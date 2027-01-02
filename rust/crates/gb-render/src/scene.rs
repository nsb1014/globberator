//! Renderable scenes: an assembled asset posed at a clip time, or an exported
//! GLB (skinned and animated from the file itself, so deliverables are
//! checked exactly as an engine would load them).
use crate::raster::{AlphaMode, RenderMesh, Textures};
use anyhow::{anyhow, bail, Result};
use gb_core::{math::*,diagnostic::Diagnostic};
use serde_json::{json,Value};
use anyhow::Context;
use gb_gltf::Glb;
use gb_motion::{pose_at, posed_skin, Clip};
use gb_rig::Asset;
use std::collections::BTreeMap;
use std::sync::Arc;

pub struct Scene {
    pub meshes: Vec<RenderMesh>,
    /// World positions of named joints in this pose.
    pub joints: Vec<(String, V3)>,
}

impl Scene {
    pub fn bounds(&self) -> (V3, V3) {
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for m in &self.meshes { for p in m.positions.chunks_exact(3) { for k in 0..3 { lo[k] = lo[k].min(p[k] as f64); hi[k] = hi[k].max(p[k] as f64); } } }
        (lo, hi)
    }
    pub fn joint(&self, name: &str) -> Option<V3> { self.joints.iter().find(|(n, _)| n == name).map(|j| j.1) }
    pub fn joint_names(&self) -> Vec<String> { self.joints.iter().map(|(n, _)| n.clone()).collect() }
}

/// Asset at time t of a clip (None = rest), optionally as a weight heat map of one bone.
pub fn from_asset(asset: &Asset, clip: Option<&Clip>, t: f64, heat_bone: Option<&str>) -> Result<Scene> {
    from_asset_capture(asset,clip,t,heat_bone,None)
}

/// A posed asset and transforms from the same sampled joint evaluation,
/// for cameras attached to a joint. Ordinary rendering does not capture them.
pub fn from_asset_with_joint_transforms(asset:&Asset,clip:Option<&Clip>,t:f64,heat_bone:Option<&str>)->Result<(Scene,Vec<JointTransform>)>{
    let mut frames=vec![];
    let scene=from_asset_capture(asset,clip,t,heat_bone,Some(&mut frames))?;
    Ok((scene,frames))
}

fn from_asset_capture(asset:&Asset,clip:Option<&Clip>,t:f64,heat_bone:Option<&str>,capture:Option<&mut Vec<JointTransform>>)->Result<Scene>{
    let (wm, mut wp) = pose_at(asset, clip, t);
    let (mut positions, mut normals) = posed_skin(asset, clip, t);
    let root=clip.and_then(|c| gb_motion::loose::authored_root_at(c,t));
    if let Some((q, shift)) = root {
        let each = |v: &mut Vec<f32>, point: bool| for p in v.chunks_exact_mut(3) {
            let mut v = quat_rotate(q, [p[0] as f64,p[1] as f64,p[2] as f64]);
            if point { v = add(v,shift); }
            p.copy_from_slice(&v.map(|x| x as f32));
        };
        each(&mut positions,true);
        each(&mut normals,false);
        for p in &mut wp { *p = add(quat_rotate(q,*p),shift); }
    }
    if let Some(out)=capture {
        out.extend(asset.bones.iter().zip(wm.iter().zip(&wp)).map(|(b,(m,p))|{
            let mut basis=[[m[0],m[1],m[2]],[m[3],m[4],m[5]],[m[6],m[7],m[8]]];
            if let Some((q,_))=root{for v in &mut basis{*v=quat_rotate(q,*v);}}
            JointTransform{name:b.name.clone(),position:*p,basis}
        }));
    }
    let heat = match heat_bone {
        Some(b) => {
            let bi = *asset.bone_index.get(b).ok_or_else(|| anyhow!("no bone {b}"))? as u16;
            Some((0..asset.vertex_count()).map(|v| (0..4).filter(|&k| asset.skin_index[4 * v + k] == bi).map(|k| asset.skin_weight[4 * v + k]).sum()).collect())
        }
        None => None,
    };
    Ok(Scene {
        meshes: vec![RenderMesh { positions, normals, colors: asset.colors.clone(), vertex_roughness:asset.preview_roughness.clone(), indices: asset.indices.clone(), heat, ..Default::default() }],
        joints: asset.bones.iter().zip(&wp).map(|(b, p)| (b.name.clone(), *p)).collect(),
    })
}

type M4 = [f64; 16];
fn m_mul(a: &M4, b: &M4) -> M4 {
    let mut o = [0.0; 16];
    for c in 0..4 { for r in 0..4 { o[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum(); } }
    o
}
fn m_trs(t: V3, q: Quat, s: V3) -> M4 {
    let m = quat_to_mat3(q);
    [m[0] * s[0], m[1] * s[0], m[2] * s[0], 0.0, m[3] * s[1], m[4] * s[1], m[5] * s[1], 0.0, m[6] * s[2], m[7] * s[2], m[8] * s[2], 0.0, t[0], t[1], t[2], 1.0]
}
fn m_point(m: &M4, p: V3) -> V3 { [0, 1, 2].map(|r| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r]) }
fn m_dir(m: &M4, p: V3) -> V3 { [0, 1, 2].map(|r| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2]) }

/// Numeric buffers retained by the selected scene, plus each primitive's
/// peak transient materialization. Reused accessors cost only their current
/// copy; already emitted meshes cost their actual retained buffers.
struct SceneBudget { retained: usize, limit: usize }
impl SceneBudget {
    fn new()->Self{Self{retained:0,limit:gb_gltf::MAX_DECODED_BYTES}}
    fn check(&self,temporary:usize,loc:&str)->Result<()> {
        let bytes=self.retained.checked_add(temporary).context("decoded scene byte count overflow")?;
        if bytes>self.limit {return Err(Diagnostic::error("render.sceneBudget",loc,"--glb","Decoded scene byte budget exceeded",
            Some(json!({"bytes":bytes,"temporary":temporary,"retained":self.retained})),json!({"bytes":{"maximum":self.limit}})).into());}
        Ok(())
    }
    fn retain(&mut self,bytes:usize,loc:&str)->Result<()> {
        self.check(bytes,loc)?;
        self.retained+=bytes;
        Ok(())
    }
}
fn numeric_bytes(count:usize,width:usize)->Result<usize>{
    count.checked_mul(width).context("decoded scene byte count overflow")
}
fn add_bytes(total:&mut usize,bytes:usize)->Result<()>{
    *total=total.checked_add(bytes).context("decoded scene byte count overflow")?;
    Ok(())
}
fn mesh_bytes(m:&RenderMesh)->Result<usize>{
    let mut total=0;
    for n in [m.positions.len(),m.normals.len(),m.colors.len(),m.indices.len(),
              m.uvs.as_ref().map_or(0,Vec::len),m.tangents.as_ref().map_or(0,Vec::len),m.vertex_alpha.as_ref().map_or(0,Vec::len),m.vertex_roughness.as_ref().map_or(0,Vec::len)]{
        add_bytes(&mut total,numeric_bytes(n,4)?)?;
    }
    Ok(total)
}

/// A loaded GLB: node hierarchy, skin, meshes and animations.
pub struct GlbAsset { pub glb: Glb, parents: Vec<Option<usize>>, order: Vec<usize>, names: Vec<String>, strict_capture: bool, checked_clips: ClipChecks, source_path: Option<std::path::PathBuf>, tex_cache: std::sync::Mutex<std::collections::HashMap<(u64,bool,bool), Option<Arc<Textures>>>> }

// The evaluator only consumes the selected clip. Merely inspecting a mesh at
// rest must not parse the keys of unrequested clips, or fail on a foreign one.
enum ClipError { Input(Diagnostic), Other(String) }
type ClipChecks = BTreeMap<String,std::sync::OnceLock<std::result::Result<(),ClipError>>>;
fn clip_checks(g:&Glb)->ClipChecks{
    g.json["animations"].as_array().into_iter().flatten()
        .map(|a|(a["name"].as_str().unwrap_or("").to_owned(),std::sync::OnceLock::new())).collect()
}

/// A named node's world-space transform. The basis columns include scale.
pub struct JointTransform {
    pub name: String,
    pub position: V3,
    pub basis: [V3; 3],
}

