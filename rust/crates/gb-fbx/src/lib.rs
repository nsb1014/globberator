//! Native FBX reader and inspector backed by `ufbx` (=0.11.8).
//!
//! Normalizes scenes into +Y-up right-handed metres with explicit untrusted-input
//! limits, emits a self-contained in-memory glTF 2.0 binary (GLB) compatible with
//! Globberator's existing GLB tools, preserves original pivot/pre-rotation/axis/unit
//! metadata in the report, and names every unsupported or missing feature explicitly
//! so nothing is dropped silently.

mod glb_out;
mod report;

use anyhow::{ensure, Context, Result};
use glb_out::GlbBuilder;
use report::{axis_name, collect_node_metadata, collect_scene_unsupported, elem_name, push_unsupported};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Untrusted-input resource limits and clip sampling settings.
#[derive(Debug, Clone)]
pub struct Limits {
    /// Maximum raw input byte length (default: 512 MiB, matching `gb_core::asset_io::GLB_BYTES`).
    pub max_file_bytes: usize,
    /// Maximum memory bytes for each `ufbx` allocator (temp + result).
    pub max_memory_bytes: usize,
    /// Maximum total vertices across all meshes in the scene.
    pub max_vertices: usize,
    /// Maximum skeleton / joint nodes (FBX bones + skin cluster targets).
    pub max_bones: usize,
    /// Maximum duration in seconds for any single animation clip (`AnimStack`).
    pub max_clip_seconds: f64,
    /// Maximum scene graph depth.
    pub max_node_depth: u32,
    /// Maximum total blend shape channels across all meshes.
    pub max_morph_targets: usize,
    /// Maximum total texture objects in the scene.
    pub max_textures: usize,
    /// Sampling rate in Hz for converting FBX animation curves into sampled glTF frames.
    pub sample_rate_hz: f64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_file_bytes: gb_core::asset_io::GLB_BYTES as usize,
            max_memory_bytes: 512 * 1024 * 1024,
            max_vertices: 500_000,
            max_bones: 512,
            max_clip_seconds: 300.0,
            max_node_depth: 128,
            max_morph_targets: 256,
            max_textures: 128,
            sample_rate_hz: 30.0,
        }
    }
}

/// Output of reading an FBX file: an in-memory glTF 2.0 GLB plus a structured report.
#[derive(Debug, Clone)]
pub struct FbxReadResult {
    pub glb: Vec<u8>,
    pub report: Value,
}

/// Read an FBX file from disk under `gb_core::asset_io` byte limits.
pub fn read_fbx_file(path: &Path, limits: &Limits) -> Result<FbxReadResult> {
    let bytes = gb_core::asset_io::read(path, limits.max_file_bytes as u64)
        .with_context(|| format!("read FBX {}", path.display()))?;
    read_fbx_bytes(&bytes, limits).with_context(|| format!("parse FBX {}", path.display()))
}

