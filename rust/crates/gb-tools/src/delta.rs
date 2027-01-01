//! What changed between two checked builds: gates, flags, meshes and clips.
use anyhow::{bail, Context, Result};
use gb_core::json as j;
use gb_gltf::Glb;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// A growth below this share of the earlier size is the same finding.
const WORSE: f64 = 0.1;

/// The build report a user points at: the file, or the folder it was written to.
pub fn report_path(at: &Path) -> Result<PathBuf> {
    if gb_core::file_access::is_file(at) { return Ok(at.to_path_buf()); }
    let mut found: Vec<PathBuf> = gb_core::file_access::read_dir(at).with_context(|| at.display().to_string())?
        .filter_map(|e| Some(e.ok()?.path())).filter(|p| p.to_string_lossy().ends_with(".report.json")).collect();
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => bail!("{} holds no *.report.json; point at the folder or report of an earlier check", at.display()),
        _ => bail!("{} holds several reports; name one", at.display()),
    }
}

/// A checked build: its report and the GLB beside it.
pub struct Checked { report: Value, glb: Vec<u8> }

impl Checked {
    /// A check to compare with. It has to have a result for everything.
    pub fn baseline(at: &Path) -> Result<Self> {
        let c = Self::load(at)?;
        if c.report["gates"]["complete"] != true { bail!("{} doesn't have a result for every check, so it can't be compared with; run check on it with --only all first", at.display()); }
        Ok(c)
    }

    /// Any checked build, such as the one just made, which may have failed early.
    pub fn load(at: &Path) -> Result<Self> {
        let path = report_path(at)?;
        let report: Value = serde_json::from_str(&gb_core::file_access::read_to_string(&path)?).with_context(|| format!("{} is not valid JSON", path.display()))?;
        if report["gates"]["gates"].is_null() { bail!("{} comes from a build without checks; run check on it with --only all first", path.display()); }
        let glb = path.with_file_name(report["glb"].as_str().context("the report names no GLB")?);
        Ok(Checked { glb: gb_core::asset_io::read(&glb, gb_core::asset_io::GLB_BYTES).with_context(|| glb.display().to_string())?, report })
    }
}

/// What a flag is about, without the numbers that move with every edit.
fn identity(f: &Value) -> String {
    // A layer is one finding, wherever in the clips it is worst.
    if let Some(l) = f["layer"].as_str() { return format!("layer|{l}"); }
    // Exported overlap is about two parts. The bones at its deepest point move with every edit.
    if f["metric"] == "exported touch maximum" { return format!("overlap|{}|{}", f["clip"].as_str().unwrap_or(""), f["group"]); }
    ["source", "kind", "clip", "bone", "parent", "into", "with", "pose", "piece", "link", "issue"].iter().map(|k| f[*k].as_str().unwrap_or("")).collect::<Vec<_>>().join("|")
}

/// How bad a flag is: its severity, its largest measure, then how many it counts.
fn size(f: &Value) -> (u8, f64, u64) {
    let rank = match f["severity"].as_str() { Some("error") => 3, Some("warning") => 2, Some("info") => 1, _ => 0 };
    let mut most = ["depthOfHeight", "reachOfHeight", "volume", "folded", "stretchRatio", "depth", "gap"].iter().filter_map(|k| f[*k].as_f64()).map(f64::abs).fold(0.0, f64::max);
    // A smaller compression ratio is a deeper pinch.
    if let Some(r) = f["areaRatio"].as_f64() { most = most.max(1.0 - r); }
    (rank, most, f["cutting"].as_u64().unwrap_or(0) + f["steep"].as_u64().unwrap_or(0))
}