/// Put a creature's separate objects back into its meshes, as further surfaces,
/// so that each mesh is a whole detail level. That only holds while an object
/// has the skeleton and shape keys of its level, so a file edited otherwise is
/// refused, before anything is changed. A node's own transform has no effect
/// on a skinned mesh, here as in any viewer.
fn gather(glb: &mut Glb) -> Result<()> {
    let none = vec![];
    let j = &glb.json;
    let nodes = j["nodes"].as_array().unwrap_or(&none);
    let mark = |n: &serde_json::Value| n["extras"]["globberator"].get("object").is_some() && n["mesh"].is_u64();
    let own: Vec<usize> = (0..nodes.len()).filter(|&i| nodes[i]["mesh"].is_u64() && !mark(&nodes[i])).collect();
    // What each animation does to a node's shapes: the times, values and how they are joined.
    let shaped = |a: &serde_json::Value, node: usize| -> Result<Option<(Vec<f64>, Vec<f64>, String)>> {
        let Some(c) = a["channels"].as_array().into_iter().flatten().find(|c| c["target"]["node"] == node && c["target"]["path"] == "weights") else { return Ok(None) };
        let s = &a["samplers"][c["sampler"].as_u64().unwrap_or(u64::MAX) as usize];
        let read = |k: &str| -> Result<Vec<f64>> { Ok(glb.read(s[k].as_u64().ok_or_else(|| anyhow!("an animation has no {k}"))? as usize)?.0) };
        Ok(Some((read("input")?, read("output")?, s["interpolation"].as_str().unwrap_or("LINEAR").into())))
    };
    let mut moves: Vec<(usize, u64, Vec<serde_json::Value>)> = vec![];
    for (i, n) in nodes.iter().enumerate().filter(|(_, n)| mark(n)) {
        let tag = &n["extras"]["globberator"];
        let id=n["name"].as_str().unwrap_or("mesh");
        let refuse=|code:&'static str,field:&str,why:&str,received:Option<Value>,allowed:Value| -> anyhow::Error {
            Diagnostic::error(code,id,format!("/nodes/{i}/{field}"),why,received,allowed).into()
        };
        if !tag["object"].is_string() {
            return Err(refuse("glb.objectName","extras/globberator/object","Separate object name must be a string",tag.get("object").cloned(),json!({"type":"string"})));
        }
        let Some(&level) = tag["lod"].as_u64().and_then(|l| own.get(l as usize)) else {
            return Err(refuse("glb.objectLod","extras/globberator/lod","Object LOD has no matching detail level",tag.get("lod").cloned(),json!({"type":"integer","minimum":0,"exclusiveMaximum":own.len()})));
        };
        let to = &nodes[level];
        if !n["skin"].is_u64() || n["skin"] != to["skin"] {
            return Err(refuse("glb.objectSkin","skin","Object skin differs from host skin",n.get("skin").cloned(),json!({"type":"integer","const":to["skin"]})));
        }
        let mesh = |n: &serde_json::Value| n["mesh"].as_u64().and_then(|m| j["meshes"].get(m as usize));
        let (Some(from), Some(host)) = (mesh(n), mesh(to)) else { return Err(refuse("glb.objectMesh","mesh","Object or host mesh is missing",n.get("mesh").cloned(),json!({"type":"integer","minimum":0,"exclusiveMaximum":j["meshes"].as_array().map_or(0,Vec::len),"hostMesh":to["mesh"]}))) };
        let targets = |m: &serde_json::Value| m["primitives"].as_array().into_iter().flatten().map(|p| p["targets"].as_array().map_or(0, Vec::len)).collect::<std::collections::BTreeSet<_>>();
        let standing = |n: &serde_json::Value, m: &serde_json::Value| { let w = if n["weights"].is_array() { &n["weights"] } else { &m["weights"] }; w.as_array().map_or(vec![], |w| w.iter().filter_map(serde_json::Value::as_f64).collect::<Vec<_>>()) };
        let mut same = targets(from) == targets(host) && standing(n, from) == standing(to, host);
        for a in j["animations"].as_array().into_iter().flatten() { same = same && shaped(a, i)? == shaped(a, level)?; }
        if !same {
            return Err(refuse("glb.objectMorph","extras/globberator","Object shape keys differ from host",
                tag.get("object").cloned(),json!({"relation":"object target counts, standing weights and animated weight channels equal host","hostNode":level})));
        }
        let mut more = from["primitives"].as_array().cloned().unwrap_or_default();
        for p in &mut more { p["extras"] = n["extras"].clone(); }
        moves.push((i, to["mesh"].as_u64().unwrap(), more));
    }
    let gone: std::collections::HashSet<u64> = moves.iter().map(|m| m.0 as u64).collect();
    let j = &mut glb.json;
    for (i, to, more) in moves {
        j["meshes"][to as usize]["primitives"].as_array_mut().unwrap().extend(more);
        // The node stays, empty, so that no other number in the file changes.
        let n = j["nodes"][i].as_object_mut().unwrap();
        for k in ["mesh", "skin", "weights"] { n.remove(k); }
    }
    if gone.is_empty() { return Ok(()); }
    for a in j["animations"].as_array_mut().into_iter().flatten() {
        if let Some(c) = a["channels"].as_array_mut() { c.retain(|c| c["target"]["path"] != "weights" || !c["target"]["node"].as_u64().is_some_and(|n| gone.contains(&n))); }
    }
    Ok(())
}

impl GlbAsset {
    pub fn load(bytes: &[u8]) -> Result<Self> {
        Self::from_glb(Glb::parse(bytes)?)
    }
    pub fn from_glb(mut glb:Glb)->Result<Self>{
        // Required compression cannot be rendered by the conventional
        // accessor reader. Optional compressed data may have a valid plain
        // fallback; don't reject it merely because the extension is declared.
        for name in ["KHR_draco_mesh_compression","EXT_meshopt_compression"] {
            if let Some(i)=glb.json["extensionsRequired"].as_array().and_then(|a|a.iter().position(|v|v==name)) {
                return Err(Diagnostic::error("glb.requiredCompression",name,format!("/extensionsRequired/{i}"),"Required geometry compression is unsupported",Some(json!(name)),
                    json!({"not":{"enum":["KHR_draco_mesh_compression","EXT_meshopt_compression"]}})).into());
            }
        }
        let j = &glb.json;
        for n in j["nodes"].as_array().into_iter().flatten() {
            let Some(mi) = n["mesh"].as_u64().and_then(|m| usize::try_from(m).ok()) else { continue };
            for (pi,p) in j["meshes"].get(mi).and_then(|m| m["primitives"].as_array()).into_iter().flatten().enumerate() {
                let Some(draco) = p["extensions"].get("KHR_draco_mesh_compression") else { continue };
                // A non-required Draco primitive is supposed to contain
                // conventional data. Missing storage on a compressed mapped
                // attribute is ambiguous (the ordinary accessor reader would
                // silently invent zeros); refuse that placeholder.
                let fallback = |v: &serde_json::Value| -> Result<()> {
                    let id = v.as_u64().and_then(|k| usize::try_from(k).ok()).context("invalid Draco fallback accessor index")?;
                    let a = j["accessors"].get(id).with_context(|| format!("Draco fallback accessor {id} does not exist"))?;
                    if a.get("bufferView").is_none() && a.get("sparse").is_none() {
                        return Err(Diagnostic::error("glb.dracoFallback","KHR_draco_mesh_compression",format!("/accessors/{id}"),"Compressed attribute has no stored conventional fallback",
                            Some(json!({"accessor":id,"mesh":mi,"primitive":pi})),json!({"anyOf":[{"required":["bufferView"]},{"required":["sparse"]}]})).into());
                    }
                    glb.shape(id).with_context(|| format!("mesh {mi} primitive {pi}: optional KHR_draco_mesh_compression fallback accessor {id} is unavailable"))?;
                    Ok(())
                };
                for key in draco["attributes"].as_object().into_iter().flat_map(|a| a.keys()) {
                    fallback(&p["attributes"][key])?;
                }
                if let Some(idx) = p.get("indices") { fallback(idx)?; }
            }
        }
        glb.playback_geometry()?;
        gather(&mut glb)?;
        let nodes = glb.json["nodes"].as_array().cloned().unwrap_or_default();
        let (parents,order)=gb_gltf::hierarchy(&glb.json,None)?;
        let names = nodes.iter().map(|n| n["name"].as_str().unwrap_or("").to_string()).collect();
        Ok(GlbAsset { checked_clips:clip_checks(&glb),source_path:None,glb, parents, order, names, strict_capture: false, tex_cache: Default::default() })
    }
    /// Node-only source capture: do not gather Globberator objects, read
    /// geometry, skin, or textures. The caller must preflight the animation
    /// accessors and TRS/matrix values before invoking the existing sampler.
    /// Check the hierarchy here so its recursive world evaluator is bounded.
    pub fn from_node_glb(glb: Glb) -> Result<Self> {
        let nodes = glb.json["nodes"].as_array().ok_or_else(|| anyhow!("GLB nodes must be an array"))?;
        let (parents,order)=gb_gltf::hierarchy(&glb.json,Some(64))?;
        let names = nodes.iter().map(|n| n["name"].as_str().unwrap_or("").to_string()).collect();
        Ok(Self { checked_clips:Default::default(),source_path:None,glb, parents, order, names, strict_capture: true, tex_cache: Default::default() })
    }
    pub fn with_source(mut self,path:&std::path::Path)->Self{self.source_path=Some(path.to_owned());self}
    /// Change reporting metadata/clip selection only; accessor layouts,
    /// geometry and the node hierarchy remain the same. Invalidate clip
    /// preparation so no old verdict is used for a new view of the channels.
    pub fn replace_clip_view(&mut self,doc:serde_json::Value){
        self.glb.json=doc;
        self.checked_clips=clip_checks(&self.glb);
    }
    pub fn node_parents(&self) -> &[Option<usize>] { &self.parents }

    pub fn animation_names(&self) -> Vec<String> {
        self.glb.json["animations"].as_array().into_iter().flatten().map(|a| a["name"].as_str().unwrap_or("").to_string()).collect()
    }
    pub fn mesh_nodes(&self) -> Vec<(usize, String)> {
        self.glb.json["nodes"].as_array().into_iter().flatten().enumerate().filter(|(_, n)| n.get("mesh").is_some()).map(|(i, n)| (i, n["name"].as_str().unwrap_or("").to_string())).collect()
    }
    /// Authored loop intent, if explicitly marked in the animation metadata.
    pub fn animation_loops(&self, name: &str) -> Option<bool> {
        let a = self.glb.json["animations"].as_array()?.iter().find(|a| a["name"] == name)?;
        a["extras"]["globberator"]["loop"].as_bool()
    }
    pub fn animation_duration(&self, name: &str) -> Option<f64> {
        let a = self.glb.json["animations"].as_array()?.iter().find(|a| a["name"] == name)?;
        let mut d = 0f64;
        for s in a["samplers"].as_array()? { d = d.max(self.glb.json["accessors"][s["input"].as_u64()? as usize]["max"][0].as_f64().unwrap_or(0.0)); }
        Some(d)
    }