/// Read an FBX scene from in-memory bytes with strict untrusted-input limits.
pub fn read_fbx_bytes(bytes: &[u8], limits: &Limits) -> Result<FbxReadResult> {
    ensure!(!bytes.is_empty(), "FBX input is empty");
    ensure!(
        bytes.len() <= limits.max_file_bytes,
        "FBX input is {} bytes, exceeding max_file_bytes limit of {}",
        bytes.len(),
        limits.max_file_bytes
    );
    ensure!(
        limits.sample_rate_hz.is_finite() && limits.sample_rate_hz > 0.0,
        "sample_rate_hz must be finite and positive, got {}",
        limits.sample_rate_hz
    );

    let mut opts = ufbx::LoadOpts::default();
    opts.temp_allocator.memory_limit = limits.max_memory_bytes;
    opts.result_allocator.memory_limit = limits.max_memory_bytes;
    opts.node_depth_limit = limits.max_node_depth;
    opts.load_external_files = false;
    opts.file_format = ufbx::FileFormat::Fbx;
    opts.generate_missing_normals = true;
    opts.normalize_normals = true;
    opts.normalize_tangents = true;
    opts.clean_skin_weights = true;
    opts.use_blender_pbr_material = true;
    opts.target_axes = ufbx::CoordinateAxes::right_handed_y_up();
    opts.target_unit_meters = 1.0;
    opts.space_conversion = ufbx::SpaceConversion::ModifyGeometry;
    opts.geometry_transform_handling = ufbx::GeometryTransformHandling::ModifyGeometry;
    opts.pivot_handling = ufbx::PivotHandling::AdjustToPivot;
    opts.inherit_mode_handling = ufbx::InheritModeHandling::Compensate;

    let scene = ufbx::load_memory(bytes, opts)
        .map_err(|e| anyhow::anyhow!("ufbx failed to parse FBX ({:?}): {}", e.type_, e.description))?;

    enforce_limits(&scene, limits)?;

    let mut unsupported: Vec<Value> = Vec::new();
    let mut missing_textures: Vec<Value> = Vec::new();
    let mut notes: Vec<String> = Vec::new();

    collect_scene_unsupported(&scene, &mut unsupported);
    let node_metadata = collect_node_metadata(&scene);

    let mut builder = GlbBuilder::new();

    // 1. Map non-root FBX nodes to glTF node indices (0..N).
    let mut node_id_to_gltf: HashMap<u32, usize> = HashMap::new();
    let mut ordered_nodes: Vec<&ufbx::Node> = Vec::new();
    for n in &scene.nodes {
        if n.is_root {
            continue;
        }
        let idx = ordered_nodes.len();
        node_id_to_gltf.insert(n.element.element_id, idx);
        ordered_nodes.push(n);
    }

    let mut gltf_nodes: Vec<Value> = ordered_nodes
        .iter()
        .map(|n| {
            let t = n.local_transform;
            let mut obj = Map::new();
            obj.insert("name".into(), json!(elem_name(&n.element, "node")));
            obj.insert(
                "translation".into(),
                json!([t.translation.x, t.translation.y, t.translation.z]),
            );
            let q = norm_quat([t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w]);
            obj.insert("rotation".into(), json!(q));
            obj.insert("scale".into(), json!([t.scale.x, t.scale.y, t.scale.z]));
            let children: Vec<usize> = n
                .children
                .iter()
                .filter_map(|c| node_id_to_gltf.get(&c.element.element_id).copied())
                .collect();
            if !children.is_empty() {
                obj.insert("children".into(), json!(children));
            }
            Value::Object(obj)
        })
        .collect();

    let scene_roots: Vec<usize> = scene
        .root_node
        .children
        .iter()
        .filter_map(|c| node_id_to_gltf.get(&c.element.element_id).copied())
        .collect();

    // 2. Materials and embedded textures.
    let mut gltf_images: Vec<Value> = Vec::new();
    let mut gltf_textures: Vec<Value> = Vec::new();
    let mut gltf_samplers: Vec<Value> = Vec::new();
    let mut tex_id_to_gltf: HashMap<u32, usize> = HashMap::new();
    let mut seen_missing_tex: HashSet<u32> = HashSet::new();
    let mut sampler_map: HashMap<(u32, u32), usize> = HashMap::new();

    let mut embed_texture = |tex: &ufbx::Texture,
                             mat_name: &str,
                             slot: &str,
                             builder: &mut GlbBuilder,
                             gltf_images: &mut Vec<Value>,
                             gltf_textures: &mut Vec<Value>,
                             gltf_samplers: &mut Vec<Value>,
                             missing_textures: &mut Vec<Value>,
                             unsupported: &mut Vec<Value>|
     -> Option<usize> {
        let tid = tex.element.element_id;
        if let Some(&idx) = tex_id_to_gltf.get(&tid) {
            return Some(idx);
        }
        let tname = elem_name(&tex.element, "texture");
        if tex.has_uv_transform {
            push_unsupported(
                unsupported,
                "textureUvTransform",
                format!("{mat_name}.{slot}:{tname}"),
                "texture UV transform is not exported to glTF base texture slot",
            );
        }
        let data: &[u8] = if !tex.content.is_empty() {
            &tex.content
        } else if let Some(v) = &tex.video {
            &v.content
        } else {
            &[]
        };
        if data.is_empty() {
            if seen_missing_tex.insert(tid) {
                let filename = tex.filename.as_ref();
                let rel = tex.relative_filename.as_ref();
                missing_textures.push(json!({
                    "material": mat_name,
                    "slot": slot,
                    "texture": tname,
                    "filename": filename,
                    "relativeFilename": rel,
                }));
                push_unsupported(
                    unsupported,
                    "missingTexture",
                    format!("{tname} ({})", if !rel.is_empty() { rel } else { filename }),
                    format!("external texture on {mat_name}.{slot} is not embedded in the FBX"),
                );
            }
            return None;
        }
        let mime = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            "image/png"
        } else if data.starts_with(&[0xff, 0xd8]) {
            "image/jpeg"
        } else {
            push_unsupported(
                unsupported,
                "textureFormat",
                format!("{mat_name}.{slot}:{tname}"),
                "embedded texture is neither PNG nor JPEG",
            );
            return None;
        };
        let wrap_s = wrap_mode_gltf(tex.wrap_u);
        let wrap_t = wrap_mode_gltf(tex.wrap_v);
        let sampler_idx = *sampler_map.entry((wrap_s, wrap_t)).or_insert_with(|| {
            let i = gltf_samplers.len();
            gltf_samplers.push(json!({
                "magFilter": 9729,
                "minFilter": 9987,
                "wrapS": wrap_s,
                "wrapT": wrap_t,
            }));
            i
        });
        let view = builder.view(data, None);
        let img_idx = gltf_images.len();
        gltf_images.push(json!({
            "name": tname,
            "mimeType": mime,
            "bufferView": view,
        }));
        let tex_idx = gltf_textures.len();
        gltf_textures.push(json!({
            "name": tname,
            "source": img_idx,
            "sampler": sampler_idx,
        }));
        tex_id_to_gltf.insert(tid, tex_idx);
        Some(tex_idx)
    };

    let mut mat_id_to_gltf: HashMap<u32, usize> = HashMap::new();
    let mut gltf_materials: Vec<Value> = Vec::new();
    for mat in &scene.materials {
        let mname = elem_name(&mat.element, "material");
        let idx = gltf_materials.len();
        mat_id_to_gltf.insert(mat.element.element_id, idx);

        let (base_rgb, base_tex_ref) = if mat.pbr.base_color.has_value || mat.pbr.base_color.texture.is_some() {
            let f = if mat.pbr.base_factor.has_value { mat.pbr.base_factor.value_vec4.x } else { 1.0 };
            let c = mat.pbr.base_color.value_vec4;
            let rgb = if mat.pbr.base_color.has_value {
                [(c.x * f).clamp(0.0, 1.0), (c.y * f).clamp(0.0, 1.0), (c.z * f).clamp(0.0, 1.0)]
            } else {
                [f.clamp(0.0, 1.0); 3]
            };
            (rgb, mat.pbr.base_color.texture.as_deref())
        } else if mat.fbx.diffuse_color.has_value || mat.fbx.diffuse_color.texture.is_some() {
            let f = if mat.fbx.diffuse_factor.has_value { mat.fbx.diffuse_factor.value_vec4.x } else { 1.0 };
            let c = mat.fbx.diffuse_color.value_vec4;
            let rgb = if mat.fbx.diffuse_color.has_value {
                [(c.x * f).clamp(0.0, 1.0), (c.y * f).clamp(0.0, 1.0), (c.z * f).clamp(0.0, 1.0)]
            } else {
                [f.clamp(0.0, 1.0); 3]
            };
            (rgb, mat.fbx.diffuse_color.texture.as_deref())
        } else {
            ([0.8, 0.8, 0.8], None)
        };

        let alpha = if mat.pbr.opacity.has_value {
            mat.pbr.opacity.value_vec4.x.clamp(0.0, 1.0)
        } else if mat.fbx.transparency_factor.has_value {
            (1.0 - mat.fbx.transparency_factor.value_vec4.x).clamp(0.0, 1.0)
        } else {
            1.0
        };

        let metallic = if mat.pbr.metalness.has_value {
            mat.pbr.metalness.value_vec4.x.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let roughness = if mat.pbr.roughness.has_value {
            mat.pbr.roughness.value_vec4.x.clamp(0.0, 1.0)
        } else {
            0.85
        };

        let mut pbr = Map::new();
        pbr.insert("baseColorFactor".into(), json!([base_rgb[0], base_rgb[1], base_rgb[2], alpha]));
        pbr.insert("metallicFactor".into(), json!(metallic));
        pbr.insert("roughnessFactor".into(), json!(roughness));

        if let Some(tex) = base_tex_ref {
            if let Some(ti) = embed_texture(
                tex,
                &mname,
                "baseColor",
                &mut builder,
                &mut gltf_images,
                &mut gltf_textures,
                &mut gltf_samplers,
                &mut missing_textures,
                &mut unsupported,
            ) {
                pbr.insert("baseColorTexture".into(), json!({"index": ti}));
            }
        }

        let mut mobj = Map::new();
        mobj.insert("name".into(), json!(mname));
        mobj.insert("pbrMetallicRoughness".into(), Value::Object(pbr));
        if alpha < 0.999 {
            mobj.insert("alphaMode".into(), json!("BLEND"));
        }

        let normal_tex_ref = mat
            .pbr
            .normal_map
            .texture
            .as_deref()
            .or(mat.fbx.normal_map.texture.as_deref());
        if let Some(tex) = normal_tex_ref {
            if let Some(ti) = embed_texture(
                tex,
                &mname,
                "normal",
                &mut builder,
                &mut gltf_images,
                &mut gltf_textures,
                &mut gltf_samplers,
                &mut missing_textures,
                &mut unsupported,
            ) {
                mobj.insert("normalTexture".into(), json!({"index": ti}));
            }
        }

        if let Some(tex) = mat.pbr.ambient_occlusion.texture.as_deref() {
            if let Some(ti) = embed_texture(
                tex,
                &mname,
                "occlusion",
                &mut builder,
                &mut gltf_images,
                &mut gltf_textures,
                &mut gltf_samplers,
                &mut missing_textures,
                &mut unsupported,
            ) {
                mobj.insert("occlusionTexture".into(), json!({"index": ti}));
            }
        }

        let (em_rgb, em_tex_ref) = if mat.pbr.emission_color.has_value || mat.pbr.emission_color.texture.is_some() {
            let f = if mat.pbr.emission_factor.has_value { mat.pbr.emission_factor.value_vec4.x } else { 1.0 };
            let c = mat.pbr.emission_color.value_vec4;
            ([(c.x * f).clamp(0.0, 1.0), (c.y * f).clamp(0.0, 1.0), (c.z * f).clamp(0.0, 1.0)], mat.pbr.emission_color.texture.as_deref())
        } else if mat.fbx.emission_color.has_value || mat.fbx.emission_color.texture.is_some() {
            let f = if mat.fbx.emission_factor.has_value { mat.fbx.emission_factor.value_vec4.x } else { 1.0 };
            let c = mat.fbx.emission_color.value_vec4;
            ([(c.x * f).clamp(0.0, 1.0), (c.y * f).clamp(0.0, 1.0), (c.z * f).clamp(0.0, 1.0)], mat.fbx.emission_color.texture.as_deref())
        } else {
            ([0.0; 3], None)
        };
        if em_rgb.iter().any(|&v| v > 1e-6) {
            mobj.insert("emissiveFactor".into(), json!(em_rgb));
        }
        if let Some(tex) = em_tex_ref {
            if let Some(ti) = embed_texture(
                tex,
                &mname,
                "emissive",
                &mut builder,
                &mut gltf_images,
                &mut gltf_textures,
                &mut gltf_samplers,
                &mut missing_textures,
                &mut unsupported,
            ) {
                mobj.insert("emissiveTexture".into(), json!({"index": ti}));
            }
        }

        // Report unsupported / unmapped material texture slots explicitly so nothing is dropped silently.
        for (slot, map) in [
            ("roughnessTexture", &mat.pbr.roughness),
            ("metalnessTexture", &mat.pbr.metalness),
            ("opacityTexture", &mat.pbr.opacity),
            ("bumpMap", &mat.fbx.bump),
            ("displacementMap", &mat.pbr.displacement_map),
            ("fbxDisplacement", &mat.fbx.displacement),
            ("transmission", &mat.pbr.transmission_color),
            ("subsurface", &mat.pbr.subsurface_color),
            ("sheen", &mat.pbr.sheen_color),
            ("coat", &mat.pbr.coat_color),
            ("specularColor", &mat.fbx.specular_color),
            ("reflection", &mat.fbx.reflection_color),
        ] {
            if let Some(tex) = map.texture.as_deref() {
                let tname = elem_name(&tex.element, "texture");
                push_unsupported(
                    &mut unsupported,
                    "materialTextureSlot",
                    format!("{mname}.{slot}:{tname}"),
                    format!("texture slot {slot} is not packed into glTF ORM/PBR maps"),
                );
            }
        }

        gltf_materials.push(Value::Object(mobj));
    }

    // Check any standalone scene textures not referenced by a material.
    for tex in &scene.textures {
        let tid = tex.element.element_id;
        if !tex_id_to_gltf.contains_key(&tid) && !seen_missing_tex.contains(&tid) {
            let tname = elem_name(&tex.element, "texture");
            let data: &[u8] = if !tex.content.is_empty() {
                &tex.content
            } else if let Some(v) = &tex.video {
                &v.content
            } else {
                &[]
            };
            if data.is_empty() && tex.has_file {
                let filename = tex.filename.as_ref();
                let rel = tex.relative_filename.as_ref();
                missing_textures.push(json!({
                    "material": Value::Null,
                    "slot": "unreferenced",
                    "texture": tname,
                    "filename": filename,
                    "relativeFilename": rel,
                }));
                push_unsupported(
                    &mut unsupported,
                    "missingTexture",
                    format!("{tname} ({})", if !rel.is_empty() { rel } else { filename }),
                    "external texture file is not embedded in the FBX",
                );
            }
        }
    }

    // Ensure at least one default material exists if any mesh lacks a material.
    let mut default_material_idx: Option<usize> = None;

    // 3. Meshes, skins, and blend shapes.
    let mut gltf_meshes: Vec<Value> = Vec::new();
    let mut gltf_skins: Vec<Value> = Vec::new();
    let mut eval_meshes: Vec<EvalMeshData> = Vec::new();
    let mut mesh_blend_channels: Vec<Vec<&ufbx::BlendChannel>> = Vec::new();

    let mut total_triangles = 0usize;
    let mut total_exported_verts = 0usize;
    let mut triangulated_ngons = 0usize;

    for (gltf_node_idx, node) in ordered_nodes.iter().enumerate() {
        let Some(mesh) = node.mesh.as_deref() else {
            continue;
        };
        let mesh_name = elem_name(&mesh.element, "mesh");

        if mesh.num_point_faces > 0 || mesh.num_line_faces > 0 || mesh.num_empty_faces > 0 {
            push_unsupported(
                &mut unsupported,
                "nonTriangleFaces",
                mesh_name.clone(),
                format!(
                    "mesh has {} point, {} line, {} empty face(s) skipped",
                    mesh.num_point_faces, mesh.num_line_faces, mesh.num_empty_faces
                ),
            );
        }
        if mesh.uv_sets.len() > 1 {
            for uv in mesh.uv_sets.iter().skip(1) {
                push_unsupported(
                    &mut unsupported,
                    "uvSet",
                    format!("{mesh_name}:{}", uv.name.as_ref()),
                    "only the primary UV set (TEXCOORD_0) is exported",
                );
            }
        }
        if mesh.color_sets.len() > 1 {
            for cs in mesh.color_sets.iter().skip(1) {
                push_unsupported(
                    &mut unsupported,
                    "colorSet",
                    format!("{mesh_name}:{}", cs.name.as_ref()),
                    "only the primary vertex color set (COLOR_0) is exported",
                );
            }
        }
        if mesh.skin_deformers.len() > 1 {
            for sd in mesh.skin_deformers.iter().skip(1) {
                push_unsupported(
                    &mut unsupported,
                    "skinDeformer",
                    format!("{mesh_name}:{}", elem_name(&sd.element, "skin")),
                    "multiple skin deformers on one mesh are not supported in glTF; only the first is used",
                );
            }
        }
        for cd in &mesh.cache_deformers {
            push_unsupported(
                &mut unsupported,
                "cacheDeformer",
                format!("{mesh_name}:{}", elem_name(&cd.element, "cache")),
                "cache deformer on mesh is not imported into GLB",
            );
        }

        // Primary skin deformer (if any).
        let mut skin_idx_opt: Option<usize> = None;
        let mut skin_joints: Vec<usize> = Vec::new();
        let mut skin_ibms: Vec<[f64; 16]> = Vec::new();
        let mut cluster_to_joint: Vec<Option<u16>> = Vec::new();

        let primary_skin = mesh.skin_deformers.first().map(|s| s.as_ref());
        if let Some(skin) = primary_skin {
            if matches!(
                skin.skinning_method,
                ufbx::SkinningMethod::DualQuaternion | ufbx::SkinningMethod::BlendedDqLinear
            ) {
                push_unsupported(
                    &mut unsupported,
                    "skinningMethod",
                    format!("{mesh_name}:{}", elem_name(&skin.element, "skin")),
                    format!("{:?} skinning approximated as linear blend skinning in glTF", skin.skinning_method),
                );
            }
            let mut ibm_f32: Vec<f32> = Vec::new();
            for cluster in &skin.clusters {
                if let Some(bone_node) = cluster.bone_node.as_deref() {
                    if let Some(&j_idx) = node_id_to_gltf.get(&bone_node.element.element_id) {
                        let local_j = skin_joints.len();
                        skin_joints.push(j_idx);
                        let m64 = matrix_to_col_major_f64(&cluster.geometry_to_bone);
                        skin_ibms.push(m64);
                        ibm_f32.extend(m64.iter().map(|&v| v as f32));
                        cluster_to_joint.push(Some(local_j as u16));
                    } else {
                        cluster_to_joint.push(None);
                    }
                } else {
                    cluster_to_joint.push(None);
                }
            }
            if !skin_joints.is_empty() {
                let ibm_acc = builder.accessor_f32(&ibm_f32, 16, "MAT4", None, false);
                let s_idx = gltf_skins.len();
                gltf_skins.push(json!({
                    "name": elem_name(&skin.element, "skin"),
                    "joints": skin_joints,
                    "inverseBindMatrices": ibm_acc,
                }));
                skin_idx_opt = Some(s_idx);
            }
        }

        // Collect blend shape channels across all blend deformers on this mesh.
        let mut blend_channels: Vec<&ufbx::BlendChannel> = Vec::new();
        let mut target_names: Vec<String> = Vec::new();
        let mut target_default_weights: Vec<f64> = Vec::new();
        let mut target_vert_pos: Vec<HashMap<u32, [f32; 3]>> = Vec::new();
        let mut target_vert_nrm: Vec<HashMap<u32, [f32; 3]>> = Vec::new();

        for bd in &mesh.blend_deformers {
            for ch in &bd.channels {
                let cname = elem_name(&ch.element, "blendChannel");
                if ch.keyframes.len() > 1 {
                    push_unsupported(
                        &mut unsupported,
                        "blendInBetweenKeyframes",
                        format!("{mesh_name}:{cname}"),
                        format!("blend channel has {} keyframes; only the primary target shape is exported", ch.keyframes.len()),
                    );
                }
                let shape_opt = ch
                    .target_shape
                    .as_deref()
                    .or_else(|| ch.keyframes.last().map(|k| k.shape.as_ref()));
                let Some(shape) = shape_opt else {
                    push_unsupported(
                        &mut unsupported,
                        "emptyBlendChannel",
                        format!("{mesh_name}:{cname}"),
                        "blend channel has no target shape",
                    );
                    continue;
                };
                let mut pos_map = HashMap::with_capacity(shape.num_offsets);
                let mut nrm_map = HashMap::new();
                for k in 0..shape.num_offsets {
                    let v = shape.offset_vertices[k];
                    if k < shape.position_offsets.len() {
                        let d = shape.position_offsets[k];
                        pos_map.insert(v, [d.x as f32, d.y as f32, d.z as f32]);
                    }
                    if k < shape.normal_offsets.len() {
                        let d = shape.normal_offsets[k];
                        nrm_map.insert(v, [d.x as f32, d.y as f32, d.z as f32]);
                    }
                }
                blend_channels.push(ch);
                target_names.push(cname);
                target_default_weights.push(ch.weight);
                target_vert_pos.push(pos_map);
                target_vert_nrm.push(nrm_map);
            }
        }

        // Partition faces by material_parts if multi-material, else one part for all faces.
        let face_groups: Vec<(Option<usize>, Vec<u32>)> = if !mesh.material_parts.is_empty() {
            mesh.material_parts
                .iter()
                .filter(|p| p.num_triangles > 0)
                .map(|p| {
                    let mat_gltf = mesh
                        .materials
                        .get(p.index as usize)
                        .and_then(|m| mat_id_to_gltf.get(&m.element.element_id).copied())
                        .or_else(|| {
                            node.materials
                                .get(p.index as usize)
                                .and_then(|m| mat_id_to_gltf.get(&m.element.element_id).copied())
                        });
                    (mat_gltf, p.face_indices.as_ref().to_vec())
                })
                .collect()
        } else {
            let mat_gltf = node
                .materials
                .first()
                .or_else(|| mesh.materials.first())
                .and_then(|m| mat_id_to_gltf.get(&m.element.element_id).copied());
            vec![(mat_gltf, (0..mesh.num_faces as u32).collect())]
        };

        let mut primitives: Vec<Value> = Vec::new();
        let mut tri_buf = vec![0u32; mesh.max_face_triangles.max(1) * 3];
        let mut truncated_skin_verts = 0usize;
        let mut max_dropped_weight = 0.0f64;

        // Collect a compact vertex sample for clip midpoint vertex error measurement.
        let mut sample_fbx_verts: Vec<usize> = Vec::new();
        let mut sample_rest_pos: Vec<[f64; 3]> = Vec::new();
        let mut sample_skin_joints: Vec<[usize; 4]> = Vec::new();
        let mut sample_skin_weights: Vec<[f64; 4]> = Vec::new();
        let mut sample_morph_deltas: Vec<Vec<[f64; 3]>> = vec![Vec::new(); blend_channels.len()];
        let mut seen_sample_v: HashSet<usize> = HashSet::new();

        let has_uv = mesh.vertex_uv.exists;
        let has_tangent = mesh.vertex_tangent.exists && mesh.vertex_bitangent.exists;
        let has_color = mesh.vertex_color.exists;

        for (mat_gltf_opt, face_indices) in face_groups {
            let mut positions: Vec<f32> = Vec::new();
            let mut normals: Vec<f32> = Vec::new();
            let mut uvs: Vec<f32> = Vec::new();
            let mut tangents: Vec<f32> = Vec::new();
            let mut colors: Vec<f32> = Vec::new();
            let mut joints: Vec<u16> = Vec::new();
            let mut weights: Vec<f32> = Vec::new();
            let mut indices: Vec<u32> = Vec::new();
            let mut morph_pos: Vec<Vec<f32>> = vec![Vec::new(); blend_channels.len()];
            let mut morph_nrm: Vec<Vec<f32>> = vec![Vec::new(); blend_channels.len()];

            for &fi in &face_indices {
                let face = mesh.faces[fi as usize];
                if face.num_indices < 3 {
                    continue;
                }
                if face.num_indices > 3 {
                    triangulated_ngons += 1;
                }
                let num_tris = mesh.triangulate_face(&mut tri_buf, face) as usize;
                for t in 0..num_tris {
                    total_triangles += 1;
                    for k in 0..3 {
                        let corner = tri_buf[t * 3 + k] as usize;
                        let fbx_v = mesh.vertex_indices[corner];
                        let out_v = (positions.len() / 3) as u32;
                        indices.push(out_v);

                        let p = mesh.vertex_position[corner];
                        positions.extend_from_slice(&[p.x as f32, p.y as f32, p.z as f32]);

                        let n = if mesh.vertex_normal.exists {
                            mesh.vertex_normal[corner]
                        } else {
                            ufbx::Vec3 { x: 0.0, y: 1.0, z: 0.0 }
                        };
                        normals.extend_from_slice(&[n.x as f32, n.y as f32, n.z as f32]);

                        if has_uv {
                            let uv = mesh.vertex_uv[corner];
                            // FBX UV origin is bottom-left; glTF UV origin is top-left.
                            uvs.extend_from_slice(&[uv.x as f32, (1.0 - uv.y) as f32]);
                        }
                        if has_tangent {
                            let tg = mesh.vertex_tangent[corner];
                            let bt = mesh.vertex_bitangent[corner];
                            let cx = n.y * tg.z - n.z * tg.y;
                            let cy = n.z * tg.x - n.x * tg.z;
                            let cz = n.x * tg.y - n.y * tg.x;
                            let w = if cx * bt.x + cy * bt.y + cz * bt.z >= 0.0 { 1.0f32 } else { -1.0f32 };
                            tangents.extend_from_slice(&[tg.x as f32, tg.y as f32, tg.z as f32, w]);
                        }
                        if has_color {
                            let c = mesh.vertex_color[corner];
                            colors.extend_from_slice(&[
                                c.x.clamp(0.0, 1.0) as f32,
                                c.y.clamp(0.0, 1.0) as f32,
                                c.z.clamp(0.0, 1.0) as f32,
                                c.w.clamp(0.0, 1.0) as f32,
                            ]);
                        }

                        let (mut j4, mut w4) = ([0u16; 4], [0.0f32; 4]);
                        if let Some(skin) = primary_skin {
                            if skin_idx_opt.is_some() && (fbx_v as usize) < skin.vertices.len() {
                                let sv = skin.vertices[fbx_v as usize];
                                let begin = sv.weight_begin as usize;
                                let end = begin + sv.num_weights as usize;
                                let mut pairs: Vec<(u16, f64)> = skin.weights.as_ref()[begin..end]
                                    .iter()
                                    .filter_map(|sw| {
                                        let j = cluster_to_joint.get(sw.cluster_index as usize).copied().flatten()?;
                                        if sw.weight > 0.0 { Some((j, sw.weight)) } else { None }
                                    })
                                    .collect();
                                pairs.sort_by(|a, b| b.1.total_cmp(&a.1));
                                if pairs.len() > 4 {
                                    truncated_skin_verts += 1;
                                    let dropped: f64 = pairs[4..].iter().map(|x| x.1).sum();
                                    max_dropped_weight = max_dropped_weight.max(dropped);
                                    pairs.truncate(4);
                                }
                                let sum: f64 = pairs.iter().map(|x| x.1).sum();
                                if sum > 1e-12 {
                                    for (slot, &(j, w)) in pairs.iter().enumerate() {
                                        j4[slot] = j;
                                        w4[slot] = (w / sum) as f32;
                                    }
                                } else {
                                    w4[0] = 1.0;
                                }
                            } else {
                                w4[0] = 1.0;
                            }
                            joints.extend_from_slice(&j4);
                            weights.extend_from_slice(&w4);
                        }

                        for (ti, (pm, nm)) in target_vert_pos.iter().zip(&target_vert_nrm).enumerate() {
                            let dp = pm.get(&fbx_v).copied().unwrap_or([0.0; 3]);
                            morph_pos[ti].extend_from_slice(&dp);
                            let dn = nm.get(&fbx_v).copied().unwrap_or([0.0; 3]);
                            morph_nrm[ti].extend_from_slice(&dn);
                        }

                        // Record unique vertices (up to 512 per mesh) for fast clip error checks.
                        if sample_fbx_verts.len() < 512 && seen_sample_v.insert(fbx_v as usize) {
                            sample_fbx_verts.push(fbx_v as usize);
                            sample_rest_pos.push([p.x, p.y, p.z]);
                            sample_skin_joints.push([j4[0] as usize, j4[1] as usize, j4[2] as usize, j4[3] as usize]);
                            sample_skin_weights.push([w4[0] as f64, w4[1] as f64, w4[2] as f64, w4[3] as f64]);
                            for (ti, pm) in target_vert_pos.iter().enumerate() {
                                let dp = pm.get(&fbx_v).copied().unwrap_or([0.0; 3]);
                                sample_morph_deltas[ti].push([dp[0] as f64, dp[1] as f64, dp[2] as f64]);
                            }
                        }
                    }
                }
            }

            if indices.is_empty() {
                continue;
            }
            let vcount = positions.len() / 3;
            total_exported_verts += vcount;

            let mat_idx = match mat_gltf_opt {
                Some(i) => i,
                None => *default_material_idx.get_or_insert_with(|| {
                    let i = gltf_materials.len();
                    gltf_materials.push(json!({
                        "name": "default",
                        "pbrMetallicRoughness": {
                            "baseColorFactor": [0.8, 0.8, 0.8, 1.0],
                            "metallicFactor": 0.0,
                            "roughnessFactor": 0.85,
                        }
                    }));
                    i
                }),
            };

            let mut attrs = Map::new();
            attrs.insert("POSITION".into(), json!(builder.accessor_f32(&positions, 3, "VEC3", Some(34962), true)));
            attrs.insert("NORMAL".into(), json!(builder.accessor_f32(&normals, 3, "VEC3", Some(34962), false)));
            if has_uv {
                attrs.insert("TEXCOORD_0".into(), json!(builder.accessor_f32(&uvs, 2, "VEC2", Some(34962), false)));
            }
            if has_tangent {
                attrs.insert("TANGENT".into(), json!(builder.accessor_f32(&tangents, 4, "VEC4", Some(34962), false)));
            }
            if has_color {
                attrs.insert("COLOR_0".into(), json!(builder.accessor_f32(&colors, 4, "VEC4", Some(34962), false)));
            }
            if skin_idx_opt.is_some() {
                attrs.insert("JOINTS_0".into(), json!(builder.accessor_u16(&joints, 4, "VEC4", Some(34962))));
                attrs.insert("WEIGHTS_0".into(), json!(builder.accessor_f32(&weights, 4, "VEC4", Some(34962), false)));
            }
            let idx_acc = builder.indices(&indices, vcount);
            let mut prim = json!({
                "attributes": attrs,
                "indices": idx_acc,
                "material": mat_idx,
                "mode": 4,
            });
            if !blend_channels.is_empty() {
                let mut targets = Vec::with_capacity(blend_channels.len());
                for ti in 0..blend_channels.len() {
                    let mut tobj = Map::new();
                    tobj.insert(
                        "POSITION".into(),
                        json!(builder.accessor_f32(&morph_pos[ti], 3, "VEC3", None, true)),
                    );
                    if morph_nrm[ti].iter().any(|&v| v.abs() > 1e-7) {
                        tobj.insert(
                            "NORMAL".into(),
                            json!(builder.accessor_f32(&morph_nrm[ti], 3, "VEC3", None, false)),
                        );
                    }
                    targets.push(Value::Object(tobj));
                }
                prim["targets"] = Value::Array(targets);
            }
            primitives.push(prim);
        }

        if truncated_skin_verts > 0 {
            push_unsupported(
                &mut unsupported,
                "skinWeightsOver4",
                mesh_name.clone(),
                format!(
                    "{truncated_skin_verts} vertex corner(s) had >4 bone influences; kept top 4 normalized (max dropped weight {:.4})",
                    max_dropped_weight
                ),
            );
        }

        if !primitives.is_empty() {
            let m_idx = gltf_meshes.len();
            let mut mobj = Map::new();
            mobj.insert("name".into(), json!(mesh_name));
            mobj.insert("primitives".into(), Value::Array(primitives));
            if !blend_channels.is_empty() {
                mobj.insert("weights".into(), json!(target_default_weights));
                mobj.insert("extras".into(), json!({"targetNames": target_names}));
            }
            gltf_meshes.push(Value::Object(mobj));

            let nobj = gltf_nodes[gltf_node_idx].as_object_mut().unwrap();
            nobj.insert("mesh".into(), json!(m_idx));
            if let Some(si) = skin_idx_opt {
                nobj.insert("skin".into(), json!(si));
            }
            eval_meshes.push(EvalMeshData {
                gltf_node_idx,
                fbx_node_id: node.element.element_id,
                skin_joints,
                skin_ibms,
                sample_fbx_verts,
                sample_rest_pos,
                sample_skin_joints,
                sample_skin_weights,
                sample_morph_deltas,
            });
            mesh_blend_channels.push(blend_channels);
        }
    }

    if triangulated_ngons > 0 {
        notes.push(format!("triangulated {triangulated_ngons} non-triangle polygon face(s)"));
    }

    // 4. Sample animation clips and measure midpoint vertex error.
    let mut gltf_animations: Vec<Value> = Vec::new();
    let mut clip_reports: Vec<Value> = Vec::new();

    // Parent index lookup for forward kinematics during clip midpoint evaluation.
    let node_parents: Vec<Option<usize>> = ordered_nodes
        .iter()
        .map(|n| {
            n.parent
                .as_deref()
                .filter(|p| !p.is_root)
                .and_then(|p| node_id_to_gltf.get(&p.element.element_id).copied())
        })
        .collect();

    for stack in &scene.anim_stacks {
        let cname = elem_name(&stack.element, "clip");
        let t0 = stack.time_begin;
        let t1 = stack.time_end.max(t0);
        let dur = t1 - t0;
        let hz = limits.sample_rate_hz;
        let n_frames: usize = if dur <= 1e-9 {
            1
        } else {
            ((dur * hz).ceil() as usize).max(1) + 1
        };

        let mut times_f32 = Vec::with_capacity(n_frames);
        let mut src_times = Vec::with_capacity(n_frames);
        for k in 0..n_frames {
            let rel = if n_frames == 1 {
                0.0
            } else {
                (k as f64 / (n_frames - 1) as f64) * dur
            };
            times_f32.push(rel as f32);
            src_times.push(t0 + rel);
        }

        // Sample every node's TRS across frames.
        let mut sampled_t: Vec<Vec<[f64; 3]>> = vec![Vec::with_capacity(n_frames); ordered_nodes.len()];
        let mut sampled_r: Vec<Vec<[f64; 4]>> = vec![Vec::with_capacity(n_frames); ordered_nodes.len()];
        let mut sampled_s: Vec<Vec<[f64; 3]>> = vec![Vec::with_capacity(n_frames); ordered_nodes.len()];

        for &st in &src_times {
            for (ni, node) in ordered_nodes.iter().enumerate() {
                let tr = ufbx::evaluate_transform(&stack.anim, node, st);
                sampled_t[ni].push([tr.translation.x, tr.translation.y, tr.translation.z]);
                let mut q = norm_quat([tr.rotation.x, tr.rotation.y, tr.rotation.z, tr.rotation.w]);
                if let Some(prev) = sampled_r[ni].last() {
                    if dot4(*prev, q) < 0.0 {
                        q = [-q[0], -q[1], -q[2], -q[3]];
                    }
                }
                sampled_r[ni].push(q);
                sampled_s[ni].push([tr.scale.x, tr.scale.y, tr.scale.z]);
            }
        }

        // Sample blend weights for every mesh with blend shapes.
        let mut sampled_w: Vec<Vec<Vec<f64>>> = Vec::with_capacity(eval_meshes.len());
        for channels_for_mesh in &mesh_blend_channels {
            let mut frames_w = Vec::with_capacity(n_frames);
            for &st in &src_times {
                let mut fw = Vec::with_capacity(channels_for_mesh.len());
                for ch in channels_for_mesh {
                    fw.push(ufbx::evaluate_blend_weight(&stack.anim, ch, st));
                }
                frames_w.push(fw);
            }
            sampled_w.push(frames_w);
        }

        let mut samplers: Vec<Value> = Vec::new();
        let mut channels: Vec<Value> = Vec::new();
        let time_acc = builder.accessor_f32(&times_f32, 1, "SCALAR", None, true);

        for (ni, node) in ordered_nodes.iter().enumerate() {
            let rest = node.local_transform;
            let rt = [rest.translation.x, rest.translation.y, rest.translation.z];
            let rr = norm_quat([rest.rotation.x, rest.rotation.y, rest.rotation.z, rest.rotation.w]);
            let rs = [rest.scale.x, rest.scale.y, rest.scale.z];

            if varies3(&sampled_t[ni], rt) {
                let flat: Vec<f32> = sampled_t[ni].iter().flatten().map(|&v| v as f32).collect();
                let out = builder.accessor_f32(&flat, 3, "VEC3", None, false);
                let si = samplers.len();
                samplers.push(json!({"input": time_acc, "output": out, "interpolation": "LINEAR"}));
                channels.push(json!({"sampler": si, "target": {"node": ni, "path": "translation"}}));
            }
            if varies_quat(&sampled_r[ni], rr) {
                let flat: Vec<f32> = sampled_r[ni].iter().flatten().map(|&v| v as f32).collect();
                let out = builder.accessor_f32(&flat, 4, "VEC4", None, false);
                let si = samplers.len();
                samplers.push(json!({"input": time_acc, "output": out, "interpolation": "LINEAR"}));
                channels.push(json!({"sampler": si, "target": {"node": ni, "path": "rotation"}}));
            }
            if varies3(&sampled_s[ni], rs) {
                let flat: Vec<f32> = sampled_s[ni].iter().flatten().map(|&v| v as f32).collect();
                let out = builder.accessor_f32(&flat, 3, "VEC3", None, false);
                let si = samplers.len();
                samplers.push(json!({"input": time_acc, "output": out, "interpolation": "LINEAR"}));
                channels.push(json!({"sampler": si, "target": {"node": ni, "path": "scale"}}));
            }
        }

        for (mi, (em, channels_for_mesh)) in eval_meshes.iter().zip(&mesh_blend_channels).enumerate() {
            if channels_for_mesh.is_empty() {
                continue;
            }
            let defaults: Vec<f64> = channels_for_mesh.iter().map(|c| c.weight).collect();
            let varies = sampled_w[mi]
                .iter()
                .any(|fw| fw.iter().zip(&defaults).any(|(a, b)| (a - b).abs() > 1e-6));
            if varies {
                let flat: Vec<f32> = sampled_w[mi].iter().flatten().map(|&v| v as f32).collect();
                let out = builder.accessor_f32(&flat, 1, "SCALAR", None, false);
                let si = samplers.len();
                samplers.push(json!({"input": time_acc, "output": out, "interpolation": "LINEAR"}));
                channels.push(json!({"sampler": si, "target": {"node": em.gltf_node_idx, "path": "weights"}}));
            }
        }

        // Measure largest vertex error between sampled frames against exact ufbx evaluation.
        let max_vertex_error_m = measure_clip_midpoint_error(
            &scene,
            stack,
            &src_times,
            &node_parents,
            &sampled_t,
            &sampled_r,
            &sampled_s,
            &sampled_w,
            &eval_meshes,
            limits,
        )?;

        if !channels.is_empty() {
            gltf_animations.push(json!({
                "name": cname,
                "samplers": samplers,
                "channels": channels,
            }));
        }
        clip_reports.push(json!({
            "name": cname,
            "durationSeconds": dur,
            "sourceTimeBegin": t0,
            "sourceTimeEnd": t1,
            "sampleRateHz": hz,
            "frames": n_frames,
            "channels": channels.len(),
            "maxVertexErrorM": max_vertex_error_m,
        }));
    }

    let num_skins = gltf_skins.len();
    let num_embedded_textures = gltf_textures.len();

    // 5. Assemble final GLB document.
    let mut root = Map::new();
    root.insert("scene".into(), json!(0));
    root.insert("scenes".into(), json!([{"name": "fbx_scene", "nodes": scene_roots}]));
    root.insert("nodes".into(), Value::Array(gltf_nodes));
    if !gltf_meshes.is_empty() {
        root.insert("meshes".into(), Value::Array(gltf_meshes));
    }
    if !gltf_materials.is_empty() {
        root.insert("materials".into(), Value::Array(gltf_materials));
    }
    if !gltf_skins.is_empty() {
        root.insert("skins".into(), Value::Array(gltf_skins));
    }
    if !gltf_images.is_empty() {
        root.insert("images".into(), Value::Array(gltf_images));
        root.insert("textures".into(), Value::Array(gltf_textures));
        root.insert("samplers".into(), Value::Array(gltf_samplers));
    }
    if !gltf_animations.is_empty() {
        root.insert("animations".into(), Value::Array(gltf_animations));
    }

    let glb = builder.finish(root);

    // Self-verify that Globberator's own GLB parser accepts what we emitted.
    gb_gltf::Glb::parse(&glb).context("internal error: emitted GLB failed gb_gltf::Glb::parse")?;

    let bone_count = count_bones(&scene);
    let report = json!({
        "source": {
            "fileVersion": scene.metadata.version,
            "isAscii": scene.metadata.ascii,
            "originalAxisUp": axis_name(scene.settings.original_axis_up),
            "originalUnitMeters": scene.settings.original_unit_meters,
            "framesPerSecond": scene.settings.frames_per_second,
            "normalizedAxes": "right_handed_y_up",
            "normalizedUnitMeters": 1.0,
        },
        "limits": {
            "maxFileBytes": limits.max_file_bytes,
            "maxMemoryBytes": limits.max_memory_bytes,
            "maxVertices": limits.max_vertices,
            "maxBones": limits.max_bones,
            "maxClipSeconds": limits.max_clip_seconds,
            "maxNodeDepth": limits.max_node_depth,
            "maxMorphTargets": limits.max_morph_targets,
            "maxTextures": limits.max_textures,
            "sampleRateHz": limits.sample_rate_hz,
        },
        "summary": {
            "nodes": ordered_nodes.len(),
            "bones": bone_count,
            "meshes": eval_meshes.len(),
            "vertices": total_exported_verts,
            "triangles": total_triangles,
            "skins": num_skins,
            "morphTargets": scene.blend_channels.len(),
            "materials": scene.materials.len(),
            "embeddedTextures": num_embedded_textures,
            "missingTextures": missing_textures.len(),
            "clips": clip_reports.len(),
        },
        "nodeMetadata": node_metadata,
        "clips": clip_reports,
        "missingTextures": missing_textures,
        "unsupported": unsupported,
        "notes": notes,
    });

    Ok(FbxReadResult { glb, report })
}

