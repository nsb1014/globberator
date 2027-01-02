//! Native FBX reader and inspector backed by `ufbx` (=0.11.8).
//!
//! Normalizes scenes into +Y-up right-handed metres with explicit untrusted-input
//! limits, emits a self-contained in-memory glTF 2.0 binary (GLB) compatible with
//! Globberator's existing GLB tools, preserves original pivot/pre-rotation/axis/unit
//! metadata in the report, and names every unsupported or missing feature explicitly
//! so nothing is dropped silently.

mod glb_out;
mod fbx_out;
pub use fbx_out::{write_fbx_bytes,write_fbx_bytes_auto,FbxWriteResult};
mod report;
mod textures;

pub use textures::TextureLimits;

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
    /// Per-`ufbx` allocator ceiling (temp and result), also used for a
    /// conservative Rust conversion-array preflight. Not a process RSS cap.
    pub max_memory_bytes: usize,
    /// Maximum total unique-source mesh control points.
    pub max_vertices: usize,
    /// Maximum aggregate triangle corners after expanding every mesh instance,
    /// before any identical-corner sharing.
    pub max_expanded_vertices: usize,
    /// Maximum aggregate instantiated triangle corners times active morph targets.
    pub max_morph_vertices: usize,
    /// Maximum aggregate native frame samples times nodes and active morph channels.
    pub max_animation_samples: usize,
    /// Maximum complete output GLB bytes, including headers, JSON and padding.
    /// Cannot exceed Globberator's own GLB reader limit.
    pub max_output_bytes: usize,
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
    /// Bounded emitted image decoding and opt-in external texture lookup.
    pub texture_limits: TextureLimits,
    /// Maximum accepted native FBX frame rate in Hz. The file's rate is used.
    pub max_sample_rate_hz: f64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_file_bytes: gb_core::asset_io::GLB_BYTES as usize,
            max_memory_bytes: 512 * 1024 * 1024,
            max_vertices: 500_000,
            max_expanded_vertices: 2_000_000,
            max_morph_vertices: 8_000_000,
            max_animation_samples: 10_000_000,
            max_output_bytes: gb_core::asset_io::GLB_BYTES as usize,
            max_bones: 512,
            max_clip_seconds: 300.0,
            max_node_depth: 128,
            max_morph_targets: 256,
            max_textures: 128,
            texture_limits: TextureLimits::default(),
            max_sample_rate_hz: 1000.0,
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
    read_fbx_file_with_textures(path, limits, None)
}

/// Read an FBX file, optionally resolving missing texture basenames only
/// inside the explicitly supplied directory. Neither API opens the paths
/// named in the FBX; ufbx external loading stays disabled.
pub fn read_fbx_file_with_textures(path: &Path, limits: &Limits, textures: Option<&Path>) -> Result<FbxReadResult> {
    validate_limits(limits)?;
    let bytes = gb_core::asset_io::read(path, limits.max_file_bytes as u64)
        .with_context(|| format!("read FBX {}", path.display()))?;
    read_scene(&bytes, limits, textures).with_context(|| format!("parse FBX {}", path.display()))
}

/// Read an FBX scene from in-memory bytes with strict untrusted-input limits.
/// No external lookup is performed.
pub fn read_fbx_bytes(bytes: &[u8], limits: &Limits) -> Result<FbxReadResult> {
    read_scene(bytes, limits, None)
}

fn embedded_texture_bytes(tex: &ufbx::Texture) -> &[u8] {
    if !tex.content.is_empty() { &tex.content }
    else if let Some(video) = &tex.video { &video.content }
    else { &[] }
}

fn base_picture(mat: &ufbx::Material) -> Option<&ufbx::Texture> {
    mat.pbr.base_color.texture.as_deref().or(mat.fbx.diffuse_color.texture.as_deref())
}

fn normal_picture(mat: &ufbx::Material) -> Option<&ufbx::Texture> {
    mat.pbr.normal_map.texture.as_deref().or(mat.fbx.normal_map.texture.as_deref())
}

fn emission_picture(mat: &ufbx::Material) -> Option<&ufbx::Texture> {
    mat.pbr.emission_color.texture.as_deref().or(mat.fbx.emission_color.texture.as_deref())
}

/// Compare only the actual source image: the same texture object, the same
/// nonempty embedded bytes, or the identical unique enumerated file candidate.
/// Looking up a transparency reference does not read its file or trust a
/// path from the FBX (even if the original filenames happen to match).
fn same_image(a: &ufbx::Texture, b: &ufbx::Texture, resolver: Option<&textures::Resolver>) -> bool {
    if a.element.element_id == b.element.element_id { return true; }
    let (one, two) = (embedded_texture_bytes(a), embedded_texture_bytes(b));
    if !one.is_empty() || !two.is_empty() {
        return !one.is_empty() && !two.is_empty() && (std::ptr::eq(one, two) || one == two);
    }
    let a = textures::Reference::new(a.filename.as_ref(), a.relative_filename.as_ref());
    let b = textures::Reference::new(b.filename.as_ref(), b.relative_filename.as_ref());
    match (textures::resolve(&a, resolver), textures::resolve(&b, resolver)) {
        (textures::Resolution::Found(a), textures::Resolution::Found(b)) => std::ptr::eq(a,b),
        _ => false,
    }
}

fn unsupported_material_texture(out: &mut Vec<Value>, material: &str, slot: &str, tex: &ufbx::Texture) {
    let tname = elem_name(&tex.element, "texture");
    out.push(json!({
        "kind": "materialTextureSlot", "name": format!("{material}.{slot}:{tname}"),
        "reason": format!("texture slot {slot} is not carried over to glTF"),
        "material": material, "slot": slot, "texture": tname,
    }));
}