    /// What every channel of an animation sets at time t: node, path, value.
    fn played(&self, name: &str, t: f64) -> Result<Vec<(usize, String, Vec<f64>)>> {
        let a = self.glb.json["animations"].as_array().and_then(|x| x.iter().find(|a| a["name"] == name)).ok_or_else(|| anyhow!("no animation {name}"))?;
        if !self.strict_capture {
            if let Some(slot)=self.checked_clips.get(name){
                let verdict=slot.get_or_init(||self.glb.playback_clip(a).map_err(|e|match e.downcast_ref::<Diagnostic>(){
                    Some(d)=>ClipError::Input(d.clone()),None=>ClipError::Other(format!("{e:#}"))
                }));
                if let Err(why)=verdict {
                    let e: anyhow::Error=match why {
                        ClipError::Input(d)=>d.clone().into(),ClipError::Other(e)=>anyhow!("{e}")
                    };
                    return Err(match &self.source_path {Some(p)=>e.context(format!("{}: animation {name}",p.display())),None=>e.context(format!("animation {name}"))});
                }
            }else{self.glb.playback_clip(a)?;}
        }
        let mut out = vec![];
        for ch in a["channels"].as_array().into_iter().flatten() {
            let s = &a["samplers"][ch["sampler"].as_u64().unwrap() as usize];
            let (times, _) = self.glb.read(s["input"].as_u64().unwrap() as usize)?;
            let (vals, comps) = self.glb.read(s["output"].as_u64().unwrap() as usize)?;
            let node = ch["target"]["node"].as_u64().unwrap() as usize;
            let path = ch["target"]["path"].as_str().unwrap_or("");
            let n = times.len();
            // Morph weights come as plain numbers: one for each target, at each key.
            let comps = match path {
                "rotation" | "translation" | "scale" => comps,
                "weights" => {
                    let mesh = self.glb.json["nodes"][node]["mesh"].as_u64().map(|m| &self.glb.json["meshes"][m as usize]);
                    let targets = mesh.and_then(|m| m["primitives"][0]["targets"].as_array()).map_or(0, Vec::len);
                    let each = if s["interpolation"] == "CUBICSPLINE" { 3 } else { 1 };
                    if targets == 0 || vals.len() != n * targets * each { bail!("animation {name} sets morph targets its mesh does not have"); }
                    targets
                }
                _ => bail!("unsupported animation path"),
            };
            let tc = clamp(t, times[0], times[n - 1]);
            let mut i = 0;
            while i + 1 < n - 1 && times[i + 1] <= tc { i += 1; }
            let j = (i + 1).min(n - 1);
            let f = if times[j] > times[i] { (tc - times[i]) / (times[j] - times[i]) } else { 0.0 };
            let at = |k: usize, c: usize| vals[k * comps + c];
            let mix = |f: f64| -> Vec<f64> {
                if path == "rotation" { return quat_slerp([at(i, 0), at(i, 1), at(i, 2), at(i, 3)], [at(j, 0), at(j, 1), at(j, 2), at(j, 3)], f).to_vec(); }
                (0..comps).map(|c| at(i, c) + (at(j, c) - at(i, c)) * f).collect()
            };
            let v = match s["interpolation"].as_str() {
                // Holds each value until the next key.
                Some("STEP") => mix(if f < 1.0 { 0.0 } else { 1.0 }),
                // In-tangent, value and out-tangent per key.
                Some("CUBICSPLINE") => {
                    let at = |k: usize, part: usize, c: usize| vals[(3 * k + part) * comps + c];
                    let (dt, f2, f3) = (times[j] - times[i], f * f, f * f * f);
                    let v: Vec<f64> = (0..comps).map(|c| (2.0 * f3 - 3.0 * f2 + 1.0) * at(i, 1, c) + dt * (f3 - 2.0 * f2 + f) * at(i, 2, c)
                        + (3.0 * f2 - 2.0 * f3) * at(j, 1, c) + dt * (f3 - f2) * at(j, 0, c)).collect();
                    if path == "rotation" {
                        // Unit keys do not ensure a nonzero cubic interpolant
                        // (opposite quaternion signs with zero tangents can
                        // cancel). A capture must not invent an identity pose
                        // at that observed time; retain ordinary load behavior.
                        if self.strict_capture {
                            let norm2 = v.iter().map(|x| x*x).sum::<f64>();
                            if !norm2.is_finite() || norm2 == 0.0 {
                                return Err(Diagnostic::error("glb.cubicQuaternion",name,format!("/nodes/{node}/rotation"),"Evaluated CUBICSPLINE quaternion is zero or nonfinite",
                                    Some(json!({"node":node,"time":t,"value":v.iter().map(|&x|if x.is_finite(){json!(x)}else{json!(x.to_string())}).collect::<Vec<_>>()})),
                                    json!({"normSquared":{"exclusiveMinimum":0},"finite":true})).into());
                            }
                        }
                        quat_normalize([v[0], v[1], v[2], v[3]]).to_vec()
                    } else { v }
                }
                _ => mix(f),
            };
            out.push((node, path.to_string(), v));
        }
        Ok(out)
    }

    /// Local TRS of every node at time t of an animation (None = rest).
    fn locals(&self, anim: Option<&str>, t: f64) -> Result<Vec<(V3, Quat, V3)>> { Ok(self.pose(anim, t)?.0) }

    /// The same, with the weights the animation sets on each node's shapes.
    fn pose(&self, anim: Option<&str>, t: f64) -> Result<(Vec<(V3, Quat, V3)>, BTreeMap<usize, Vec<f64>>)> {
        let nodes = self.glb.json["nodes"].as_array().cloned().unwrap_or_default();
        let v3 = |v: &serde_json::Value, d: V3| v.as_array().map(|a| [a[0].as_f64().unwrap(), a[1].as_f64().unwrap(), a[2].as_f64().unwrap()]).unwrap_or(d);
        let mut out: Vec<(V3, Quat, V3)> = nodes.iter().map(|n| {
            let q = n["rotation"].as_array().map(|a| [a[0].as_f64().unwrap(), a[1].as_f64().unwrap(), a[2].as_f64().unwrap(), a[3].as_f64().unwrap()]).unwrap_or(QID);
            (v3(&n["translation"], [0.0; 3]), q, v3(&n["scale"], [1.0; 3]))
        }).collect();
        let mut weights = BTreeMap::new();
        for (node, path, v) in anim.map(|a| self.played(a, t)).transpose()?.into_iter().flatten() {
            match path.as_str() {
                "rotation" => out[node].1 = [v[0], v[1], v[2], v[3]],
                "translation" => out[node].0 = [v[0], v[1], v[2]],
                "scale" => out[node].2 = [v[0], v[1], v[2]],
                _ => { weights.insert(node, v); }
            }
        }
        Ok((out, weights))
    }

    fn worlds(&self, locals: &[(V3, Quat, V3)]) -> Vec<M4> {
        let mut w=vec![[0.;16];locals.len()];
        for &i in &self.order {
            let n=&self.glb.json["nodes"][i];
            let local=n["matrix"].as_array().map(|a|std::array::from_fn(|k|a[k].as_f64().unwrap())).unwrap_or_else(||m_trs(locals[i].0,locals[i].1,locals[i].2));
            w[i]=self.parents[i].map_or(local,|parent|m_mul(&w[parent],&local));
        }
        w
    }