fn count_bones(scene: &ufbx::Scene) -> usize {
    let mut ids: HashSet<u32> = HashSet::new();
    for n in &scene.nodes {
        if n.bone.is_some() {
            ids.insert(n.element.element_id);
        }
    }
    for c in &scene.skin_clusters {
        if let Some(bn) = c.bone_node.as_deref() {
            ids.insert(bn.element.element_id);
        }
    }
    ids.len()
}

fn enforce_limits(scene: &ufbx::Scene, limits: &Limits) -> Result<()> {
    let total_verts: usize = scene.meshes.iter().map(|m| m.num_vertices).sum();
    ensure!(
        total_verts <= limits.max_vertices,
        "FBX has {total_verts} vertices, exceeding max_vertices limit of {}",
        limits.max_vertices
    );
    let bones = count_bones(scene);
    ensure!(
        bones <= limits.max_bones,
        "FBX has {bones} bones, exceeding max_bones limit of {}",
        limits.max_bones
    );
    let max_depth = scene.nodes.iter().map(|n| n.node_depth).max().unwrap_or(0);
    ensure!(
        max_depth <= limits.max_node_depth,
        "FBX node depth {max_depth} exceeds max_node_depth limit of {}",
        limits.max_node_depth
    );
    ensure!(
        scene.blend_channels.len() <= limits.max_morph_targets,
        "FBX has {} blend shape channels, exceeding max_morph_targets limit of {}",
        scene.blend_channels.len(),
        limits.max_morph_targets
    );
    ensure!(
        scene.textures.len() <= limits.max_textures,
        "FBX has {} textures, exceeding max_textures limit of {}",
        scene.textures.len(),
        limits.max_textures
    );
    for stack in &scene.anim_stacks {
        let dur = stack.time_end - stack.time_begin;
        ensure!(
            dur.is_finite() && dur >= 0.0,
            "FBX clip {:?} has invalid time span {}..{}",
            elem_name(&stack.element, "clip"),
            stack.time_begin,
            stack.time_end
        );
        ensure!(
            dur <= limits.max_clip_seconds,
            "FBX clip {:?} is {:.2}s long, exceeding max_clip_seconds limit of {:.2}s",
            elem_name(&stack.element, "clip"),
            dur,
            limits.max_clip_seconds
        );
    }
    Ok(())
}