fn read_scene(bytes: &[u8], limits: &Limits, textures_dir: Option<&Path>) -> Result<FbxReadResult> {
    ensure!(!bytes.is_empty(), "FBX input is empty");
    ensure!(
        bytes.len() <= limits.max_file_bytes,
        "FBX input is {} bytes, exceeding max_file_bytes limit of {}",
        bytes.len(),
        limits.max_file_bytes
    );
    validate_limits(limits)?;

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
    let mut resolved_textures: Vec<Value> = Vec::new();
    let mut notes: Vec<String> = Vec::new();

    // Only an explicit caller argument authorizes this scan. Source FBX
    // strings are used exclusively as bounded basename lookup keys.
    let resolver = if let Some(dir) = textures_dir {
        // Only the pictures we can bind, plus opacity candidates that may
        // identify the same base image. Unmapped slots never need image lookup.
        let wanted = scene.materials.iter().flat_map(|mat| [
                base_picture(mat), normal_picture(mat), mat.pbr.ambient_occlusion.texture.as_deref(),
                emission_picture(mat), mat.pbr.opacity.texture.as_deref(), mat.fbx.transparency_color.texture.as_deref(),
                mat.fbx.transparency_factor.texture.as_deref(),
            ].into_iter().flatten())
            .filter(|tex| embedded_texture_bytes(tex).is_empty())
            .filter_map(|tex| textures::Reference::new(tex.filename.as_ref(), tex.relative_filename.as_ref()).key())
            .collect::<HashSet<_>>();
        Some(textures::Resolver::new(dir, &wanted, &limits.texture_limits)?)
    } else { None };
    let mut texture_budget = textures::Budget::new(limits);

    collect_scene_unsupported(&scene, &mut unsupported);
    let node_metadata = collect_node_metadata(&scene);

    let mut builder = GlbBuilder::new(limits.max_output_bytes);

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

    // 2. Materials and self-contained textures.
    let mut gltf_images: Vec<Value> = Vec::new();
    let mut gltf_textures: Vec<Value> = Vec::new();
    let mut gltf_samplers: Vec<Value> = Vec::new();
    // Cached image index and alpha-channel existence from the actual decode.
    let mut tex_id_to_gltf: HashMap<u32, (usize, bool)> = HashMap::new();
    let mut seen_missing_tex: HashSet<u32> = HashSet::new();
    let mut accounted_tex_ids: HashSet<u32> = HashSet::new();
    let mut same_image_cache: HashMap<(u32, u32), bool> = HashMap::new();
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
     -> Result<Option<(usize, bool)>> {
        let tid = tex.element.element_id;
        if let Some(&bound) = tex_id_to_gltf.get(&tid) {
            return Ok(Some(bound));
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
        let filename = tex.filename.as_ref();
        let rel = tex.relative_filename.as_ref();
        let reference = textures::Reference::new(filename, rel);
        let embedded = embedded_texture_bytes(tex);
        let missing_row = || json!({
            "material": mat_name,
            "slot": slot,
            "texture": tname,
            "filename": filename,
            "relativeFilename": rel,
        });
        let external = if embedded.is_empty() {
            if seen_missing_tex.contains(&tid) { return Ok(None); }
            match textures::resolve(&reference, resolver.as_ref()) {
                textures::Resolution::Found(candidate) => {
                    let data = resolver.as_ref().unwrap().read(candidate, texture_budget.input_limit())
                        .with_context(|| format!("texture {tname} on {mat_name}.{slot}"))?;
                    Some((candidate, data))
                }
                textures::Resolution::Missing(reason, candidates) => {
                    seen_missing_tex.insert(tid);
                    let mut row = missing_row();
                    reference.missing_fields(&mut row, reason, candidates);
                    missing_textures.push(row);
                    push_unsupported(
                        unsupported, "missingTexture",
                        format!("{tname} ({})", if !rel.is_empty() { rel } else { filename }),
                        format!("external texture on {mat_name}.{slot}: {reason}"),
                    );
                    return Ok(None);
                }
            }
        } else {
            None
        };
        let (data, hint) = match &external {
            Some((candidate, bytes)) => (bytes.as_slice(), Some(candidate.name.as_str())),
            None => (embedded, reference.basename.as_deref()),
        };
        let context = || match &external {
            Some((candidate, _)) => format!("texture {tname} on {mat_name}.{slot} ({})", candidate.name),
            None => format!("embedded texture {tname} on {mat_name}.{slot}"),
        };
        texture_budget.account_input(data.len()).with_context(|| context())?;
        let Some(image) = textures::image(data, hint, &mut texture_budget)
            .with_context(|| context())? else {
            if let Some((candidate, _)) = &external {
                seen_missing_tex.insert(tid);
                let mut row = missing_row();
                reference.missing_fields(&mut row, "unsupportedFormat", &[]);
                row["path"] = json!(candidate.name);
                missing_textures.push(row);
            }
            push_unsupported(
                unsupported, "textureFormat", format!("{mat_name}.{slot}:{tname}"),
                "texture is neither PNG, JPEG nor supported TGA",
            );
            return Ok(None);
        };
        texture_budget.account_output(image.bytes.len()).with_context(|| context())?;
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
        let view = builder.view(image.bytes.as_ref(), None)?;
        let img_idx = gltf_images.len();
        gltf_images.push(json!({
            "name": tname,
            "mimeType": image.mime,
            "bufferView": view,
        }));
        if let Some((candidate, _)) = &external {
            resolved_textures.push(json!({
                "texture": tname, "material": mat_name, "slot": slot,
                "basename": reference.basename, "path": candidate.name,
                "sourceFormat": image.source_format, "width": image.width, "height": image.height,
                "hasAlpha": image.has_alpha,
                "sourceBytes": data.len(), "bytes": image.bytes.len(),
            }));
        }
        let tex_idx = gltf_textures.len();
        gltf_textures.push(json!({
            "name": tname,
            "source": img_idx,
            "sampler": sampler_idx,
        }));
        let bound = (tex_idx, image.has_alpha);
        tex_id_to_gltf.insert(tid, bound);
        Ok(Some(bound))
    };

    let mut mat_id_to_gltf: HashMap<u32, usize> = HashMap::new();
    let mut gltf_materials: Vec<Value> = Vec::new();
    for mat in &scene.materials {
        let mname = elem_name(&mat.element, "material");
        let idx = gltf_materials.len();
        mat_id_to_gltf.insert(mat.element.element_id, idx);
        let mut material_tex_ids = HashSet::new();
        let base_tex_ref = base_picture(mat);

        let mut base_rgb = if mat.pbr.base_color.has_value || mat.pbr.base_color.texture.is_some() {
            let f = if mat.pbr.base_factor.has_value { mat.pbr.base_factor.value_vec4.x } else { 1.0 };
            let c = mat.pbr.base_color.value_vec4;
            if mat.pbr.base_color.has_value {
                [(c.x * f).clamp(0.0, 1.0), (c.y * f).clamp(0.0, 1.0), (c.z * f).clamp(0.0, 1.0)]
            } else {
                [f.clamp(0.0, 1.0); 3]
            }
        } else if mat.fbx.diffuse_color.has_value || mat.fbx.diffuse_color.texture.is_some() {
            let f = if mat.fbx.diffuse_factor.has_value { mat.fbx.diffuse_factor.value_vec4.x } else { 1.0 };
            let c = mat.fbx.diffuse_color.value_vec4;
            if mat.fbx.diffuse_color.has_value {
                [(c.x * f).clamp(0.0, 1.0), (c.y * f).clamp(0.0, 1.0), (c.z * f).clamp(0.0, 1.0)]
            } else {
                [f.clamp(0.0, 1.0); 3]
            }
        } else {
            [0.8, 0.8, 0.8]
        };
        // A literal black stored color in a textured FBX may only stand in
        // for the image. Do not reinterpret an untextured black material.
        let stored_base = if mat.pbr.base_color.has_value { &mat.pbr.base_color } else { &mat.fbx.diffuse_color };
        let c = stored_base.value_vec4;
        let black_placeholder = stored_base.has_value && c.x == 0.0 && c.y == 0.0 && c.z == 0.0;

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

        let mut base_has_alpha = false;
        if let Some(tex) = base_tex_ref {
            material_tex_ids.insert(tex.element.element_id);
            if let Some((ti, has_alpha)) = embed_texture(
                tex,
                &mname,
                "baseColor",
                &mut builder,
                &mut gltf_images,
                &mut gltf_textures,
                &mut gltf_samplers,
                &mut missing_textures,
                &mut unsupported,
            )? {
                // glTF multiplies the picture by baseColorFactor; keep the
                // bound diffuse image visible instead of the FBX placeholder.
                base_rgb = [1.0; 3];
                base_has_alpha = has_alpha;
                pbr.insert("baseColorTexture".into(), json!({"index": ti}));
            } else if black_placeholder {
                base_rgb = [0.8; 3];
            }
        }
        pbr.insert("baseColorFactor".into(), json!([base_rgb[0], base_rgb[1], base_rgb[2], alpha]));

        let mut mobj = Map::new();
        mobj.insert("name".into(), json!(mname));
        mobj.insert("pbrMetallicRoughness".into(), Value::Object(pbr));

        // Opacity may be the raw FBX TransparentColor or its PBR alias.
        // Only the already bound base image can supply this alpha channel.
        // Distinct transparency sources remain explicit unsupported slots.
        let mut opacity_ids = HashSet::new();
        let mut blend = alpha < 0.999;
        let mut handled_cutout = false;
        for (slot, map) in [
            ("opacityTexture", &mat.pbr.opacity),
            ("opacityTexture", &mat.fbx.transparency_color),
            ("transparencyFactorTexture", &mat.fbx.transparency_factor),
        ] {
            let Some(tex) = map.texture.as_deref() else { continue; };
            let tid = tex.element.element_id;
            material_tex_ids.insert(tid);
            if !opacity_ids.insert(tid) { continue; }
            let handled = base_has_alpha && base_tex_ref.is_some_and(|base| {
                let key = (base.element.element_id, tid);
                *same_image_cache.entry(key).or_insert_with(|| same_image(base, tex, resolver.as_ref()))
            });
            if handled {
                blend = true;
                handled_cutout = true;
            } else {
                unsupported_material_texture(&mut unsupported, &mname, slot, tex);
            }
        }
        if blend {
            mobj.insert("alphaMode".into(), json!("BLEND"));
        }

        let normal_tex_ref = normal_picture(mat);
        if let Some(tex) = normal_tex_ref {
            material_tex_ids.insert(tex.element.element_id);
            if let Some((ti, _)) = embed_texture(
                tex,
                &mname,
                "normal",
                &mut builder,
                &mut gltf_images,
                &mut gltf_textures,
                &mut gltf_samplers,
                &mut missing_textures,
                &mut unsupported,
            )? {
                mobj.insert("normalTexture".into(), json!({"index": ti}));
            }
        }

        if let Some(tex) = mat.pbr.ambient_occlusion.texture.as_deref() {
            material_tex_ids.insert(tex.element.element_id);
            if let Some((ti, _)) = embed_texture(
                tex,
                &mname,
                "occlusion",
                &mut builder,
                &mut gltf_images,
                &mut gltf_textures,
                &mut gltf_samplers,
                &mut missing_textures,
                &mut unsupported,
            )? {
                mobj.insert("occlusionTexture".into(), json!({"index": ti}));
            }
        }

        let pbr_emission = mat.pbr.emission_color.has_value || mat.pbr.emission_color.texture.is_some();
        // Preserve the original constant color calculation when no image is bound.
        let (mut em_rgb, emission_strength) =
            if pbr_emission {
                let f = if mat.pbr.emission_factor.has_value { mat.pbr.emission_factor.value_vec4.x } else { 1.0 };
                let c = mat.pbr.emission_color.value_vec4;
                ([(c.x * f).clamp(0.0, 1.0), (c.y * f).clamp(0.0, 1.0), (c.z * f).clamp(0.0, 1.0)], f)
            } else if mat.fbx.emission_color.has_value || mat.fbx.emission_color.texture.is_some() {
                let f = if mat.fbx.emission_factor.has_value { mat.fbx.emission_factor.value_vec4.x } else { 1.0 };
                let c = mat.fbx.emission_color.value_vec4;
                ([(c.x * f).clamp(0.0, 1.0), (c.y * f).clamp(0.0, 1.0), (c.z * f).clamp(0.0, 1.0)], f)
            } else {
                ([0.0; 3], 1.0)
            };
        let mut emissive_index = None;
        if let Some(tex) = emission_picture(mat) {
            material_tex_ids.insert(tex.element.element_id);
            if let Some((ti, _)) = embed_texture(
                tex,
                &mname,
                "emissive",
                &mut builder,
                &mut gltf_images,
                &mut gltf_textures,
                &mut gltf_samplers,
                &mut missing_textures,
                &mut unsupported,
            )? {
                emissive_index = Some(ti);
                // glTF defaults emissiveFactor to black: a bound image
                // needs a neutral factor when FBX gave no color (or a
                // black placeholder). Keep explicit nonblack tint and the
                // existing [0,1] strength clamp, including zero.
                let strength = if pbr_emission && !mat.pbr.emission_factor.has_value && mat.fbx.emission_factor.has_value {
                    mat.fbx.emission_factor.value_vec4.x
                } else { emission_strength };
                let stored = if pbr_emission && mat.pbr.emission_color.has_value {
                    &mat.pbr.emission_color
                } else { &mat.fbx.emission_color };
                let c = stored.value_vec4;
                let tint = [(c.x * strength).clamp(0.0, 1.0), (c.y * strength).clamp(0.0, 1.0), (c.z * strength).clamp(0.0, 1.0)];
                em_rgb = if !stored.has_value || tint == [0.0; 3] {
                    [strength.clamp(0.0, 1.0); 3]
                } else { tint };
            }
        }
        if emissive_index.is_some() || em_rgb.iter().any(|&v| v > 1e-6) {
            mobj.insert("emissiveFactor".into(), json!(em_rgb));
        }
        if let Some(ti) = emissive_index {
            mobj.insert("emissiveTexture".into(), json!({"index": ti}));
        }

        // Report unsupported/unmapped material texture slots, not missing pictures.
        for (slot, map) in [
            ("roughnessTexture", &mat.pbr.roughness),
            ("metalnessTexture", &mat.pbr.metalness),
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
                let tid = tex.element.element_id;
                material_tex_ids.insert(tid);
                // ufbx can also expose the handled TransparentColor picture
                // as transmission_color. Omit only that redundant cutout
                // alias, not a distinct or otherwise unhandled transmission.
                if slot == "transmission" && handled_cutout && base_tex_ref.is_some_and(|base| {
                    let key = (base.element.element_id, tid);
                    *same_image_cache.entry(key).or_insert_with(|| same_image(base, tex, resolver.as_ref()))
                }) {
                    continue;
                }
                unsupported_material_texture(&mut unsupported, &mname, slot, tex);
            }
        }
        // A connected raw material property outside the mapped slots is
        // unsupported, not a missing picture or an unreferenced texture.
        for link in &mat.textures {
            let tex = &*link.texture;
            if material_tex_ids.insert(tex.element.element_id) {
                let slot: &str = link.material_prop.as_ref();
                unsupported_material_texture(&mut unsupported, &mname,
                    if slot.is_empty() { "unmappedTexture" } else { slot }, tex);
            }
        }
        accounted_tex_ids.extend(material_tex_ids);
        gltf_materials.push(Value::Object(mobj));
    }

    // Truly unreferenced file textures cannot affect the exported material.
    // Report them as unused; no need to look for them or call them missing.
    for tex in &scene.textures {
        if tex.has_file && !accounted_tex_ids.contains(&tex.element.element_id) {
            push_unsupported(&mut unsupported, "unusedTexture", elem_name(&tex.element, "texture"),
                "texture is not connected to an exported material slot");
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
    let mut total_unweighted_vertices = 0usize;
    let mut total_unweighted_corners = 0usize;
    let mut total_unweighted_points = 0usize;
    let mut total_unresolved_corners = 0usize;
    let mut total_unresolved_points = 0usize;
    let mut total_unskinned_corners = 0usize;
    let mut total_unskinned_points = 0usize;
    let mut skin_weight_report = Vec::new();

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
                        ibm_f32.extend(m64.iter().map(|&v| v as f32));
                        cluster_to_joint.push(Some(u16::try_from(local_j)
                            .context("FBX skin joint slot exceeds glTF u16")?));
                    } else {
                        cluster_to_joint.push(None);
                    }
                } else {
                    cluster_to_joint.push(None);
                }
            }
            if !skin_joints.is_empty() {
                let ibm_acc = builder.accessor_f32(&ibm_f32, 16, "MAT4", None, false)?;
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
        // Count affected source control IDs per mesh instance, before corner
        // expansion, as well as expanded corners and actual emitted vertices.
        let mut unweighted_points = HashSet::new();
        let mut unweighted_corners = 0usize;
        let mut unweighted_vertices = 0usize;
        let mut unresolved_points = HashSet::new();
        let mut unresolved_corners = 0usize;
        let mut unskinned_points = HashSet::new();
        let mut unskinned_corners = 0usize;

        // One sample per used source control point, with the corresponding
        // serialized primitive-local vertex even if another control shared it.
        let mut sample_fbx_verts: Vec<usize> = Vec::new();
        let mut sample_glb_verts: Vec<(usize, usize)> = Vec::new();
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
            let mut shared = CornerIndex::default();
            let mut unweighted_indices = HashSet::new();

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
                        let new_v = positions.len() / 3;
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

                        let mut forced_first_joint = false;
                        if let Some(skin) = primary_skin {
                            let mut unresolved = false;
                            let mut pairs: Vec<(u16, f64)> = if let Some(sv) = skin.vertices.get(fbx_v as usize) {
                                let begin = sv.weight_begin as usize;
                                let end = begin.checked_add(sv.num_weights as usize).context("FBX skin weight range overflow")?;
                                let skin_weights = skin.weights.as_ref().get(begin..end).context("FBX skin weight range out of bounds")?;
                                skin_weights.iter().filter_map(|sw| {
                                    if sw.weight > 0.0 {
                                        if let Some(j) = cluster_to_joint.get(sw.cluster_index as usize).copied().flatten() {
                                            Some((j, sw.weight))
                                        } else {
                                            unresolved = true;
                                            None
                                        }
                                    } else { None }
                                }).collect()
                            } else { Vec::new() };
                            if unresolved {
                                unresolved_points.insert(fbx_v);
                                unresolved_corners += 1;
                            }
                            if skin_idx_opt.is_some() {
                                let (mut j4, mut w4) = ([0u16; 4], [0.0f32; 4]);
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
                                    // Preserve the previous fallback, but say it happened.
                                    w4[0] = 1.0;
                                    forced_first_joint = true;
                                    unweighted_points.insert(fbx_v);
                                    unweighted_corners += 1;
                                }
                                joints.extend_from_slice(&j4);
                                weights.extend_from_slice(&w4);
                            } else {
                                // No mapped joint means no skin/weight accessors are emitted.
                                // This is not a first-joint fallback.
                                unskinned_points.insert(fbx_v);
                                unskinned_corners += 1;
                            }
                        }

                        for (ti, (pm, nm)) in target_vert_pos.iter().zip(&target_vert_nrm).enumerate() {
                            let dp = pm.get(&fbx_v).copied().unwrap_or([0.0; 3]);
                            morph_pos[ti].extend_from_slice(&dp);
                            let dn = nm.get(&fbx_v).copied().unwrap_or([0.0; 3]);
                            morph_nrm[ti].extend_from_slice(&dn);
                        }

                        // Compare the values that the writer emits, not just the
                        // FBX control point (corner normals, UVs, color, tangent,
                        // skin and every morph can differ). Keep the first index
                        // in this material primitive and the original triangle order.
                        let fields = [
                            (positions.as_slice(), 3), (normals.as_slice(), 3),
                            (uvs.as_slice(), 2), (tangents.as_slice(), 4),
                            (colors.as_slice(), 4), (weights.as_slice(), 4),
                        ].into_iter()
                            .chain(morph_pos.iter().map(|v| (v.as_slice(), 3)))
                            .chain(morph_nrm.iter().map(|v| (v.as_slice(), 3)));
                        let out_v = shared.intern(fields, &joints).with_context(|| format!("FBX mesh {mesh_name}, control point {fbx_v}"))?;
                        if out_v as usize != new_v {
                            // Discard only the just-appended duplicate candidate.
                            positions.truncate(new_v * 3);
                            normals.truncate(new_v * 3);
                            uvs.truncate(new_v * 2);
                            tangents.truncate(new_v * 4);
                            colors.truncate(new_v * 4);
                            joints.truncate(new_v * 4);
                            weights.truncate(new_v * 4);
                            for v in morph_pos.iter_mut().chain(morph_nrm.iter_mut()) {
                                v.truncate(new_v * 3);
                            }
                        }
                        indices.push(out_v);
                        if forced_first_joint { unweighted_indices.insert(out_v); }

                        // The source identity is not part of vertex equality:
                        // sample each distinct used FBX control even if it
                        // maps to exactly the same output vertex as another.
                        if sample_fbx_verts.len() < 512 && seen_sample_v.insert(fbx_v as usize) {
                            sample_fbx_verts.push(fbx_v as usize);
                            sample_glb_verts.push((primitives.len(), out_v as usize));
                        }
                    }
                }
            }

            if indices.is_empty() {
                continue;
            }
            let vcount = positions.len() / 3;
            total_exported_verts += vcount;
            unweighted_vertices += unweighted_indices.len();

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
            attrs.insert("POSITION".into(), json!(builder.accessor_f32(&positions, 3, "VEC3", Some(34962), true)?));
            attrs.insert("NORMAL".into(), json!(builder.accessor_f32(&normals, 3, "VEC3", Some(34962), false)?));
            if has_uv {
                attrs.insert("TEXCOORD_0".into(), json!(builder.accessor_f32(&uvs, 2, "VEC2", Some(34962), false)?));
            }
            if has_tangent {
                attrs.insert("TANGENT".into(), json!(builder.accessor_f32(&tangents, 4, "VEC4", Some(34962), false)?));
            }
            if has_color {
                attrs.insert("COLOR_0".into(), json!(builder.accessor_f32(&colors, 4, "VEC4", Some(34962), false)?));
            }
            if skin_idx_opt.is_some() {
                attrs.insert("JOINTS_0".into(), json!(builder.accessor_u16(&joints, 4, "VEC4", Some(34962))?));
                attrs.insert("WEIGHTS_0".into(), json!(builder.accessor_f32(&weights, 4, "VEC4", Some(34962), false)?));
            }
            let idx_acc = builder.indices(&indices, vcount)?;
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
                        json!(builder.accessor_f32(&morph_pos[ti], 3, "VEC3", None, true)?),
                    );
                    if morph_nrm[ti].iter().any(|&v| v.abs() > 1e-7) {
                        tobj.insert(
                            "NORMAL".into(),
                            json!(builder.accessor_f32(&morph_nrm[ti], 3, "VEC3", None, false)?),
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

        total_unweighted_vertices += unweighted_vertices;
        total_unweighted_corners += unweighted_corners;
        total_unweighted_points += unweighted_points.len();
        total_unresolved_corners += unresolved_corners;
        total_unresolved_points += unresolved_points.len();
        total_unskinned_corners += unskinned_corners;
        total_unskinned_points += unskinned_points.len();
        if unweighted_corners > 0 {
            push_unsupported(&mut unsupported, "unweightedSkinVertices", mesh_name.clone(), format!(
                "{} used control point(s), {} triangle corner(s), {} emitted vertex indices affected by missing usable weights; assigned to the first exported joint",
                unweighted_points.len(), unweighted_corners, unweighted_vertices));
        }
        if unresolved_corners > 0 {
            push_unsupported(&mut unsupported, "unresolvedSkinWeights", mesh_name.clone(), format!(
                "{} used control point(s), {} triangle corner(s) had positive weights with no mapped joint after FBX weight cleaning; those influences were dropped",
                unresolved_points.len(), unresolved_corners));
        }
        let skin_without_usable_joints = primary_skin.is_some() && skin_idx_opt.is_none();
        if skin_without_usable_joints {
            push_unsupported(&mut unsupported, "skinNoUsableJoints", mesh_name.clone(),
                "skin has no mapped joint; no skin was exported");
        }
        if unweighted_corners > 0 || unresolved_corners > 0 || skin_without_usable_joints {
            skin_weight_report.push(json!({
                "mesh": mesh_name, "node": elem_name(&node.element, "node"), "nodeId": node.element.element_id,
                "unweightedVertices": unweighted_vertices, "unweightedControlPoints": unweighted_points.len(),
                "unweightedVertexCorners": unweighted_corners,
                "unresolvedWeightControlPoints": unresolved_points.len(), "unresolvedWeightVertexCorners": unresolved_corners,
                "skinWithoutUsableJoints": skin_without_usable_joints,
                "unskinnedControlPoints": unskinned_points.len(), "unskinnedVertexCorners": unskinned_corners,
            }));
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
                sample_fbx_verts,
                sample_glb_verts,
            });
            mesh_blend_channels.push(blend_channels);
        }
    }

    if triangulated_ngons > 0 {
        notes.push(format!("triangulated {triangulated_ngons} non-triangle polygon face(s)"));
    }

    // 4. Bake the source's own frame clock, plus its exact terminal pose
    // when it stops between frames. Do not add arbitrary interior subframes:
    // interpolating FBX Euler keys can invent spins (equivalent 360° poses).
    let mut gltf_animations: Vec<Value> = Vec::new();
    let mut clip_reports: Vec<Value> = Vec::new();
    let hz = native_sample_rate(&scene)?;
    for stack in &scene.anim_stacks {
        let cname = elem_name(&stack.element, "clip");
        let t0 = stack.time_begin;
        let t1 = stack.time_end;
        let dur = t1 - t0;
        let n_frames = native_frame_count(t0, t1, hz)?;
        let mut times_f32 = Vec::with_capacity(n_frames);
        let mut src_times = Vec::with_capacity(n_frames);
        for k in 0..n_frames {
            let rel = native_frame_time(t0,t1,hz,k,n_frames);
            times_f32.push(rel as f32);
            src_times.push(if k+1==n_frames {t1} else {t0+rel});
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
        let time_acc = builder.accessor_f32(&times_f32, 1, "SCALAR", None, true)?;

        for (ni, node) in ordered_nodes.iter().enumerate() {
            let rest = node.local_transform;
            let rt = [rest.translation.x, rest.translation.y, rest.translation.z];
            let rr = norm_quat([rest.rotation.x, rest.rotation.y, rest.rotation.z, rest.rotation.w]);
            let rs = [rest.scale.x, rest.scale.y, rest.scale.z];

            if varies3(&sampled_t[ni], rt) {
                let flat: Vec<f32> = sampled_t[ni].iter().flatten().map(|&v| v as f32).collect();
                let out = builder.accessor_f32(&flat, 3, "VEC3", None, false)?;
                let si = samplers.len();
                samplers.push(json!({"input": time_acc, "output": out, "interpolation": "LINEAR"}));
                channels.push(json!({"sampler": si, "target": {"node": ni, "path": "translation"}}));
            }
            if varies_quat(&sampled_r[ni], rr) {
                let flat: Vec<f32> = sampled_r[ni].iter().flatten().map(|&v| v as f32).collect();
                let out = builder.accessor_f32(&flat, 4, "VEC4", None, false)?;
                let si = samplers.len();
                samplers.push(json!({"input": time_acc, "output": out, "interpolation": "LINEAR"}));
                channels.push(json!({"sampler": si, "target": {"node": ni, "path": "rotation"}}));
            }
            if varies3(&sampled_s[ni], rs) {
                let flat: Vec<f32> = sampled_s[ni].iter().flatten().map(|&v| v as f32).collect();
                let out = builder.accessor_f32(&flat, 3, "VEC3", None, false)?;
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
                let out = builder.accessor_f32(&flat, 1, "SCALAR", None, false)?;
                let si = samplers.len();
                samplers.push(json!({"input": time_acc, "output": out, "interpolation": "LINEAR"}));
                channels.push(json!({"sampler": si, "target": {"node": em.gltf_node_idx, "path": "weights"}}));
            }
        }

        // A named still pose is still a clip. Preserve its clock with one
        // constant channel rather than silently dropping the animation stack.
        if channels.is_empty() && !ordered_nodes.is_empty() {
            let t = ordered_nodes[0].local_transform.translation;
            let flat = [t.x as f32, t.y as f32, t.z as f32].repeat(n_frames);
            let out = builder.accessor_f32(&flat, 3, "VEC3", None, false)?;
            samplers.push(json!({"input": time_acc, "output": out, "interpolation": "LINEAR"}));
            channels.push(json!({"sampler": 0, "target": {"node": 0, "path": "translation"}}));
        }
        let delivered = !channels.is_empty();
        let animation_index = delivered.then_some(gltf_animations.len());
        let channel_count = channels.len();
        if delivered {
            gltf_animations.push(json!({
                "name": cname,
                "samplers": samplers,
                "channels": channels,
            }));
        } else {
            push_unsupported(&mut unsupported, "emptyAnimation", cname.clone(),
                "no non-root node can carry a constant animation channel");
        }
        let last_rel = native_frame_time(t0,t1,hz,n_frames-1,n_frames);
        clip_reports.push(json!({
            "name": cname,
            "durationSeconds": delivered.then_some(*times_f32.last().unwrap() as f64),
            "sourceDurationSeconds": dur,
            "sourceTimeBegin": t0,
            "sourceTimeEnd": t1,
            "unsampledTailSeconds": (dur - last_rel).max(0.0),
            "sampleRateHz": hz,
            "frames": n_frames,
            "channels": channel_count,
            "delivered": delivered,
            "animationIndex": animation_index,
            "maxVertexErrorM": null,
            "vertexErrorFrames": 0,
            "vertexErrorSamples": 0,
        }));
    }
    let num_clips = gltf_animations.len();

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

    let glb = builder.finish(root)?;

    // Measure the serialized artifact, not the pre-write f64 transforms or
    // a hypothetical interpolated mesh. The reader sees actual f32 accessors
    // and the mesh/skin/target mapping that a GLB player receives.
    let parsed = gb_gltf::Glb::parse(&glb).context("internal error: emitted GLB failed gb_gltf::Glb::parse")?;
    if num_clips > 0 && !eval_meshes.is_empty() {
        let meshes = emitted_mesh_samples(&parsed, &eval_meshes)?;
        for (stack, row) in scene.anim_stacks.iter().zip(&mut clip_reports) {
            let Some(index) = row["animationIndex"].as_u64() else { continue };
            let anim = &parsed.json["animations"][index as usize];
            let measured = measure_emitted_clip(&parsed, &scene, stack, anim, &meshes, hz, limits)?;
            row["maxVertexErrorM"] = json!(measured.max);
            row["vertexErrorFrames"] = json!(measured.frames);
            row["vertexErrorSamples"] = json!(measured.samples);
        }
    }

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
            "maxExpandedVertices": limits.max_expanded_vertices,
            "maxMorphVertices": limits.max_morph_vertices,
            "maxAnimationSamples": limits.max_animation_samples,
            "maxOutputBytes": limits.max_output_bytes,
            "maxBones": limits.max_bones,
            "maxClipSeconds": limits.max_clip_seconds,
            "maxNodeDepth": limits.max_node_depth,
            "maxMorphTargets": limits.max_morph_targets,
            "maxTextures": limits.max_textures,
            "textureLimits": limits.texture_limits.report(),
            "maxSampleRateHz": limits.max_sample_rate_hz,
        },
        "summary": {
            "nodes": ordered_nodes.len(),
            "bones": bone_count,
            "meshes": eval_meshes.len(),
            "vertices": total_exported_verts,
            "vertexCorners": total_triangles * 3,
            "triangles": total_triangles,
            "unweightedVertices": total_unweighted_vertices,
            "unweightedControlPoints": total_unweighted_points,
            "unweightedVertexCorners": total_unweighted_corners,
            "unresolvedWeightControlPoints": total_unresolved_points,
            "unresolvedWeightVertexCorners": total_unresolved_corners,
            "unskinnedControlPoints": total_unskinned_points,
            "unskinnedVertexCorners": total_unskinned_corners,
            "skins": num_skins,
            "morphTargets": scene.blend_channels.len(),
            "materials": scene.materials.len(),
            "embeddedTextures": num_embedded_textures,
            "resolvedExternalTextures": resolved_textures.len(),
            "missingTextures": missing_textures.len(),
            "clips": num_clips,
            "sourceClips": clip_reports.len(),
        },
        "nodeMetadata": node_metadata,
        // Counts are per mesh instance, used source IDs vs triangulated
        // corners; unweightedVertices counts each emitted primitive-local
        // index touched by the fallback once, even if a valid weighted source
        // point had exactly the same exported attributes.
        "skinWeightReport": skin_weight_report,
        "vertexErrorSampling": "serialized GLB at up to 8 native whole frames or the exact off-grid terminal pose, up to 512 unique source vertices per mesh instance; not an interpolation or all-vertex guarantee",
        "clips": clip_reports,
        "missingTextures": missing_textures,
        "resolvedTextures": resolved_textures,
        "textureBudget": texture_budget.report(),
        "unsupported": unsupported,
        "notes": notes,
    });

    Ok(FbxReadResult { glb, report })
}

