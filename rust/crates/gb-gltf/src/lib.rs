//! Minimal glTF 2.0 binary writer and reader for skinned, animated creatures.
//!
//! Layout written: one skeleton (joint node hierarchy with world-aligned rest
//! frames), one or more skinned meshes sharing that skin (only the finest
//! game LOD of each object is a scene root),
//! one material, optional embedded PNG textures, and animations of joint
//! rotations/translations with linear interpolation.
use anyhow::{bail, Context, Result};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

pub struct Joint { pub name: String, pub parent: Option<usize>, pub rest: [f64; 3] }

#[derive(Default)]
pub struct MeshData {
    pub name: String,
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub colors: Option<Vec<f32>>,
    pub uvs: Option<Vec<f32>>,
    pub tangents: Option<Vec<f32>>,
    pub joints: Vec<u16>,
    pub weights: Vec<f32>,
    pub indices: Vec<u32>,
    /// Source region of each vertex, written as the application attribute
    /// `_REGION`, a float index into the scene extras' `regions`.
    pub regions: Option<Vec<u16>>,
    /// Morph targets: every mesh of a document has the same ones, in order.
    pub targets: Vec<Target>,
    /// A separate object and the detail level it belongs to. These come after
    /// the creature's own meshes.
    pub object: Option<(String, usize)>,
}

/// How far each vertex and normal moves with the target fully on.
pub struct Target { pub name: String, pub positions: Vec<f32>, pub normals: Vec<f32> }

pub enum Material {
    /// Vertex-coloured clay.
    Clay { name: String, roughness: f64 },
    /// Baked PBR textures (PNG bytes): base colour, normal, ORM.
    Textured { name: String, base_color: (String, Vec<u8>), normal: (String, Vec<u8>), orm: (String, Vec<u8>) },
}

pub enum Channel { Rotation(Vec<[f32; 4]>), Translation(Vec<[f32; 3]>), Scale(Vec<[f32; 3]>) }
pub struct Track { pub joint: usize, pub times: Vec<f32>, pub channel: Channel }
pub struct Animation {
    pub name: String,
    pub tracks: Vec<Track>,
    pub extras: Option<Value>,
    /// Key times, and at each how far on every morph target is.
    pub weights: Option<(Vec<f32>, Vec<f32>)>,
}

pub struct Document {
    pub scene_name: String,
    pub joints: Vec<Joint>,
    pub meshes: Vec<MeshData>,
    pub material: Material,
    pub animations: Vec<Animation>,
    pub scene_extras: Option<Value>,
}

struct Builder { bin: Vec<u8>, views: Vec<Value>, accessors: Vec<Value> }

