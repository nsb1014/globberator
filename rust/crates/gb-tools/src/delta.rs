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
    if at.is_file() { return Ok(at.to_path_buf()); }
    let mut found: Vec<PathBuf> = std::fs::read_dir(at).with_context(|| at.display().to_string())?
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
    pub fn load(at: &Path) -> Result<Self> {
        let path = report_path(at)?;
        let report: Value = serde_json::from_str(&std::fs::read_to_string(&path)?).with_context(|| format!("{} is not valid JSON", path.display()))?;
        if report["gates"]["gates"].is_null() { bail!("{} comes from a build without checks; run check on it first", path.display()); }
        let glb = path.with_file_name(report["glb"].as_str().context("the report names no GLB")?);
        Ok(Checked { glb: std::fs::read(&glb).with_context(|| glb.display().to_string())?, report })
    }
}

/// What a flag is about, without the numbers that move with every edit.
fn identity(f: &Value) -> String {
    ["source", "kind", "clip", "bone", "parent", "into", "with", "pose"].iter().map(|k| f[*k].as_str().unwrap_or("")).collect::<Vec<_>>().join("|")
}

/// How bad a flag is: its severity, then its largest measure.
fn size(f: &Value) -> (u8, f64) {
    let rank = match f["severity"].as_str() { Some("error") => 3, Some("warning") => 2, Some("info") => 1, _ => 0 };
    let mut most = ["depthOfHeight", "reachOfHeight", "volume", "folded", "stretchRatio"].iter().filter_map(|k| f[*k].as_f64()).map(f64::abs).fold(0.0, f64::max);
    // A smaller compression ratio is a deeper pinch.
    if let Some(r) = f["areaRatio"].as_f64() { most = most.max(1.0 - r); }
    (rank, most)
}

fn flags(before: &Value, after: &Value) -> Value {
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
                (Some(f), None) => cleared.push(f["look"].clone()),
                (Some(x), Some(y)) => {
                    let ((rx, sx), (ry, sy)) = (size(x), size(y));
                    if ry > rx || ry == rx && sy > sx * (1.0 + WORSE) + 1e-6 {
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
    j::arr(&report["gates"], "gates").iter().filter(|g| g["pass"] != true).filter_map(|g| g["gate"].as_str().map(String::from)).collect()
}

/// The gates a report fails, with their detail.
pub fn failures(report: &Value) -> Vec<Value> {
    j::arr(&report["gates"], "gates").iter().filter(|g| g["pass"] != true).cloned().collect()
}

/// A fingerprint of each mesh and clip, and of the rest skeleton. Clips are
/// read by bone name, so renumbered nodes are not a change.
struct Content { meshes: BTreeMap<String, String>, clips: BTreeMap<String, String>, skeleton: String }

fn content(bytes: &[u8]) -> Result<Content> {
    let glb = Glb::parse(bytes)?;
    let nodes = j::arr(&glb.json, "nodes");
    let name = |i: &Value| i.as_u64().and_then(|i| nodes.get(i as usize)).and_then(|n| n["name"].as_str()).unwrap_or("").to_string();
    let data = |h: &mut Sha256, accessor: &Value| -> Result<()> {
        if let Some(a) = accessor.as_u64() { for v in glb.read(a as usize)?.0 { h.update(v.to_le_bytes()); } }
        Ok(())
    };
    let mut meshes = BTreeMap::new();
    for m in j::arr(&glb.json, "meshes") {
        let mut h = Sha256::new();
        for p in j::arr(m, "primitives") {
            data(&mut h, &p["indices"])?;
            for (k, a) in p["attributes"].as_object().into_iter().flatten() { h.update(k); data(&mut h, a)?; }
        }
        meshes.insert(m["name"].as_str().unwrap_or("").to_string(), format!("{:x}", h.finalize()));
    }
    let mut clips = BTreeMap::new();
    for a in j::arr(&glb.json, "animations") {
        let mut tracks = BTreeMap::new();
        for c in j::arr(a, "channels") {
            let s = &a["samplers"][c["sampler"].as_u64().unwrap_or(0) as usize];
            let mut h = Sha256::new();
            h.update(s["interpolation"].as_str().unwrap_or("LINEAR"));
            data(&mut h, &s["input"])?;
            data(&mut h, &s["output"])?;
            tracks.insert(format!("{}.{}", name(&c["target"]["node"]), c["target"]["path"].as_str().unwrap_or("")), format!("{:x}", h.finalize()));
        }
        clips.insert(a["name"].as_str().unwrap_or("").to_string(), format!("{tracks:?}"));
    }
    let mut rest = Sha256::new();
    for n in nodes { for k in ["name", "translation", "rotation", "scale", "matrix"] { rest.update(n[k].to_string()); } rest.update(";"); }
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
pub fn compare(before: &Checked, after: &Checked) -> Result<Value> {
    let (old, new) = (failed(&before.report), failed(&after.report));
    let (a, b) = (content(&before.glb)?, content(&after.glb)?);
    let nothing = |v: &Value| v.as_object().is_some_and(Map::is_empty);
    let (meshes, clips) = (changed(&a.meshes, &b.meshes), changed(&a.clips, &b.clips));
    let flags = flags(&before.report, &after.report);
    let quiet = ["new", "worse", "cleared"].iter().all(|k| flags[*k].as_array().is_some_and(Vec::is_empty));
    let skeleton = a.skeleton != b.skeleton;
    let same = old == new && quiet && !skeleton && nothing(&meshes) && nothing(&clips);
    Ok(json!({"same": same,
        "gates": {"newlyFailing": new.difference(&old).collect::<Vec<_>>(), "stillFailing": new.intersection(&old).collect::<Vec<_>>(), "fixed": old.difference(&new).collect::<Vec<_>>()},
        "flags": flags, "meshes": meshes, "clips": clips, "skeletonChanged": skeleton}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_are_matched_by_what_they_are_about() {
        let hit = |clip: &str, into: &str, depth: f64, severity: &str| json!({"source": "clipping", "kind": "collision", "clip": clip, "bone": "ear_L", "into": into,
            "depthOfHeight": depth, "severity": severity, "peakTime": depth, "look": format!("{clip} {into} {depth}")});
        let pinch = |ratio: f64| json!({"source": "deformation", "kind": "compression", "clip": "sniff", "bone": "neck", "areaRatio": ratio, "severity": "info", "look": format!("pinch {ratio}")});
        let before = json!({"flags": [hit("walk", "head", 0.03, "info"), hit("run", "head", 0.03, "info"), hit("trot", "head", 0.04, "info"), pinch(0.4)]});
        // walk grows, run is a hair deeper, trot clears, sniff is new and the pinch tightens.
        let after = json!({"flags": [hit("walk", "head", 0.04, "info"), hit("run", "head", 0.031, "info"), hit("sniff", "chest", 0.01, "info"), hit("sniff", "neck", 0.2, "warning"), pinch(0.2)]});
        let d = flags(&before, &after);
        let looks = |k: &str| d[k].as_array().unwrap().iter().map(|f| f["look"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(looks("new"), ["sniff neck 0.2", "sniff chest 0.01"], "worst first");
        assert_eq!(looks("worse"), ["pinch 0.2", "walk head 0.04"]);
        assert_eq!((&d["worse"][0]["was"], &d["cleared"], &d["unchanged"]), (&json!("pinch 0.4"), &json!(["trot head 0.04"]), &json!(1)));
        assert_eq!(flags(&after, &after), json!({"new": [], "worse": [], "cleared": [], "unchanged": 5}));
    }
}