/// One table per primitive. A randomized fingerprint is only a lookup hint:
/// a match must compare every actual f32 bit pattern and joint index. Collision
/// links use one u32 per emitted vertex, not a copy of every morph target's
/// attributes in the key. Insertion order is the original triangle order.
#[derive(Default)]
struct CornerIndex {
    state: std::collections::hash_map::RandomState,
    heads: HashMap<u64, u32>,
    previous: Vec<u32>,
}

impl CornerIndex {
    fn intern<'a>(
        &mut self, fields: impl Iterator<Item = (&'a [f32], usize)> + Clone, joints: &[u16],
    ) -> Result<u32> {
        use std::hash::{BuildHasher, Hasher};
        const NONE: u32 = u32::MAX;
        let next = u32::try_from(self.previous.len()).context("FBX primitive vertex index overflow")?;
        ensure!(next != NONE, "FBX primitive vertex index overflow");
        let mut hash = self.state.build_hasher();
        for (data, width) in fields.clone().filter(|(data, _)| !data.is_empty()) {
            for v in &data[data.len() - width..] {
                ensure!(v.is_finite(), "FBX mesh has a nonfinite converted vertex attribute");
                hash.write_u32(v.to_bits());
            }
        }
        if !joints.is_empty() {
            for &j in &joints[joints.len() - 4..] { hash.write_u16(j); }
        }
        let key = hash.finish();
        let head = self.heads.get(&key).copied().unwrap_or(NONE);
        let mut candidate = head;
        while candidate != NONE {
            let i = candidate as usize;
            let same = fields.clone().all(|(data, width)| {
                data.is_empty() || data[i * width..(i + 1) * width].iter()
                    .zip(&data[data.len() - width..]).all(|(a, b)| a.to_bits() == b.to_bits())
            });
            if same && (joints.is_empty() || joints[i * 4..i * 4 + 4] == joints[joints.len() - 4..]) {
                return Ok(candidate);
            }
            candidate = self.previous[i];
        }
        self.previous.push(head);
        self.heads.insert(key, next);
        Ok(next)
    }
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

fn validate_limits(limits: &Limits) -> Result<()> {
    limits.texture_limits.validate()?;
    for (name, value) in [
        ("max_file_bytes", limits.max_file_bytes),
        ("max_memory_bytes", limits.max_memory_bytes),
        ("max_vertices", limits.max_vertices),
        ("max_expanded_vertices", limits.max_expanded_vertices),
        ("max_morph_vertices", limits.max_morph_vertices),
        ("max_animation_samples", limits.max_animation_samples),
        ("max_bones", limits.max_bones),
        ("max_node_depth", limits.max_node_depth as usize),
        ("max_morph_targets", limits.max_morph_targets),
        ("max_textures", limits.max_textures),
    ] {
        ensure!(value > 0, "{name} must be positive");
    }
    ensure!((28..=gb_core::asset_io::GLB_BYTES as usize).contains(&limits.max_output_bytes),
        "max_output_bytes must be between 28 and {} (the GLB reader limit)", gb_core::asset_io::GLB_BYTES);
    ensure!(limits.max_clip_seconds.is_finite() && limits.max_clip_seconds > 0.,
        "max_clip_seconds must be finite and positive");
    ensure!(limits.max_sample_rate_hz.is_finite() && limits.max_sample_rate_hz > 0.,
        "max_sample_rate_hz must be finite and positive");
    Ok(())
}

fn bounded_add(total: &mut usize, count: usize, name: &str) -> Result<()> {
    *total = total.checked_add(count).with_context(|| format!("FBX {name} count overflow"))?;
    Ok(())
}

fn bounded_mul(a: usize, b: usize, name: &str) -> Result<usize> {
    a.checked_mul(b).with_context(|| format!("FBX {name} count overflow"))
}

fn enforce_limits(scene: &ufbx::Scene, limits: &Limits) -> Result<()> {
    let mut total_verts = 0usize;
    for mesh in &scene.meshes {
        bounded_add(&mut total_verts, mesh.num_vertices, "source mesh vertices")?;
    }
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

    // Account the actual conversion traversal, not just unique FBX meshes.
    // Every node instance can emit another mesh. Count before identical-corner
    // sharing and include both dense position and normal morph arrays.
    let nodes = scene.nodes.iter().filter(|n| !n.is_root).count();
    ensure!(nodes <= u32::MAX as usize, "FBX node index exceeds glTF u32");
    let mut expanded = 0usize;
    let mut morph_vertices = 0usize;
    let mut morph_channels = 0usize;
    let mut mesh_instances = 0usize;
    let mut conversion_bytes = bounded_mul(nodes, 512, "node conversion bytes")?;
    ensure!(conversion_bytes <= limits.max_memory_bytes, "FBX node conversion arrays need a conservative {conversion_bytes} bytes, exceeding max_memory_bytes limit of {}", limits.max_memory_bytes);
    for node in scene.nodes.iter().filter(|n| !n.is_root) {
        let tr = node.local_transform;
        ensure!([tr.translation.x, tr.translation.y, tr.translation.z,
            tr.rotation.x, tr.rotation.y, tr.rotation.z, tr.rotation.w,
            tr.scale.x, tr.scale.y, tr.scale.z].iter().all(|v| (*v as f32).is_finite()),
            "FBX node {:?} has a non-finite glTF transform", elem_name(&node.element, "node"));
        let Some(mesh) = node.mesh.as_deref() else { continue };
        ensure!(mesh.num_faces <= u32::MAX as usize, "FBX mesh face index exceeds u32");
        bounded_add(&mut mesh_instances, 1, "mesh instances")?;
        let mut corners = 0usize;
        let mut face_refs = 0usize;
        let mut groups = 0usize;
        // Match the material-part loop exactly; n-2 triangles per polygon is
        // a safe upper bound even if triangulation omits degenerate faces.
        if mesh.material_parts.is_empty() {
            for face in &mesh.faces {
                bounded_add(&mut corners, bounded_mul((face.num_indices as usize).saturating_sub(2), 3, "triangle corners")?, "triangle corners")?;
            }
            face_refs = mesh.num_faces;
            groups = usize::from(corners > 0);
        } else {
            for part in mesh.material_parts.iter().filter(|p| p.num_triangles > 0) {
                bounded_add(&mut groups, 1, "material groups")?;
                bounded_add(&mut face_refs, part.face_indices.len(), "material face references")?;
                for &fi in part.face_indices.iter() {
                    let face = mesh.faces.get(fi as usize).context("FBX material face index out of range")?;
                    bounded_add(&mut corners, bounded_mul((face.num_indices as usize).saturating_sub(2), 3, "triangle corners")?, "triangle corners")?;
                }
            }
        }
        bounded_add(&mut expanded, corners, "expanded triangle corners")?;
        ensure!(expanded <= limits.max_expanded_vertices && expanded <= u32::MAX as usize,
            "FBX has {expanded} expanded triangle corners, exceeding max_expanded_vertices limit of {} or glTF u32",
            limits.max_expanded_vertices);

        let mut targets = 0usize;
        let mut offsets = 0usize;
        for deformer in &mesh.blend_deformers {
            for ch in &deformer.channels {
                if let Some(shape) = ch.target_shape.as_deref().or_else(|| ch.keyframes.last().map(|k| k.shape.as_ref())) {
                    bounded_add(&mut targets, 1, "instantiated morph channels")?;
                    bounded_add(&mut offsets, shape.num_offsets, "morph offset map")?;
                }
            }
        }
        if corners > 0 { bounded_add(&mut morph_channels, targets, "instantiated morph channels")?; }
        let dense = bounded_mul(corners, targets, "expanded morph vertices")?;
        bounded_add(&mut morph_vertices, dense, "expanded morph vertices")?;
        ensure!(morph_vertices <= limits.max_morph_vertices,
            "FBX has {morph_vertices} expanded morph vertices, exceeding max_morph_vertices limit of {}",
            limits.max_morph_vertices);

        let mut bytes_per_corner = 24 + 4; // position, normal, u32 index
        if mesh.vertex_uv.exists { bytes_per_corner += 8; }
        if mesh.vertex_tangent.exists && mesh.vertex_bitangent.exists { bytes_per_corner += 16; }
        if mesh.vertex_color.exists { bytes_per_corner += 16; }
        if let Some(skin) = mesh.skin_deformers.first() {
            bytes_per_corner += 24; // four u16 joints and four f32 weights
            let slots = skin.clusters.iter().filter(|c| c.bone_node.as_deref().is_some_and(|b| !b.is_root)).count();
            ensure!(slots <= u16::MAX as usize + 1, "FBX skin joint slot exceeds glTF u16");
            bounded_add(&mut conversion_bytes, bounded_mul(skin.clusters.len(), 256, "skin conversion bytes")?, "conversion bytes")?;
        }
        // Conservative aggregate working-array estimate: actual vertex and
        // index buffers; up to f64 decoding during final error measurement;
        // upper allowance for the corner dedup table/links; dense morph data,
        // sparse offset maps, triangulation workspace and retained probes.
        bounded_add(&mut conversion_bytes, bounded_mul(corners, bytes_per_corner * 3 + 96, "corner conversion bytes")?, "conversion bytes")?;
        bounded_add(&mut conversion_bytes, bounded_mul(dense, 72, "morph conversion bytes")?, "conversion bytes")?;
        bounded_add(&mut conversion_bytes, bounded_mul(offsets, 128, "morph offset maps")?, "conversion bytes")?;
        let group_bytes = 4096usize.checked_add(bounded_mul(targets, 1024, "morph accessor metadata")?).context("FBX primitive metadata overflow")?;
        bounded_add(&mut conversion_bytes, bounded_mul(groups, group_bytes, "primitive metadata")?, "conversion bytes")?;
        bounded_add(&mut conversion_bytes, bounded_mul(face_refs, 4, "material face references")?, "conversion bytes")?;
        bounded_add(&mut conversion_bytes, bounded_mul(mesh.max_face_triangles.max(1), 12, "triangulation workspace")?, "conversion bytes")?;
        let probe_stride = 96usize.checked_add(bounded_mul(targets, 24, "probe morph bytes")?).context("FBX probe stride overflow")?;
        bounded_add(&mut conversion_bytes, bounded_mul(mesh.num_vertices.min(512), probe_stride, "retained probe bytes")?, "conversion bytes")?;
        ensure!(conversion_bytes <= limits.max_memory_bytes,
            "FBX conversion arrays need a conservative {conversion_bytes} bytes, exceeding max_memory_bytes limit of {}", limits.max_memory_bytes);
    }

    let hz = native_sample_rate(scene)?;
    ensure!(hz <= limits.max_sample_rate_hz,
        "FBX native sample rate {hz} Hz exceeds max_sample_rate_hz limit of {}", limits.max_sample_rate_hz);
    let lanes = nodes.checked_add(morph_channels).context("FBX animation channels overflow")?.max(1);
    let frame_bytes = bounded_mul(nodes, 80, "sampled TRS bytes")?
        .checked_add(bounded_mul(morph_channels, 8, "sampled weight bytes")?)
        .and_then(|n| n.checked_add(mesh_instances.checked_mul(std::mem::size_of::<Vec<f64>>())?))
        .and_then(|n| n.checked_add(16)).context("FBX animation frame bytes overflow")?;
    let mut samples = 0usize;
    let mut peak_sample_bytes = 0usize;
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
        // The same native frame lattice as the actual exporter, including
        // one sample for a still clip.
        let frames = native_frame_count(stack.time_begin, stack.time_end, hz)?;
        bounded_add(&mut samples, bounded_mul(frames, lanes, "animation samples")?, "animation samples")?;
        ensure!(samples <= limits.max_animation_samples,
            "FBX has {samples} animation samples, exceeding max_animation_samples limit of {}", limits.max_animation_samples);
        // Animation metadata accumulates; the sampled TRS/weight arrays are
        // per clip and only their peak remains relevant.
        bounded_add(&mut conversion_bytes, bounded_mul(lanes, 3072, "animation channel metadata")?, "conversion bytes")?;
        peak_sample_bytes = peak_sample_bytes.max(bounded_mul(frames, frame_bytes, "clip sample bytes")?);
        let bytes = conversion_bytes.checked_add(peak_sample_bytes).context("FBX conversion bytes overflow")?;
        ensure!(bytes <= limits.max_memory_bytes,
            "FBX clip {:?} conversion arrays need a conservative {bytes} bytes, exceeding max_memory_bytes limit of {}",
            elem_name(&stack.element, "clip"), limits.max_memory_bytes);
    }
    Ok(())
}