fn wrap_mode_gltf(w: ufbx::WrapMode) -> u32 {
    match w {
        ufbx::WrapMode::Clamp => 33071,
        ufbx::WrapMode::Repeat => 10497,
    }
}

fn matrix_to_col_major_f64(m: &ufbx::Matrix) -> [f64; 16] {
    [
        m.m00, m.m10, m.m20, 0.0,
        m.m01, m.m11, m.m21, 0.0,
        m.m02, m.m12, m.m22, 0.0,
        m.m03, m.m13, m.m23, 1.0,
    ]
}

fn norm_quat(q: [f64; 4]) -> [f64; 4] {
    let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if l > 1e-12 {
        [q[0] / l, q[1] / l, q[2] / l, q[3] / l]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

fn dot4(a: [f64; 4], b: [f64; 4]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}

fn varies3(frames: &[[f64; 3]], rest: [f64; 3]) -> bool {
    frames.iter().any(|p| {
        (p[0] - rest[0]).abs() > 1e-6
            || (p[1] - rest[1]).abs() > 1e-6
            || (p[2] - rest[2]).abs() > 1e-6
    })
}

fn varies_quat(frames: &[[f64; 4]], rest: [f64; 4]) -> bool {
    frames.iter().any(|q| dot4(*q, rest).abs() < 1.0 - 1e-7)
}

fn trs_to_mat(t: [f64; 3], q: [f64; 4], s: [f64; 3]) -> [f64; 16] {
    let [x, y, z, w] = norm_quat(q);
    [
        (1.0 - 2.0 * (y * y + z * z)) * s[0],
        2.0 * (x * y + z * w) * s[0],
        2.0 * (x * z - y * w) * s[0],
        0.0,
        2.0 * (x * y - z * w) * s[1],
        (1.0 - 2.0 * (x * x + z * z)) * s[1],
        2.0 * (y * z + x * w) * s[1],
        0.0,
        2.0 * (x * z + y * w) * s[2],
        2.0 * (y * z - x * w) * s[2],
        (1.0 - 2.0 * (x * x + y * y)) * s[2],
        0.0,
        t[0],
        t[1],
        t[2],
        1.0,
    ]
}

fn mat_mul(a: &[f64; 16], b: &[f64; 16]) -> [f64; 16] {
    std::array::from_fn(|i| {
        let r = i % 4;
        let c = i / 4;
        (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum()
    })
}

fn mat_point(m: &[f64; 16], p: [f64; 3]) -> [f64; 3] {
    [
        m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
        m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
        m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
    ]
}

#[allow(clippy::too_many_arguments)]
fn measure_clip_midpoint_error(
    scene: &ufbx::Scene,
    stack: &ufbx::AnimStack,
    src_times: &[f64],
    node_parents: &[Option<usize>],
    sampled_t: &[Vec<[f64; 3]>],
    sampled_r: &[Vec<[f64; 4]>],
    sampled_s: &[Vec<[f64; 3]>],
    sampled_w: &[Vec<Vec<f64>>],
    eval_meshes: &[impl EvalMeshRef],
    limits: &Limits,
) -> Result<f64> {
    if src_times.len() < 2 || eval_meshes.is_empty() {
        return Ok(0.0);
    }
    let intervals = src_times.len() - 1;
    let probe_count = intervals.min(8);
    let mut max_err = 0.0f64;

    for p in 0..probe_count {
        let k = if probe_count == 1 {
            0
        } else {
            p * (intervals - 1) / (probe_count - 1)
        };
        let t_mid = 0.5 * (src_times[k] + src_times[k + 1]);

        let mut eopts = ufbx::EvaluateOpts::default();
        eopts.temp_allocator.memory_limit = limits.max_memory_bytes;
        eopts.result_allocator.memory_limit = limits.max_memory_bytes;
        eopts.evaluate_skinning = true;
        eopts.load_external_files = false;
        let eval = ufbx::evaluate_scene(scene, &stack.anim, t_mid, eopts)
            .map_err(|e| anyhow::anyhow!("ufbx evaluate_scene failed at t={t_mid}: {}", e.description))?;

        // Compute interpolated world transforms at midpoint (t=0.5 between frame k and k+1).
        let n_nodes = node_parents.len();
        let locals: Vec<[f64; 16]> = (0..n_nodes)
            .map(|ni| {
                let t = [
                    0.5 * (sampled_t[ni][k][0] + sampled_t[ni][k + 1][0]),
                    0.5 * (sampled_t[ni][k][1] + sampled_t[ni][k + 1][1]),
                    0.5 * (sampled_t[ni][k][2] + sampled_t[ni][k + 1][2]),
                ];
                let q = norm_quat([
                    0.5 * (sampled_r[ni][k][0] + sampled_r[ni][k + 1][0]),
                    0.5 * (sampled_r[ni][k][1] + sampled_r[ni][k + 1][1]),
                    0.5 * (sampled_r[ni][k][2] + sampled_r[ni][k + 1][2]),
                    0.5 * (sampled_r[ni][k][3] + sampled_r[ni][k + 1][3]),
                ]);
                let s = [
                    0.5 * (sampled_s[ni][k][0] + sampled_s[ni][k + 1][0]),
                    0.5 * (sampled_s[ni][k][1] + sampled_s[ni][k + 1][1]),
                    0.5 * (sampled_s[ni][k][2] + sampled_s[ni][k + 1][2]),
                ];
                trs_to_mat(t, q, s)
            })
            .collect();

        let mut worlds: Vec<Option<[f64; 16]>> = vec![None; n_nodes];
        fn resolve_world(
            i: usize,
            parents: &[Option<usize>],
            locals: &[[f64; 16]],
            worlds: &mut [Option<[f64; 16]>],
        ) -> [f64; 16] {
            if let Some(w) = worlds[i] {
                return w;
            }
            let w = match parents[i] {
                Some(p) => mat_mul(&resolve_world(p, parents, locals, worlds), &locals[i]),
                None => locals[i],
            };
            worlds[i] = Some(w);
            w
        }
        for i in 0..n_nodes {
            resolve_world(i, node_parents, &locals, &mut worlds);
        }

        // Compare each sampled vertex against ufbx exact evaluated world position.
        for (mi, em) in eval_meshes.iter().enumerate() {
            let Some(eval_node) = eval
                .nodes
                .iter()
                .find(|n| n.element.element_id == em.fbx_node_id())
            else {
                continue;
            };
            let Some(eval_mesh) = eval_node.mesh.as_deref() else {
                continue;
            };
            let eval_g2w = matrix_to_col_major_f64(&eval_node.geometry_to_world);
            let skin_mats: Vec<[f64; 16]> = em
                .skin_joints()
                .iter()
                .zip(em.skin_ibms())
                .map(|(&ji, ibm)| mat_mul(&worlds[ji].unwrap(), ibm))
                .collect();
            let mesh_world = worlds[em.gltf_node_idx()].unwrap();

            for (si, &fbx_v) in em.sample_fbx_verts().iter().enumerate() {
                if fbx_v >= eval_mesh.vertices.len() {
                    continue;
                }
                // Exact ufbx position in world space (skinned_position if skinned, else vertex).
                let exact_world = if !eval_mesh.skin_deformers.is_empty() && eval_mesh.skinned_position.exists {
                    let c = eval_mesh.vertex_first_index[fbx_v] as usize;
                    let p = eval_mesh.skinned_position[c];
                    if eval_mesh.skinned_is_local {
                        mat_point(&eval_g2w, [p.x, p.y, p.z])
                    } else {
                        [p.x, p.y, p.z]
                    }
                } else {
                    let p = eval_mesh.vertices[fbx_v];
                    mat_point(&eval_g2w, [p.x, p.y, p.z])
                };

                // Sampled glTF position at midpoint: rest + morphed -> skinned or node-transformed.
                let mut p_local = em.sample_rest_pos()[si];
                for (ti, deltas) in em.sample_morph_deltas().iter().enumerate() {
                    let w = 0.5 * (sampled_w[mi][k][ti] + sampled_w[mi][k + 1][ti]);
                    if w.abs() > 1e-9 {
                        p_local[0] += w * deltas[si][0];
                        p_local[1] += w * deltas[si][1];
                        p_local[2] += w * deltas[si][2];
                    }
                }
                let sampled_world = if !skin_mats.is_empty() {
                    let j4 = em.sample_skin_joints()[si];
                    let w4 = em.sample_skin_weights()[si];
                    let mut acc = [0.0; 3];
                    for slot in 0..4 {
                        if w4[slot] == 0.0 {
                            continue;
                        }
                        let q = mat_point(&skin_mats[j4[slot]], p_local);
                        acc[0] += w4[slot] * q[0];
                        acc[1] += w4[slot] * q[1];
                        acc[2] += w4[slot] * q[2];
                    }
                    acc
                } else {
                    mat_point(&mesh_world, p_local)
                };

                let dx = exact_world[0] - sampled_world[0];
                let dy = exact_world[1] - sampled_world[1];
                let dz = exact_world[2] - sampled_world[2];
                let err = (dx * dx + dy * dy + dz * dz).sqrt();
                if err.is_finite() {
                    max_err = max_err.max(err);
                }
            }
        }
    }

    Ok(max_err)
}

trait EvalMeshRef {
    fn gltf_node_idx(&self) -> usize;
    fn fbx_node_id(&self) -> u32;
    fn skin_joints(&self) -> &[usize];
    fn skin_ibms(&self) -> &[[f64; 16]];
    fn sample_fbx_verts(&self) -> &[usize];
    fn sample_rest_pos(&self) -> &[[f64; 3]];
    fn sample_skin_joints(&self) -> &[[usize; 4]];
    fn sample_skin_weights(&self) -> &[[f64; 4]];
    fn sample_morph_deltas(&self) -> &[Vec<[f64; 3]>];
}

// Implement helper trait for the local MeshNodeEval struct via a thin wrapper.
struct EvalMeshData {
    gltf_node_idx: usize,
    fbx_node_id: u32,
    skin_joints: Vec<usize>,
    skin_ibms: Vec<[f64; 16]>,
    sample_fbx_verts: Vec<usize>,
    sample_rest_pos: Vec<[f64; 3]>,
    sample_skin_joints: Vec<[usize; 4]>,
    sample_skin_weights: Vec<[f64; 4]>,
    sample_morph_deltas: Vec<Vec<[f64; 3]>>,
}

impl EvalMeshRef for EvalMeshData {
    fn gltf_node_idx(&self) -> usize { self.gltf_node_idx }
    fn fbx_node_id(&self) -> u32 { self.fbx_node_id }
    fn skin_joints(&self) -> &[usize] { &self.skin_joints }
    fn skin_ibms(&self) -> &[[f64; 16]] { &self.skin_ibms }
    fn sample_fbx_verts(&self) -> &[usize] { &self.sample_fbx_verts }
    fn sample_rest_pos(&self) -> &[[f64; 3]] { &self.sample_rest_pos }
    fn sample_skin_joints(&self) -> &[[usize; 4]] { &self.sample_skin_joints }
    fn sample_skin_weights(&self) -> &[[f64; 4]] { &self.sample_skin_weights }
    fn sample_morph_deltas(&self) -> &[Vec<[f64; 3]>] { &self.sample_morph_deltas }
}
