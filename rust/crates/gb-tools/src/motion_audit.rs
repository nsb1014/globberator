//! Motion audit of a serialized GLB: measured timing and stride, and findings
//! with the affected chain and time interval for slipping supports, root
//! displacement applied twice, joints bending against their axis, crossings
//! between keys and (from the recipe) ambiguous track writes.
//!
//! Everything is sampled from the exported file the way an engine plays it:
//! each channel's own keys, the midpoints between them, and every contact
//! event. Distances are metres in the file and recipe units after dividing by
//! the file's metersPerUnit.
use crate::behavior::ground::GroundFrame;
use anyhow::{Context, Result};
use gb_core::{json as j, math::*, Recipe};
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

/// Finding thresholds, as fractions of the rest height unless stated.
pub struct Tolerance {
    pub slip: f64,
    pub crossing: f64,
    /// Degrees past a joint limit before the joint is reported.
    pub limit_deg: f64,
}
impl Default for Tolerance {
    fn default() -> Self {
        Self { slip: 0.02, crossing: 0.01, limit_deg: 8. }
    }
}

/// Key times of an animation: the union of every sampler's input.
pub fn key_times(glb: &GlbAsset, name: &str) -> Result<Vec<f64>> {
    let a = glb.glb.json["animations"]
        .as_array()
        .and_then(|x| x.iter().find(|a| a["name"] == name))
        .with_context(|| format!("no animation {name:?}"))?;
    let mut times: Vec<f64> = vec![];
    for s in a["samplers"].as_array().into_iter().flatten() {
        let (t, _) = glb.glb.read(s["input"].as_u64().context("sampler input")? as usize)?;
        times.extend(t);
    }
    times.sort_by(f64::total_cmp);
    times.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    Ok(times)
}

fn meta<'a>(glb: &'a GlbAsset, name: &str) -> &'a Value {
    glb.glb.json["animations"]
        .as_array()
        .and_then(|x| x.iter().find(|a| a["name"] == name))
        .map_or(&Value::Null, |a| &a["extras"]["globberator"])
}

pub fn meters_per_unit(glb: &GlbAsset) -> f64 {
    glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().filter(|m| *m > 0.).unwrap_or(1.)
}

/// Joint names, JOINTS_0 and WEIGHTS_0 of one LOD, in the order `scene` emits vertices.
/// Joint names, then per-vertex joint indices and weights.
pub type Skin = (Vec<String>, Vec<[usize; 4]>, Vec<[f64; 4]>);

pub fn lod_skin(glb: &GlbAsset, lod: usize) -> Result<Skin> {
    let j = &glb.glb.json;
    let (node, _) = *glb.mesh_nodes().get(lod).with_context(|| format!("no LOD {lod}"))?;
    let nd = &j["nodes"][node];
    let names: Vec<String> = match nd["skin"].as_u64() {
        Some(s) => j["skins"][s as usize]["joints"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|n| j["nodes"][n.as_u64().unwrap() as usize]["name"].as_str().unwrap_or("").to_owned())
            .collect(),
        None => vec![],
    };
    let mesh = &j["meshes"][nd["mesh"].as_u64().context("mesh")? as usize];
    let (mut joints, mut weights) = (vec![], vec![]);
    for prim in mesh["primitives"].as_array().into_iter().flatten() {
        let n = glb.glb.read(prim["attributes"]["POSITION"].as_u64().context("POSITION")? as usize)?.0.len() / 3;
        match (prim["attributes"]["JOINTS_0"].as_u64(), prim["attributes"]["WEIGHTS_0"].as_u64()) {
            (Some(a), Some(b)) => {
                let (js, ws) = (glb.glb.read(a as usize)?.0, glb.glb.read(b as usize)?.0);
                for v in 0..n {
                    joints.push(std::array::from_fn(|k| js[4 * v + k] as usize));
                    weights.push(std::array::from_fn(|k| ws[4 * v + k]));
                }
            }
            _ => {
                joints.extend(std::iter::repeat_n([0; 4], n));
                weights.extend(std::iter::repeat_n([1., 0., 0., 0.], n));
            }
        }
    }
    Ok((names, joints, weights))
}

/// The floor witness keeps the old global minimum. For the additional rows,
/// intern the chain of each dominant skin joint once, then use integer indices
/// during the posed-vertex scan. Zero denotes unknown ownership.
struct FloorOwners {
    vertex_bone: Vec<Option<usize>>,
    bone_chain: Vec<usize>,
    chains: Vec<Option<String>>,
}

impl FloorOwners {
    fn new(glb: &GlbAsset, chains: &Chains, names: &[String], joints: &[[usize; 4]], weights: &[[f64; 4]]) -> Self {
        let mut chain_ids = BTreeMap::new();
        let mut labels = vec![None];
        let bone_chain = names.iter().map(|bone| {
            if bone.is_empty() { return 0; }
            let chain = chains.of.get(bone).unwrap_or(bone);
            *chain_ids.entry(chain.clone()).or_insert_with(|| {
                labels.push(Some(chain.clone()));
                labels.len() - 1
            })
        }).collect();
        let mut vertex_bone = vec![None; joints.len()];
        // lod_skin supplies joint 0 and weight 1 for missing skin attributes.
        // That remains the legacy witness, but is not evidence of ownership.
        let j = &glb.glb.json;
        let (node, _) = glb.mesh_nodes()[0].clone();
        let mesh = &j["meshes"][j["nodes"][node]["mesh"].as_u64().unwrap() as usize];
        let mut base = 0;
        for prim in mesh["primitives"].as_array().into_iter().flatten() {
            let attrs = &prim["attributes"];
            let n = j["accessors"][attrs["POSITION"].as_u64().unwrap() as usize]["count"].as_u64().unwrap() as usize;
            if attrs["JOINTS_0"].is_u64() && attrs["WEIGHTS_0"].is_u64() {
                for v in base..base + n {
                    let (js, ws) = (&joints[v], &weights[v]);
                    let k = (0..4).max_by(|&a, &b| ws[a].total_cmp(&ws[b])).unwrap();
                    if ws[k].is_finite() && ws[k] > 0. && names.get(js[k]).is_some_and(|b| !b.is_empty()) {
                        vertex_bone[v] = Some(js[k]);
                    }
                }
            }
            base += n;
        }
        Self { vertex_bone, bone_chain, chains: labels }
    }

    fn chain(&self, vertex: usize) -> usize {
        self.vertex_bone.get(vertex).copied().flatten().map_or(0, |b| self.bone_chain[b])
    }

    fn rows(&self, hits: &BTreeMap<usize, FloorHit>, bones: &[String], midpoint: bool) -> Value {
        let mut rows: Vec<_> = hits.iter().collect();
        rows.sort_by(|(a, x), (b, y)| x.y.total_cmp(&y.y).then_with(|| self.chains[**a].cmp(&self.chains[**b])));
        json!(rows.into_iter().map(|(&chain, hit)| {
            let bone = self.vertex_bone.get(hit.vertex).copied().flatten().map(|b| &bones[b]);
            let mut row = json!({"chain":self.chains[chain],"bone":bone,"depth":round_dp(-hit.y,5),"vertex":hit.vertex});
            if midpoint {
                row["worstTime"] = json!(round_dp(hit.time,4));
                row["samples"] = json!(1);
            } else {
                row["worstKey"] = json!(round_dp(hit.time,4));
                row["keys"] = json!(hit.keys);
            }
            row
        }).collect::<Vec<_>>())
    }
}

/// One minimum per chain per sampled key, folded immediately into the run.
/// Affected key counts never count multiple vertices at the same key.
struct FloorHit { y: f64, vertex: usize, time: f64, keys: usize }

/// (limb key, bone above, joint bone, bone below, rest bend axis, limits)
type Hinge = (String, String, String, String, V3, (f64, f64), bool);

struct Chains {
    /// bone name -> chain (limb key, spine, or the bone itself)
    of: HashMap<String, String>,
    hinges: Vec<Hinge>,
}

/// Resolve authored chain metadata without meshing the recipe. For a native
/// matching export, use its actual bind (including automatic skin pivots)
/// instead of the approximate skeleton-only preview positions.
fn audit_asset(glb: &GlbAsset, recipe: &Recipe) -> Result<(gb_rig::Asset, Option<&'static str>)> {
    // The old conflict compiler also validates whether a skin hold has a
    // permissible target patch. A simplified export cannot prove eligibility
    // on the dense skin, especially for newly edited, not-yet-built clips.
    // Do not silently replace this validation with a skeleton-only check.
    let dense = |reason: &'static str| -> Result<_> { Ok((gb_rig::assemble(recipe,&Default::default())?,Some(reason))) };
    let has_skin_hold = j::obj(recipe.get("motion"),"clips").as_object().into_iter().flat_map(|o|o.values()).any(|c|
        j::arr(c,"ops").iter().any(|op|op["op"]=="hold" && op["to"].as_str().is_some_and(|t|t=="skin"||t.starts_with("skin:"))));
    if has_skin_hold { return dense("authored skin hold targets require dense patch validation"); }
    let Some((mpu,bind)) = crate::behavior::limits::audit_bind(glb, recipe) else {
        return dense("no matching verified exported bind for the recipe");
    };
    let expanded = recipe.expanded()?;
    let mut asset = gb_rig::asset::draft(&expanded)?;
    if asset.bones.iter().any(|b| !bind.contains_key(&b.name)) {
        return dense("export lacks a matching recipe bind joint");
    }
    // The trunk station's bind doesn't use skin-centred pivots. The common
    // vertical offset between the draft and the shipped bind is the floor.
    if let Some(b) = asset.layout.trunk.names.first().and_then(|n| asset.bone(n)) {
        let shift = bind[&b.name][1]/mpu - b.rest[1];
        asset.ground += shift;
        for (_,p) in &mut asset.contacts { p[1] += shift; }
    }
    for b in &mut asset.bones { b.rest = scale(bind[&b.name],1./mpu); }
    asset.report["auditMetersPerUnit"]=json!(mpu);
    Ok((asset,None))
}