impl Builder {
    fn align(&mut self) { while self.bin.len() % 4 != 0 { self.bin.push(0); } }
    fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        self.align();
        let off = self.bin.len();
        self.bin.extend_from_slice(bytes);
        let mut v = json!({"buffer": 0, "byteOffset": off, "byteLength": bytes.len()});
        if let Some(t) = target { v["target"] = json!(t); }
        self.views.push(v);
        self.views.len() - 1
    }
    fn accessor_f32(&mut self, data: &[f32], comps: usize, ty: &str, target: Option<u32>, minmax: bool) -> usize {
        let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.view(&bytes, target);
        let count = data.len() / comps;
        let mut a = json!({"bufferView": view, "componentType": 5126, "count": count, "type": ty});
        if minmax && count > 0 {
            let mut lo = vec![f32::INFINITY; comps];
            let mut hi = vec![f32::NEG_INFINITY; comps];
            for c in data.chunks_exact(comps) { for k in 0..comps { lo[k] = lo[k].min(c[k]); hi[k] = hi[k].max(c[k]); } }
            a["min"] = json!(lo);
            a["max"] = json!(hi);
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }
    /// Offsets of a morph target. Most of a mesh does not move, so only the
    /// rows that do are written when that is smaller.
    fn accessor_moves(&mut self, data: &[f32], minmax: bool) -> usize {
        let rows: Vec<u32> = data.chunks_exact(3).enumerate().filter(|(_, r)| r.iter().any(|x| *x != 0.0)).map(|(i, _)| i as u32).collect();
        if rows.is_empty() || rows.len() * 16 >= data.len() * 4 { return self.accessor_f32(data, 3, "VEC3", None, minmax); }
        let at: Vec<u8> = rows.iter().flat_map(|i| i.to_le_bytes()).collect();
        let to: Vec<u8> = rows.iter().flat_map(|&i| &data[3 * i as usize..3 * i as usize + 3]).flat_map(|x| x.to_le_bytes()).collect();
        let (at, to) = (self.view(&at, None), self.view(&to, None));
        let mut a = json!({"componentType": 5126, "count": data.len() / 3, "type": "VEC3",
            "sparse": {"count": rows.len(), "indices": {"bufferView": at, "componentType": 5125}, "values": {"bufferView": to}}});
        if minmax {
            let ends = |f: fn(f32, f32) -> f32| [0, 1, 2].map(|k| data.chunks_exact(3).map(|r| r[k]).fold(0.0, f));
            a["min"] = json!(ends(f32::min));
            a["max"] = json!(ends(f32::max));
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }
    fn accessor_u16(&mut self, data: &[u16], comps: usize, ty: &str, target: Option<u32>) -> usize {
        let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.view(&bytes, target);
        self.accessors.push(json!({"bufferView": view, "componentType": 5123, "count": data.len() / comps, "type": ty}));
        self.accessors.len() - 1
    }
    fn indices(&mut self, data: &[u32], vertex_count: usize) -> usize {
        if vertex_count <= 65535 {
            let d: Vec<u16> = data.iter().map(|&i| i as u16).collect();
            self.accessor_u16(&d, 1, "SCALAR", Some(34963))
        } else {
            let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_le_bytes()).collect();
            let view = self.view(&bytes, Some(34963));
            self.accessors.push(json!({"bufferView": view, "componentType": 5125, "count": data.len(), "type": "SCALAR"}));
            self.accessors.len() - 1
        }
    }
}

impl Document {
    /// Generic document writer: each mesh is an object in the scene.
    pub fn to_glb(&self) -> Result<Vec<u8>> { self.write_glb(false) }

    /// Game export: the untagged meshes are successive detail levels, and
    /// each tagged separate object has its own levels. Ordinary readers see
    /// the finest available mesh of each object; LOD-aware ones can select
    /// the alternatives without changing skin, morphs or other data.
    pub fn to_glb_with_lods(&self) -> Result<Vec<u8>> { self.write_glb(true) }