    /// Does a rendered mesh's carrier actually translate at the requested
    /// poses? Native files name their root; for foreign skins the carrier is
    /// the root of the joint tree (or an ancestor), not a swinging limb.
    /// Use the same selected scene and animation evaluator as rendering.
    pub fn root_travels(&self, anim: &str, times: &[f64]) -> Result<bool> {
        let j = &self.glb.json;
        let mut carriers = std::collections::BTreeSet::new();
        if self.native_render() {
            carriers.extend(self.names.iter().enumerate().filter_map(|(i,n)| (n == "root").then_some(i)));
        } else {
            let (meshes, _) = self.foreign_render_nodes()?;
            let mut add_chain = |mut node: usize| {
                loop {
                    carriers.insert(node);
                    let Some(parent) = self.parents.get(node).copied().flatten() else { break };
                    node = parent;
                }
            };
            for node in meshes {
                add_chain(node);
                let Some(skin) = j["nodes"][node]["skin"].as_u64() else { continue };
                let joints: std::collections::BTreeSet<usize> = j["skins"][skin as usize]["joints"]
                    .as_array().into_iter().flatten().filter_map(|v| v.as_u64().map(|i| i as usize)).collect();
                for &joint in &joints {
                    let mut parent = self.parents.get(joint).copied().flatten();
                    let mut below_joint = false;
                    while let Some(p) = parent {
                        if joints.contains(&p) { below_joint = true; break; }
                        parent = self.parents.get(p).copied().flatten();
                    }
                    if !below_joint { add_chain(joint); }
                }
            }
        }
        let a = j["animations"].as_array().into_iter().flatten().find(|a| a["name"] == anim)
            .with_context(|| format!("no animation {anim}"))?;
        // Without a translation channel on a carrier there is no translated
        // root path to frame. Do not decode extra mesh data for in-place clips.
        carriers.retain(|i| a["channels"].as_array().into_iter().flatten().any(|c|
            c["target"]["path"] == "translation" && c["target"]["node"].as_u64() == Some(*i as u64)));
        if carriers.is_empty() { return Ok(false); }
        let rest = self.worlds(&self.locals(None, 0.)?);
        for &t in times {
            let world = self.worlds(&self.locals(Some(anim), t)?);
            if carriers.iter().any(|&i| (12..15).any(|k| (world[i][k] - rest[i][k]).abs() > 1e-7)) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// World positions of every named node at time t.
    pub fn joint_positions(&self, anim: Option<&str>, t: f64) -> Result<Vec<(String, V3)>> {
        let w = self.worlds(&self.locals(anim, t)?);
        Ok(self.names.iter().zip(&w).map(|(n, m)| (n.clone(), [m[12], m[13], m[14]])).collect())
    }

    pub fn joint_transforms(&self, anim: Option<&str>, t: f64) -> Result<Vec<JointTransform>> {
        let worlds = self.worlds(&self.locals(anim, t)?);
        Ok(self.names.iter().zip(&worlds).map(|(name, m)| JointTransform {
            name: name.clone(),
            position: [m[12], m[13], m[14]],
            basis: [[m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]],
        }).collect())
    }

    /// The weights of a node's shapes where no animation sets them.
    fn standing(&self, node: usize) -> Vec<f64> {
        let nd = &self.glb.json["nodes"][node];
        let mesh = &self.glb.json["meshes"][nd["mesh"].as_u64().unwrap_or(u64::MAX) as usize];
        let set = nd["weights"].as_array().or(mesh["weights"].as_array());
        let count = mesh["primitives"][0]["targets"].as_array().map_or(0, Vec::len);
        (0..count).map(|i| set.and_then(|w| w.get(i)).and_then(|w| w.as_f64()).unwrap_or(0.0)).collect()
    }

    /// How far a clip's shapes leave the skin at time `b` from where they have
    /// it at `a`, with the bones as they are at `a`: the furthest any point is
    /// moved, on which mesh, and the shape whose weight differs most.
    pub fn shape_gap(&self, anim: &str, a: f64, b: f64) -> Result<Option<(f64, String, String)>> {
        let (from, to) = (self.pose(Some(anim), a)?.1, self.pose(Some(anim), b)?.1);
        let mut worst: Option<(f64, String, String)> = None;
        for (lod, (node, name)) in self.mesh_nodes().into_iter().enumerate() {
            let (Some(p), Some(q)) = (from.get(&node), to.get(&node)) else { continue };
            let Some((i, _)) = p.iter().zip(q).map(|(p, q)| (p - q).abs()).enumerate().max_by(|x, y| x.1.total_cmp(&y.1)).filter(|x| x.1 > 0.0) else { continue };
            let (p, q) = (self.scene_shaped(lod, Some(anim), a, a, false, false, false)?, self.scene_shaped(lod, Some(anim), a, b, false, false, false)?);
            let moved = p.meshes.iter().zip(&q.meshes).flat_map(|(p, q)| p.positions.chunks_exact(3).zip(q.positions.chunks_exact(3)))
                .map(|(p, q)| len([0, 1, 2].map(|k| (p[k] - q[k]) as f64))).fold(0.0, f64::max);
            if worst.as_ref().is_none_or(|w| moved > w.0) {
                let mesh = &self.glb.json["meshes"][self.glb.json["nodes"][node]["mesh"].as_u64().unwrap() as usize];
                worst = Some((moved, name, mesh["extras"]["targetNames"][i].as_str().map_or_else(|| format!("target_{i}"), String::from)));
            }
        }
        Ok(worst)
    }

    /// Each shape of a detail level at time t of a clip: its name, how far on it
    /// is, and how it moves three of the vertices, counted as `scene` has them.
    pub fn shapes_at(&self, lod: usize, anim: &str, t: f64, vertices: [usize; 3]) -> Result<Vec<(String, f64, [V3; 3])>> {
        let (node, _) = *self.mesh_nodes().get(lod).ok_or_else(|| anyhow!("no LOD {lod}"))?;
        let mesh = &self.glb.json["meshes"][self.glb.json["nodes"][node]["mesh"].as_u64().unwrap() as usize];
        let on = self.pose(Some(anim), t)?.1.remove(&node).unwrap_or_else(|| self.standing(node));
        let mut out: Vec<(String, f64, [V3; 3])> = on.into_iter().enumerate().map(|(i, w)| (mesh["extras"]["targetNames"][i].as_str().map_or_else(|| format!("target_{i}"), String::from), w, [[0.0; 3]; 3])).collect();
        let mut base = 0;
        for prim in mesh["primitives"].as_array().into_iter().flatten() {
            let n = self.glb.json["accessors"][prim["attributes"]["POSITION"].as_u64().unwrap() as usize]["count"].as_u64().unwrap() as usize;
            if vertices.iter().any(|v| (base..base + n).contains(v)) {
                for (target, o) in prim["targets"].as_array().into_iter().flatten().zip(&mut out).filter(|(_, o)| o.1 != 0.0) {
                    let Some(a) = target["POSITION"].as_u64() else { continue };
                    let d = self.glb.read(a as usize)?.0;
                    for (v, m) in vertices.iter().zip(&mut o.2) { if let Some(v) = v.checked_sub(base).filter(|v| *v < n) { *m = [d[3 * v], d[3 * v + 1], d[3 * v + 2]]; } }
                }
            }
            base += n;
        }
        Ok(out)
    }

    /// Skinned scene of one mesh node (by LOD index among mesh nodes) at time t.
    pub fn scene(&self, lod: usize, anim: Option<&str>, t: f64, textures: bool) -> Result<Scene> { self.scene_shaped(lod, anim, t, t, textures, false, textures && self.native_render()) }

    /// The very same posed positions, normals and indices without unused
    /// appearance accessors. For geometric measurements, not rendering.
    pub fn geometry_scene(&self,lod:usize,anim:Option<&str>,t:f64)->Result<Scene>{
        self.scene_shaped(lod,anim,t,t,false,true,false)
    }

    /// The bones at time `t` with the shapes they have at `shaped`.
    fn scene_shaped(&self, lod: usize, anim: Option<&str>, t: f64, shaped: f64, textures: bool, geometry_only:bool, native_paint:bool) -> Result<Scene> {
        self.scene_shaped_capture(lod,anim,t,shaped,textures,geometry_only,native_paint,None)
    }
    fn scene_shaped_capture(&self,lod:usize,anim:Option<&str>,t:f64,shaped:f64,textures:bool,geometry_only:bool,native_paint:bool,capture:Option<&mut Vec<JointTransform>>)->Result<Scene>{
        let (locals, mut set) = self.pose(anim, t)?;
        if shaped != t { set = self.pose(anim, shaped)?.1; }
        let worlds = self.worlds(&locals);
        let mesh_nodes = self.mesh_nodes();
        let (node, _) = *mesh_nodes.get(lod).ok_or_else(|| anyhow!("GLB has {} mesh nodes; no LOD {lod}", mesh_nodes.len()))?;
        let morph = set.remove(&node).unwrap_or_else(|| self.standing(node));
        let meshes = self.node_meshes(node, &worlds, &morph, textures, geometry_only, false, native_paint, &mut SceneBudget::new())?;
        if let Some(out)=capture {
            out.extend(self.names.iter().zip(&worlds).map(|(name,m)|JointTransform{name:name.clone(),
                position:[m[12],m[13],m[14]],basis:[[m[0],m[1],m[2]],[m[4],m[5],m[6]],[m[8],m[9],m[10]]]}));
        }
        let jp = self.names.iter().zip(&worlds).map(|(n, m)| (n.clone(), [m[12], m[13], m[14]])).collect();
        Ok(Scene { meshes, joints: jp })
    }

    /// Rendering only: native files retain their existing LOD selection and
    /// paint. Other files are a scene, not a list of alternate detail levels.
    /// Geometry audits keep the old explicit mesh-node API.
    pub fn render_scene(&self, lod: usize, anim: Option<&str>, t: f64, textures: bool) -> Result<Scene> {
        self.render_scene_capture(lod,anim,t,textures,None)
    }

    /// Transforms for the selected rendered scene, captured from its actual
    /// sampled world matrices rather than decoding/evaluating a second pose.
    pub fn render_scene_with_joint_transforms(&self,lod:usize,anim:Option<&str>,t:f64,textures:bool)->Result<(Scene,Vec<JointTransform>)>{
        let mut frames=vec![];
        let scene=self.render_scene_capture(lod,anim,t,textures,Some(&mut frames))?;
        Ok((scene,frames))
    }

    fn render_scene_capture(&self,lod:usize,anim:Option<&str>,t:f64,textures:bool,capture:Option<&mut Vec<JointTransform>>)->Result<Scene>{
        if self.native_render() { return self.scene_shaped_capture(lod, anim, t, t, textures, false, true,capture); }
        anyhow::ensure!(lod == 0, "external GLB review draws the selected scene, not separate LODs; use --lod 0");
        let (nodes, selected) = self.foreign_render_nodes()?;
        let (locals, mut set) = self.pose(anim, t)?;
        let worlds = self.worlds(&locals);
        let mut meshes = vec![];
        let mut budget=SceneBudget::new();
        for node in nodes {
            let morph = set.remove(&node).unwrap_or_else(|| self.standing(node));
            meshes.extend(self.node_meshes(node, &worlds, &morph, textures, false, true, false,&mut budget)?);
        }
        if let Some(out)=capture {
            out.extend(self.names.iter().zip(&worlds).zip(&selected).filter_map(|((name,m),on)|(*on).then(||JointTransform{name:name.clone(),
                position:[m[12],m[13],m[14]],basis:[[m[0],m[1],m[2]],[m[4],m[5],m[6]],[m[8],m[9],m[10]]]})));
        }
        let joints = self.names.iter().zip(&worlds).zip(selected).filter_map(|((n,m),on)| on.then(|| (n.clone(), [m[12],m[13],m[14]]))).collect();
        Ok(Scene { meshes, joints })
    }

    /// Identity of each primitive in exactly the order `render_scene` produces.
    /// Native detail levels are gathered first; foreign files use only the
    /// selected scene. Multiple primitives may share a node; unnamed or
    /// duplicate node names are identified by their unambiguous node index.
    pub fn review_mesh_parts(&self, lod: usize) -> Result<Vec<(usize, usize, String)>> {
        let nodes = if self.native_render() {
            vec![self.mesh_nodes().get(lod).map(|n| n.0).with_context(|| format!("no LOD {lod}"))?]
        } else {
            anyhow::ensure!(lod == 0, "external GLB review draws the selected scene, not separate LODs; use --lod 0");
            self.foreign_render_nodes()?.0
        };
        let j = &self.glb.json;
        let mut names = BTreeMap::new();
        for &node in &nodes {
            if let Some(name) = j["nodes"][node]["name"].as_str().filter(|n| !n.is_empty()) {
                *names.entry(name).or_insert(0usize) += 1;
            }
        }
        let mut parts = Vec::new();
        for node in nodes {
            let label = j["nodes"][node]["name"].as_str().filter(|n| !n.is_empty() && !n.starts_with("node:") && names.get(n) == Some(&1usize))
                .map(str::to_owned).unwrap_or_else(|| format!("node:{node}"));
            // The node evaluator has exactly one RenderMesh per primitive,
            // even when it splits corners for missing flat normals.
            let mesh = j["nodes"][node]["mesh"].as_u64().context("review mesh index")? as usize;
            let prims = j["meshes"][mesh]["primitives"].as_array().context("review mesh primitives")?;
            parts.extend((0..prims.len()).map(|primitive| (node, primitive, label.clone())));
        }
        Ok(parts)
    }

    /// Native exports select one detail level; an external file selects a scene.
    pub fn native_render(&self) -> bool {
        let j = &self.glb.json;
        j["asset"]["generator"] == "globberator" ||
            j["scenes"].as_array().into_iter().flatten().any(|s| s["extras"]["globberator"].is_object()) ||
            j["nodes"].as_array().into_iter().flatten().any(|n| n["extras"]["globberator"]["lod"].is_u64())
    }

    fn foreign_render_nodes(&self) -> Result<(Vec<usize>, Vec<bool>)> {
        let j = &self.glb.json;
        if let Some(a) = j["extensionsRequired"].as_array() {
            let unsupported: Vec<_> = a.iter().filter(|v| **v != "KHR_materials_pbrSpecularGlossiness").cloned().collect();
            if !unsupported.is_empty() { bail!("external GLB review does not support required extensions: {}", serde_json::Value::Array(unsupported)); }
        }
        let all = j["nodes"].as_array().context("GLB nodes must be an array")?;
        let mut selected = vec![false; all.len()];
        if let Some(scenes) = j["scenes"].as_array().filter(|s| !s.is_empty()) {
            let si = match j.get("scene") { Some(s) => s.as_u64().context("invalid default scene index")? as usize, None => 0 };
            let scene = scenes.get(si).with_context(|| format!("no GLB scene {si}"))?;
            let mut todo = vec![];
            for n in scene["nodes"].as_array().into_iter().flatten() {
                todo.push(n.as_u64().context("invalid scene node index")? as usize);
            }
            while let Some(i) = todo.pop() {
                let node = all.get(i).with_context(|| format!("scene node {i} outside nodes"))?;
                if std::mem::replace(&mut selected[i], true) { continue; }
                for c in node["children"].as_array().into_iter().flatten() {
                    todo.push(c.as_u64().context("invalid child node index")? as usize);
                }
            }
        } else {
            // glTF may omit scenes; in that case review all mesh nodes.
            selected.fill(true);
        }
        let nodes: Vec<_> = self.mesh_nodes().into_iter().filter_map(|(i,_)| selected[i].then_some(i)).collect();
        anyhow::ensure!(!nodes.is_empty(), "selected GLB scene has no mesh nodes");
        Ok((nodes, selected))
    }

    /// Only limitations evidenced by the selected foreign scene. The findings describe only limitations present in that scene.
    pub fn render_limitations(&self) -> Option<Vec<String>> { self.render_limitations_for(&[]) }
    pub fn render_limitations_for(&self, clips:&[&str]) -> Option<Vec<String>> {
        use std::collections::BTreeSet;
        use serde_json::Value;
        if self.native_render() { return None; }
        let (nodes, selected) = self.foreign_render_nodes().ok()?;
        let j=&self.glb.json;
        let mut notes=BTreeSet::<&str>::new();
        let mut extensions=BTreeSet::<String>::new();
        let mut relevant: BTreeSet<usize> = selected.iter().enumerate().filter_map(|(i,on)|on.then_some(i)).collect();
        fn ext(v:&Value, out:&mut BTreeSet<String>) {
            if let Some(e)=v["extensions"].as_object() {
                out.extend(e.keys().filter(|k|k.as_str()!="KHR_materials_pbrSpecularGlossiness").cloned());
            }
        }
        fn unequal(s:[f64;3])->bool {
            let max=s.iter().copied().fold(0.,f64::max);
            let min=s.iter().copied().fold(f64::INFINITY,f64::min);
            max-min > 1e-6*max.max(1.)
        }
        // Some root extensions describe the selected character globally;
        // a root library of lights or material variants alone is not usage.
        if let Some(e)=j["extensions"].as_object() {
            extensions.extend(e.keys().filter(|k|!matches!(k.as_str(),"KHR_lights_punctual"|"KHR_materials_variants"|"KHR_materials_pbrSpecularGlossiness")).cloned());
        }
        if let Some(si)=j["scene"].as_u64().or_else(|| j["scenes"].as_array().filter(|a|!a.is_empty()).map(|_|0)) {
            ext(&j["scenes"][si as usize],&mut extensions);
        }
        for id in nodes {
            let n=&j["nodes"][id];
            ext(n,&mut extensions);
            if let Some(skin)=n["skin"].as_u64().and_then(|i|j["skins"].get(i as usize)) {
                ext(skin,&mut extensions);
                for id in skin["joints"].as_array().into_iter().flatten().filter_map(Value::as_u64) {
                    let mut k=Some(id as usize);
                    while let Some(i)=k { relevant.insert(i); k=self.parents.get(i).copied().flatten(); }
                }
            }
            let mesh=&j["meshes"][n["mesh"].as_u64().unwrap() as usize];
            ext(mesh,&mut extensions);
            for p in mesh["primitives"].as_array().into_iter().flatten() {
                ext(p,&mut extensions);
                if p["attributes"].get("JOINTS_1").is_some() || p["attributes"].get("WEIGHTS_1").is_some() {
                    notes.insert("Only the first four skin weights per vertex are used");
                }
                // Only extensions on accessors actually referenced by this
                // selected mesh (including optional compressed fallback).
                for a in p["attributes"].as_object().into_iter().flat_map(|o|o.values())
                    .chain(p.get("indices")).chain(p["targets"].as_array().into_iter().flatten().flat_map(|t|t.as_object().into_iter().flat_map(|o|o.values()))) {
                    if let Some(a)=a.as_u64().and_then(|i|j["accessors"].get(i as usize)) {
                        ext(a,&mut extensions);
                        if let Some(v)=a["bufferView"].as_u64().and_then(|i|j["bufferViews"].get(i as usize)) {ext(v,&mut extensions);}
                    }
                }
                let Some(m)=p["material"].as_u64().and_then(|i|j["materials"].get(i as usize)) else {continue};
                ext(m,&mut extensions);
                let (diffuse,factor)=Self::diffuse(m,true);
                if factor=="diffuseFactor" {
                    notes.insert("Legacy specular/glossiness: diffuse factor and texture only; gloss/specular response not interpreted");
                }
                if m["alphaMode"]=="BLEND" {notes.insert("BLEND material transparency is rendered with ordered sample coverage (approximation, not sorted compositing)");}
                if m.get("emissiveTexture").is_some() || m["emissiveFactor"].as_array().is_some_and(|a|a.iter().any(|v|v.as_f64().is_some_and(|x|x!=0.))) {
                    notes.insert("Emissive appearance is rendered on the surface only; no bloom or cast light");
                }
                let base_key=if factor=="diffuseFactor" {"diffuseTexture"}else{"baseColorTexture"};
                let base=&diffuse[base_key];
                let uv=p["attributes"].get("TEXCOORD_0").is_some();
                let base_supported=uv && self.render_image_bytes(base,true).ok().flatten().is_some();
                if !base_supported && (m.get("normalTexture").is_some() || m.get("occlusionTexture").is_some()) {
                    notes.insert("Normal/occlusion maps require a supported base texture");
                }
                if m["normalTexture"]["scale"].as_f64().is_some_and(|v|v!=1.) || m["occlusionTexture"]["strength"].as_f64().is_some_and(|v|v!=1.) {
                    notes.insert("Per-map normal scale/occlusion strength is not interpreted");
                }
                if m.get("normalTexture").is_some() && base_supported && (p["attributes"].get("TANGENT").is_none() || p["attributes"].get("NORMAL").is_none()) {
                    notes.insert("Normal map omitted: authored normals and tangents are required");
                }
                for info in [base,&m["normalTexture"],&m["occlusionTexture"],&m["emissiveTexture"],&diffuse["metallicRoughnessTexture"]] {
                    if info.is_null() {continue}
                    ext(info,&mut extensions);
                    if info["texCoord"].as_u64().unwrap_or(0)!=0 || !uv {
                        notes.insert("A texture is omitted: preview requires TEXCOORD_0");
                    }
                    if info["extensions"].get("KHR_texture_transform").is_some() {
                        notes.insert("A texture with KHR_texture_transform is omitted");
                        extensions.remove("KHR_texture_transform");
                    }
                    if let Some(tex)=info["index"].as_u64().and_then(|i|j["textures"].get(i as usize)) {
                        ext(tex,&mut extensions);
                        if let Some(image)=tex["source"].as_u64().and_then(|i|j["images"].get(i as usize)) {
                            ext(image,&mut extensions);
                            if image.get("bufferView").is_none() { notes.insert("External image omitted; preview does not fetch resources"); }
                        } else { notes.insert("Extension-only texture source omitted"); }
                        if let Some(s)=tex["sampler"].as_u64().and_then(|i|j["samplers"].get(i as usize)) {
                            ext(s,&mut extensions);
                        }
                    }
                }
            }
        }
        for i in &relevant {
            let n=&j["nodes"][*i];
            ext(n,&mut extensions);
            let nonuniform = n["scale"].as_array().is_some_and(|a|a.len()==3 && unequal([0,1,2].map(|k|a[k].as_f64().unwrap_or(1.).abs()))) ||
                n["matrix"].as_array().is_some_and(|a|a.len()==16 && unequal([0,1,2].map(|k| (0..3).map(|r|a[k*4+r].as_f64().unwrap_or(0.).powi(2)).sum::<f64>().sqrt())));
            if nonuniform {notes.insert("Normals are approximate under nonuniform scaling");}
        }
        // Check only scale tracks in clips actually drawn. Uniform TRS
        // animation is not itself a limitation and must not create a note.
        for a in j["animations"].as_array().into_iter().flatten().filter(|a|a["name"].as_str().is_some_and(|n|clips.contains(&n))) {
            for c in a["channels"].as_array().into_iter().flatten().filter(|c|c["target"]["path"]=="scale" && c["target"]["node"].as_u64().is_some_and(|i|relevant.contains(&(i as usize)))) {
                if let Some(k)=c["sampler"].as_u64().and_then(|i|a["samplers"].get(i as usize)).and_then(|s|s["output"].as_u64()) {
                    if let Ok((v,3))=self.glb.read(k as usize) {
                        if v.chunks_exact(3).any(|v| unequal([v[0].abs(),v[1].abs(),v[2].abs()])) {
                            notes.insert("Normals are approximate under nonuniform scaling");
                        }
                    }
                }
            }
        }
        let mut result:Vec<String>=notes.into_iter().map(str::to_owned).collect();
        if !extensions.is_empty() {result.push(format!("Extensions not interpreted: {}",extensions.into_iter().collect::<Vec<_>>().join(", ")));}
        (!result.is_empty()).then_some(result)
    }

    fn node_meshes(&self, node: usize, worlds: &[M4], morph: &[f64], textures: bool, geometry_only: bool, foreign: bool, native_paint: bool, budget: &mut SceneBudget) -> Result<Vec<RenderMesh>> {
        let j = &self.glb.json;
        let nd = &j["nodes"][node];
        let mesh = &j["meshes"][nd["mesh"].as_u64().unwrap() as usize];
        let skin = nd["skin"].as_u64().map(|s| &j["skins"][s as usize]);
        let skin_count=skin.map_or(1,|s|s["joints"].as_array().map_or(0,Vec::len));
        let skin_bytes=numeric_bytes(skin_count,128)?;
        let mut skin_peak=skin_bytes;
        if skin.is_some(){add_bytes(&mut skin_peak,skin_bytes)?;add_bytes(&mut skin_peak,numeric_bytes(skin_count,std::mem::size_of::<usize>())?)?;}
        budget.check(skin_peak,&format!("node {node} skin"))?;
        let skin_mats: Vec<M4> = match skin {
            Some(s) => {
                let joints: Vec<usize> = s["joints"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as usize).collect();
                let ibm = match s["inverseBindMatrices"].as_u64() { Some(a) => self.glb.read(a as usize)?.0, None => [1.0, 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.].repeat(joints.len()) };
                joints.iter().enumerate().map(|(k, &jn)| { let mut b = [0.0; 16]; b.copy_from_slice(&ibm[16 * k..16 * k + 16]); m_mul(&worlds[jn], &b) }).collect()
            }
            None => vec![worlds[node]],
        };
        let mut meshes = vec![];
        for (pi,prim) in mesh["primitives"].as_array().into_iter().flatten().enumerate() {
            let loc=format!("node {node} primitive {pi}");
            self.primitive_budget(prim,morph,geometry_only,foreign,native_paint,skin_bytes,budget,&loc)?;
            if foreign && prim.get("mode").is_some_and(|m|m!=4) {
                return Err(Diagnostic::error("glb.primitiveMode","mode",format!("/meshes/{}/primitives/{pi}/mode",nd["mesh"]),"External GLB review requires triangles",
                    prim.get("mode").cloned(),json!({"const":4})).into());
            }
            let attr = |n: &str| prim["attributes"][n].as_u64().map(|a| self.glb.read(a as usize).map(|r| r.0)).transpose();
            let pos = attr("POSITION")?.ok_or_else(|| anyhow!("primitive without POSITION"))?;
            let nrm = attr("NORMAL")?.unwrap_or_else(|| vec![0.0; pos.len()]);
            let joints = attr("JOINTS_0")?;
            let weights = attr("WEIGHTS_0")?;
            let nv = pos.len() / 3;
            // The shape the file stands in: its morph targets at their set weights.
            let (mut pos, mut nrm, mut tangents) = (pos, nrm, if geometry_only {None}else{attr("TANGENT")?});
            for (target, w) in prim["targets"].as_array().into_iter().flatten().zip(morph) {
                let w = *w;
                if w == 0.0 { continue; }
                let moved = |n: &str| target[n].as_u64().map(|a| self.glb.read(a as usize).map(|r| r.0)).transpose();
                if let Some(d) = moved("POSITION")? { for (p, d) in pos.iter_mut().zip(d) { *p += w * d; } }
                if let Some(d) = moved("NORMAL")? { for (n, d) in nrm.iter_mut().zip(d) { *n += w * d; } }
                // A tangent's fourth number is its side, which targets leave out.
                if !geometry_only {
                    if let (Some(t),Some(d))=(&mut tangents,moved("TANGENT")?) {
                        for (k,d) in d.into_iter().enumerate() {t[k/3*4+k%3]+=w*d;}
                    }
                }
            }
            let mut p_out = Vec::with_capacity(pos.len());
            let mut n_out = Vec::with_capacity(pos.len());
            let mut t_out = tangents.as_ref().map(|_| Vec::with_capacity(nv * 4));
            for v in 0..nv {
                let (p, n) = ([pos[3 * v], pos[3 * v + 1], pos[3 * v + 2]], [nrm[3 * v], nrm[3 * v + 1], nrm[3 * v + 2]]);
                let (mut pp, mut nn, mut tt) = ([0.0; 3], [0.0; 3], [0.0; 3]);
                let tv = tangents.as_ref().map(|t| [t[4 * v], t[4 * v + 1], t[4 * v + 2]]);
                match (&joints, &weights) {
                    (Some(js), Some(ws)) if nd["skin"].is_u64() => for k in 0..4 {
                        let w = ws[4 * v + k];
                        if w == 0.0 { continue; }
                        let m = &skin_mats[js[4 * v + k] as usize];
                        pp = add(pp, scale(m_point(m, p), w));
                        nn = add(nn, scale(m_dir(m, n), w));
                        if let Some(tv) = tv { tt = add(tt, scale(m_dir(m, tv), w)); }
                    },
                    _ => { pp = m_point(&skin_mats[0], p); nn = m_dir(&skin_mats[0], n); if let Some(tv) = tv { tt = m_dir(&skin_mats[0], tv); } }
                }
                let nn = norm(nn);
                p_out.extend(pp.map(|c| c as f32));
                n_out.extend(nn.map(|c| c as f32));
                if let (Some(to), Some(t)) = (&mut t_out, &tangents) { let u = norm(tt); to.extend([u[0] as f32, u[1] as f32, u[2] as f32, t[4 * v + 3] as f32]); }
            }
            let material = prim["material"].as_u64();
            let m = material.and_then(|i|self.glb.json["materials"].get(i as usize));
            let (alpha_mode,alpha_factor,emissive_factor,double_sided)=if foreign {
                if let Some(m)=m { Self::appearance(m,material.unwrap())? } else { (AlphaMode::Opaque,1.,[0.;3],false) }
            }else{(AlphaMode::Opaque,1.,[0.;3],false)};
            let pbr = if !geometry_only && (foreign || native_paint) {
                material.map(|mi|self.pbr_factors(mi,foreign)).transpose()?.flatten()
            } else { None };
            let mut vertex_alpha=None;
            let mut colors: Vec<f32> = if geometry_only {Vec::new()} else if let Some(id)=prim["attributes"]["COLOR_0"].as_u64(){
                let (values,width)=self.glb.read(id as usize)?;
                if !matches!(alpha_mode,AlphaMode::Opaque) && width==4 {
                    vertex_alpha=Some(values.chunks_exact(4).map(|v|v[3] as f32).collect::<Vec<_>>());
                }
                values.chunks_exact(width).flat_map(|rgba|rgba[..3].iter().map(|&x|x as f32)).collect()
            }else{Vec::new()};
            let uvs = if geometry_only {None}else{attr("TEXCOORD_0")?.map(|u| u.iter().map(|&x| x as f32).collect::<Vec<f32>>())};
            let idx: Vec<u32> = match prim["indices"].as_u64() { Some(a) => self.glb.read(a as usize)?.0.iter().map(|&i| i as u32).collect(), None => (0..nv as u32).collect() };
            if foreign {
                anyhow::ensure!(prim.get("material").is_none() || material.is_some(), "invalid external material index");
                let factor = self.base_factor(material, true)?.map(|v| v as f32);
                if colors.is_empty() { colors = factor.repeat(nv); }
                else { for c in colors.chunks_exact_mut(3) { for k in 0..3 { c[k] *= factor[k]; } } }
            }
            // Native unity is the ordinary exported file: no new color
            // allocation or per-texel work. An edited RGB factor still tints
            // that very same selected LOD, preserving its previous look.
            let native_factor = if native_paint {
                let f = self.base_factor(material, false)?;
                (f != [1.;3]).then(|| f.map(|v| v as f32))
            } else { None };
            let tex = if textures { self.textures(material, foreign, native_factor)? } else { None };
            if let Some(factor) = native_factor.filter(|_| tex.is_none() || uvs.is_none()) {
                if colors.is_empty() { colors = factor.map(|v| v*0.26).repeat(nv); }
                else { for c in colors.chunks_exact_mut(3) { for k in 0..3 { c[k] *= factor[k]; } } }
            }
            if foreign && prim["attributes"].get("NORMAL").is_none() {
                // glTF's flat triangle normals need split vertices; compute
                // after morphing and skinning so adjacent faces stay flat in
                // the actual pose. Preserve the per-corner UVs and colors.
                anyhow::ensure!(idx.len()%3 == 0, "triangle indices must occur in triples");
                let count=u32::try_from(idx.len()).context("flat-normal mesh has too many triangle corners")?;
                let pick = |a: &[f32], w: usize| idx.iter().flat_map(|&i| a[w*i as usize..][..w].iter().copied()).collect::<Vec<f32>>();
                let p=pick(&p_out,3);
                let normals=p.chunks_exact(9).flat_map(|t| {
                    let at=|i:usize| [t[3*i] as f64,t[3*i+1] as f64,t[3*i+2] as f64];
                    let n=norm(cross(sub(at(1),at(0)),sub(at(2),at(0)))).map(|c|c as f32);
                    [n,n,n].into_iter().flatten()
                }).collect();
                let rendered=RenderMesh { positions:p, normals, colors:pick(&colors,3), indices:(0..count).collect(), uvs:uvs.map(|u|pick(&u,2)), tangents:None, textures:tex, heat:None, alpha_mode, alpha_factor, vertex_alpha:vertex_alpha.map(|a|pick(&a,1)), emissive_factor, pbr, vertex_roughness:None, double_sided };
                budget.retain(mesh_bytes(&rendered)?,&loc)?;
                meshes.push(rendered);
                continue;
            }
            let rendered=RenderMesh { positions: p_out, normals: n_out, colors, indices: idx, uvs, tangents: t_out, textures: tex, heat: None, alpha_mode, alpha_factor, vertex_alpha, emissive_factor, pbr, vertex_roughness:None, double_sided };
            budget.retain(mesh_bytes(&rendered)?,&loc)?;
            meshes.push(rendered);
        }
        Ok(meshes)
    }

    fn primitive_budget(&self,prim:&serde_json::Value,morph:&[f64],geometry_only:bool,foreign:bool,
        native_paint:bool,skin_bytes:usize,budget:&SceneBudget,loc:&str)->Result<()>{
        let attrs=&prim["attributes"];
        let bytes=|v:&serde_json::Value|->Result<usize>{
            v.as_u64().map_or(Ok(0),|a|self.glb.decoded_bytes(a as usize))
        };
        let pos=attrs["POSITION"].as_u64().context("primitive without POSITION")?;
        let (nv,_)=self.glb.shape(pos as usize)?;
        let mut base=skin_bytes;
        for name in ["POSITION","NORMAL","JOINTS_0","WEIGHTS_0"] {
            let n=if name=="NORMAL"&&attrs.get(name).is_none(){numeric_bytes(nv,24)?}else{bytes(&attrs[name])?};
            add_bytes(&mut base,n)?;
        }
        if !geometry_only {add_bytes(&mut base,bytes(&attrs["TANGENT"])?)?;}
        // A morph delta is consumed and dropped before the next delta.
        let mut delta=0;
        for (target,w) in prim["targets"].as_array().into_iter().flatten().zip(morph) {
            if *w==0. {continue;}
            for name in ["POSITION","NORMAL","TANGENT"] {
                if geometry_only&&name=="TANGENT" {continue;}
                delta=delta.max(bytes(&target[name])?);
            }
        }
        let mut morph_peak=base;add_bytes(&mut morph_peak,delta)?;
        budget.check(morph_peak,loc)?;
        let ni=if let Some(i)=prim["indices"].as_u64(){self.glb.shape(i as usize)?.0}else{nv};
        let colors=!geometry_only&&(attrs.get("COLOR_0").is_some()||foreign||native_paint);
        let uvs=!geometry_only&&attrs.get("TEXCOORD_0").is_some();
        let tangents=!geometry_only&&attrs.get("TANGENT").is_some();
        let alpha=!geometry_only&&foreign&&prim["material"].as_u64().and_then(|i|self.glb.json["materials"].get(i as usize)).is_some_and(|m|matches!(m["alphaMode"].as_str(),Some("MASK"|"BLEND")))&&attrs.get("COLOR_0").is_some();
        let vertex_width=24+if colors{12}else{0}+if uvs{8}else{0}+if tangents{16}else{0}+if alpha{4}else{0};
        // Skinning output and decoded base coexist. Appearance and index
        // reads are sequential; only the largest transient needs a charge.
        let mut output=numeric_bytes(nv,vertex_width)?;
        add_bytes(&mut output,numeric_bytes(ni,4)?)?;
        let mut peak=base;add_bytes(&mut peak,output)?;
        let transient=bytes(&prim["indices"])?.max(if geometry_only{0}else{bytes(&attrs["COLOR_0"])?.max(bytes(&attrs["TEXCOORD_0"])? )});
        add_bytes(&mut peak,transient)?;
        budget.check(peak,loc)?;
        if foreign&&attrs.get("NORMAL").is_none(){
            // Flat shading emits one vertex per triangle corner and copies
            // the already-produced shared-vertex data before dropping it.
            let mut flat=base;add_bytes(&mut flat,output)?;
            add_bytes(&mut flat,numeric_bytes(ni,28+if colors{12}else{0}+if uvs{8}else{0}+if alpha{4}else{0})?)?;
            budget.check(flat,loc)?;
        }
        Ok(())
    }

    fn pbr_factors(&self, mi:u64, foreign:bool)->Result<Option<[f32;2]>> {
        let m=self.glb.json["materials"].get(mi as usize).with_context(||format!("material {mi} does not exist"))?;
        let (pbr,name)=Self::diffuse(m,foreign);
        if name=="diffuseFactor" {return Ok(None);}
        let read=|key:&str|->Result<f32>{
            let Some(v)=pbr.get(key) else{return Ok(1.);};
            v.as_f64().filter(|v|(0.0..=1.0).contains(v)).map(|v|v as f32)
                .ok_or_else(||Diagnostic::error("glb.materialFactor","material",format!("/materials/{mi}/pbrMetallicRoughness/{key}"),"Material factor outside supported range",Some(v.clone()),json!({"type":"number","minimum":0,"maximum":1})).into())
        };
        let factors=[read("roughnessFactor")?,read("metallicFactor")?];
        // Keep an ordinary native clay export identical. Material edits and
        // baked textures take the appearance path.
        if !foreign && factors==[0.85,0.] && pbr.get("metallicRoughnessTexture").is_none() && self.base_factor(Some(mi),false)?==[1.;3] {return Ok(None);}
        Ok(Some(factors))
    }

    fn appearance(m:&serde_json::Value,mi:u64)->Result<(AlphaMode,f32,[f32;3],bool)> {
        let unit=|v:&serde_json::Value,path:&str|->Result<f32>{v.as_f64().filter(|v|(0.0..=1.0).contains(v)).map(|v|v as f32)
            .ok_or_else(||Diagnostic::error("glb.materialFactor","material",path,"Material factor outside supported range",Some(v.clone()),json!({"type":"number","minimum":0,"maximum":1})).into())};
        let alpha_mode=match m["alphaMode"].as_str() {
            Some("MASK")=>AlphaMode::Mask(if let Some(v)=m.get("alphaCutoff"){v.as_f64().filter(|v|v.is_finite()&&*v>=0.).context("alphaCutoff must be nonnegative")?.min(f32::MAX as f64) as f32}else{0.5}),
            Some("BLEND")=>AlphaMode::Blend,
            Some("OPAQUE")|None=>AlphaMode::Opaque,
            Some(mode)=>bail!("unsupported material alphaMode {mode}"),
        };
        let (base,key)=Self::diffuse(m,true);
        let prefix=if key=="diffuseFactor" {"extensions/KHR_materials_pbrSpecularGlossiness"}else{"pbrMetallicRoughness"};
        let alpha_factor=if let Some(v)=base.get(key) {unit(&v[3],&format!("/materials/{mi}/{prefix}/{key}/3"))?}else{1.};
        let mut emission=[0.;3];
        if let Some(v)=m.get("emissiveFactor") {
            let a=v.as_array().filter(|a|a.len()==3).context("emissiveFactor must have three components")?;
            for (i,v) in a.iter().enumerate(){emission[i]=unit(v,&format!("/materials/{mi}/emissiveFactor/{i}"))?;}
        }
        Ok((alpha_mode,alpha_factor,emission,m["doubleSided"]==true))
    }

    fn base_factor(&self, material: Option<u64>, foreign: bool) -> Result<[f64;3]> {
        let Some(mi) = material else { return Ok([1.;3]); };
        let m = self.glb.json["materials"].get(mi as usize).with_context(|| format!("material {mi} does not exist"))?;
        let (mat,name) = Self::diffuse(m,foreign);
        let Some(f) = mat.get(name) else { return Ok([1.;3]); };
        let prefix=if name=="diffuseFactor" {"extensions/KHR_materials_pbrSpecularGlossiness"}else{"pbrMetallicRoughness"};
        let path=format!("/materials/{mi}/{prefix}/{name}");
        let a = f.as_array().filter(|a| a.len() == 4).ok_or_else(||Diagnostic::error("glb.materialFactorShape","material",&path,"Material factor must contain four components",Some(f.clone()),json!({"type":"array","minItems":4,"maxItems":4})))?;
        let mut rgb = [1.;3];
        for (k,v) in a.iter().enumerate() {
            let x = v.as_f64().filter(|x| (0.0..=1.0).contains(x)).ok_or_else(||Diagnostic::error("glb.materialFactor","material",format!("{path}/{k}"),"Material factor outside supported range",Some(v.clone()),json!({"type":"number","minimum":0,"maximum":1})))?;
            if k < 3 { rgb[k] = x; }
        }
        Ok(rgb)
    }

    // Legacy materials specify diffuse color instead of base color.
    // For preview only, use their diffuse input rather than a core fallback.
    fn diffuse(m: &serde_json::Value, foreign: bool) -> (&serde_json::Value, &'static str) {
        if foreign {
            if let Some(legacy) = m["extensions"].get("KHR_materials_pbrSpecularGlossiness") {
                return (legacy,"diffuseFactor");
            }
        }
        (&m["pbrMetallicRoughness"],"baseColorFactor")
    }

    fn image_bytes(&self, tex: &serde_json::Value) -> Result<Option<(usize,&[u8])>> {
        if tex.is_null(){return Ok(None);}
        let j=&self.glb.json;
        let ti=tex["index"].as_u64().context("material texture index is missing")? as usize;
        let texture=j["textures"].get(ti).with_context(||format!("texture {ti} does not exist"))?;
        // Leave external images and extension-only texture sources out,
        // just as the previous native renderer did. Never follow a URI.
        let Some(source)=texture.get("source") else {return Ok(None)};
        let src=source.as_u64().context("texture source must be an image index")? as usize;
        let img=j["images"].get(src).with_context(||format!("image {src} does not exist"))?;
        let Some(view)=img.get("bufferView") else {return Ok(None)};
        let bv=view.as_u64().with_context(||format!("image {src}: invalid buffer view index"))?;
        Ok(Some((src,self.glb.view_bytes(bv as usize)?)))
    }

    // Foreign images outside this supported subset are not substituted with
    // the wrong UVs or interpreted as PNG. The result names these limitations.
    fn render_image_bytes(&self, tex: &serde_json::Value, foreign: bool) -> Result<Option<(usize,&[u8])>> {
        if !foreign || tex.is_null() { return self.image_bytes(tex); }
        if tex["texCoord"].as_u64().unwrap_or(0) != 0 || tex["extensions"]["KHR_texture_transform"].is_object() { return Ok(None); }
        let Some((id,bytes)) = self.image_bytes(tex)? else { return Ok(None); };
        if let Some(mime) = self.glb.json["images"][id].get("mimeType") {
            let mime = mime.as_str().ok_or_else(|| Diagnostic::error("image.mimeType","mimeType",format!("/images/{id}/mimeType"),"Declared MIME must be a string",Some(mime.clone()),json!({"type":"string"})))?;
            if !matches!(mime,"image/png"|"image/jpeg") {
                return Err(Diagnostic::error("image.unsupportedMime","mimeType",format!("/images/{id}/mimeType"),"Unsupported embedded image MIME",Some(json!(mime)),json!({"enum":["image/png","image/jpeg"]})).into());
            }
        }
        Ok(Some((id,bytes)))
    }

    fn textures(&self, material: Option<u64>, foreign: bool, native_factor: Option<[f32;3]>) -> Result<Option<Arc<Textures>>> {
        let Some(mi) = material else { return Ok(None) };
        // Decoded once per material (video renders hundreds of frames).
        if let Some(t) = self.tex_cache.lock().unwrap().get(&(mi,foreign,native_factor.is_some())) { return Ok(t.clone()); }
        let t=self.decode_textures(mi,foreign,native_factor).map_err(|e|match &self.source_path {Some(p)=>e.context(format!("{}",p.display())),None=>e})?;
        let mut cache=self.tex_cache.lock().unwrap();
        if let Some(existing)=cache.get(&(mi,foreign,native_factor.is_some())) {return Ok(existing.clone());}
        if t.as_ref().is_some_and(|v|v.appearance_bytes()>0) {
            let mut bytes=t.as_ref().map_or(0,|v|v.appearance_bytes());
            for v in cache.values().flatten(){add_bytes(&mut bytes,v.appearance_bytes())?;}
            anyhow::ensure!(bytes<=gb_gltf::MAX_DECODED_BYTES,"appearance map cache needs {bytes} bytes; limit is {}",gb_gltf::MAX_DECODED_BYTES);
        }
        cache.insert((mi,foreign,native_factor.is_some()), t.clone());
        Ok(t)
    }

    fn decode_textures(&self, mi: u64, foreign: bool, native_factor: Option<[f32;3]>) -> Result<Option<Arc<Textures>>> {
        let m = &self.glb.json["materials"][mi as usize];
        let (mat, factor_name) = Self::diffuse(m,foreign);
        let key = if factor_name == "diffuseFactor" { "diffuseTexture" } else { "baseColorTexture" };
        let base_input=self.render_image_bytes(&mat[key],foreign)
            .with_context(|| format!("material {mi}: base color image"))?;
        let emissive=if foreign {self.render_image_bytes(&m["emissiveTexture"],true)
            .with_context(||format!("material {mi}: emissive image"))?}else{None};
        let mr=if factor_name=="baseColorFactor" {self.render_image_bytes(&mat["metallicRoughnessTexture"],foreign)
            .with_context(||format!("material {mi}: metallic roughness image"))?}else{None};
        if base_input.is_none() && emissive.is_none() && mr.is_none(){return Ok(None);}
        let (base_id,base)=base_input.unwrap_or((0,&[]));
        let normal = if base_input.is_some(){self.render_image_bytes(&m["normalTexture"],foreign)}else{Ok(None)}
            .with_context(|| format!("material {mi}: normal image"))?;
        let orm = if base_input.is_some(){self.render_image_bytes(&m["occlusionTexture"],foreign)}else{Ok(None)}
            .with_context(|| format!("material {mi}: occlusion image"))?;
        let mime = |id: usize| self.glb.json["images"][id]["mimeType"].as_str();
        let mut maps=if base_input.is_none(){Ok(Textures::without_base())}else if foreign {
            Textures::from_images((base,mime(base_id)),normal.map(|(id,bytes)|(bytes,mime(id))),orm.map(|(id,bytes)|(bytes,mime(id))))
        } else {
            Textures::from_png(base,normal.map(|(_,bytes)|bytes),orm.map(|(_,bytes)|bytes))
        }
            .with_context(||format!("material {mi}: base color image {base_id}, normal image {}, occlusion image {}",
                normal.map_or_else(||"none".into(),|(id,_)|id.to_string()),
                orm.map_or_else(||"none".into(),|(id,_)|id.to_string())))?;
        Ok(Some(Arc::new(if foreign {
            let sampler = |tex: &serde_json::Value| -> Result<[u32;2]> {
                let index = tex["index"].as_u64().context("material texture index is missing")? as usize;
                let texture = &self.glb.json["textures"][index];
                let Some(si)=texture.get("sampler") else { return Ok([10497;2]); };
                let si=si.as_u64().context("texture sampler index must be an integer")? as usize;
                let s=self.glb.json["samplers"].get(si).with_context(||format!("texture sampler {si} does not exist"))?;
                let mut wrap=[10497;2];
                for (i,key) in ["wrapS","wrapT"].iter().enumerate() {
                    if let Some(v)=s.get(*key) {
                        wrap[i]=v.as_u64().filter(|v|matches!(*v,33071|33648|10497))
                            .with_context(||format!("sampler {si} {key}: invalid wrap mode"))? as u32;
                    }
                }
                Ok(wrap)
            };
            if let Some((id,bytes))=base_input {
                if matches!(m["alphaMode"].as_str(),Some("MASK"|"BLEND")) {
                    maps=maps.with_alpha_image(bytes,mime(id)).with_context(||format!("material {mi}: base alpha image"))?;
                }
            }
            if let Some((id,bytes))=emissive {
                maps=maps.with_emissive_image(bytes,mime(id),sampler(&m["emissiveTexture"])?)
                    .with_context(||format!("material {mi}: emissive image"))?;
            }
            if let Some((id,bytes))=mr {
                maps=maps.with_metallic_roughness(bytes,mime(id),sampler(&mat["metallicRoughnessTexture"])?).with_context(||format!("material {mi}: metallic roughness image"))?;
            }
            maps.with_vertex_modulation().with_wrap([
                if base_input.is_some(){sampler(&mat[key])?}else{[10497;2]},
                if normal.is_some(){sampler(&m["normalTexture"])?}else{[10497;2]},
                if orm.is_some(){sampler(&m["occlusionTexture"])?}else{[10497;2]},
            ])
        } else {
            if let Some((id,bytes))=mr {
                maps=maps.with_metallic_roughness(bytes,mime(id),[33071;2]).with_context(||format!("material {mi}: metallic roughness image"))?;
            }
            if let Some(factor)=native_factor { maps.with_base_factor(factor) } else { maps }
        })))
    }
}

#[cfg(test)]
mod geometry_tests {
    use super::*;
    use gb_gltf::{Animation,Channel,Document,Joint,Material,MeshData,Target,Track};

    #[test]
    fn cumulative_scene_budget_counts_output_copies_not_released_transients(){
        let mut b=SceneBudget{retained:0,limit:64};
        b.check(48,"primitive 0").unwrap();
        b.retain(16,"primitive 0").unwrap();
        b.check(48,"primitive 1").unwrap();
        b.retain(16,"primitive 1").unwrap();
        let e=b.check(48,"primitive 2").unwrap_err();
        let d=e.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.id.as_str(),d.path.as_str()),("render.sceneBudget","primitive 2","--glb"));
        assert_eq!(d.received,Some(json!({"bytes":80,"temporary":48,"retained":32})));
        assert_eq!(d.allowed["bytes"]["maximum"],64);
        assert!(numeric_bytes(usize::MAX,24).is_err());
    }