fn chains(asset: Option<&gb_rig::Asset>, recipe: Option<&Recipe>) -> Result<Chains> {
    let mut out = Chains { of: HashMap::new(), hinges: vec![] };
    let (Some(asset),Some(recipe)) = (asset,recipe) else { return Ok(out) };
    let spineless = asset.layout.spine.is_none();
    let rig = if spineless {
        // The authored descriptor knows the actual declared support chains
        // without creating an axial Animator or inventing arbitrary supports.
        gb_motion::anim::AnimRig::authored_for_asset(asset, recipe)?
    } else {
        gb_motion::anim::AnimRig::from_asset(asset, recipe)?
    };
    for &b in &rig.spine {
        out.of.insert(rig.names[b].clone(), "spine".into());
    }
    // A custom support tree can fork. A proximal bone that belongs to
    // distinct declared chains has no unique chain; retain the bone fallback.
    // None stays ambiguous even if a later chain repeats an earlier label.
    let mut core_labels = HashMap::<String, Option<String>>::new();
    for l in &rig.limbs {
        for &b in &l.bones {
            if spineless {
                core_labels.entry(rig.names[b].clone()).and_modify(|label| {
                    if label.as_deref() != Some(l.key.as_str()) { *label = None; }
                }).or_insert_with(|| Some(l.key.clone()));
            } else {
                out.of.insert(rig.names[b].clone(), l.key.clone());
            }
        }
        let refs = gb_motion::anim::Animator::bend_references(&l.joints, l);
        for k in 1..l.joints.len().saturating_sub(1) {
            let (Some(Some(axis)), Some(Some(lim))) = (refs.get(k - 1), l.joint_limits.get(k - 1)) else { continue };
            if l.joint_any.get(k - 1).copied().unwrap_or(false) || k + 1 >= l.bones.len() {
                continue;
            }
            out.hinges.push((l.key.clone(), rig.names[l.bones[k - 1]].clone(), rig.names[l.bones[k]].clone(),
                rig.names[l.bones[k + 1]].clone(), *axis, *lim, l.hinges.get(k - 1).is_some_and(Option::is_some)));
        }
    }
    if spineless {
        out.of.extend(core_labels.into_iter().filter_map(|(bone, label)| label.map(|key| (bone, key))));
    }
    Ok(out)
}

/// Stance windows of one foot as [down, up] fractions of the cycle (unwrapped).
fn stance_windows(events: &[Value], foot: &str, looping: bool) -> Vec<(f64, f64)> {
    let mut marks: Vec<(f64, bool)> = events
        .iter()
        .filter(|e| e["foot"] == foot && (e["type"] == "footdown" || e["type"] == "footup"))
        .filter_map(|e| Some((e["phase"].as_f64().filter(|p| (0. ..=1.).contains(p))?, e["type"] == "footdown")))
        .collect();
    marks.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = vec![];
    for (i, &(ph, down)) in marks.iter().enumerate() {
        if !down {
            continue;
        }
        let next = if looping {
            (1..=marks.len()).map(|k| marks[(i + k) % marks.len()]).find(|m| !m.1).map(|m| if m.0 <= ph { m.0 + 1. } else { m.0 })
        } else {
            marks[i + 1..].iter().find(|m| !m.1).map(|m| m.0)
        };
        out.push((ph, next.unwrap_or(if looping { ph + 1. } else { 1. })));
    }
    if !looping {
        if let Some(first) = marks.first().filter(|m| !m.1) {
            out.push((0., first.0));
        }
    }
    out
}

fn interval(a: f64, b: f64) -> Value {
    json!([round_dp(a, 4), round_dp(b, 4)])
}

// Measure exported skin-joint links by node identity, not names (foreign
// files may contain duplicate names). A non-joint intermediary is not a
// bone: use the nearest ancestor that is itself a skin joint.
#[derive(Clone, Copy)]
struct ParentLink { bone: usize, parent: usize, parent_is_root:bool, rest: f64, precision: f64 }

fn distance_precision(a: V3, b: V3, d: f64) -> f64 {
    // Exported local channels are f32; world composition is f64. Allow only
    // representation roundoff, not a physical distance or design tolerance.
    let magnitude=a.into_iter().chain(b).map(f64::abs).fold(0.0,f64::max);
    8.0*f32::EPSILON as f64*d + 64.0*f64::EPSILON*magnitude
}

/// Cached nearest skin joint above a node; None means no skin-joint ancestor.
fn nearest_skin_joint(mut search:Option<usize>,parents:&[Option<usize>],nearest:&mut[Option<Option<usize>>])->Option<usize>{
    let mut visited=vec![];
    let ancestor=loop {
        let Some(i)=search else {break None};
        if let Some(hit)=nearest[i] {break hit}
        visited.push(i);
        search=parents[i];
    };
    for i in visited {nearest[i]=Some(ancestor);}
    ancestor
}
fn parent_links(glb:&GlbAsset, rest:&[(String,V3)]) -> Vec<ParentLink> {
    let parents=glb.node_parents();
    let mut joints=vec![false;parents.len()];
    for skin in glb.glb.json["skins"].as_array().into_iter().flatten() {
        for node in skin["joints"].as_array().into_iter().flatten() {
            if let Some(i)=node.as_u64().and_then(|i|usize::try_from(i).ok()).filter(|&i|i<joints.len()) {
                joints[i]=true;
            }
        }
    }
    // Cache the nearest joint at intermediary nodes, so many children of
    // the same non-joint carrier do not repeatedly walk the same hierarchy.
    let mut nearest:Vec<Option<Option<usize>>>=joints.iter().enumerate()
        .map(|(i,&joint)|joint.then_some(Some(i))).collect();
    parents.iter().enumerate().filter_map(|(bone,&parent)| {
        if !joints[bone] {return None}
        let parent=nearest_skin_joint(parent,parents,&mut nearest)?;
        let parent_is_root=nearest_skin_joint(parents[parent],parents,&mut nearest).is_none();
        let (a,b)=(rest[bone].1,rest[parent].1);
        let d=len(sub(a,b));
        d.is_finite().then(||ParentLink{bone,parent,parent_is_root,rest:d,precision:distance_precision(a,b,d)})
    }).collect()
}

#[derive(Clone, Copy)]
struct ParentRange { shortest:f64, longest:f64, shortest_at:f64, longest_at:f64, precision:f64 }
impl ParentRange {
    fn new(link:&ParentLink)->Self {
        Self{shortest:f64::INFINITY,longest:f64::NEG_INFINITY,shortest_at:0.0,longest_at:0.0,precision:link.precision}
    }
    fn sample(&mut self, link:&ParentLink, pose:&[(String,V3)], time:f64) {
        let (a,b)=(pose[link.bone].1,pose[link.parent].1);
        let d=len(sub(a,b));
        if !d.is_finite() {return}
        if d<self.shortest {self.shortest=d;self.shortest_at=time;}
        if d>self.longest {self.longest=d;self.longest_at=time;}
        self.precision=self.precision.max(distance_precision(a,b,d));
    }
    fn changed(&self,link:&ParentLink)->bool {
        self.shortest.is_finite() && self.longest.is_finite()
            && ((self.shortest-link.rest).abs()>self.precision
                || (self.longest-link.rest).abs()>self.precision
                || self.longest-self.shortest>self.precision)
    }
}

// This cutoff only controls compact evidence volume, not validity or design.
const COMPACT_REST_FRACTION:f64=0.0001;
#[derive(Clone,Copy)]
struct LargestDistance { range:ParentRange,clip:usize,samples:usize,change:f64,at:f64 }

fn collect_largest(links:&[ParentLink],ranges:&[ParentRange],best:&mut[Option<LargestDistance>],clip:usize,samples:usize){
    for ((link,range),best) in links.iter().zip(ranges).zip(best){
        if link.parent_is_root||!range.changed(link){continue;}
        let shorter=(range.shortest-link.rest).abs();
        let longer=(range.longest-link.rest).abs();
        let (change,at)=if shorter>longer||(shorter==longer&&range.shortest_at<=range.longest_at){
            (shorter,range.shortest_at)
        }else{(longer,range.longest_at)};
        if change<link.rest*COMPACT_REST_FRACTION{continue;}
        if best.is_none_or(|b|change>b.change){
            *best=Some(LargestDistance{range:*range,clip,samples,change,at});
        }
    }
}
fn compact_distance_rows(links:&[ParentLink],best:&[Option<LargestDistance>],names:&[String],clips:&[String])->Vec<Value>{
    links.iter().zip(best).filter_map(|(link,b)|b.as_ref().map(|b|{
        let r=b.range;
        let percent=(link.rest>0.).then(||b.change/link.rest*100.).filter(|v|v.is_finite());
        json!({"bone":names[link.bone],"parent":names[link.parent],"node":link.bone,"parentNode":link.parent,
            "clip":clips[b.clip],"samples":b.samples,"rest":link.rest,"shortest":r.shortest,"shortestAt":r.shortest_at,
            "longest":r.longest,"longestAt":r.longest_at,"largestChange":b.change,"largestAt":b.at,"changePercent":percent})
    })).collect()
}
fn parent_distance_rows(links:&[ParentLink],ranges:&[ParentRange],names:&[String])->Vec<Value> {
    links.iter().zip(ranges).filter(|(link,range)|range.changed(link)).map(|(link,range)|json!({
        "bone":names[link.bone],"parent":names[link.parent],"node":link.bone,"parentNode":link.parent,
        "rest":link.rest,"shortest":range.shortest,"shortestAt":range.shortest_at,
        "longest":range.longest,"longestAt":range.longest_at
    })).collect()
}

/// Audit the clips of a GLB. `recipe` adds chain names, joint axes and limits,
/// and the recipe-level conflict check.
pub fn audit(glb: &GlbAsset, recipe: Option<&Recipe>, clips: Option<Vec<String>>, tol: &Tolerance) -> Result<Value> {
    audit_detail(glb,recipe,clips,tol,false)
}

/// Explicit file output additionally retains the original per-clip rows.
pub(crate) fn audit_detail(glb:&GlbAsset,recipe:Option<&Recipe>,clips:Option<Vec<String>>,tol:&Tolerance,full:bool)->Result<Value>{
    let resolved = recipe.map(|r|audit_asset(glb,r)).transpose()?;
    let mut report=audit_using(glb,recipe,resolved.as_ref().map(|(a,_)|a),clips,tol,full)?;
    if let Some(reason)=resolved.as_ref().and_then(|(_,reason)|*reason) {
        report["recipeRig"] = json!({"source":"dense recipe fallback","reason":reason});
    }
    Ok(report)
}

/// After saving a full file, return the same concise reply as a default audit.
pub(crate) fn compact_reply(report:&mut Value){
    if let Some(clips)=report["clips"].as_array_mut(){
        for clip in clips {if let Some(clip)=clip.as_object_mut(){clip.remove("boneDistances");}}
    }
}