/// The source rate is part of FBX's authored clock, not a resampling knob.
pub(crate) fn native_sample_rate(scene: &ufbx::Scene) -> Result<f64> {
    let hz = scene.settings.frames_per_second;
    ensure!(hz.is_finite() && hz > 0.0, "invalid source FBX frame rate {hz}");
    Ok(hz)
}

/// Native whole-frame lattice from the source start, including one exact
/// terminal pose if the take ends between frames. The count is shared by
/// output preflight, import baking, and export to keep the extra key bounded.
pub(crate) fn native_frame_count(t0: f64, t1: f64, hz: f64) -> Result<usize> {
    let duration = t1 - t0;
    ensure!(t0.is_finite() && duration.is_finite() && duration >= 0.0 && hz.is_finite() && hz > 0.0,
        "invalid FBX clip clock {t0}..{t1} at {hz} Hz");
    let span = duration * hz;
    let floor = span.floor();
    // If the duration and the last whole frame would have identical f32
    // clocks, use one endpoint key, evaluated at the actual source end. This
    // is a representation-based decision, not a fixed seconds tolerance.
    let intervals = if duration == 0.0 { 0.0 }
        else if floor >= 1.0 && (floor/hz) as f32 == duration as f32 { floor }
        else { span.ceil().max(1.0) };
    ensure!(intervals.is_finite() && intervals >= 0.0 && intervals <= (1u32 << 23) as f64,
        "FBX clip too many native frame keys for a distinct f32 clock");
    let count = intervals as usize + 1;
    if count > 1 {
        let last = duration;
        let prior = (intervals - 1.0) / hz;
        ensure!((last as f32).is_finite() && (last as f32) > (prior as f32)
            && t1 > t0 + prior, "FBX native frame clock cannot be represented distinctly");
        if count > 2 {
            let step=1.0/hz;
            ensure!((step as f32)>0.0 && t0+step>t0,
                "FBX native frame clock cannot be represented distinctly");
        }
    }
    Ok(count)
}