    #[test]
    fn geometry_scene_is_exact_with_skin_morphs_and_appearance() {
        let mesh=MeshData {
            name:"skin".into(),
            positions:vec![0.,0.,0.,1.,0.,0.,0.,1.,0.],
            normals:[0.,0.,1.].repeat(3),
            colors:Some([0.2,0.4,0.6].repeat(3)),
            uvs:Some(vec![0.,0.,1.,0.,0.,1.]),
            tangents:Some([1.,0.,0.,1.].repeat(3)),
            joints:vec![0;12],weights:[1.,0.,0.,0.].repeat(3),indices:vec![0,1,2],
            targets:vec![Target{name:"bend".into(),positions:vec![0.,0.,0.,0.,0.,0.2,0.,0.,0.4],normals:[0.,0.1,0.].repeat(3)}],
            ..Default::default()
        };
        let bytes=Document{scene_name:"geometry".into(),joints:vec![Joint{name:"root".into(),parent:None,rest:[0.;3]}],
            meshes:vec![mesh],material:Material::Clay{name:"clay".into(),roughness:0.8},
            animations:vec![Animation{name:"act".into(),tracks:vec![Track{joint:0,times:vec![0.,1.],channel:Channel::Translation(vec![[0.;3],[0.2,0.3,0.4]])}],
                extras:None,weights:Some((vec![0.,1.],vec![0.,1.]))}],scene_extras:None}.to_glb().unwrap();
        let g=GlbAsset::load(&bytes).unwrap();
        let identities=g.review_mesh_parts(0).unwrap();
        assert!(g.native_render());
        assert_eq!(identities.len(),g.render_scene(0,None,0.,false).unwrap().meshes.len());
        assert_eq!(identities[0].0,g.mesh_nodes()[0].0);
        assert_eq!(identities[0].1,0);
        assert!(g.review_mesh_parts(1).is_err());
        for (clip,t) in [(None,0.),(Some("act"),0.),(Some("act"),0.375),(Some("act"),1.)] {
            let normal=g.scene(0,clip,t,false).unwrap();
            let geometry=g.geometry_scene(0,clip,t).unwrap();
            assert_eq!(normal.joints,geometry.joints);
            let a=&normal.meshes[0];let b=&geometry.meshes[0];
            assert_eq!(a.positions,b.positions);
            assert_eq!(a.normals,b.normals);
            assert_eq!(a.indices,b.indices);
            assert!(!a.colors.is_empty() && a.uvs.is_some() && a.tangents.is_some());
            assert!(b.colors.is_empty() && b.uvs.is_none() && b.tangents.is_none() && b.textures.is_none());
        }
    }
}