    fn write_glb(&self, lods: bool) -> Result<Vec<u8>> {
        let mut b = Builder { bin: vec![], views: vec![], accessors: vec![] };
        let nj = self.joints.len();
        // Nodes: joints first (0..nj), then one node per mesh.
        let mut nodes: Vec<Value> = self.joints.iter().map(|j| {
            let t = match j.parent { Some(p) => {
                let q = self.joints[p].rest;
                [j.rest[0] - q[0], j.rest[1] - q[1], j.rest[2] - q[2]]
            } None => j.rest };
            json!({"name": j.name, "translation": t})
        }).collect();
        for (i, j) in self.joints.iter().enumerate() {
            if let Some(p) = j.parent {
                let children = nodes[p].as_object_mut().unwrap().entry("children").or_insert(json!([]));
                children.as_array_mut().unwrap().push(json!(i));
            }
        }
        let ibm: Vec<f32> = self.joints.iter().flat_map(|j| {
            let r = j.rest;
            [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -r[0] as f32, -r[1] as f32, -r[2] as f32, 1.0]
        }).collect();
        let ibm_acc = b.accessor_f32(&ibm, 16, "MAT4", None, false);
        let root = self.joints.iter().position(|j| j.parent.is_none()).context("skeleton has no root")?;
        let skin = json!({"inverseBindMatrices": ibm_acc, "joints": (0..nj).collect::<Vec<_>>(), "skeleton": root, "name": self.scene_name});

        let mut images = vec![];
        let mut textures = vec![];
        let material = match &self.material {
            Material::Clay { name, roughness } => json!({"name": name, "pbrMetallicRoughness": {"baseColorFactor": [1, 1, 1, 1], "metallicFactor": 0, "roughnessFactor": roughness}}),
            Material::Textured { name, base_color, normal, orm } => {
                for (n, png) in [base_color, normal, orm] {
                    let view = b.view(png, None);
                    images.push(json!({"name": n, "mimeType": "image/png", "bufferView": view}));
                    textures.push(json!({"name": n, "source": images.len() - 1, "sampler": 0}));
                }
                json!({"name": name,
                    "pbrMetallicRoughness": {"baseColorFactor": [1, 1, 1, 1], "baseColorTexture": {"index": 0}, "metallicFactor": 1, "roughnessFactor": 1, "metallicRoughnessTexture": {"index": 2}},
                    "normalTexture": {"index": 1}, "occlusionTexture": {"index": 2}})
            }
        };

        let mut meshes = vec![];
        let mut scene_nodes: Vec<usize> = vec![root];
        for m in &self.meshes {
            let n = m.positions.len() / 3;
            if m.normals.len() != n * 3 || m.joints.len() != n * 4 || m.weights.len() != n * 4 { bail!("mesh {} has mismatched attribute lengths", m.name); }
            let mut attrs = Map::new();
            attrs.insert("POSITION".into(), json!(b.accessor_f32(&m.positions, 3, "VEC3", Some(34962), true)));
            attrs.insert("NORMAL".into(), json!(b.accessor_f32(&m.normals, 3, "VEC3", Some(34962), false)));
            if let Some(t) = &m.tangents { attrs.insert("TANGENT".into(), json!(b.accessor_f32(t, 4, "VEC4", Some(34962), false))); }
            if let Some(uv) = &m.uvs { attrs.insert("TEXCOORD_0".into(), json!(b.accessor_f32(uv, 2, "VEC2", Some(34962), false))); }
            if let Some(c) = &m.colors { attrs.insert("COLOR_0".into(), json!(b.accessor_f32(c, 3, "VEC3", Some(34962), false))); }
            attrs.insert("JOINTS_0".into(), json!(b.accessor_u16(&m.joints, 4, "VEC4", Some(34962))));
            attrs.insert("WEIGHTS_0".into(), json!(b.accessor_f32(&m.weights, 4, "VEC4", Some(34962), false)));
            if let Some(r) = &m.regions {
                if r.len() != n { bail!("mesh {} has mismatched region length", m.name); }
                // A float scalar: vertex attributes must keep a 4-byte stride.
                let f: Vec<f32> = r.iter().map(|&x| x as f32).collect();
                attrs.insert("_REGION".into(), json!(b.accessor_f32(&f, 1, "SCALAR", Some(34962), false)));
            }
            let idx = b.indices(&m.indices, n);
            let mut mesh = json!({"name": m.name, "primitives": [{"attributes": attrs, "indices": idx, "material": 0, "mode": 4}]});
            if !m.targets.is_empty() {
                let mut targets = vec![];
                for t in &m.targets {
                    if t.positions.len() != n * 3 || t.normals.len() != n * 3 { bail!("mesh {} has mismatched lengths in target {}", m.name, t.name); }
                    targets.push(json!({"POSITION": b.accessor_moves(&t.positions, true), "NORMAL": b.accessor_moves(&t.normals, false)}));
                }
                mesh["primitives"][0]["targets"] = json!(targets);
                mesh["weights"] = json!(vec![0; targets.len()]);
                // The common place for target names, which the format has no field for.
                mesh["extras"] = json!({"targetNames": m.targets.iter().map(|t| &t.name).collect::<Vec<_>>()});
            }
            meshes.push(mesh);
            nodes.push(json!({"name": m.name, "mesh": meshes.len() - 1, "skin": 0}));
            if let Some((name, lod)) = &m.object { nodes.last_mut().unwrap()["extras"] = json!({"globberator": {"object": name, "lod": lod}}); }
            scene_nodes.push(nodes.len() - 1);
        }

        let has_lods = lods && lod_alternates(&self.meshes, nj, &mut nodes, &mut scene_nodes)?;

        let mut animations = vec![];
        for a in &self.animations {
            let mut samplers = vec![];
            let mut channels = vec![];
            for t in &a.tracks {
                let input = b.accessor_f32(&t.times, 1, "SCALAR", None, true);
                let (output, path) = match &t.channel {
                    Channel::Rotation(q) => (b.accessor_f32(&q.iter().flatten().copied().collect::<Vec<_>>(), 4, "VEC4", None, false), "rotation"),
                    Channel::Translation(p) => (b.accessor_f32(&p.iter().flatten().copied().collect::<Vec<_>>(), 3, "VEC3", None, false), "translation"),
                    Channel::Scale(p) => (b.accessor_f32(&p.iter().flatten().copied().collect::<Vec<_>>(), 3, "VEC3", None, false), "scale"),
                };
                samplers.push(json!({"input": input, "output": output, "interpolation": "LINEAR"}));
                channels.push(json!({"sampler": samplers.len() - 1, "target": {"node": t.joint, "path": path}}));
            }
            if let Some((times, on)) = &a.weights {
                let (input, output) = (b.accessor_f32(times, 1, "SCALAR", None, true), b.accessor_f32(on, 1, "SCALAR", None, false));
                samplers.push(json!({"input": input, "output": output, "interpolation": "LINEAR"}));
                // Every mesh is one detail level of the same creature.
                for k in 0..self.meshes.len() { channels.push(json!({"sampler": samplers.len() - 1, "target": {"node": nj + k, "path": "weights"}})); }
            }
            let mut v = json!({"name": a.name, "samplers": samplers, "channels": channels});
            if let Some(e) = &a.extras { v["extras"] = json!({"globberator": e}); }
            animations.push(v);
        }

        b.align();
        let mut scene = json!({"name": self.scene_name, "nodes": scene_nodes});
        if let Some(e) = &self.scene_extras { scene["extras"] = json!({"globberator": e}); }
        let mut gltf = json!({
            "asset": {"version": "2.0", "generator": "globberator"},
            "scene": 0,
            "scenes": [scene],
            "nodes": nodes,
            "meshes": meshes,
            "materials": [material],
            "skins": [skin],
            "accessors": b.accessors,
            "bufferViews": b.views,
            "buffers": [{"byteLength": b.bin.len()}],
        });
        if has_lods { gltf["extensionsUsed"] = json!(["MSFT_lod"]); }
        if !animations.is_empty() { gltf["animations"] = json!(animations); }
        if !images.is_empty() {
            gltf["images"] = json!(images);
            gltf["textures"] = json!(textures);
            gltf["samplers"] = json!([{"magFilter": 9729, "minFilter": 9987, "wrapS": 33071, "wrapT": 33071}]);
        }
        Ok(pack(&gltf, &b.bin))
    }
}