fn flags(before: &Value, after: &Value, untested: &[Value]) -> Value {
    let group = |r: &Value| {
        let mut m: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        for f in j::arr(r, "flags") { m.entry(identity(f)).or_default().push(f.clone()); }
        for v in m.values_mut() { v.sort_by(|a, b| size(b).partial_cmp(&size(a)).unwrap_or(std::cmp::Ordering::Equal)); }
        m
    };
    let (old, new) = (group(before), group(after));
    let (mut added, mut worse, mut cleared, mut same) = (vec![], vec![], vec![], 0usize);
    for key in old.keys().chain(new.keys()).collect::<BTreeSet<_>>() {
        let none = vec![];
        let (a, b) = (old.get(key).unwrap_or(&none), new.get(key).unwrap_or(&none));
        for i in 0..a.len().max(b.len()) {
            match (a.get(i), b.get(i)) {
                (None, Some(f)) => added.push(f.clone()),
                (Some(f), None) if !f["declaration"].is_null() && untested.iter().any(|r| r["clip"] == f["clip"]) => {}
                (Some(f), None) => cleared.push(f["look"].clone()),
                (Some(x), Some(y)) => {
                    let ((rx, sx, nx), (ry, sy, ny)) = (size(x), size(y));
                    if ry > rx || ry == rx && (sy > sx * (1.0 + WORSE) + 1e-6 || ny > nx) {
                        let mut f = y.clone();
                        f["was"] = x["look"].clone();
                        worse.push(f);
                    } else { same += 1; }
                }
                (None, None) => {}
            }
        }
    }
    for l in [&mut added, &mut worse] { l.sort_by(|a, b| size(b).partial_cmp(&size(a)).unwrap_or(std::cmp::Ordering::Equal)); }
    json!({"new": added, "worse": worse, "cleared": cleared, "unchanged": same})
}

fn failed(report: &Value) -> BTreeSet<String> {
    j::arr(&report["gates"], "gates").iter().filter(|g| g["pass"] != true && g["status"] != "not tested").filter_map(|g| g["gate"].as_str().map(String::from)).collect()
}

/// The gates a report fails, with their detail.
pub fn failures(report: &Value) -> Vec<Value> {
    j::arr(&report["gates"], "gates").iter().filter(|g| g["pass"] != true).cloned().collect()
}

/// A fingerprint of each mesh and clip, and of the rest skeleton. Bones are
/// read by name, so renumbered nodes or joint slots are not a change, and a
/// new parent, binding or bind pose is.
struct Content { meshes: BTreeMap<String, String>, clips: BTreeMap<String, String>, skeleton: String }