pub(crate) fn validate_output(input:&std::path::Path,recipe:Option<&std::path::Path>,out:&std::path::Path)->Result<()>{
    let canonical=gb_core::file_access::canonicalize(out).ok();
    for source in std::iter::once(input).chain(recipe){
        let alias=canonical.as_ref().zip(gb_core::file_access::canonicalize(source).ok()).is_some_and(|(a,b)|a==&b);
        if out==source||alias {
            return Err(gb_core::diagnostic::Diagnostic::error("motion.auditOutputAlias",source.display().to_string(),"--out",
                format!("{} resolves to the audit input {}",out.display(),source.display()),Some(json!(out.display().to_string())),json!({"not":{"const":source.display().to_string()},"distinctResolvedPath":true})).into());
        }
    }
    Ok(())
}

fn audit_using(glb: &GlbAsset, recipe: Option<&Recipe>, asset: Option<&gb_rig::Asset>, clips: Option<Vec<String>>, tol: &Tolerance,full:bool) -> Result<Value> {
    let mpu = meters_per_unit(glb);
    let rest = glb.scene(0, None, 0., false)?;
    let (lo, hi) = rest.bounds();
    let height = (hi[1] - lo[1]).max(1e-6);
    let chains = chains(asset,recipe)?;
    let mut missing_chains = Vec::new();
    let mut unmeasured_support_clips = Vec::new();
    let chain_of = |bone: &str| chains.of.get(bone).cloned().unwrap_or_else(|| bone.to_owned());
    let names = clips.unwrap_or_else(|| glb.animation_names());
    let rest_nodes=glb.joint_positions(None,0.)?;
    let joint_names:Vec<String>=rest_nodes.iter().map(|(n,_)|n.clone()).collect();
    let links=parent_links(glb,&rest_nodes);
    let mut largest=vec![None;links.len()];
    let mut detail_bytes=0usize;
    let (skin_names, skin_joints, skin_weights) = lod_skin(glb, 0)?;
    let mut floor_owners = None;
    let rest_joints: HashMap<String,V3>=rest_nodes.into_iter().collect();
    let mut out = vec![];
    let mut findings = vec![];
    let mut ground_clips = vec![];
    for (clip_index,name) in names.iter().enumerate() {
        let m = meta(glb, name);
        let d = glb.animation_duration(name).with_context(|| format!("no animation {name:?}"))?;
        let looping = m["loop"].as_bool() != Some(false);
        let root_motion = m["rootMotion"] == true;
        let events: Vec<Value> = j::arr(m, "events").to_vec();
        let frame = GroundFrame::new(m);
        let heading = frame.forward();
        let keys = key_times(glb, name)?;
        let mut times: Vec<f64> = keys.clone();
        for w in keys.windows(2) {
            times.push(0.5 * (w[0] + w[1]));
        }
        times.extend(events.iter().filter_map(|e| e["time"].as_f64()));
        times.sort_by(f64::total_cmp);
        times.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
        let mut parent_ranges:Vec<ParentRange>=links.iter().map(ParentRange::new).collect();
        let poses: Vec<HashMap<String,V3>>=times.iter().map(|&t| {
            let nodes=glb.joint_positions(Some(name),t)?;
            // This is the same pose already required by the audit. No
            // extra clip evaluation, skin sampling or quality finding.
            for (link,range) in links.iter().zip(&mut parent_ranges) {
                if full||!link.parent_is_root{range.sample(link,&nodes,t);}
            }
            Ok(nodes.into_iter().collect())
        }).collect::<Result<_>>()?;
        collect_largest(&links,&parent_ranges,&mut largest,clip_index,times.len());
        let bone_distances=if full{
            let rows=parent_distance_rows(&links,&parent_ranges,&joint_names);
            // The output writer has a byte budget. Bound optional detail as
            // it accumulates rather than retaining an arbitrarily large list.
            detail_bytes=detail_bytes.checked_add(serde_json::to_vec(&rows)?.len()).context("bone distance detail size overflow")?;
            anyhow::ensure!(detail_bytes as u64<=gb_core::asset_io::DATA_BYTES,
                "bone distance detail exceeds the audit file byte limit of {}",gb_core::asset_io::DATA_BYTES);
            rows
        }else{vec![]};
        let root = |i: usize| poses[i].get("root").copied().unwrap_or([0.; 3]);
        let root_travel = sub(root(times.len() - 1), root(0));
        let root_distance = (root_travel[0].powi(2) + root_travel[2].powi(2)).sqrt();
        // Supports: contact markers when both heel and toe exist, else the socket.
        let mut clip_findings = vec![];
        let mut supports = BTreeMap::new();
        let mut planted_speed = vec![];
        let resolved = crate::support_markers::resolve(glb, &joint_names, &events)?;
        // Native grounded:true may be omitted from the export. Distinguish
        // this convention from explicitly unspecified/assumed or foreign intent.
        let known_ground = m["grounded"] == true || m["groundTimes"].is_array()
            || (resolved.source == "exported anatomical supports" && m["type"].is_string() && m["loop"].is_boolean())
            || events.iter().any(|e| e["type"] == "footdown" && e["phase"].as_f64().is_some_and(|p| (0. ..=1.).contains(&p))
                && e["foot"].as_str().is_some_and(|key| resolved.feet.iter().any(|f| f.key == key)));
        let grounded = known_ground && m["grounded"] != false && m["groundIntent"] != "unspecified" && m["groundAssumed"] != true
            && times.iter().copied().chain(j::ground_moments(m)).any(|t| (0. ..=d).contains(&t) && j::on_ground(m, t));
        if grounded { ground_clips.push(name.clone()); }
        let missing_grounded_feet = resolved.missing_grounded_feet(m, d);
        if missing_grounded_feet { unmeasured_support_clips.push(name.clone()); }
        for support in resolved.feet.iter().filter(|_| grounded) {
            let foot = &support.key;
            let points = support.points();
            let windows = stance_windows(&events, foot, looping);
            let declared: f64 = windows.iter().map(|w| w.1 - w.0).sum();
            if !support.measured() {
                supports.insert(foot.clone(), json!({"measured":false,"missingMarkers":support.missing_markers,
                    "markers":points,"sole":support.sole,"stanceWindows":windows.iter().map(|w| interval(w.0,w.1)).collect::<Vec<_>>(),
                    "declaredDuty":round_dp(declared,4),"measuredDuty":null,"maxDrift":null,"markerDrift":null,
                    "note":"required support markers are missing; support motion unmeasured"}));
                continue;
            }
            // Measured duty: samples whose lowest marker is on the ground.
            let low = times.iter().enumerate().filter(|(i, _)| points.iter().filter_map(|p| poses[*i].get(p)).map(|p| p[1]).fold(f64::INFINITY, f64::min) <= tol.crossing * height).count();
            let mut worst: Option<(f64, f64, f64, f64, f64)> = None; // drift, t0, t1, ratio, cos
            let mut marker_drift: BTreeMap<String, f64> = BTreeMap::new();
            for &(a, b) in &windows {
                // Interior of the window: contact events can land a key early or late.
                let (a2, b2) = (a + 0.03 * (b - a), b - 0.03 * (b - a));
                let idx: Vec<usize> = times.iter().enumerate().filter(|(_, &t)| {
                    let ph = t / d.max(1e-9);
                    j::on_ground(m, t) && ((ph >= a2 && ph <= b2) || (looping && ph + 1. >= a2 && ph + 1. <= b2))
                }).map(|(i, _)| i).collect();
                if idx.len() < 2 {
                    continue;
                }
                // Order by unwrapped phase so a window across the loop seam is continuous.
                let mut ordered: Vec<(f64, usize)> = idx.iter().map(|&i| { let ph = times[i] / d; (if ph < a2 { ph + 1. } else { ph }, i) }).collect();
                ordered.sort_by(|x, y| x.0.total_cmp(&y.0));
                // Travel space, continued across the seam for in-place loops.
                let ground = |i: usize, p: &str, unwrapped: f64| {
                    let g = frame.point(poses[i][p], times[i], d);
                    if unwrapped - times[i] / d.max(1e-9) < 0.5 {
                        g
                    } else if root_motion {
                        add(g, root_travel)
                    } else {
                        add(g, frame.advance(d))
                    }
                };
                let (first, last) = (ordered[0], *ordered.last().unwrap());
                let mut drift = 0f64;
                for p in &points {
                    let anchor = ground(first.1, p, first.0);
                    let mut d = 0f64;
                    for &(u, i) in &ordered {
                        let g = ground(i, p, u);
                        d = d.max(((g[0] - anchor[0]).powi(2) + (g[2] - anchor[2]).powi(2)).sqrt());
                    }
                    let e = marker_drift.entry(p.clone()).or_insert(0f64);
                    *e = e.max(d);
                    drift = drift.max(d);
                }
                // World motion of the support against the root's over the same window.
                let p0 = poses[first.1][&points[0]];
                let mut p1 = poses[last.1][&points[0]];
                if last.0 - times[last.1] / d.max(1e-9) >= 0.5 && root_motion { p1 = add(p1, root_travel); }
                let span = (last.0 - first.0) * d;
                let world = (p1[0] - p0[0]).hypot(p1[2] - p0[2]);
                let rootw = sub(root(last.1), root(first.1));
                let rootw = if last.0 - times[last.1] / d.max(1e-9) >= 0.5 { add(rootw, root_travel) } else { rootw };
                let rootd = rootw[0].hypot(rootw[2]);
                if span > 0. && !root_motion {
                    // In place, a planted support moves backward at the travel speed.
                    planted_speed.push(-((p1[0] - p0[0]) * heading[0] + (p1[2] - p0[2]) * heading[2]) / span);
                }
                let ratio = if rootd > 1e-9 { world / rootd } else { 0. };
                // Direction: does the support move the way the root does?
                let cos = if rootd > 1e-9 && world > 1e-9 { ((p1[0] - p0[0]) * rootw[0] + (p1[2] - p0[2]) * rootw[2]) / (world * rootd) } else { 0. };
                if worst.is_none_or(|w| drift > w.0) {
                    worst = Some((drift, first.0 * d, last.0 * d, ratio, cos));
                }
            }
            let mut entry = json!({"stanceWindows":windows.iter().map(|w| interval(w.0, w.1)).collect::<Vec<_>>(),
                "declaredDuty":round_dp(declared, 4),"measuredDuty":round_dp(low as f64 / times.len() as f64, 4),
                "markers":points});
            if points.len() > 1 {
                entry["markerDrift"] = json!(marker_drift.iter().map(|(k, v)| (k.clone(), json!(round_dp(*v, 5)))).collect::<serde_json::Map<_, _>>());
            }
            if let Some((drift, t0, t1, ratio, cos)) = worst {
                entry["maxDrift"] = json!(round_dp(drift, 5));
                if grounded && drift > tol.slip * height {
                    let (t0, t1) = (t0.rem_euclid(d), t1.rem_euclid(d));
                    if root_motion && root_distance > tol.slip * height && (0.6..1.4).contains(&ratio) && cos > 0.9 {
                        // A candidate only: a doubled root needs several supports agreeing.
                        clip_findings.push(json!({"kind":"rootLikeSupportTravel","clip":name,"chain":"root","supports":[foot],
                            "interval":interval(t0, t1),"units":"s","drift":round_dp(drift, 5),"driftUnits":"m","tolerance":round_dp(tol.slip * height, 5),
                            "ratioToRootTravel":round_dp(ratio, 3),"directionCos":round_dp(cos, 3)}));
                    } else {
                        let mut f = json!({"kind":"slip","clip":name,"chain":foot,"interval":interval(t0, t1),"units":"s",
                            "drift":round_dp(drift, 5),"driftUnits":"m","tolerance":round_dp(tol.slip * height, 5),
                            "space":if root_motion {"world"} else {"travel"}});
                        if root_motion {
                            f["againstRoot"] = json!({"ratio":round_dp(ratio, 3),"directionCos":round_dp(cos, 3)});
                        }
                        clip_findings.push(f);
                    }
                }
            }
            supports.insert(foot.clone(), entry);
        }
        // A shared root-like support travel pattern requires at least two
        // supports; a single support keeps its own raw root comparison.
        let doubled: Vec<Value> = clip_findings.iter().filter(|f| f["kind"] == "rootLikeSupportTravel").cloned().collect();
        clip_findings.retain(|f| f["kind"] != "rootLikeSupportTravel");
        if doubled.len() >= 2 {
            let mut f = doubled[0].clone();
            f["supports"] = json!(doubled.iter().map(|x| x["supports"][0].clone()).collect::<Vec<_>>());
            let a = doubled.iter().map(|x| x["interval"][0].as_f64().unwrap()).fold(f64::INFINITY, f64::min);
            let b = doubled.iter().map(|x| x["interval"][1].as_f64().unwrap()).fold(0., f64::max);
            f["interval"] = interval(a, b);
            let r: Vec<f64> = doubled.iter().filter_map(|x| x["ratioToRootTravel"].as_f64()).collect();
            let c: Vec<f64> = doubled.iter().filter_map(|x| x["directionCos"].as_f64()).collect();
            f["ratioToRootTravel"] = json!([r.iter().cloned().fold(f64::INFINITY, f64::min), r.iter().cloned().fold(0., f64::max)]);
            f["directionCos"] = json!(c.iter().cloned().fold(f64::INFINITY, f64::min));
            // Pelvis control: over the same window, how far the pelvis moves
            // relative to the root, against how far the root moves.
            let near = |t: f64| (0..times.len()).min_by(|&x, &y| (times[x] - t).abs().total_cmp(&(times[y] - t).abs())).unwrap();
            let (i0, i1) = (near(a), near(b));
            if let (true, Some(p0), Some(p1)) = (b > a, poses[i0].get("pelvis"), poses[i1].get("pelvis")) {
                let rw = sub(root(i1), root(i0));
                let rel = sub(sub(*p1, *p0), rw);
                let along = (rel[0] * rw[0] + rel[2] * rw[2]) / rw[0].hypot(rw[2]).max(1e-9);
                f["pelvis"] = json!({"window":interval(times[i0], times[i1]),"relativeToRoot":round_dp(rel[0].hypot(rel[2]), 5),
                    "alongRoot":round_dp(along, 5),"rootTravel":round_dp(rw[0].hypot(rw[2]), 5),"units":"m"});
            }
            f["detail"] = json!("Several planted supports travel with the root in its direction and at about its speed.");
            clip_findings.push(f);
        } else {
            for x in doubled {
                let mut f = json!({"kind":"slip","clip":name,"chain":x["supports"][0],"interval":x["interval"],"units":"s",
                    "drift":x["drift"],"driftUnits":"m","tolerance":x["tolerance"],"space":"world"});
                f["rootComparison"] = json!({"ratioToRootTravel":x["ratioToRootTravel"],"directionCos":x["directionCos"],
                    "scope":"one support showing root-like travel"});
                clip_findings.push(f);
            }
        }
        // Joints bending against their axis or past their limits.
        for (limb, above, joint, below, axis, (low, high), authored) in &chains.hinges {
            let missing: Vec<_> = [above,joint,below].into_iter().filter(|n| !poses[0].contains_key(*n)).collect();
            if !missing.is_empty() {
                missing_chains.push(json!({"clip":name,"chain":limb,"joint":joint,"missingJoints":missing,
                    "reason":"export lacks one or more chain joints"}));
                continue;
            }
            let bend = |p: &HashMap<String, V3>, basis: Option<[[f64; 3]; 3]>| {
                let inc = sub(p[joint], p[above]);
                let outv = sub(p[below], p[joint]);
                let ax = basis.map_or(*axis, |b| norm([b[0][0] * axis[0] + b[1][0] * axis[1] + b[2][0] * axis[2],
                    b[0][1] * axis[0] + b[1][1] * axis[1] + b[2][1] * axis[2], b[0][2] * axis[0] + b[1][2] * axis[1] + b[2][2] * axis[2]]));
                // An authored axis need not be square to the bones: measure around it.
                if *authored { return gb_motion::anim::bend_about(ax, inc, outv).to_degrees(); }
                dot(cross(inc, outv), ax).atan2(dot(inc, outv)).to_degrees()
            };
            let rest_bend = bend(&rest_joints, None);
            let mut reversed: Vec<(f64, f64)> = vec![];
            let mut beyond: Vec<(f64, f64)> = vec![];
            for (i, &t) in times.iter().enumerate() {
                let tr = glb.joint_transforms(Some(name), t)?;
                let basis = tr.iter().find(|x| x.name == *above).map(|x| x.basis);
                let b = bend(&poses[i], basis);
                // A hinge limited to one side bends the other way: its axis is reversed.
                let wrong = (*low >= 0. && b < -tol.limit_deg) || (*high <= 0. && b > tol.limit_deg);
                if wrong {
                    reversed.push((t, b));
                } else if b < low - tol.limit_deg || b > high + tol.limit_deg {
                    beyond.push((t, b));
                }
            }
            for (kind, hits) in [("reversedAxis", reversed), ("jointLimit", beyond)] {
                if hits.is_empty() {
                    continue;
                }
                let peak = hits.iter().map(|h| h.1).fold(0., |a: f64, b| if b.abs() > a.abs() { b } else { a });
                clip_findings.push(json!({"kind":kind,"clip":name,"chain":limb,"joint":joint,
                    "interval":interval(hits[0].0, hits.last().unwrap().0),"units":"s","samples":hits.len(),
                    "peakBendDeg":round_dp(peak, 2),"limitsDeg":[low, high],"restBendDeg":round_dp(rest_bend, 2)}));
            }
        }
        // Crossings between keys: the whole LOD0 surface below the ground at a
        // midpoint, clear at both keys around it.
        let mut floor_surface = None;
        if grounded {
            let owners = floor_owners.get_or_insert_with(|| FloorOwners::new(glb, &chains, &skin_names, &skin_joints, &skin_weights));
            let threshold = -tol.crossing * height;
            let mut raw_minima: Vec<Option<FloorHit>> = (0..owners.chains.len()).map(|_|None).collect();
            let mut sampled_ground_times = Vec::<f64>::new();
            let mut lowest = |t: f64, collect: bool| -> Result<((f64, usize), BTreeMap<usize, FloorHit>)> {
                let raw = collect && !sampled_ground_times.iter().any(|&old| (old-t).abs() < 1e-9);
                if raw { sampled_ground_times.push(t); }
                let s = glb.scene(0, Some(name), t, false)?;
                let mut best = (f64::INFINITY, 0);
                let mut hits = BTreeMap::<usize, FloorHit>::new();
                let mut base = 0;
                for mesh in &s.meshes {
                    for (v, y) in mesh.positions.chunks(3).map(|p| p[1] as f64).enumerate() {
                        if y < best.0 { best = (y, base + v); }
                        if raw {
                            let vertex=base+v;
                            let hit=&mut raw_minima[owners.chain(vertex)];
                            if hit.as_ref().is_none_or(|old|y<old.y) { *hit=Some(FloorHit { y,vertex,time:t,keys:0 }); }
                        }
                        if collect && y < threshold {
                            let vertex = base + v;
                            let hit = hits.entry(owners.chain(vertex)).or_insert(FloorHit { y, vertex, time: t, keys: 1 });
                            if y < hit.y { hit.y = y; hit.vertex = vertex; }
                        }
                    }
                    base += mesh.positions.len() / 3;
                }
                Ok((best, hits))
            };
            let bone_of = |vertex: usize| skin_joints.get(vertex).zip(skin_weights.get(vertex)).map(|(js, ws)| {
                let k = (0..4).max_by(|&a, &b| ws[a].total_cmp(&ws[b])).unwrap();
                skin_names.get(js[k]).cloned().unwrap_or_default()
            }).unwrap_or_default();
            let finish_run = |a: usize, end: usize, key_low: &[(f64, usize)], hits: &BTreeMap<usize, FloorHit>| {
                let deepest = (a..end).min_by(|&x, &y| key_low[x].0.total_cmp(&key_low[y].0)).unwrap();
                let bone = bone_of(key_low[deepest].1);
                json!({"kind":"keyPenetration","clip":name,"chain":chain_of(&bone),"bone":bone,
                    "interval":interval(keys[a], keys[end - 1]),"units":"s","keys":end - a,"depth":round_dp(-key_low[deepest].0, 5),"depthUnits":"m",
                    "worstKey":round_dp(keys[deepest], 4),"vertex":key_low[deepest].1,"lod":0,
                    "affectedChains":owners.rows(hits,&skin_names,false)})
            };
            // Same runs of keys and same global witness, with each chain's
            // minimum folded into the current run rather than retained per key.
            let mut key_low = Vec::with_capacity(keys.len());
            let mut below = Vec::with_capacity(keys.len());
            let mut start = None;
            let mut run = BTreeMap::<usize, FloorHit>::new();
            for (i, &t) in keys.iter().enumerate() {
                let active = j::on_ground(m, t);
                let (best, hits) = lowest(t, active)?;
                key_low.push(best);
                let down = active && best.0 < threshold;
                below.push(down);
                if down {
                    start.get_or_insert(i);
                    for (chain, hit) in hits {
                        let entry = run.entry(chain).or_insert(FloorHit { y: hit.y, vertex: hit.vertex, time: t, keys: 0 });
                        entry.keys += 1;
                        if hit.y < entry.y { entry.y = hit.y; entry.vertex = hit.vertex; entry.time = t; }
                    }
                } else if let Some(a) = start.take() {
                    clip_findings.push(finish_run(a, i, &key_low, &run));
                    run.clear();
                }
            }
            if let Some(a) = start { clip_findings.push(finish_run(a, keys.len(), &key_low, &run)); }
            // Crossings between keys: below the ground at a midpoint while
            // both keys around it are clear. Keep the original global gate.
            let mut crossings: Vec<Value> = vec![];
            for (k, w) in keys.windows(2).enumerate() {
                let mid_t=0.5 * (w[0] + w[1]);
                if !j::on_ground(m, mid_t) { continue; }
                let ((mid, vertex), hits) = lowest(mid_t, true)?;
                if below[k] || below[k + 1] || [w[0], w[1]].iter().any(|&t| !j::on_ground(m, t)) {
                    continue;
                }
                let clear = key_low[k].0.min(key_low[k + 1].0);
                if mid < threshold {
                    let bone = bone_of(vertex);
                    crossings.push(json!({"kind":"betweenKeyCrossing","clip":name,"chain":chain_of(&bone),"bone":bone,
                        "interval":interval(w[0], w[1]),"units":"s","depth":round_dp(-mid, 5),"depthUnits":"m",
                        "clearAtKeys":round_dp(clear, 5),"vertex":vertex,"lod":0,
                        "affectedChains":owners.rows(&hits,&skin_names,true)}));
                }
            }
            clip_findings.extend(crossings);
            // Short declared ground intervals may fall entirely between the
            // old key/midpoint witnesses. Sample their explicit moments too.
            // Only the raw surface measurement changes, not threshold rows.
            for t in j::ground_moments(m).into_iter().filter(|&t| (0. ..=d).contains(&t) && j::on_ground(m,t)) {
                if keys.iter().any(|&k| (k-t).abs()<1e-9) || keys.windows(2).any(|w| (0.5*(w[0]+w[1])-t).abs()<1e-9) { continue; }
                lowest(t,true)?;
            }
            drop(lowest);
            let mut rows: Vec<_> = raw_minima.iter().enumerate().filter_map(|(chain,hit)| hit.as_ref().map(|hit|(chain,hit))).collect();
            rows.sort_by(|(a,x),(b,y)| x.y.total_cmp(&y.y).then_with(|| owners.chains[*a].cmp(&owners.chains[*b])));
            let rows = rows.into_iter().map(|(chain,hit)| {
                let bone=owners.vertex_bone.get(hit.vertex).copied().flatten().map(|b| &skin_names[b]);
                json!({"chain":owners.chains[chain],"bone":bone,
                    "minimumYM":round_dp(hit.y,5),"depthM":round_dp((-hit.y).max(0.),5),
                    "time":hit.time,"vertex":hit.vertex})
            }).collect::<Vec<_>>();
            floor_surface=Some(json!({"lod":0,"samples":sampled_ground_times.len(),
                "scope":"minimum signed vertex Y for each dominant skin chain at grounded keys, midpoints and declared ground moments; unowned vertices have null chain/bone",
                "rows":rows}));
        }
        // Timing and stride.
        let declared_speed = j::f(m, "speed", 0.);
        let measured_speed = if root_motion {
            root_distance / d.max(1e-9)
        } else if !planted_speed.is_empty() {
            planted_speed.iter().sum::<f64>() / planted_speed.len() as f64
        } else {
            0.
        };
        // If the speed would rely on the incomplete contact patch and no
        // complete planted window was sampled, do not invent zero travel.
        let speed_unmeasured = !root_motion && planted_speed.is_empty() && (missing_grounded_feet
            || (grounded && times.iter().any(|&t| j::on_ground(m, t)) && resolved.feet.iter().any(|f| !f.measured())));
        let mut entry = json!({"clip":name,"duration":d,"loop":looping,"rootMotion":root_motion,
            "keys":keys.len(),"samples":times.len(),"frequencyHz":if looping && d > 0. {1. / d} else {0.},
            "stride":{"measured":(!speed_unmeasured).then(||round_dp(measured_speed * d, 5)),"measuredRecipeUnits":(!speed_unmeasured).then(||round_dp(measured_speed * d / mpu, 5)),
                "declared":round_dp(declared_speed * d, 5),"source":if root_motion {"root translation"} else if speed_unmeasured {"unmeasured: missing support markers"} else {"planted contact speed"},"units":"m per cycle"},
            "speed":{"measured":(!speed_unmeasured).then(||round_dp(measured_speed, 5)),"declared":declared_speed,"units":"m/s"},
            "rootTravel":round_dp(root_distance, 5),"supports":supports,
            "supportClassification":{"source":resolved.source,"unresolvedEvents":resolved.unresolved_events,
                "unmeasuredSupports":resolved.unmeasured(),
                "note":if resolved.feet.is_empty() { Some("no identified support markers; support motion unmeasured") }
                    else if resolved.feet.iter().any(|f| !f.measured()) { Some("some support markers are missing; those supports are unmeasured") } else { None }}});
        if !bone_distances.is_empty() {
            entry["boneDistances"]=json!({"units":"m","timeUnits":"s","samples":times.len(),
                "scope":"Full per-clip detail: exported skin joints and their nearest skin-joint ancestor, including root-parent and small changes omitted from the concise reply. Samples are keys, adjacent-key midpoints and contact events; world-space joint-origin separations. Unchanged within representation roundoff omitted.",
                "rows":bone_distances});
        }
        entry["groundContact"] = json!(if grounded {"declared"} else {"not declared"});
        if let Some(surface)=floor_surface { entry["floorSurface"]=surface; }
        if !grounded {
            let fields = entry.as_object_mut().unwrap();
            fields.remove("supports");
            if resolved.unmeasured().is_empty() && resolved.unresolved_events.is_empty() {
                fields.remove("supportClassification");
            }
            // No support-based timing can be measured for a non-grounded clip.
            if !root_motion {
                entry["stride"]["measured"] = Value::Null;
                entry["stride"]["measuredRecipeUnits"] = Value::Null;
                entry["stride"]["source"] = json!("unmeasured: ground contact not declared");
                entry["speed"]["measured"] = Value::Null;
            }
        }
        if missing_grounded_feet { entry["supportClassification"]["status"] = json!("unmeasured"); }
        findings.extend(clip_findings);
        out.push(entry);
    }
    // Recipe-level: ambiguous writes in authored clips.
    if let (Some(recipe),Some(asset)) = (recipe,asset) {
        if asset.layout.spine.is_some() {
            let mut scaled;
            let source = if let Some(mpu)=asset.report["auditMetersPerUnit"].as_f64() {
                scaled=recipe.clone();
                scaled.0["scale"]=json!({"metersPerUnit":mpu});
                &scaled
            } else { recipe };
            findings.extend(gb_motion::dispatch::conflicts(asset, source)?);
        }
    }
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for f in &findings {
        *kinds.entry(f["kind"].as_str().unwrap_or("").to_owned()).or_default() += 1;
    }
    // Explain each measured finding kind once, rather than repeat its rule on
    // every witness. This describes existing measurements, not new gates.
    let meanings: BTreeMap<_,_> = kinds.keys().filter_map(|kind| {
        let text = match kind.as_str() {
            "slip" => "Horizontal support drift during planted intervals (exclude first/last 3% of each window). Travel space is world for root motion; recorded travel/yaw or declared forward speed times time for in-place clips.",
            "rootLikeSupportTravel" => "At least two planted supports travel with the root (direction cosine >0.9, root-distance ratio >=0.6 and <1.4, clip root travel greater than slip tolerance). A single support keeps its own rootComparison ratios.",
            "reversedAxis" => "One-sided signed hinge bends opposite its declared direction by more than limitDeg.",
            "jointLimit" => "Measured signed geometric hinge bend outside its authored interval by more than limitDeg.",
            "keyPenetration" => "Run of grounded LOD0 keys deeper than crossing tolerance. affectedChains gives the deepest vertex of each affected chain and number of affected keys, not a vertex count.",
            "betweenKeyCrossing" => "Grounded LOD0 midpoint deeper than crossing tolerance while both bounding keys are clear. affectedChains gives each chain's deepest vertex at that midpoint.",
            _ => return None,
        };
        Some((kind.clone(), text))
    }).collect();
    let mut report=json!({"metersPerUnit":mpu,"height":height,"tolerance":{"slip":tol.slip*height,"crossing":tol.crossing*height,"limitDeg":tol.limit_deg,"units":"m"},
        "clips":out,
        "note":"Sampled GLB keys, midpoints and contact events; floor witnesses use LOD0 in grounded intervals. Raw floorSurface includes minimum signed vertex height per dominant chain even when above the plane. Selection thresholds for slip/crossing are metres (default 2%/1% of rest height), limitDeg is degrees (default 8). Raw supportMeasurements additionally samples 60 Hz, keys and declared ground boundaries; no continuous guarantee between samples."});
    let rows=compact_distance_rows(&links,&largest,&joint_names,&names);
    if !rows.is_empty(){
        report["boneDistances"]=json!({"units":"m","timeUnits":"s","minimumRelativeChangePercent":0.01,
            "scope":"Largest sampled absolute change from rest per exported joint across selected clips. Parent-root links and changes under 0.01% of rest length are omitted here; --out includes full per-clip detail beyond representation roundoff. Measurements are sampled distances, not continuous coverage.",
            "rows":rows});
    }
    if !findings.is_empty() { report["findings"] = json!(findings); }
    if !meanings.is_empty() { report["findingMeaning"] = json!(meanings); }
    if !missing_chains.is_empty() {
        // The requested hinge audit is incomplete even if no measured
        // finding was emitted. Keep any actual findings alongside this.
        report["unmeasuredRecipeChains"]=json!(missing_chains);
    }
    if !unmeasured_support_clips.is_empty() {
        report["unmeasuredSupportClips"] = json!(unmeasured_support_clips);
        report["coverage"] = json!(crate::support_markers::NO_FEET_NOTE);
    }
    if !ground_clips.is_empty() {
        report["supportMeasurements"] = crate::support_measurements::measure_selected(glb,recipe,Some(&ground_clips))?;
    }
    Ok(report)
}