/// Only the graph changes. Keep node/mesh/accessor order (animation channels
/// and application metadata use those indices), and never group an object by
/// a name suffix alone. An object may have no triangles at a particular tier.
fn lod_alternates(meshes: &[MeshData], nj: usize, nodes: &mut [Value], scene: &mut Vec<usize>) -> Result<bool> {
    let mut body = Vec::new();
    let mut objects: BTreeMap<&str, Vec<(usize, usize)>> = BTreeMap::new();
    for (i, mesh) in meshes.iter().enumerate() {
        if let Some((name, level)) = &mesh.object {
            objects.entry(name.as_str()).or_default().push((*level, nj + i));
        } else {
            body.push((body.len(), nj + i));
        }
    }
    let mut lower = BTreeSet::new();
    for mut levels in std::iter::once(body).chain(objects.into_values()) {
        levels.sort_unstable();
        if levels.windows(2).any(|p| p[0].0 == p[1].0) { bail!("an object has two meshes at one detail level"); }
        if levels.len() < 2 { continue; }
        let ids: Vec<usize> = levels[1..].iter().map(|&(_, node)| node).collect();
        lower.extend(ids.iter().copied());
        nodes[levels[0].1]["extensions"]["MSFT_lod"] = json!({"ids": ids});
    }
    scene.retain(|n| !lower.contains(n));
    Ok(!lower.is_empty())
}

fn pack(gltf: &Value, bin: &[u8]) -> Vec<u8> {
    let mut js = serde_json::to_vec(gltf).unwrap();
    while js.len() % 4 != 0 { js.push(b' '); }
    let total = 12 + 8 + js.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(js.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&js);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(bin);
    out
}

mod reader;
mod playable;
mod edit;
pub use edit::{edit_materials, inspect_glb, linear_to_srgb, srgb_to_linear, EditReport, MaterialPatch};
pub use reader::{chunks, Chunks, hierarchy, Glb, ReadError};
