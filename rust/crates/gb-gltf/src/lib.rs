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

/// Existing interchange file-size limit, including headers and chunk padding.
pub const MAX_GLB_BYTES: usize = 512 * 1024 * 1024;
const GLB_OVERHEAD: usize = 28;

fn aligned(n:usize)->Result<usize>{
    n.checked_add(3).map(|v|v & !3).context("GLB chunk padding overflow")
}
fn byte_count(count:usize,width:usize)->Result<usize>{
    count.checked_mul(width).context("GLB byte count overflow")
}
fn add_view(total:&mut usize,bytes:usize,limit:usize)->Result<()> {
    let next=aligned(*total)?.checked_add(bytes).context("GLB BIN byte count overflow")?;
    if next>limit {bail!("GLB BIN requires at least {next} bytes; limit is {limit} bytes");}
    *total=next; Ok(())
}
fn moving_rows(data:&[f32])->usize{
    data.chunks_exact(3).filter(|r|r.iter().any(|x|*x!=0.0)).count()
}

struct Builder { bin: Vec<u8>, views: Vec<Value>, accessors: Vec<Value> }

impl Builder {
    fn align(&mut self) { while self.bin.len() % 4 != 0 { self.bin.push(0); } }
    fn finish_view(&mut self, off:usize,target:Option<u32>)->usize{
        let mut v=json!({"buffer":0,"byteOffset":off,"byteLength":self.bin.len()-off});
        if let Some(t)=target{v["target"]=json!(t);}
        self.views.push(v);
        self.views.len()-1
    }
    fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        self.align();
        let off=self.bin.len();
        self.bin.extend_from_slice(bytes);
        self.finish_view(off,target)
    }
    fn accessor_f32(&mut self, data: &[f32], comps: usize, ty: &str, target: Option<u32>, minmax: bool) -> usize {
        self.align();
        let off=self.bin.len();
        for v in data {self.bin.extend_from_slice(&v.to_le_bytes());}
        let view=self.finish_view(off,target);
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
        let count=moving_rows(data);
        if count==0 || count*16>=data.len()*4 {return self.accessor_f32(data,3,"VEC3",None,minmax);}
        self.align();let off=self.bin.len();
        for (i,_) in data.chunks_exact(3).enumerate().filter(|(_,r)|r.iter().any(|x|*x!=0.0)) {
            self.bin.extend_from_slice(&(i as u32).to_le_bytes());
        }
        let at=self.finish_view(off,None);
        self.align();let off=self.bin.len();
        for r in data.chunks_exact(3).filter(|r|r.iter().any(|x|*x!=0.0)) {
            for v in r {self.bin.extend_from_slice(&v.to_le_bytes());}
        }
        let to=self.finish_view(off,None);
        let mut a = json!({"componentType": 5126, "count": data.len() / 3, "type": "VEC3",
            "sparse": {"count": count, "indices": {"bufferView": at, "componentType": 5125}, "values": {"bufferView": to}}});
        if minmax {
            let ends = |f: fn(f32, f32) -> f32| [0, 1, 2].map(|k| data.chunks_exact(3).map(|r| r[k]).fold(0.0, f));
            a["min"] = json!(ends(f32::min));
            a["max"] = json!(ends(f32::max));
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }
    fn accessor_u16(&mut self, data: &[u16], comps: usize, ty: &str, target: Option<u32>) -> usize {
        self.align();let off=self.bin.len();
        for v in data {self.bin.extend_from_slice(&v.to_le_bytes());}
        let view=self.finish_view(off,target);
        self.accessors.push(json!({"bufferView": view, "componentType": 5123, "count": data.len() / comps, "type": ty}));
        self.accessors.len() - 1
    }
    fn indices(&mut self, data: &[u32], vertex_count: usize) -> usize {
        self.align();let off=self.bin.len();
        let ct=if vertex_count<=65535 {
            for &v in data {self.bin.extend_from_slice(&(v as u16).to_le_bytes());}
            5123
        }else{
            for v in data {self.bin.extend_from_slice(&v.to_le_bytes());}
            5125
        };
        let view=self.finish_view(off,Some(34963));
        self.accessors.push(json!({"bufferView":view,"componentType":ct,"count":data.len(),"type":"SCALAR"}));
        self.accessors.len()-1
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

    // Count the actual encoded views, not the dense logical morph size.
    // This runs before the writer copies any mesh, animation or texture bytes.
    fn bin_size(&self,limit:usize)->Result<usize>{
        if self.joints.len()>usize::from(u16::MAX)+1 {bail!("GLB skin has {} joints; unsigned 16-bit joint indices address at most 65536",self.joints.len());}
        let mut total=0usize;
        let mut view=|count:usize,width:usize|add_view(&mut total,byte_count(count,width)?,limit);
        view(self.joints.len(),64)?;
        if let Material::Textured{base_color,normal,orm,..}=&self.material {
            for (_,png) in [base_color,normal,orm] {view(png.len(),1)?;}
        }
        for m in &self.meshes {
            let n=m.positions.len()/3;
            for d in [&m.positions,&m.normals] {view(d.len(),4)?;}
            for d in [&m.tangents,&m.uvs,&m.colors].into_iter().flatten() {view(d.len(),4)?;}
            view(m.joints.len(),2)?;view(m.weights.len(),4)?;
            if let Some(r)=&m.regions {view(r.len(),4)?;}
            if m.indices.iter().any(|&i|i as usize>=n) {bail!("mesh {} has an index outside its vertices",m.name);}
            view(m.indices.len(),if n<=65535{2}else{4})?;
            for t in &m.targets {
                for d in [&t.positions,&t.normals] {
                    let rows=moving_rows(d);
                    let dense=byte_count(d.len(),4)?;
                    let sparse=byte_count(rows,16)?;
                    if rows==0 || sparse>=dense {view(d.len(),4)?;}
                    else{
                        if d.len()/3>u32::MAX as usize {bail!("mesh {} morph target index exceeds the GLB unsigned index range",m.name);}
                        view(rows,4)?;view(rows,12)?;
                    }
                }
            }
        }
        for a in &self.animations {
            for t in &a.tracks {
                view(t.times.len(),4)?;
                match &t.channel {
                    Channel::Rotation(q)=>view(q.len(),16)?,
                    Channel::Translation(p)|Channel::Scale(p)=>view(p.len(),12)?,
                }
            }
            if let Some((times,on))=&a.weights {view(times.len(),4)?;view(on.len(),4)?;}
        }
        let total=aligned(total)?;
        if total>limit {bail!("padded GLB BIN requires {total} bytes; limit is {limit} bytes");}
        Ok(total)
    }

    fn write_glb(&self, lods: bool) -> Result<Vec<u8>> {
        let size=self.bin_size(MAX_GLB_BYTES-GLB_OVERHEAD)?;
        // Extras are already supplied as JSON values, but cloning very large
        // extras into the document must not evade the combined file limit.
        let mut extras=JsonSize{len:0,limit:MAX_GLB_BYTES-GLB_OVERHEAD-size};
        for e in self.scene_extras.iter().chain(self.animations.iter().filter_map(|a|a.extras.as_ref())){
            serde_json::to_writer(&mut extras,e).context("count GLB extras")?;
        }
        let mut bin=Vec::new();
        bin.try_reserve_exact(size).context("cannot allocate bounded GLB BIN")?;
        let mut b = Builder { bin, views: vec![], accessors: vec![] };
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
        debug_assert_eq!(b.bin.len(),size);
        pack(&gltf, &b.bin)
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

/// Count serialized bytes with an upper bound, then serialize directly
/// into the final output. No unbounded JSON Vec or unchecked u32 cast.
struct JsonSize { len:usize, limit:usize }
impl std::io::Write for JsonSize{
    fn write(&mut self,b:&[u8])->std::io::Result<usize>{
        let next=self.len.checked_add(b.len()).ok_or_else(||std::io::Error::other("GLB JSON byte count overflow"))?;
        if next>self.limit {return Err(std::io::Error::other(format!("GLB JSON requires at least {next} bytes; remaining limit is {} bytes",self.limit)));}
        self.len=next;Ok(b.len())
    }
    fn flush(&mut self)->std::io::Result<()>{Ok(())}
}
fn pack_bounded(gltf:&Value,bin:&[u8],limit:usize)->Result<Vec<u8>> {
    // The private writer historically permits an unaligned BIN in test
    // fixtures; the actual Document builder always aligns it.
    let remaining=limit.checked_sub(GLB_OVERHEAD).and_then(|n|n.checked_sub(bin.len()))
        .context("GLB BIN and headers exceed the file size limit")?;
    let mut js=JsonSize{len:0,limit:remaining};
    serde_json::to_writer(&mut js,gltf).context("count GLB JSON chunk")?;
    let js_len=aligned(js.len)?;
    let total=GLB_OVERHEAD.checked_add(js_len).and_then(|n|n.checked_add(bin.len())).context("GLB file byte count overflow")?;
    if total>limit {bail!("GLB requires {total} bytes including padding; limit is {limit} bytes");}
    let total_u32=u32::try_from(total).context("GLB file length exceeds u32")?;
    let js_u32=u32::try_from(js_len).context("GLB JSON length exceeds u32")?;
    let bin_u32=u32::try_from(bin.len()).context("GLB BIN length exceeds u32")?;
    let mut out=Vec::new();
    out.try_reserve_exact(total).context("cannot allocate bounded GLB file")?;
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&total_u32.to_le_bytes());
    out.extend_from_slice(&js_u32.to_le_bytes());
    out.extend_from_slice(b"JSON");
    serde_json::to_writer(&mut out,gltf).context("serialize GLB JSON chunk")?;
    out.resize(20+js_len,b' ');
    out.extend_from_slice(&bin_u32.to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(bin);
    Ok(out)
}
fn pack(gltf:&Value,bin:&[u8])->Result<Vec<u8>> {pack_bounded(gltf,bin,MAX_GLB_BYTES)}

#[cfg(test)]
mod budget_tests {
    use super::*;
    #[test]
    fn binary_counts_and_padding_fail_before_allocating() {
        let mut n=0;
        add_view(&mut n,3,7).unwrap();
        add_view(&mut n,3,7).unwrap();
        assert_eq!(n,7);
        assert!(add_view(&mut n,1,7).is_err());
        assert!(byte_count(usize::MAX,16).is_err());
    }
    #[test]
    fn json_and_bin_share_the_exact_file_limit() {
        let j=json!({"a":1});
        let full=pack_bounded(&j,&[1,2,3,4],40).unwrap();
        assert_eq!(full.len(),40);
        assert!(pack_bounded(&j,&[1,2,3,4],39).is_err());
        assert!(pack_bounded(&json!({"long":"abc".repeat(20)}),&[],40).is_err());
        assert_eq!(&full[20..28],b"{\"a\":1} ");
        assert_eq!(&full[36..],[1,2,3,4]);
    }
}

mod reader;
mod playable;
mod edit;
pub use edit::{edit_materials, inspect_glb, linear_to_srgb, srgb_to_linear, EditReport, MaterialPatch};
pub use reader::{chunks, Chunks, hierarchy, Glb, ReadError, MAX_DECODED_BYTES};