/// Engine samples of a serialized GLB for an independent player to match:
/// every LOD, at each clip's keys, the midpoints between them, contact plant
/// and release, and both ends of the loop. `every` keeps every Nth vertex.
pub fn samples(glb: &GlbAsset, clips: Option<Vec<String>>, every: usize) -> Result<Value> {
    let every = every.max(1);
    let lods = glb.mesh_nodes();
    let names = clips.unwrap_or_else(|| glb.animation_names());
    let markers: Vec<String> = glb
        .joint_positions(None, 0.)?
        .into_iter()
        .map(|(n, _)| n)
        .filter(|n| n == "root" || n.starts_with("socket_") || n.starts_with("contact_"))
        .collect();
    let mut out_clips = vec![];
    for name in &names {
        let m = meta(glb, name);
        let d = glb.animation_duration(name).with_context(|| format!("no animation {name:?}"))?;
        let keys = key_times(glb, name)?;
        let mut times: Vec<(f64, &str)> = keys.iter().map(|&t| (t, "key")).collect();
        for w in keys.windows(2) {
            times.push((0.5 * (w[0] + w[1]), "midpoint"));
        }
        for e in j::arr(m, "events") {
            if let (Some(t), Some(ty)) = (e["time"].as_f64(), e["type"].as_str()) {
                times.push((t.min(d), if ty == "footdown" { "plant" } else if ty == "footup" { "release" } else { "event" }));
            }
        }
        times.push((0., "wrap"));
        times.push((d, "wrap"));
        times.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)));
        times.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-7 && a.1 == b.1);
        let mut frames = vec![];
        for &(t, kind) in &times {
            let joints: HashMap<String, V3> = glb.joint_positions(Some(name), t)?.into_iter().collect();
            let mut per_lod = vec![];
            for lod in 0..lods.len() {
                let s = glb.scene(lod, Some(name), t, false)?;
                let all: Vec<f32> = s.meshes.iter().flat_map(|mesh| mesh.positions.iter().copied()).collect();
                let kept: Vec<f64> = all.chunks(3).step_by(every).flat_map(|p| p.iter().map(|&x| round_dp(x as f64, 6))).collect();
                per_lod.push(kept);
            }
            frames.push(json!({"t":t,"kind":kind,"lods":per_lod,
                "markers":markers.iter().map(|n| joints[n].map(|x| round_dp(x, 6))).collect::<Vec<_>>()}));
        }
        out_clips.push(json!({"name":name,"duration":d,"loop":m["loop"].as_bool() != Some(false),"rootMotion":m["rootMotion"] == true,"frames":frames}));
    }
    Ok(json!({"every":every,"lods":lods.iter().map(|(i, n)| json!({"node":i,"name":n})).collect::<Vec<_>>(),
        "markers":markers,"clips":out_clips,"sampler":"gb-render GlbAsset (slerp rotations, linear translations, 4-influence skinning)"}))
}