/// Relative source time for a validated native frame clock. The final key is
/// always the original take endpoint, including a partial last frame.
pub(crate) fn native_frame_time(t0:f64,t1:f64,hz:f64,k:usize,count:usize)->f64 {
    if k+1==count {t1-t0}else{k as f64/hz}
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

// Mapping from source control points to their actual serialized, deduplicated
// primitive/vertex pair. One sample per source point, not per UV seam corner.
struct EvalMeshData {
    gltf_node_idx: usize,
    fbx_node_id: u32,
    sample_fbx_verts: Vec<usize>,
    sample_glb_verts: Vec<(usize, usize)>,
}

struct VertexSample {
    fbx_vertex: usize,
    position: [f64; 3],
    joints: [usize; 4],
    weights: [f64; 4],
    morphs: Vec<[f64; 3]>,
}
struct MeshSamples {
    node: usize,
    source: u32,
    joints: Vec<usize>,
    ibms: Vec<[f64; 16]>,
    vertices: Vec<VertexSample>,
}

fn index(value: &Value) -> Result<usize> {
    value.as_u64().and_then(|x| usize::try_from(x).ok()).context("invalid emitted GLB index")
}
fn accessor(glb: &gb_gltf::Glb, value: &Value, width: usize) -> Result<Vec<f64>> {
    let (data, comps) = glb.read(index(value)?)?;
    ensure!(comps == width && data.iter().all(|x| x.is_finite()), "invalid emitted GLB accessor");
    Ok(data)
}
fn sample<const N: usize>(data: &[f64], i: usize) -> Result<[f64; N]> {
    let at = i.checked_mul(N).context("sample index overflow")?;
    Ok(data.get(at..).and_then(|p| p.get(..N)).context("emitted vertex/key index out of bounds")?.try_into()?)
}

// Decode only the relevant serialized mesh primitives once. Do not retain
// the full accessor arrays; sample storage is bounded by the geometry budget.
fn emitted_mesh_samples(glb: &gb_gltf::Glb, meshes: &[EvalMeshData]) -> Result<Vec<MeshSamples>> {
    let mut out = Vec::with_capacity(meshes.len());
    for map in meshes {
        ensure!(map.sample_glb_verts.len() == map.sample_fbx_verts.len(), "incomplete FBX vertex mapping");
        let node = &glb.json["nodes"][map.gltf_node_idx];
        let mesh = &glb.json["meshes"][index(&node["mesh"])?];
        let (joints, ibms) = if let Some(skin) = node.get("skin") {
            let skin = &glb.json["skins"][index(skin)?];
            let joints = skin["joints"].as_array().context("missing emitted skin joints")?
                .iter().map(index).collect::<Result<Vec<_>>>()?;
            let raw = accessor(glb, &skin["inverseBindMatrices"], 16)?;
            ensure!(raw.len() / 16 == joints.len(), "incomplete emitted skin matrices");
            let ibms = raw.chunks_exact(16).map(|m| m.try_into().unwrap()).collect();
            (joints, ibms)
        } else { (vec![], vec![]) };
        let mut vertices = Vec::with_capacity(map.sample_fbx_verts.len());
        for (pi, prim) in mesh["primitives"].as_array().context("missing emitted primitives")?.iter().enumerate() {
            let selected: Vec<_> = map.sample_fbx_verts.iter().copied().zip(map.sample_glb_verts.iter().copied())
                .filter_map(|(fbx, (p, v))| (p == pi).then_some((fbx, v))).collect();
            if selected.is_empty() { continue; }
            let attrs = &prim["attributes"];
            let pos = accessor(glb, &attrs["POSITION"], 3)?;
            let (js, ws) = if joints.is_empty() { (vec![], vec![]) } else {
                (accessor(glb, &attrs["JOINTS_0"], 4)?, accessor(glb, &attrs["WEIGHTS_0"], 4)?)
            };
            // Copy just these vertices' morph offsets, one accessor at a time.
            let first = vertices.len();
            for &(fbx_vertex, vi) in &selected {
                let (j4, w4) = if joints.is_empty() { ([0; 4], [0.; 4]) } else {
                    let j4 = sample::<4>(&js, vi)?.map(|x| x as usize);
                    let w4 = sample::<4>(&ws, vi)?;
                    ensure!(j4.iter().all(|&j| j < joints.len()), "emitted skin joint out of range");
                    (j4, w4)
                };
                vertices.push(VertexSample { fbx_vertex, position: sample::<3>(&pos, vi)?, joints: j4, weights: w4, morphs: vec![] });
            }
            for target in prim["targets"].as_array().into_iter().flatten() {
                let delta = accessor(glb, &target["POSITION"], 3)?;
                for (v, &(_, vi)) in vertices[first..].iter_mut().zip(&selected) {
                    v.morphs.push(sample::<3>(&delta, vi)?);
                }
            }
        }
        ensure!(vertices.len() == map.sample_glb_verts.len(), "unmeasured emitted FBX sample vertex");
        out.push(MeshSamples { node: map.gltf_node_idx, source: map.fbx_node_id, joints, ibms, vertices });
    }
    Ok(out)
}

#[derive(Clone)]
struct KeyPose {
    translation: Vec<[f64; 3]>,
    rotation: Vec<[f64; 4]>,
    scale: Vec<[f64; 3]>,
    weights: Vec<Vec<f64>>,
}
fn json_vec<const N: usize>(v: &Value) -> Result<[f64; N]> {
    let a = v.as_array().context("missing emitted node TRS")?;
    ensure!(a.len() == N, "wrong emitted node TRS size");
    let mut out = [0.; N];
    for (i, v) in a.iter().enumerate() { out[i] = v.as_f64().context("invalid emitted node TRS")?; }
    Ok(out)
}
fn rest_key_pose(glb: &gb_gltf::Glb) -> Result<(Vec<Option<usize>>, KeyPose)> {
    let nodes = glb.json["nodes"].as_array().context("missing emitted nodes")?;
    let mut parents = vec![None; nodes.len()];
    let mut pose = KeyPose { translation: vec![], rotation: vec![], scale: vec![], weights: vec![] };
    for (i, node) in nodes.iter().enumerate() {
        for child in node["children"].as_array().into_iter().flatten() {
            let child = index(child)?;
            let p = parents.get_mut(child).context("invalid emitted node parent")?;
            ensure!(p.is_none(), "duplicate emitted node parent");
            *p = Some(i);
        }
        pose.translation.push(json_vec(&node["translation"])?);
        pose.rotation.push(json_vec(&node["rotation"])?);
        pose.scale.push(json_vec(&node["scale"])?);
        let weights = if let Some(m) = node.get("mesh") {
            node.get("weights").or(glb.json["meshes"][index(m)?].get("weights"))
                .and_then(Value::as_array).into_iter().flatten()
                .map(|w| w.as_f64().context("invalid emitted morph weight")).collect::<Result<Vec<_>>>()?
        } else { vec![] };
        pose.weights.push(weights);
    }
    Ok((parents, pose))
}

fn resolve_world(i: usize, parents: &[Option<usize>], locals: &[[f64; 16]], worlds: &mut [Option<[f64; 16]>]) -> [f64; 16] {
    if let Some(w) = worlds[i] { return w; }
    let w = parents[i].map_or_else(|| locals[i], |p| mat_mul(&resolve_world(p, parents, locals, worlds), &locals[i]));
    worlds[i] = Some(w);
    w
}

#[derive(Default)]
struct VertexError {
    max: Option<f64>,
    frames: usize,
    samples: usize,
}

fn measure_emitted_clip(
    glb: &gb_gltf::Glb, scene: &ufbx::Scene, stack: &ufbx::AnimStack,
    anim: &Value, meshes: &[MeshSamples], hz: f64, limits: &Limits,
) -> Result<VertexError> {
    let mut result = VertexError::default();
    if !meshes.iter().any(|m| !m.vertices.is_empty()) { return Ok(result); }
    let count = native_frame_count(stack.time_begin, stack.time_end, hz)?;
    let probes = count.min(8);
    let keys: Vec<usize> = (0..probes).map(|i| if probes == 1 { 0 } else { i * (count - 1) / (probes - 1) }).collect();
    let samplers = anim["samplers"].as_array().context("missing emitted animation samplers")?;
    let first = samplers.first().context("empty emitted animation samplers")?;
    let clock = accessor(glb, &first["input"], 1)?;
    ensure!(clock.len() == count && clock.windows(2).all(|w| w[0] < w[1]), "emitted FBX clock differs from native frames");
    let (parents, rest) = rest_key_pose(glb)?;
    let mut poses = vec![rest; probes];
    // Decode emitted f32 channels exactly at their keys, not a hypothetical
    // interpolated f64 pose. Every generated sampler has the same clock.
    for channel in anim["channels"].as_array().context("missing emitted clip channels")? {
        let sampler = &samplers[index(&channel["sampler"])?];
        ensure!(sampler["input"] == first["input"], "emitted FBX sampler clock mismatch");
        let node = index(&channel["target"]["node"])?;
        let path = channel["target"]["path"].as_str().context("missing emitted channel path")?;
        let width = match path { "rotation" => 4, "weights" => 1, "translation" | "scale" => 3, _ => anyhow::bail!("unsupported emitted channel {path}") };
        let data = accessor(glb, &sampler["output"], width)?;
        for (key, pose) in keys.iter().copied().zip(&mut poses) {
            match path {
                "translation" => pose.translation[node] = sample::<3>(&data, key)?,
                "rotation" => pose.rotation[node] = sample::<4>(&data, key)?,
                "scale" => pose.scale[node] = sample::<3>(&data, key)?,
                "weights" => {
                    let n = pose.weights[node].len();
                    let at = key.checked_mul(n).context("emitted weight index overflow")?;
                    pose.weights[node].copy_from_slice(data.get(at..).and_then(|d| d.get(..n)).context("missing emitted morph key")?);
                }
                _ => unreachable!(),
            }
        }
    }
    for (key, pose) in keys.into_iter().zip(poses) {
        let rel = native_frame_time(stack.time_begin,stack.time_end,hz,key,count);
        ensure!(clock[key] == (rel as f32) as f64, "emitted FBX key does not match native clock");
        let time = if key+1==count {stack.time_end}else{stack.time_begin+rel};
        let mut eopts = ufbx::EvaluateOpts::default();
        eopts.temp_allocator.memory_limit = limits.max_memory_bytes;
        eopts.result_allocator.memory_limit = limits.max_memory_bytes;
        eopts.evaluate_skinning = true;
        eopts.load_external_files = false;
        let eval = ufbx::evaluate_scene(scene, &stack.anim, time, eopts)
            .map_err(|e| anyhow::anyhow!("ufbx evaluate_scene failed at t={time}: {}", e.description))?;
        let locals: Vec<_> = pose.translation.iter().zip(&pose.rotation).zip(&pose.scale)
            .map(|((&t, &r), &s)| trs_to_mat(t, r, s)).collect();
        let mut worlds = vec![None; parents.len()];
        for i in 0..parents.len() { resolve_world(i, &parents, &locals, &mut worlds); }
        let before = result.samples;
        for mesh in meshes {
            if mesh.vertices.is_empty() { continue; }
            let node = eval.nodes.iter().find(|n| n.element.element_id == mesh.source)
                .context("missing evaluated FBX source node")?;
            let source = node.mesh.as_deref().context("missing evaluated FBX source mesh")?;
            let geometry_world = matrix_to_col_major_f64(&node.geometry_to_world);
            let skin_mats: Vec<_> = mesh.joints.iter().zip(&mesh.ibms).map(|(&j, m)| mat_mul(&worlds[j].unwrap(), m)).collect();
            for v in &mesh.vertices {
                ensure!(v.fbx_vertex < source.vertices.len(), "missing evaluated FBX source vertex");
                // ufbx's evaluated positions include the active deformations
                // where present, even on a mesh with no skeletal skin.
                let expected = if source.skinned_position.exists {
                    let c = source.vertex_first_index[v.fbx_vertex] as usize;
                    let p = source.skinned_position[c];
                    if source.skinned_is_local { mat_point(&geometry_world, [p.x, p.y, p.z]) } else { [p.x,p.y,p.z] }
                } else {
                    let p = source.vertices[v.fbx_vertex];
                    mat_point(&geometry_world, [p.x,p.y,p.z])
                };
                let mut local = v.position;
                ensure!(v.morphs.len() == pose.weights[mesh.node].len(), "emitted FBX morph target count mismatch");
                for (delta, w) in v.morphs.iter().zip(&pose.weights[mesh.node]) {
                    for k in 0..3 { local[k] += delta[k] * w; }
                }
                let actual = if skin_mats.is_empty() { mat_point(&worlds[mesh.node].unwrap(), local) }
                else {
                    let mut p = [0.; 3];
                    for (j, w) in v.joints.iter().zip(v.weights) {
                        if w == 0.0 { continue; }
                        let q = mat_point(&skin_mats[*j], local);
                        for k in 0..3 { p[k] += w * q[k]; }
                    }
                    p
                };
                let error = (0..3).map(|k| (expected[k] - actual[k]).powi(2)).sum::<f64>().sqrt();
                ensure!(error.is_finite(), "non-finite emitted FBX vertex error");
                result.max = Some(result.max.map_or(error, |e| e.max(error)));
                result.samples += 1;
            }
        }
        result.frames += usize::from(result.samples > before);
    }
    Ok(result)
}