fn content(bytes: &[u8]) -> Result<Content> {
    let glb = Glb::parse(bytes)?;
    let nodes = j::arr(&glb.json, "nodes");
    let name=|i:&Value|->Result<String>{Ok(Glb::referenced(&glb.json,"nodes",i,"delta node")?["name"].as_str().unwrap_or("").to_owned())};
    let data = |h: &mut Sha256, accessor: &Value| -> Result<()> {
        if let Some(a) = accessor.as_u64() { for v in glb.read(a as usize)?.0 { h.update(v.to_le_bytes()); } }
        Ok(())
    };
    let mut meshes = BTreeMap::new();
    for (mi, m) in j::arr(&glb.json, "meshes").iter().enumerate() {
        let mut h = Sha256::new();
        // The bones behind the joint slots its vertices name.
        let skin=nodes.iter().find(|n|n["mesh"]==mi).and_then(|n|n.get("skin")).map(|s|Glb::referenced(&glb.json,"skins",s,"delta mesh skin")).transpose()?;
        let bones=skin.map(|s|j::arr(s,"joints").iter().map(name).collect::<Result<Vec<String>>>()).transpose()?.unwrap_or_default();
        // How much of each shape is on at rest.
        if let Some(w) = m.get("weights") { h.update(w.to_string()); }
        for p in j::arr(m, "primitives") {
            data(&mut h, &p["indices"])?;
            for (k, a) in p["attributes"].as_object().into_iter().flatten() {
                if bones.is_empty() || !(k.starts_with("JOINTS_") || k.starts_with("WEIGHTS_")) { h.update(k); data(&mut h, a)?; }
            }
            // The shapes the skin can take, by what they move.
            for (i, t) in j::arr(p, "targets").iter().enumerate() {
                h.update(format!("shape {}", m["extras"]["targetNames"][i]));
                for (k, a) in t.as_object().into_iter().flatten() { h.update(k); data(&mut h, a)?; }
            }
            if bones.is_empty() { continue; }
            let mut held: Vec<Vec<(&str, f64)>> = vec![];
            for set in 0.. {
                let (Some(js), Some(ws)) = (p["attributes"][format!("JOINTS_{set}")].as_u64(), p["attributes"][format!("WEIGHTS_{set}")].as_u64()) else { break };
                let (count,width)=glb.shape(js as usize)?;
                anyhow::ensure!(width==4 && glb.shape(ws as usize)?==(count,4),"mesh {mi}: invalid joint/weight accessor shape");
                glb.require_unsigned(js as usize,"mesh joints")?;
                let (js, ws) = (glb.read(js as usize)?.0, glb.read(ws as usize)?.0);
                anyhow::ensure!(set==0 || held.len()==js.len()/4,"mesh {mi}: joint sets have different vertex counts");
                held.resize(js.len()/4,vec![]);
                for (i, (&slot, &w)) in js.iter().zip(&ws).enumerate() { if w != 0.0 { held[i / 4].push((bones.get(slot as usize).with_context(||format!("mesh {mi}: missing skin joint {slot}"))?.as_str(),w)); } }
            }
            for mut v in held {
                v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                for (bone, w) in v { h.update(bone); h.update([0]); h.update(w.to_le_bytes()); }
                h.update(";");
            }
        }
        meshes.insert(m["name"].as_str().unwrap_or("").to_string(), format!("{:x}", h.finalize()));
    }
    let mut clips = BTreeMap::new();
    for a in j::arr(&glb.json, "animations") {
        let mut tracks = BTreeMap::new();
        for c in j::arr(a, "channels") {
            let s=Glb::referenced(a,"samplers",&c["sampler"],"delta animation sampler")?;
            let mut h = Sha256::new();
            h.update(s["interpolation"].as_str().unwrap_or("LINEAR"));
            data(&mut h, &s["input"])?;
            data(&mut h, &s["output"])?;
            tracks.insert(format!("{}.{}", name(&c["target"]["node"])?, c["target"]["path"].as_str().unwrap_or("")), format!("{:x}", h.finalize()));
        }
        clips.insert(a["name"].as_str().unwrap_or("").to_string(), format!("{tracks:?}"));
    }
    let (parents,_)=gb_gltf::hierarchy(&glb.json,None)?;
    let parent:Vec<_>=parents.iter().map(|p|p.and_then(|i|nodes[i]["name"].as_str()).unwrap_or("").to_owned()).collect();
    let mut rows: Vec<String> = nodes.iter().zip(&parent)
        .map(|(n, p)| format!("{p:?} {}", ["name", "translation", "rotation", "scale", "matrix"].map(|k| n[k].to_string()).join(" "))).collect();
    for s in j::arr(&glb.json, "skins") {
        let bind=s.get("inverseBindMatrices").map(|a|{let(id,n)=glb.require_shape(a,16,None,"delta inverse bind matrices")?;
            anyhow::ensure!(n>=j::arr(s,"joints").len(),"delta skin has too few inverse bind matrices");glb.read(id)}).transpose()?.map_or(vec![],|x|x.0);
        for (i, joint) in j::arr(s, "joints").iter().enumerate() { rows.push(format!("bind {:?} {:?}", name(joint)?, bind.get(16 * i..16 * i + 16))); }
    }
    rows.sort();
    let rest = Sha256::new().chain_update(rows.join("\n"));
    Ok(Content { meshes, clips, skeleton: format!("{:x}", rest.finalize()) })
}

fn changed(a: &BTreeMap<String, String>, b: &BTreeMap<String, String>) -> Value {
    let mut out = Map::new();
    let mut put = |k: &str, v: Vec<&String>| if !v.is_empty() { out.insert(k.into(), json!(v)); };
    put("changed", b.iter().filter(|(k, v)| a.get(*k).is_some_and(|x| x != *v)).map(|x| x.0).collect());
    put("added", b.keys().filter(|k| !a.contains_key(*k)).collect());
    put("removed", a.keys().filter(|k| !b.contains_key(*k)).collect());
    Value::Object(out)
}