/// Surface strain on every LOD at each clip's keys: per triangle, the largest
/// and smallest edge length ratio to rest, grouped by the bone that leads the
/// triangle's vertices. `bones` limits the report to those bones' skin. With
/// `before`, also compares each LOD's skin weights with an earlier build.
pub fn deformation(glb: &GlbAsset, clips: Option<Vec<String>>, bones: Option<&[String]>, before: Option<&GlbAsset>) -> Result<Value> {
    let names = clips.unwrap_or_else(|| glb.animation_names());
    let mut lods_out = vec![];
    for (lod, (_, lod_name)) in glb.mesh_nodes().iter().enumerate() {
        let (skin_names, joints, weights) = lod_skin(glb, lod)?;
        let dominant: Vec<String> = joints.iter().zip(&weights).map(|(js, ws)| {
            let k = (0..4).max_by(|&a, &b| ws[a].total_cmp(&ws[b])).unwrap();
            skin_names.get(js[k]).cloned().unwrap_or_default()
        }).collect();
        let rest = glb.scene(lod, None, 0., false)?;
        let flat = |s: &gb_render::scene::Scene| -> (Vec<V3>, Vec<[usize; 3]>) {
            let (mut p, mut t, mut base) = (vec![], vec![], 0);
            for m in &s.meshes {
                p.extend(m.positions.chunks(3).map(|c| [c[0] as f64, c[1] as f64, c[2] as f64]));
                t.extend(m.indices.chunks(3).map(|c| [base + c[0] as usize, base + c[1] as usize, base + c[2] as usize]));
                base += m.positions.len() / 3;
            }
            (p, t)
        };
        let (rp, tris) = flat(&rest);
        // Triangle owner: the bone leading most of its corners.
        let owner: Vec<String> = tris.iter().map(|t| {
            let (a, b, c) = (&dominant[t[0]], &dominant[t[1]], &dominant[t[2]]);
            if b == c { b.clone() } else { a.clone() }
        }).collect();
        let keep: Vec<usize> = (0..tris.len()).filter(|&i| bones.is_none_or(|b| b.iter().any(|x| *x == owner[i]))).collect();
        let area = |p: &[V3], t: &[usize; 3]| 0.5 * len(cross(sub(p[t[1]], p[t[0]]), sub(p[t[2]], p[t[0]])));
        let rest_area: Vec<f64> = tris.iter().map(|t| area(&rp, t)).collect();
        // Area scale sqrt(A / A_rest) of each kept triangle at every key, by owner bone.
        let mut scales: BTreeMap<String, Vec<(f64, usize, f64)>> = BTreeMap::new();
        for (ci, name) in names.iter().enumerate() {
            for t in key_times(glb, name)? {
                let (p, _) = flat(&glb.scene(lod, Some(name), t, false)?);
                for &i in &keep {
                    if rest_area[i] < 1e-12 { continue; }
                    scales.entry(owner[i].clone()).or_default().push(((area(&p, &tris[i]) / rest_area[i]).sqrt(), ci, t));
                }
            }
        }
        let pct = |v: &mut Vec<(f64, usize, f64)>, q: f64| -> (f64, usize, f64) {
            v.sort_by(|a, b| a.0.total_cmp(&b.0));
            v[((v.len() - 1) as f64 * q).round() as usize]
        };
        let mut per_bone: BTreeMap<String, Value> = BTreeMap::new();
        let (mut worst, mut least) = (1f64, 1f64);
        for (bone, v) in scales.iter_mut() {
            if v.is_empty() { continue; }
            let hi = pct(v, 0.99);
            let lo = pct(v, 0.01);
            let (max, min) = (v.last().unwrap().0, v[0].0);
            worst = worst.max(hi.0);
            least = least.min(lo.0);
            per_bone.insert(bone.clone(), json!({"p99Stretch":round_dp(hi.0, 4),"p01Compression":round_dp(lo.0, 4),
                "maxStretch":round_dp(max, 4),"minCompression":round_dp(min, 4),"clip":names[hi.1],"time":round_dp(hi.2, 4),"samples":v.len()}));
        }
        let mut entry = json!({"lod":lod,"name":lod_name,"vertices":rp.len(),"triangles":tris.len(),"checkedTriangles":keep.len(),
            "p99Stretch":round_dp(worst, 4),"p01Compression":round_dp(least, 4),"bones":per_bone});
        if let Some(old) = before {
            // LOD simplification depends on the weights, so vertices are matched by
            // rest position (every LOD vertex is a dense vertex), not by index.
            let (old_names, old_joints, old_weights) = lod_skin(old, lod)?;
            let (old_rest, _) = flat(&old.scene(lod, None, 0., false)?);
            let key = |p: V3| p.map(|x| (x * 1e5).round() as i64);
            let index: HashMap<[i64; 3], usize> = old_rest.iter().enumerate().map(|(i, p)| (key(*p), i)).collect();
            let (mut matched, mut changed) = (0usize, 0usize);
            let mut touched: BTreeMap<String, f64> = BTreeMap::new();
            for v in 0..joints.len() {
                let Some(&o) = index.get(&key(rp[v])) else { continue };
                matched += 1;
                let mut map: HashMap<&str, f64> = HashMap::new();
                for k in 0..4 {
                    *map.entry(skin_names[joints[v][k]].as_str()).or_default() += weights[v][k];
                    *map.entry(old_names[old_joints[o][k]].as_str()).or_default() -= old_weights[o][k];
                }
                if map.values().map(|x| x.abs()).sum::<f64>() > 1e-3 {
                    changed += 1;
                    for (b, x) in map {
                        if x.abs() > 1e-3 { *touched.entry(b.to_owned()).or_default() += x.abs(); }
                    }
                }
            }
            entry["weightChange"] = json!({"matchedVertices":matched,"vertices":joints.len(),"changedVertices":changed,
                "bones":touched.into_iter().map(|(b, x)| (b, json!(round_dp(x, 4)))).collect::<serde_json::Map<_, _>>()});
        }
        lods_out.push(entry);
    }
    let mut report = json!({"lods":lods_out,"clips":names,"bones":bones,"units":"Triangle area scale sqrt(A / A_rest) at every GLB key (1 unchanged, >1 stretch, <1 compression). p99/p01 and extremes per owning bone; clip/time identifies the p99 sample."});
    if before.is_some() { report["weightChangeNote"] = json!("Vertices matched by rest position rounded to 0.00001 m, not LOD index. changedVertices counts summed absolute weight changes >0.001; bones sums each absolute per-vertex change >0.001."); }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::{build_asset, BuildOptions};

    fn compare(recipe: &Recipe, glb: &GlbAsset) -> Value {
        // The pre-change audit obtained its chain and compile information
        // from a dense assembly. Keep that path in this test only.
        let dense=gb_rig::assemble(recipe,&Default::default()).unwrap();
        let old=audit_using(glb,Some(recipe),Some(&dense),None,&Tolerance::default(),false).unwrap();
        let new=audit(glb,Some(recipe),None,&Tolerance::default()).unwrap();
        assert_eq!(old,new,"same exported keys, findings and authored conflicts");
        new
    }

    #[test]
    fn parent_distances_compact_actual_largest_change_and_keep_full_file_detail() {
        use gb_gltf::{Animation,Channel,Document,Joint,Material,MeshData,Track};
        let q=quat_axis_angle([0.,0.,1.],std::f64::consts::FRAC_PI_2).map(|x|x as f32);
        let times=vec![0.,0.375,1.];
        let translation=|name:&str,joint:usize,middle:f32|Animation{name:name.into(),tracks:vec![Track{
            joint,times:times.clone(),channel:Channel::Translation(vec![[1.,0.,0.],[middle,0.,0.],[1.,0.,0.]])
        }],extras:None,weights:None};
        let mesh=MeshData{name:"arm_skin".into(),
            positions:vec![0.,0.,0.,1.,0.1,0.,2.,0.,0.],
            normals:[0.,0.,1.].repeat(3),
            joints:vec![0,0,0,0,1,0,0,0,2,0,0,0],weights:[1.,0.,0.,0.].repeat(3),indices:vec![0,1,2],
            ..Default::default()};
        let bytes=Document {scene_name:"arm".into(),
            joints:vec![
                Joint{name:"root".into(),parent:None,rest:[0.;3]},
                Joint{name:"upperArm".into(),parent:Some(0),rest:[1.,0.,0.]},
                Joint{name:"forearm".into(),parent:Some(1),rest:[2.,0.,0.]}
            ],meshes:vec![mesh],material:Material::Clay{name:"clay".into(),roughness:0.85},
            animations:vec![
                Animation{name:"rotate".into(),tracks:vec![Track{joint:1,times:times.clone(),
                    channel:Channel::Rotation(vec![[0.,0.,0.,1.],q,[0.,0.,0.,1.]])}],extras:None,weights:None},
                translation("stretch",2,1.5),
                translation("shorten",2,0.25),
                translation("tiny",2,1.00005),
                translation("root_bob",1,1.75)
            ],scene_extras:None}.to_glb().unwrap();
        let glb=GlbAsset::load(&bytes).unwrap();
        let report=audit(&glb,None,None,&Tolerance::default()).unwrap();
        assert!(report["clips"].as_array().unwrap().iter().all(|c|c.get("boneDistances").is_none()));
        let distances=&report["boneDistances"];
        assert_eq!(distances["units"],"m");
        assert_eq!(distances["minimumRelativeChangePercent"],0.01);
        let rows=distances["rows"].as_array().unwrap();
        assert_eq!(rows.len(),1,"{rows:?}");
        let row=&rows[0];
        assert_eq!(row["bone"],"forearm");
        assert_eq!(row["parent"],"upperArm");
        assert_eq!(row["clip"],"shorten");
        assert_eq!(row["samples"],5);
        assert_eq!(row["rest"],1.0);
        assert_eq!(row["shortest"],0.25);
        assert_eq!(row["longest"],1.0);
        assert_eq!(row["shortestAt"],0.375);
        assert_eq!(row["longestAt"],0.0);
        assert_eq!(row["largestChange"],0.75);
        assert_eq!(row["largestAt"],0.375);
        assert_eq!(row["changePercent"],75.0);
        assert!(report.get("findings").is_none(),"distance is not a finding: {report}");
        let suppressed=audit(&glb,None,Some(["rotate","tiny","root_bob"].map(str::to_owned).to_vec()),&Tolerance::default()).unwrap();
        assert!(suppressed.get("boneDistances").is_none());

        // The explicit output file retains per-clip evidence (including the
        // filtered root/tiny rows) while the inline result is still compact.
        let dir=gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
        let input=dir.path().join("source.glb");
        let out=dir.path().join("audit.json");
        std::fs::write(&input,&bytes).unwrap();
        let run=|dest:&std::path::Path|crate::cmd::dispatch(&["motion".into(),"audit".into(),
            input.display().to_string(),"--out".into(),dest.display().to_string()]);
        let mut compact=run(&out).unwrap();
        assert_eq!(compact["detailFile"],out.display().to_string());
        compact.as_object_mut().unwrap().remove("detailFile");
        assert_eq!(compact,report);
        let full:Value=serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
        assert_eq!(full["boneDistances"],report["boneDistances"]);
        let clips=full["clips"].as_array().unwrap();
        let find=|name:&str|clips.iter().find(|c|c["clip"]==name).unwrap();
        assert!(find("rotate").get("boneDistances").is_none());
        assert_eq!(find("root_bob")["boneDistances"]["rows"][0]["bone"],"upperArm");
        assert_eq!(find("root_bob")["boneDistances"]["rows"][0]["longest"],1.75);
        assert!((find("tiny")["boneDistances"]["rows"][0]["longest"].as_f64().unwrap()-1.00005).abs()<1e-6);
        assert_eq!(find("stretch")["boneDistances"]["rows"][0]["longest"],1.5);
        assert_eq!(find("shorten")["boneDistances"]["rows"][0]["shortest"],0.25);
        let error=run(&input).unwrap_err();
        let d=error.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!(d.code,"motion.auditOutputAlias");
        assert_eq!(d.path,"--out");assert_eq!(d.id,input.display().to_string());
        assert_eq!(std::fs::read(&input).unwrap(),bytes);
        let recipe=dir.path().join("recipe.json");
        std::fs::write(&recipe,b"{}").unwrap();
        let alias=dir.path().join(".").join("recipe.json");
        let error=crate::cmd::dispatch(&["motion".into(),"audit".into(),input.display().to_string(),
            "--recipe".into(),recipe.display().to_string(),"--out".into(),alias.display().to_string()]).unwrap_err();
        let d=error.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!(d.code,"motion.auditOutputAlias");assert_eq!(d.path,"--out");
        assert_eq!(d.id,recipe.display().to_string());
        assert_eq!(std::fs::read(&recipe).unwrap(),b"{}".to_vec());
    }

    #[test]
    fn parent_distance_measures_authored_native_slide_without_grading_it() {
        let mut raw=crate::ops::new_recipe("slide","blank").unwrap();
        raw["clay"]["voxel"]=json!(0.02);
        raw["scale"]=json!({"metersPerUnit":1.0});
        raw["parts"]=json!([{"uid":"slider","part":"prims","orient":"surface",
            "mount":{"bind":["r0","r1",0.5],"theta":90},
            "params":{"slide":{"axis":[0,1,0],"range":[0,0.15]},
                "shapes":[{"type":"plate","length":0.2,"width":0.05}]}}]);
        raw["motion"]=json!({"include":["slide"],"clips":{"slide":{"length":1,"loop":false,"ground":false,
            "tracks":{"bone:slider.slide":[[0,0],[0.5,0.12],[1,0]]}}}});
        let recipe=Recipe::from_value(raw).unwrap();
        let built=build_asset(&recipe,&BuildOptions{texture:64,ao_rays:4,triangles:vec![3000],..Default::default()}).unwrap();
        let glb=GlbAsset::load(&built.glb).unwrap();
        let report=audit_detail(&glb,None,None,&Tolerance::default(),true).unwrap();
        let entry=&report["clips"][0];
        let row=entry["boneDistances"]["rows"].as_array().unwrap().iter()
            .find(|x|x["bone"]=="slider").expect("authored slide changes parent distance");
        let rest=glb.joint_positions(None,0.).unwrap();
        let bone=row["node"].as_u64().unwrap() as usize;
        let parent=row["parentNode"].as_u64().unwrap() as usize;
        assert!((row["rest"].as_f64().unwrap()-len(sub(rest[bone].1,rest[parent].1))).abs()<1e-10);
        for (distance,time) in [("shortest","shortestAt"),("longest","longestAt")] {
            let posed=glb.joint_positions(Some("slide"),row[time].as_f64().unwrap()).unwrap();
            assert!((row[distance].as_f64().unwrap()-len(sub(posed[bone].1,posed[parent].1))).abs()<1e-10);
        }
        assert!(row["longest"].as_f64().unwrap()-row["shortest"].as_f64().unwrap()>1e-4);
        assert!(report.get("findings").is_none(),"intended slide is a measurement, not a finding: {report}");
    }

    #[test]
    fn spineless_forked_supports_keep_unique_labels_and_shared_bone_fallback() {
        // Three actual authored supports share one proximal joint. The third
        // branch must not restore an arbitrary label after the first conflict.
        let mut raw = json!({"format":"globberator.recipe",
            "body":{"part":"radial_body","params":{"arms":2,"rigid":true,"shapes":[
                {"type":"ellipsoid","center":[0,0,0],"radii":[0.16,0.09,0.16]},
                {"type":"cone","blend":0.05,"a":[0,0,0],"b":[0.36,0,0],"r":[0.08,0.035]},
                {"type":"cone","blend":0.05,"a":[0,0,0],"b":[-0.36,0,0],"r":[0.08,0.035]}
            ]}},
            "scale":{"metersPerUnit":1.0},
            "skeleton":{"joints":[
                {"id":"shared","parent":"core","at":[0,-0.07,0],"radius":0.04},
                {"id":"ornament","parent":"core","at":[0,0.12,0],"radius":0.04}
            ]}});
        let joints = raw["skeleton"]["joints"].as_array_mut().unwrap();
        for (suffix, x) in [("a",-0.08),("b",0.),("c",0.08)] {
            let branch = format!("branch_{suffix}");
            let foot = format!("foot_{suffix}");
            joints.push(json!({"id":branch,"parent":"shared","at":[x,-0.08,0.03],"radius":0.04}));
            joints.push(json!({"id":foot,"parent":branch,"at":[0,-0.08,0.02],"radius":0.04,
                "contacts":{"heel":[0,-0.04,-0.02],"sole":[0,-0.04,0],"toe":[0,-0.04,0.02]}}));
        }
        let recipe = Recipe::from_value(raw).unwrap();
        let draft = gb_rig::asset::draft(&recipe.expanded().unwrap()).unwrap();
        assert!(draft.layout.spine.is_none());
        assert_eq!(draft.vertex_count(),0);
        let declared = draft.layout.skeleton.support_chains();
        assert_eq!(declared.len(),3);
        assert!(declared.iter().all(|c|c[0].name=="shared" && c.len()==3));
        let found = chains(Some(&draft),Some(&recipe)).unwrap();
        assert!(!found.of.contains_key("shared"), "shared joint must fall back to its actual bone name");
        assert!(!found.of.contains_key("ornament"), "an arbitrary joint is not a support");
        for suffix in ["a","b","c"] {
            let branch = format!("branch_{suffix}");
            let foot = format!("foot_{suffix}");
            assert_eq!(found.of.get(&branch), Some(&foot));
            assert_eq!(found.of.get(&foot), Some(&foot));
        }
    }

    #[test]
    fn exported_bind_audit_matches_dense_reference_without_building_skin() {
        let mut hinged=crate::bodies::walker("hinged");
        for limb in hinged["limbs"].as_array_mut().unwrap().iter_mut().filter(|l|l["uid"]!="tail") {
            let spans:Vec<V3>=serde_json::from_value(limb["segments"].clone()).unwrap();
            limb["articulation"]["joints"]=json!(spans.windows(2).map(|w|
                json!({"axis":norm(cross(w[0],w[1])),"bend":[0,150]})).collect::<Vec<_>>());
        }
        hinged["expectations"]["clips"]=json!([]);
        hinged["motion"]=json!({"include":["hinge"],"clips":{"hinge":{"from":"rest","ground":false,"length":1.,"ops":[{"op":"compress","limb":"fore_L","amount":0.2}]}}});
        for (raw,clip) in [(crate::bodies::walker("walker"),"walk"),(crate::bodies::flyer("flyer"),"flap"),(crate::bodies::swimmer("swimmer"),"cruise"),(hinged,"hinge")] {
            let recipe=Recipe::from_value(raw).unwrap();
            let built=build_asset(&recipe,&BuildOptions{clips:Some(vec![clip.into()]),texture:128,triangles:vec![6000,2500],..Default::default()}).unwrap();
            let mut glb=GlbAsset::load(&built.glb).unwrap();
            let (draft,fallback)=audit_asset(&glb,&recipe).unwrap();
            assert!(fallback.is_none(),"matching native bind for {clip}: {fallback:?}");
            assert_eq!(draft.vertex_count(),0,"no skin build for hinge metadata");
            compare(&recipe,&glb);
            if clip!="hinge" {continue;}
            // Seed a faulty emitted hinge rotation, not a faulty recipe. All
            // measured findings must still match the dense reference path.
            let animation=&glb.glb.json["animations"][0];
            let node=glb.glb.json["nodes"].as_array().unwrap().iter().position(|n|n["name"]=="fore_lower_L").unwrap();
            let channel=animation["channels"].as_array().unwrap().iter().find(|c|c["target"]["node"]==node&&c["target"]["path"]=="rotation").unwrap();
            let sampler=&animation["samplers"][channel["sampler"].as_u64().unwrap() as usize];
            let acc=&glb.glb.json["accessors"][sampler["output"].as_u64().unwrap() as usize];
            let view=&glb.glb.json["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
            let start=view["byteOffset"].as_u64().unwrap_or(0) as usize + acc["byteOffset"].as_u64().unwrap_or(0) as usize;
            let count=acc["count"].as_u64().unwrap() as usize;
            let chain=chains(Some(&draft),Some(&recipe)).unwrap();
            let axis=chain.hinges.iter().find(|h|h.2=="fore_lower_L").unwrap().4;
            let q=quat_axis_angle(axis,(-130f64).to_radians()).map(|v|v as f32);
            for frame in glb.glb.bin[start..start+count*16].chunks_exact_mut(16) {
                for (to,v) in frame.chunks_exact_mut(4).zip(q){to.copy_from_slice(&v.to_le_bytes());}
            }
            let faulty=compare(&recipe,&glb);
            assert!(faulty["findings"].as_array().unwrap().iter().any(|f|f["kind"]=="reversedAxis"||f["kind"]=="jointLimit"),"seeded emitted hinge fault: {faulty}");
            for finding in faulty["findings"].as_array().unwrap().iter().filter(|f| f["kind"]=="reversedAxis" || f["kind"]=="jointLimit") {
                assert!(faulty["findingMeaning"][finding["kind"].as_str().unwrap()].as_str().unwrap().contains("limitDeg"));
            }
            assert!(faulty["note"].as_str().unwrap().contains("No continuous guarantee") || faulty["note"].as_str().unwrap().contains("no continuous guarantee"));
            // Conflicts belong to the recipe even when the mismatched clip
            // could not have been built at all.
            let mut conflict=recipe.clone();
            conflict.0["motion"]["clips"]["clash"]=json!({"length":1.,"ops":[
                {"id":"a","op":"compress","limb":"fore_L","amount":0.5,"start":0.2,"end":0.6},
                {"id":"b","op":"oscillate","chain":"fore_L","axis":"bend","amp":10,"start":0.4,"end":0.9}
            ]});
            let report=compare(&conflict,&glb);
            assert!(report["findings"].as_array().unwrap().iter().any(|f|f["kind"]=="conflict"&&f["clip"]=="clash"));
            // A changed/unbuilt skin hold cannot establish dense target
            // eligibility from a simplified GLB. Preserve error semantics.
            let mut hold=recipe.clone();
            hold.0["motion"]["clips"]["hold"]=json!({"length":1.,"ops":[
                {"op":"hold","bone":"fore_paw_L","to":"skin:not_a_region"}
            ]});
            let dense=gb_rig::assemble(&hold,&Default::default()).unwrap();
            let old=audit_using(&glb,Some(&hold),Some(&dense),None,&Tolerance::default(),false).unwrap_err();
            let new=audit(&glb,Some(&hold),None,&Tolerance::default()).unwrap_err();
            assert_eq!(format!("{old:#}"),format!("{new:#}"));
            // An export lacking one of the named chain joints must not panic
            // or silently certify the authored chain.
            for missing_name in ["fore_upper_L","fore_lower_L","fore_pastern_L"] {
                let mut missing=GlbAsset::load(&built.glb).unwrap();
                let n=missing.glb.json["nodes"].as_array_mut().unwrap().iter_mut().find(|n|n["name"]==missing_name).unwrap();
                n["name"]=json!(format!("missing_{missing_name}"));
                let missing=GlbAsset::from_glb(missing.glb).unwrap();
                let report=audit(&missing,Some(&recipe),None,&Tolerance::default()).unwrap();
                assert_eq!(report["recipeRig"]["source"],"dense recipe fallback");
                assert!(report.get("clean").is_none(),"no aggregate verdict: {report}");
                assert!(report.get("findings").is_none(),"no selected witness: {report}");
                assert!(report["unmeasuredRecipeChains"].as_array().unwrap().iter().any(|r|
                    r["clip"]=="hinge" && r["chain"]=="fore_L" && r["joint"]=="fore_lower_L" && r["missingJoints"]==json!([missing_name])));
            }
            // An actual measured fault still remains when a separate chain
            // cannot be measured. Incomplete is not a blanket clearance.
            let n=glb.glb.json["nodes"].as_array_mut().unwrap().iter_mut().find(|n|n["name"]=="fore_upper_R").unwrap();
            n["name"]=json!("missing_fore_upper_R");
            let partial=GlbAsset::from_glb(glb.glb).unwrap();
            let report=audit(&partial,Some(&recipe),None,&Tolerance::default()).unwrap();
            assert!(report.get("clean").is_none(),"no aggregate verdict: {report}");
            assert_eq!(report["findings"],faulty["findings"],"measured failure survives");
            assert!(report["unmeasuredRecipeChains"].as_array().unwrap().iter().any(|r|
                r["chain"]=="fore_R" && r["missingJoints"]==json!(["fore_upper_R"])));
        }
    }
}

// BEGIN RESULT FACTS
pub(crate) fn result_facts(command: &str) -> &'static [(&'static str, &'static str)] {
    match command {
        "motion audit" => &[
            ("floorSurface", "Signed minimum LOD0 vertex Y per dominant chain at grounded keys, midpoints and ground moments, with sampled time, vertex and depth below the reference plane (m); null chain/bone means unknown ownership."),
            ("affectedChains", "Per floor finding, deepest sampled vertex and dominant bone per affected chain, depth and worst time; count affected keys (or one midpoint), not vertices."),
            ("againstRoot", "World-space slip distance relative to root travel (dimensionless ratio and direction cosine)."),
            ("betweenKeyCrossing", "Grounded LOD0 midpoint below crossing tolerance while both bounding keys are clear; not continuous clearance."),
            ("supportMeasurements", "Raw selected support marker slide and sink in metres, rolling anchor minimum movement, 60 Hz plus keys/ground boundaries; unknown values null, not continuous clearance."),
            ("conflict", "Multiple ambiguous recipe operation/track writes reported from recipe analysis, even if build refuses them."),
            ("rootLikeSupportTravel", "At least two planted supports travel with root, direction cosine >0.9 and ratio >=0.6 and <1.4, beyond slip tolerance. Measured travel pattern, no attribution of cause."),
            ("groundSupports", "Exported support metadata identifies actual leg/heel-toe chains and points; older/external files can infer from usable timed footfall or paired heel/toe evidence, not arbitrary sockets."),
            ("rootComparison", "Single support showing root-like travel: measured distance ratio and direction cosine, not attribution of cause."),
            ("jointLimit", "Signed hinge bend outside authored range by more than limitDeg (degrees)."),
            ("keyPenetration", "Run of grounded LOD0 animation keys deeper than floor crossing tolerance (depth m, time s)."),
            ("reversedAxis", "One-sided signed hinge bends opposite declared direction beyond limitDeg degrees."),
            ("unmeasuredRecipeChains", "Recipe declares chain absent from export; coverage missing, not clear."),
            ("unmeasuredSupportClips", "Ground-support clips lack usable support-marker evidence; root travel still measured, stride/speed unmeasured."),
            ("markerDrift", "Per-marker maximum measured support drift (m) during firm support; null without measured coverage."),
            ("boneDistances", "Largest sampled absolute change from rest per exported joint across selected clips; nearest ancestor, rest and sampled shortest/longest separations (m), exact sample times (s) and clip. Parent-root links and changes below 0.01% of rest length omitted in the concise reply; --out preserves full per-clip detail beyond representation roundoff. Measurement only."),
        ],
        "motion deform" => &[
            ("p01Compression", "First percentile of sqrt(posed triangle area/rest area) by owning bone at GLB keys, dimensionless; 1 unchanged, <1 compression."),
            ("p99Stretch", "99th percentile of sqrt(posed triangle area/rest area) by owning bone at keys, dimensionless; 1 unchanged, >1 stretch (not directional edge strain)."),
            ("weightChange", "With --against, rest-position matching of LOD vertices; changed count if sum of absolute bone-weight differences >0.001; bone totals of differences >0.001."),
            ("maxTimeShift", "With --like, largest absolute time difference (seconds) between earlier diagnosis keys and matched current samples."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