/// New, worse and cleared findings, and which meshes and clips differ.
/// Failures both builds share are listed too, so they are never hidden.
/// What a check never looked for is not fixed, so an incomplete check is not
/// compared at all.
pub fn compare(before: &Checked, after: &Checked) -> Result<Value> {
    // A limit this build didn't test is not fixed, and neither is its finding.
    let untested: Vec<Value> = j::arr(&after.report["diagnostics"]["declaredDeformations"], "rules").iter().filter(|r| r["pass"].is_null()).cloned().collect();
    if after.report["gates"]["complete"] != true {
        let without: Vec<&str> = crate::checks::CHECKS.iter().filter(|c| c.always && after.report["checks"][c.name]["result"] == "not run").map(|c| c.name).collect();
        let mut out = json!({"notCompared": "this version doesn't have a result for every check, so what is missing can't be called fixed; see failures", "without": without});
        if !untested.is_empty() { out["untestedRules"] = json!(untested); }
        return Ok(out);
    }
    // A clip this build left out was not measured, so nothing about it is
    // fixed or cleared. Everything both builds measured is still compared.
    let intent: Vec<_>=j::arr(&after.report,"notRun").iter().filter(|r|
        r["path"].as_str().is_some_and(|p|!p.starts_with("/expectations/deformations/"))).cloned().collect();
    let named=|c:&Checked|content(&c.glb).map_err(|e|anyhow::anyhow!("{}: {e:#}",c.report["glb"].as_str().unwrap_or("GLB")));
    let (a,b)=(named(before)?,named(after)?);
    // Use the actual animations, not just declared ground/hold intent:
    // an airborne clip can have overlap or strain findings too.
    let unbuilt = |clip: &Value| clip.as_str().is_some_and(|c| a.clips.contains_key(c) && !b.clips.contains_key(c));
    let omitted = a.clips.keys().any(|c| !b.clips.contains_key(c));
    // Named-only diagnostics can be present in either complete report.
    // Their absence on the other side is not evidence of a new or fixed fault.
    let measured = |r: &Value, n: &str| r["checks"][n]["result"].as_str().is_some_and(|s| s != "not run");
    let uncompared: Vec<&str> = ["bend", "rebuild"].into_iter().filter(|&n|
        measured(&before.report,n) != measured(&after.report,n)).collect();
    let (mut old, mut new) = (failed(&before.report), failed(&after.report));
    if uncompared.contains(&"rebuild") {
        old.remove("deterministic build");
        new.remove("deterministic build");
    }
    let settled = |g: &&String| match g.as_str() {
        "declared deformations stay in their limits" => untested.is_empty(),
        "reference" => after.report["reference"].is_object(),
        g if g.starts_with("planted feet") || g == "holds" => !omitted && !intent.iter().any(|r| r["check"] == "ground"),
        // These aggregate gates also examine motion. With a clip missing,
        // a prior failure may have been on that clip rather than repaired.
        g if g.starts_with("clips exist") || ["membranes","connections"].contains(&g) => !omitted,
        _ => true,
    };
    let nothing = |v: &Value| v.as_object().is_some_and(Map::is_empty);
    let (meshes, clips) = (changed(&a.meshes, &b.meshes), changed(&a.clips, &b.clips));
    let mut earlier = json!({"flags": before.report["flags"]});
    let mut later = json!({"flags": after.report["flags"]});
    let comparable = |f: &Value| !uncompared.contains(&"bend") ||
        !matches!(f["source"].as_str(), Some("rom" | "restFusion"));
    if let Some(f) = earlier["flags"].as_array_mut() { f.retain(|f| !unbuilt(&f["clip"]) && comparable(f)); }
    if let Some(f) = later["flags"].as_array_mut() { f.retain(comparable); }
    let flags = flags(&earlier, &later, &untested);
    let quiet = ["new", "worse", "cleared"].iter().all(|k| flags[*k].as_array().is_some_and(Vec::is_empty));
    let skeleton = a.skeleton != b.skeleton;
    let same = old == new && quiet && !skeleton && nothing(&meshes) && nothing(&clips);
    let mut out = json!({"same": same,
        "gates": {"newlyFailing": new.difference(&old).collect::<Vec<_>>(), "stillFailing": new.intersection(&old).collect::<Vec<_>>(), "fixed": old.difference(&new).filter(settled).collect::<Vec<_>>()},
        "flags": flags, "meshes": meshes, "clips": clips, "skeletonChanged": skeleton});
    if !untested.is_empty() { out["untestedRules"] = json!(untested); }
    if !intent.is_empty() { out["untestedIntent"] = json!(intent); }
    if !uncompared.is_empty() { out["uncomparedChecks"] = json!(uncompared); }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warnings_about_loops_are_compared_loop_by_loop() {
        let report = |rows: Value| json!({"flags": crate::gates::link_flags(&json!([{"name": "bite", "links": rows}]))});
        let open = |gap: f64| json!({"gap": gap, "open": true, "time": 0.5});
        let before = report(json!({"left": open(0.02), "right": {"gap": 0.0}}));
        let change = |rows: Value| { let d = flags(&before, &report(rows), &[]); ["new", "worse", "cleared"].map(|k| d[k].as_array().unwrap().len()) };
        assert_eq!(change(json!({"left": open(0.02), "right": {"gap": 0.0}})), [0, 0, 0]);
        // The other loop opens, the same one opens further, or it flips instead.
        assert_eq!(change(json!({"left": {"gap": 0.0}, "right": open(0.02)})), [1, 0, 1]);
        assert_eq!(change(json!({"left": open(0.05), "right": {"gap": 0.0}})), [0, 1, 0]);
        assert_eq!(change(json!({"left": {"gap": 0.0, "flipped": true}, "right": {"gap": 0.0}})), [1, 0, 1]);
    }

    /// Two bones in one place, a third that hangs from one of them, and a
    /// triangle held by the second.
    fn rig(order: [&str; 4], third_on: &str, held_by: &str, bind: f32) -> Content {
        use gb_gltf::{Document, Joint, Material, MeshData};
        let at = |n: &str| order.iter().position(|x| *x == n).unwrap();
        let joints = order.iter().map(|n| Joint { name: n.to_string(), rest: if *n == "third" { [0., 1., 0.] } else { [0.; 3] },
            parent: match *n { "root" => None, "third" => Some(at(third_on)), _ => Some(at("root")) } }).collect();
        let mut bytes = Document { scene_name: "rig".into(), joints, animations: vec![], scene_extras: None, material: Material::Clay { name: "c".into(), roughness: 0.5 },
            meshes: vec![MeshData { name: "Skin".into(), positions: vec![0., 0., 0., 1., 0., 0., 0., 1., 0.], normals: [0., 0., 1.].repeat(3), indices: vec![0, 1, 2],
                joints: [at(held_by) as u16, 0, 0, 0].repeat(3), weights: [1., 0., 0., 0.].repeat(3), ..Default::default() }] }.to_glb().unwrap();
        // The root's bind pose, moved along x.
        let glb = Glb::parse(&bytes).unwrap();
        let a = &glb.json["accessors"][glb.json["skins"][0]["inverseBindMatrices"].as_u64().unwrap() as usize];
        let v = &glb.json["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
        let start = bytes.len() - glb.bin.len() + (v["byteOffset"].as_u64().unwrap_or(0) + a["byteOffset"].as_u64().unwrap_or(0)) as usize + 48;
        if bind != 0. { bytes[start..start + 4].copy_from_slice(&bind.to_le_bytes()); }
        content(&bytes).unwrap()
    }

    #[test]
    fn a_new_parent_or_binding_is_a_change_and_a_new_order_is_not() {
        let base = || rig(["root", "first", "second", "third"], "first", "second", 0.);
        let differs = |b: Content| { let a = base(); (a.skeleton != b.skeleton, a.meshes != b.meshes) };
        assert_eq!(differs(base()), (false, false));
        assert_eq!(differs(rig(["root", "third", "second", "first"], "first", "second", 0.)), (false, false), "renumbered");
        // No local transform moves in any of these.
        assert_eq!(differs(rig(["root", "first", "second", "third"], "second", "second", 0.)), (true, false), "reparented");
        assert_eq!(differs(rig(["root", "first", "second", "third"], "first", "first", 0.)), (false, true), "held by another bone");
        // The same slot numbers, now naming other bones.
        assert_eq!(differs(rig(["root", "second", "first", "third"], "first", "first", 0.)), (false, true), "slots reassigned");
        assert_eq!(differs(rig(["root", "first", "second", "third"], "first", "second", 0.5)), (true, false), "bind pose moved");
    }

    #[test]
    fn a_shape_that_moves_further_or_is_renamed_is_a_change() {
        use gb_gltf::{Document, Material, MeshData, Target};
        let shaped = |name: &str, by: f32| {
            let mesh = MeshData { name: "Skin".into(), positions: vec![0., 0., 0., 1., 0., 0., 0., 1., 0.], normals: [0., 0., 1.].repeat(3), indices: vec![0, 1, 2],
                joints: vec![0; 12], weights: [1., 0., 0., 0.].repeat(3), targets: vec![Target { name: name.into(), positions: vec![0., 0., by, 0., 0., 0., 0., 0., 0.], normals: vec![0.; 9] }], ..Default::default() };
            let bytes = Document { scene_name: "s".into(), joints: vec![gb_gltf::Joint { name: "root".into(), rest: [0.; 3], parent: None }], animations: vec![], scene_extras: None, material: Material::Clay { name: "c".into(), roughness: 0.5 }, meshes: vec![mesh] }.to_glb().unwrap();
            content(&bytes).unwrap().meshes
        };
        assert!(shaped("puff", 0.1) == shaped("puff", 0.1));
        assert!(shaped("puff", 0.1) != shaped("puff", 0.2) && shaped("puff", 0.1) != shaped("swell", 0.1));
    }

    #[test]
    fn flags_are_matched_by_what_they_are_about() {
        let hit = |clip: &str, into: &str, depth: f64, severity: &str| json!({"source": "clipping", "kind": "collision", "clip": clip, "bone": "ear_L", "into": into,
            "depthOfHeight": depth, "severity": severity, "peakTime": depth, "look": format!("{clip} {into} {depth}")});
        let pinch = |ratio: f64| json!({"source": "deformation", "kind": "compression", "clip": "sniff", "bone": "neck", "areaRatio": ratio, "severity": "info", "look": format!("pinch {ratio}")});
        let before = json!({"flags": [hit("walk", "head", 0.03, "info"), hit("run", "head", 0.03, "info"), hit("trot", "head", 0.04, "info"), pinch(0.4)]});
        // walk grows, run is a hair deeper, trot clears, sniff is new and the pinch tightens.
        let after = json!({"flags": [hit("walk", "head", 0.04, "info"), hit("run", "head", 0.031, "info"), hit("sniff", "chest", 0.01, "info"), hit("sniff", "neck", 0.2, "warning"), pinch(0.2)]});
        let d = flags(&before, &after, &[]);
        let looks = |k: &str| d[k].as_array().unwrap().iter().map(|f| f["look"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(looks("new"), ["sniff neck 0.2", "sniff chest 0.01"], "worst first");
        assert_eq!(looks("worse"), ["pinch 0.2", "walk head 0.04"]);
        assert_eq!((&d["worse"][0]["was"], &d["cleared"], &d["unchanged"]), (&json!("pinch 0.4"), &json!(["trot head 0.04"]), &json!(1)));
        assert_eq!(flags(&after, &after, &[]), json!({"new": [], "worse": [], "cleared": [], "unchanged": 5}));
    }

    #[test]
    fn a_layer_that_cuts_deeper_or_more_often_is_worse_and_another_layer_is_new() {
        let r = |rows: &[(&str, &str, u64, Option<f64>, u64)]| {
            let layers: Map<String, Value> = rows.iter().map(|(name, clip, n, depth, steep)| (name.to_string(), json!({"cutting": n, "steep": steep, "worst": {"clip": clip, "time": 0.5, "depth": depth, "pieces": ["p", "q"]}}))).collect();
            json!({"flags": crate::gates::layer_flags(&Value::Object(layers))})
        };
        let count = |a: &Value, b: &Value| { let d = flags(a, b, &[]); ["new", "worse", "cleared"].map(|k| d[k].as_array().unwrap().len()) };
        let base = r(&[("tiles", "nod", 2, Some(0.02), 0)]);
        assert_eq!(count(&base, &r(&[("fringe", "nod", 2, Some(0.02), 0)])), [1, 0, 1], "another row");
        assert_eq!(count(&base, &r(&[("tiles", "nod", 2, Some(0.03), 0)])), [0, 1, 0], "deeper");
        assert_eq!(count(&base, &r(&[("tiles", "nod", 3, Some(0.02), 0)])), [0, 1, 0], "more pairs");
        assert_eq!(count(&base, &r(&[("tiles", "nod", 2, None, 1)])), [0, 1, 0], "now straight through");
        assert_eq!(count(&base, &r(&[("tiles", "sway", 2, Some(0.02), 0)])), [0, 0, 0], "as bad, in another clip");
    }

    #[test]
    fn what_was_never_looked_for_is_not_fixed() {
        let failing = json!({"gates": {"complete": true, "pass": false, "gates": [{"gate": "valid GLB", "pass": true}, {"gate": "planted feet", "pass": false}]}, "flags": crate::gates::buried_flags(&json!(["stud"]))});
        // The next file is too broken to read, so nothing looked at its feet.
        let broken = json!({"gates": {"complete": false, "pass": false, "gates": [{"gate": "valid GLB", "pass": false}]}, "flags": [], "checks": {"ground": {"result": "not run"}, "bend": {"result": "passed"}, "rebuild": {"result": "not run"}}});
        let checked = |report: &Value| Checked { report: report.clone(), glb: b"not a model".to_vec() };
        let d = compare(&checked(&failing), &checked(&broken)).unwrap();
        assert!(d["notCompared"].is_string() && d["without"] == json!(["ground"]) && d.get("gates").is_none() && d.get("flags").is_none(), "{d}");
        assert_eq!(failures(&broken)[0]["gate"], "valid GLB");
        // Genuine incomplete checks still refuse comparison, but keep the
        // authored-limit coverage that is already known about them.
        let mut with_rule = broken;
        let rule = json!({"clip":"nod","bone":"chest","kind":"stretch","check":"stretch","status":"not tested","pass":null});
        with_rule["diagnostics"]["declaredDeformations"]["rules"] = json!([rule.clone()]);
        let d = compare(&checked(&failing),&checked(&with_rule)).unwrap();
        assert_eq!(d["untestedRules"],json!([rule]));
        assert!(d["notCompared"].is_string() && d.get("gates").is_none() && d.get("flags").is_none());
    }

    #[test]
    fn rebuild_without_a_measurement_is_neither_fixed_nor_new() {
        use gb_gltf::{Document, Joint, Material, MeshData};
        let glb = Document { scene_name: "comparison".into(),
            joints: vec![Joint { name:"root".into(), rest:[0.;3], parent:None }],
            meshes: vec![MeshData { name:"skin".into(), positions:vec![0.,0.,0.,1.,0.,0.,0.,1.,0.],
                normals:[0.,0.,1.].repeat(3), indices:vec![0,1,2], joints:vec![0;12], weights:[1.,0.,0.,0.].repeat(3),
                ..Default::default() }], animations: vec![], scene_extras: None,
            material: Material::Clay { name:"plain".into(), roughness:0.5 } }.to_glb().unwrap();
        let checked = |result: &str| {
            let mut report = json!({"checks":{"rebuild":{"result":result}},
                "gates":{"complete":true,"gates":[{"gate":"valid GLB","pass":true}]}});
            if result != "not run" {
                report["gates"]["gates"].as_array_mut().unwrap().push(json!({"gate":"deterministic build","pass": result=="passed"}));
            }
            Checked { report, glb: glb.clone() }
        };
        let failed=checked("failed");let absent=checked("not run");let passed=checked("passed");
        for (a,b) in [(&failed,&absent),(&absent,&failed)] {
            let d=compare(a,b).unwrap();
            assert_eq!(d["uncomparedChecks"],json!(["rebuild"]));
            assert_eq!(d["gates"]["fixed"],json!([]));assert_eq!(d["gates"]["newlyFailing"],json!([]));
        }
        let d=compare(&failed,&passed).unwrap();
        assert!(d.get("uncomparedChecks").is_none());assert_eq!(d["gates"]["fixed"],json!(["deterministic build"]));
        let d=compare(&passed,&failed).unwrap();
        assert_eq!(d["gates"]["newlyFailing"],json!(["deterministic build"]));
        assert_eq!(compare(&failed,&failed).unwrap()["gates"]["stillFailing"],json!(["deterministic build"]));
    }

    #[test]
    fn a_different_buried_piece_is_a_new_finding() {
        let r = |names: &[&str]| json!({"flags": crate::gates::buried_flags(&json!(names))});
        let d = flags(&r(&["a", "both"]), &r(&["b", "both"]), &[]);
        assert_eq!((d["new"].as_array().unwrap().len(), &d["new"][0]["piece"], &d["unchanged"]), (1, &json!("b"), &json!(1)));
        assert!(d["cleared"].as_array().unwrap().len() == 1 && d["cleared"][0].as_str().unwrap().starts_with("a is"));
    }
}

// BEGIN RESULT FACTS
pub(crate) fn result_facts(command: &str) -> &'static [(&'static str, &'static str)] {
    match command {
        "check" | "keep" | "kept" => &[
            ("notCompared", "changes.notCompared indicates the new report is incomplete, so absent evidence cannot count as fixed."),
            ("uncomparedChecks", "changes.uncomparedChecks lists optional bend/rebuild measured on only one side; their findings are not new or fixed. Omitted clips do not clear earlier findings."),
            ("skeletonChanged", "Compared skeletons differ by named bones, parents or skin binding; renumbered bones alone do not count. Local clips can change when the skeleton changes."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
