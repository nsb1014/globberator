//! Membrane tests: the phase 4 row
//! of the swimmer integration slice (an anchored, mirrored web between the
//! branched fin's tips, exported and reimported on every game LOD at rest,
//! folded and extended), measured anchor/fold observations, and invalid
//! structural declarations, which fail at their pointer and write nothing.
mod common;
use common::*;
use gb_core::math::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const CHAIN: [[f64; 3]; 2] = [[0.0, 0.0, 0.0], [0.0, 0.1, 0.0]];
const THICKNESS: f64 = 0.006;
const LODS: &str = "3000,1200,500";

fn save(dir: &Path, name: &str, v: &Value) -> PathBuf {
    let p = dir.join(name);
    write_json(&p, v);
    p
}

/// The phase 3 slice swimmer (bent trunk, sail, mirrored fin tree bound to
/// `mid`) with a tip on each fin branch and hinges on both branches.
fn finned() -> Value {
    let mut r = gb_tools::ops::new_recipe("Swimmer", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.016);
    r["spine"].as_array_mut().unwrap().insert(1, json!({"id": "mid", "x": 0.35, "y": 0.63, "z": 0, "w": 0.16, "h": 0.18}));
    r["rig"]["spine"].as_array_mut().unwrap().insert(1, json!({"name": "bend", "station": "mid"}));
    // The authored swim uses a bounded axial bend,
    // not independent motion of the membrane's branch anchors. Declare
    // the actual body carrier and signed lateral trunk hinges only.
    for name in ["pelvis","bend","chest"] {
        intent(&mut r,name,json!({"type":"hinge","axis":[0,1,0],"min":-50,"max":50}));
    }
    intent(&mut r,"pelvis",json!({"translation":[[-0.35,0.35],[0,0],[-0.35,0.35]]}));
    r["parts"] = json!([{"uid": "sail", "part": "prims", "mount": {"bind": ["r0", "mid", 1], "theta": 90, "depth": 0.15},
        "params": {"chain": CHAIN, "shapes": [{"type": "cone", "a": [0, -0.05, 0], "b": [0, 0.22, 0], "r": [0.07, 0.015]}]}}]);
    let hinge = json!({"type": "hinge", "axis": [0, 1, 0], "min": -30, "max": 30});
    r["skeleton"] = json!({"joints": [
        {"id": "fin", "parent": "bend", "station": "mid", "at": [0.14, -0.04, 0], "rotate": [0, 0, -20], "mirror": true, "radius": 0.03},
        {"id": "fin_mid", "parent": "fin", "at": [0.12, 0, 0], "radius": 0.022},
        {"id": "fin_a", "parent": "fin_mid", "at": [0.1, 0, 0.05], "radius": 0.012, "constraint": hinge},
        {"id": "fin_b", "parent": "fin_mid", "at": [0.1, 0, -0.06], "radius": 0.012, "constraint": hinge},
        {"id": "fin_a_tip", "parent": "fin_a", "at": [0.08, 0, 0.03], "radius": 0.008},
        {"id": "fin_b_tip", "parent": "fin_b", "at": [0.08, 0, -0.04], "radius": 0.008}
    ]});
    r["motion"] = common::axial_slice_motion("bend");
    r
}

fn rails() -> Value {
    json!([
        [{"joint": "fin_mid", "at": [0.02, 0, 0.012]}, {"joint": "fin_a"}, {"joint": "fin_a_tip"}],
        [{"joint": "fin_mid", "at": [0.02, 0, -0.012]}, {"joint": "fin_b"}, {"joint": "fin_b_tip"}]
    ])
}

fn web(rails: Value) -> Value {
    json!({"uid": "web", "part": "membrane", "mirror": true,
        "params": {"thickness": THICKNESS, "edge": 0.01, "columns": 10, "rows": 5, "rails": rails}})
}

fn webbed() -> Value {
    let mut r = finned();
    r["parts"].as_array_mut().unwrap().push(web(rails()));
    r
}

/// Bone keys for one pose of the fin branches through `rig reach`, so the
/// clip stays inside the hinge limits: branch A turns by `a` degrees and
/// branch B by `-a`, on both sides.
fn spread_keys(recipe: &Path, a: f64) -> Value {
    let angles: serde_json::Map<String, Value> = ["_L", "_R"].iter()
        .flat_map(|s| [(format!("fin_a{s}"), json!(a)), (format!("fin_b{s}"), json!(-a))]).collect();
    let spec = save(recipe.parent().unwrap(), "spread_angles.json", &json!({"angles": angles}));
    let r = cli(&["rig", "reach", recipe.to_str().unwrap(), "--spec", spec.to_str().unwrap()]).unwrap();
    for row in r["angles"].as_array().unwrap() { assert_eq!(row["clamped"], false, "{row}"); }
    r["tracks"].clone()
}

/// A one-shot clip: rest at 0, folded at 0.5, extended at 1.0, rest at 1.5.
fn spread_clip(recipe: &Path, fold: f64) -> Value {
    let (folded, extended) = (spread_keys(recipe, fold), spread_keys(recipe, -fold));
    let mut tracks = serde_json::Map::new();
    for (key, f) in folded.as_object().unwrap() {
        let e = &extended[key];
        // Reach gives the exact hinge poses in XYZ coordinates. Interpolate
        // those turns as quaternions, rather than a componentwise Euler
        // sweep that departs from the oblique mounted hinge between keys.
        tracks.insert(key.clone(), json!({"interpolation":"continuous","keys":[[0.0, 0, 0, 0], [0.5, f[0], f[1], f[2]], [1.0, e[0], e[1], e[2]], [1.5, 0, 0, 0]]}));
    }
    json!({"loop": false, "tracks": tracks})
}

fn with_spread(dir: &Path, name: &str, r: &mut Value, fold: f64) -> PathBuf {
    let path = save(dir, name, r);
    r["motion"]["include"] = json!(["swim", "spread"]);
    r["motion"]["clips"]["spread"] = spread_clip(&path, fold);
    save(dir, name, r)
}

fn build_lods(recipe: &Path, out: &Path) -> (PathBuf, Value) {
    let r = cli(&["build", recipe.to_str().unwrap(), "--out", out.to_str().unwrap(), "--lods", LODS])
        .unwrap_or_else(|e| panic!("build {}: {e:#}", recipe.display()));
    common::assert_published_integrity(&r);
    let report = read_json(Path::new(r["report"].as_str().unwrap()));
    (PathBuf::from(r["glb"].as_str().unwrap()), report)
}

fn measured_lods(recipe: &Path) -> Value {
    let recipe=gb_core::Recipe::load(recipe).unwrap();
    let opts=gb_tools::BuildOptions {triangles:LODS.split(',').map(|n|n.parse().unwrap()).collect(),..Default::default()};
    let b=gb_tools::build_asset(&recipe,&opts).unwrap();
    assert_eq!(b.report["validation"]["errors"],0);
    b.report
}

fn membrane_violations(report:&Value)->Vec<&Value> {
    report["authoredContracts"]["violations"].as_array().unwrap().iter()
        .filter(|v|v["code"]=="membrane.declared").collect()
}

fn membrane_misses(reply:&Value)->Vec<&Value> {
    reply["authoredMisses"].as_array().unwrap().iter()
        .filter(|v|v["code"]=="membrane.declared").collect()
}

fn nearest(p: V3, points: &[V3]) -> f64 {
    points.iter().map(|q| len(sub(*q, p))).fold(f64::INFINITY, f64::min)
}

const POSES: [(&str, Option<&str>, f64); 4] = [
    ("rest", None, 0.0), ("fold", Some("spread"), 0.5), ("extend", Some("spread"), 1.0), ("swim", Some("swim"), 0.45),
];

/// Phase 4 row of the swimmer slice. The exported, reimported skin of every
/// game LOD keeps both webs, tagged by region, seated on the anchors they
/// were built from, at rest, folded, extended and mid-swim; the fin
/// branches really move, and the web spans the gap they open and close.
#[test]
fn swimmer_slice_membrane_follows_rest_fold_and_extend_on_every_lod() {
    let tmp = scratch("v4-membrane-slice");
    let recipe = with_spread(&tmp, "webbed.json", &mut webbed(), 22.0);
    let (glb, report) = build_lods(&recipe, &tmp.join("out"));
    let skinned = glb_skinned(&glb);
    assert_eq!(skinned.meshes.len(), 3, "one skinned mesh per game LOD");
    let clips = glb_animations(&glb);
    assert!(clips.contains(&"swim".to_string()) && clips.contains(&"spread".to_string()), "{clips:?}");

    // The pose report covers rest and every clip and finds no fault.
    let membranes = report["membranes"].as_array().expect("report.membranes");
    assert_eq!(membranes.iter().map(|m| m["name"].as_str().unwrap()).collect::<Vec<_>>(), ["web_L", "web_R"]);
    for m in membranes {
        assert_eq!(m["pass"], true, "{m}");
        assert_eq!(m["anchors"].as_array().unwrap().len(), 6);
        for clip in ["swim", "spread"] { assert!(m["clips"][clip]["samples"].as_u64().unwrap() > 16, "{m}"); }
        assert!(m["maxRootGap"].as_f64().unwrap() < THICKNESS / 2.0, "{m}");
        assert!(m["rest"]["bow"].as_f64().unwrap() < 1e-3, "{m}");
        assert!(m["maxBow"].as_f64().unwrap() < 0.2, "{m}");
    }

    let poses: Vec<(&str, BTreeMap<String, WorldPose>)> = POSES.iter().map(|(label, clip, t)| (*label, glb_world_at(&glb, *clip, *t))).collect();
    // The clip's own first frame: the clip keys the trunk as well, so its
    // start is not the node rest.
    let start = glb_world_at(&glb, Some("spread"), 0.0);
    let rest = &start;
    for side in ["_L", "_R"] {
        let j = |n: &str, w: &BTreeMap<String, WorldPose>| w[&format!("{n}{side}")].0;
        // The branches turn on their hinges: each tip leaves its rest, and
        // folding closes the gap between the tips that extending opens.
        let gap = |w: &BTreeMap<String, WorldPose>| len(sub(j("fin_a_tip", w), j("fin_b_tip", w)));
        let (g_rest, g_fold, g_ext) = (gap(rest), gap(&poses[1].1), gap(&poses[2].1));
        assert!(len(sub(j("fin_a_tip", &poses[1].1), j("fin_a_tip", rest))) > 0.02, "fin_a_tip{side} does not move");
        assert!(g_fold < g_rest - 0.02 && g_ext > g_rest + 0.02, "{side}: tip gap fold {g_fold:.4} rest {g_rest:.4} extend {g_ext:.4}");
    }

    for mesh in &skinned.meshes {
        assert_eq!(mesh.regions.len(), mesh.positions.len(), "{} has no _REGION", mesh.name);
        for (label, world) in &poses {
            let pose = |region: &str| -> Vec<V3> {
                (0..mesh.positions.len()).filter(|&i| mesh.regions[i] == region).map(|i| skinned.posed(mesh, i, world)).collect()
            };
            for side in ["_L", "_R"] {
                let (webs, fins) = (pose(&format!("web{side}")), pose(&format!("fin{side}")));
                assert!(webs.len() >= 20, "{} {label}: web{side} has {} vertices", mesh.name, webs.len());
                assert!(!fins.is_empty(), "{} {label}: no fin{side} vertices", mesh.name);
                for (joint, radius) in [("fin_a", 0.012), ("fin_a_tip", 0.008), ("fin_b", 0.012), ("fin_b_tip", 0.008)] {
                    let p = world[&format!("{joint}{side}")].0;
                    // Seated: the web reaches its anchor, and the anchor is
                    // inside the fin's clay (radius plus one voxel).
                    let (dw, df) = (nearest(p, &webs), nearest(p, &fins));
                    assert!(dw <= THICKNESS, "{} {label}: web{side} is {dw:.4} from {joint}{side}", mesh.name);
                    assert!(df <= radius + 0.016, "{} {label}: fin{side} clay is {df:.4} from {joint}{side}", mesh.name);
                }
                // The web spans the gap between the tips in every pose: its
                // posed surface passes near the midpoint of the tip anchors
                // (the free edge may bow; report.membranes measures it).
                let (ta, tb) = (world[&format!("fin_a_tip{side}")].0, world[&format!("fin_b_tip{side}")].0);
                let mid = scale(add(ta, tb), 0.5);
                let to_web = mesh.triangles.iter().filter(|t| t.iter().all(|&i| mesh.regions[i] == format!("web{side}")))
                    .map(|t| point_triangle(mid, skinned.posed(mesh, t[0], world), skinned.posed(mesh, t[1], world), skinned.posed(mesh, t[2], world)))
                    .fold(f64::INFINITY, f64::min);
                let tips = len(sub(ta, tb));
                assert!(to_web < 0.2 * tips, "{} {label}: web{side} is {to_web:.4} from its tips' midpoint ({tips:.4} apart)", mesh.name);
            }
        }
    }
}

/// A fold that drives one branch across the other is reported with the
/// membrane, grid cell and clip time. Geometry alone does not determine
/// whether the author intended the fold.
#[test]
fn folding_a_web_past_its_rails_is_reported_with_its_time() {
    let tmp = scratch("v4-membrane-overfold");
    let mut r = webbed();
    // Wide hinges so the clip can drive the branches across each other.
    for j in r["skeleton"]["joints"].as_array_mut().unwrap() {
        if j.get("constraint").is_some() { j["constraint"]["min"] = json!(-90); j["constraint"]["max"] = json!(90); }
    }
    let recipe = with_spread(&tmp, "overfold.json", &mut r, 70.0);
    let report=measured_lods(&recipe);
    let m = &report["membranes"][0];
    assert_eq!(m["pass"], false, "{m}");
    assert_eq!(m["rest"]["faults"], json!([]), "{m}");
    let faults = m["clips"]["spread"]["faults"].as_array().unwrap();
    let grid = ["membrane.crossedRails", "membrane.collapsedSpan", "membrane.invertedFace"];
    assert!(faults.iter().any(|f| grid.contains(&f["code"].as_str().unwrap())), "{m}");
    for f in faults {
        assert!(grid.contains(&f["code"].as_str().unwrap()) || f["code"] == "membrane.rootGap", "{f}");
        let t = f["time"].as_f64().unwrap();
        assert!(t > 0.0 && t < 1.5, "{f}");
    }
    assert_eq!(m["clips"]["swim"]["faults"], json!([]), "{m}");
    // The raw observations still name both sheets. Only an explicitly
    // prohibited fold or a failed root attachment is a declared violation.
    let membranes=report["membranes"].as_array().unwrap();
    assert_eq!(membranes.iter().filter(|m|m["pass"]==false).map(|m|m["name"].as_str().unwrap()).collect::<Vec<_>>(),vec!["web_L","web_R"]);
    let root_gap=membranes.iter().any(|m|m["clips"]["spread"]["faults"].as_array().unwrap().iter().any(|f|f["code"]=="membrane.rootGap"));
    assert_eq!(!membrane_violations(&report).is_empty(),root_gap,"{report}");
    // Declaring that folding is forbidden makes the same measured geometry a
    // requirement; it doesn't change the underlying fold.
    let mut declared=read_json(&recipe);
    let part = declared["parts"].as_array_mut().unwrap().iter_mut().find(|p|p["uid"]=="web").unwrap();
    part["params"]["folds"]=json!(false);
    let path=save(&tmp,"unfolded-required.json",&declared);
    let published=tmp.join("declared-output");
    let explicit=measured_lods(&path);
    assert!(!membrane_violations(&explicit).is_empty());
    let built=cli(&["build",path.to_str().unwrap(),"--lods",LODS,"--out",published.to_str().unwrap()]).unwrap();
    common::assert_published_integrity(&built);
    assert!(Path::new(built["glb"].as_str().unwrap()).is_file());
    assert!(!membrane_misses(&built).is_empty(),"the explicit fold observation survives valid publication");
}

/// The same fold passes once the recipe says the sheet closes there, and only
/// for that: one that leaves its anchors still fails.
#[test]
fn a_web_that_is_meant_to_fold_may_close_but_not_come_off() {
    let tmp = scratch("v4-membrane-folds");
    let mut r = webbed();
    for j in r["skeleton"]["joints"].as_array_mut().unwrap() {
        if j.get("constraint").is_some() { j["constraint"]["min"] = json!(-90); j["constraint"]["max"] = json!(90); }
    }
    let k = r["parts"].as_array().unwrap().iter().position(|p| p["uid"] == "web").unwrap();
    // The default with `folds`, so that both sheets move alike.
    r["parts"][k]["params"]["support"] = json!(0);
    let undeclared = with_spread(&tmp, "undeclared.json", &mut r.clone(), 70.0);
    let (_, report) = build_lods(&undeclared, &tmp.join("undeclared"));
    let undeclared_faults = report["membranes"][0]["clips"]["spread"]["faults"].clone();
    assert!(!undeclared_faults.as_array().unwrap().is_empty());
    assert!(membrane_violations(&report).is_empty(),"an undeclared fold is an observation, not a required limit");
    assert!(report["authoredContracts"]["violations"].as_array().is_none_or(|v|v.is_empty()),"{report}");
    r["parts"][k]["params"]["folds"] = json!(true);
    let recipe = with_spread(&tmp, "folds.json", &mut r, 70.0);
    let (_, report) = build_lods(&recipe, &tmp.join("folds"));
    let m = &report["membranes"][0];
    assert!(m["pass"] == true && m["clips"]["spread"]["closesAt"].as_f64().unwrap() > 0.0 && m["clips"]["swim"].get("closesAt").is_none(), "{m}");
    // What the fold does is still told, as fully as when it was a fault.
    let spread = &m["clips"]["spread"];
    let before: Vec<Value> = undeclared_faults.as_array().unwrap().iter().filter(|f| f["code"] != "membrane.rootGap").cloned().collect();
    assert!(!before.is_empty() && spread["folded"] == json!(before) && spread.get("neverOpen").is_none(), "{spread}");
    // One held shut throughout says so, and a rail with more anchors than columns gets one for each.
    let mut shut = read_json(&recipe);
    for t in shut["motion"]["clips"]["spread"]["tracks"].as_object_mut().unwrap().values_mut() {
        let keys = t["keys"].as_array_mut().unwrap();
        let worst = keys.iter().max_by(|a, b| size(a).total_cmp(&size(b))).unwrap().clone();
        for k in keys { let at = k[0].clone(); *k = worst.clone(); k[0] = at; }
    }
    shut["parts"][k]["params"]["columns"] = json!(1);
    let file = tmp.join("shut.json");
    write_json(&file, &shut);
    let (_, report) = build_lods(&file, &tmp.join("shut"));
    let m = &report["membranes"][0];
    assert!(m["clips"]["spread"]["neverOpen"] == true && m["clips"]["swim"].get("neverOpen").is_none(), "{m}");
    let most = shut["parts"][k]["params"]["rails"].as_array().unwrap().iter().map(|r| r.as_array().unwrap().len()).max().unwrap();
    assert!(most > 2 && m["grid"][0] == json!(most - 1), "{m}");
    let strokes: Vec<Value> = ["fin_mid", "fin_a", "fin_b", "fin_a_tip", "fin_b_tip"].iter().map(|b| json!({"op": "transfer", "bone": b, "to": "bend"})).collect();
    r["skin"] = json!({"paint": strokes});
    let off = with_spread(&tmp, "off.json", &mut r, 70.0);
    let report=measured_lods(&off);
    let violations=membrane_violations(&report);
    assert!(!violations.is_empty() && violations.iter().any(|v|v.to_string().contains("membrane.rootGap")),"{violations:?}");
}

fn size(key: &Value) -> f64 { key.as_array().unwrap()[1..].iter().filter_map(Value::as_f64).map(f64::abs).sum() }

/// An intact sheet that pulls away from its anchors fails on its root gap,
/// naming the anchor, clip and time, in metres, while its grid stays clean.
/// Here every fin branch bone's weight moves onto `bend`, so the web and
/// the branch clay ride the trunk rigidly while the branch joints, and the
/// anchors on them, fold and extend. The unpainted swimmer is the passing
/// control.
#[test]
fn a_sheet_pulled_off_its_anchors_fails_on_its_root_gap() {
    let tmp = scratch("v4-membrane-detached");
    let control = with_spread(&tmp, "control.json", &mut webbed(), 22.0);
    let (_, ok) = build_lods(&control, &tmp.join("control"));
    for m in ok["membranes"].as_array().unwrap() {
        assert_eq!(m["pass"], true, "{m}");
        let (gap, allowed) = (m["maxRootGap"].as_f64().unwrap(), m["rootGapTolerance"].as_f64().unwrap());
        assert_eq!(allowed, 0.008, "half the 0.016 voxel, in metres");
        assert!(gap < allowed, "{m}");
        eprintln!("evidence: membrane {} control root gap {gap} against {allowed}", m["name"]);
    }

    let mut r = webbed();
    let strokes: Vec<Value> = ["fin_mid", "fin_a", "fin_b", "fin_a_tip", "fin_b_tip"].iter()
        .map(|b| json!({"op": "transfer", "bone": b, "to": "bend"})).collect();
    r["skin"] = json!({"paint": strokes});
    let recipe = with_spread(&tmp, "detached.json", &mut r, 22.0);
    let report=measured_lods(&recipe);
    for m in report["membranes"].as_array().unwrap() {
        assert_eq!(m["pass"], false, "{m}");
        assert_eq!(m["rest"]["faults"], json!([]), "seated at rest: {m}");
        assert_eq!(m["clips"]["swim"]["faults"], json!([]), "the branches ride bend in swim: {m}");
        let faults = m["clips"]["spread"]["faults"].as_array().unwrap();
        assert_eq!(faults.len(), 1, "only the gap, the sheet is intact: {m}");
        let f = &faults[0];
        assert_eq!(f["code"], "membrane.rootGap");
        assert_eq!(f["clip"], "spread");
        assert!(f["anchor"].as_str().unwrap().starts_with("/parts/1/params/rails/"), "{f}");
        let (t, gap) = (f["time"].as_f64().unwrap(), f["value"].as_f64().unwrap());
        assert!(t > 0.0 && t < 1.5 && gap > f["allowed"].as_f64().unwrap(), "{f}");
        eprintln!("evidence: membrane {} pulled off: rootGap {gap} at {} t={t} (allowed {})", m["name"], f["anchor"], f["allowed"]);
    }
    let violations=membrane_violations(&report);
    assert!(violations.iter().any(|v|v.to_string().contains("web_L")) && violations.iter().any(|v|v.to_string().contains("web_R")),"{violations:?}");
    let published=tmp.join("publication");
    let built=cli(&["build",recipe.to_str().unwrap(),"--lods",LODS,"--out",published.to_str().unwrap()]).unwrap();
    common::assert_published_integrity(&built);
    assert!(Path::new(built["glb"].as_str().unwrap()).is_file());
    assert!(membrane_misses(&built).iter().any(|v|v.to_string().contains("membrane.rootGap")));
}

/// The code and pointer of a failing build, and proof it wrote nothing.
fn refused(recipe: &Value, tmp: &Path, name: &str) -> (String, String) {
    let path = save(tmp, &format!("{name}.json"), recipe);
    let out = tmp.join(format!("{name}-out"));
    let err = cli(&["build", path.to_str().unwrap(), "--out", out.to_str().unwrap()]).expect_err(&format!("{name} should fail"));
    assert!(!out.exists(), "{name} wrote {}", out.display());
    let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("{name}: no diagnostic: {err:#}"));
    (d.code.to_string(), d.path.clone())
}

#[test]
fn membrane_and_anchor_faults_fail_at_their_pointer() {
    let tmp = scratch("v4-membrane-faults");
    let with = |rails: Value, edit: &dyn Fn(&mut Value)| { let mut r = finned(); let mut w = web(rails); edit(&mut w); r["parts"].as_array_mut().unwrap().push(w); r };
    let same = |_: &mut Value| {};
    let swap = |a: usize, b: usize| { let mut r = rails(); let t = r[0][a].clone(); r[0][a] = r[1][b].clone(); r[1][b] = t; r };
    let cases: Vec<(&str, Value, &str, &str)> = vec![
        // Rail A ends on branch B and rail B on branch A: the patch crosses.
        ("crossed", { let mut r = swap(1, 1); let t = r[0][2].clone(); r[0][2] = r[1][2].clone(); r[1][2] = t; with(r, &same) },
            "membrane.crossedRails", "/parts/1/params/rails"),
        ("collapsed", with(json!([rails()[0].clone(), rails()[0].clone()]), &same), "membrane.collapsedSpan", "/parts/1/params/rails"),
        ("repeated anchor", with(json!([[{"joint": "fin_a"}, {"joint": "fin_a"}], rails()[1].clone()]), &same),
            "membrane.collapsedRail", "/parts/1/params/rails/0/1"),
        ("unknown joint", with(json!([[{"joint": "fin_mid"}, {"joint": "fin_q"}], rails()[1].clone()]), &same),
            "rig.unknownAnchor", "/parts/1/params/rails/0/1/joint"),
        ("ambiguous", with(rails(), &|w: &mut Value| { w["mirror"] = json!(false); }), "rig.ambiguousAnchor", "/parts/1/params/rails/0/0/joint"),
        ("two kinds", with(json!([[{"joint": "fin_mid", "station": "mid"}, {"joint": "fin_a"}], rails()[1].clone()]), &same),
            "rig.invalidAnchor", "/parts/1/params/rails/0/0"),
        ("unknown field", with(json!([[{"joint": "fin_mid", "jiont": 1}, {"joint": "fin_a"}], rails()[1].clone()]), &same),
            "recipe.unknownField", "/parts/1/params/rails/0/0/jiont"),
        ("one rail", with(json!([rails()[0].clone()]), &same), "recipe.invalidField", "/parts/1/params/rails"),
        ("short rail", with(json!([[{"joint": "fin_a"}], rails()[1].clone()]), &same), "recipe.invalidField", "/parts/1/params/rails/0"),
        ("columns", with(rails(), &|w: &mut Value| { w["params"]["columns"] = json!(0); }), "recipe.invalidField", "/parts/1/params/columns"),
    ];
    for (name, recipe, code, path) in cases {
        assert_eq!(refused(&recipe, &tmp, name), (code.to_string(), path.to_string()), "{name}");
    }

    // Two webs each anchored on the other's surface cannot be ordered.
    let mut r = finned();
    let on = |host: &str| json!({"surface": host, "from": {"joint": "fin_a"}});
    let mut a = web(json!([[{"joint": "fin_mid"}, on("web2")], rails()[1].clone()]));
    a["uid"] = json!("web1");
    let mut b = web(json!([[{"joint": "fin_mid"}, on("web1")], rails()[1].clone()]));
    b["uid"] = json!("web2");
    r["parts"].as_array_mut().unwrap().extend([a, b]);
    let (code, path) = refused(&r, &tmp, "cycle");
    assert_eq!(code, "rig.cycle");
    assert!(["/parts/1/params/rails/0/1", "/parts/2/params/rails/0/1"].contains(&path.as_str()), "{path}");
}

fn preview(recipe: &Path, ops: &Value, out: Option<&Path>) -> anyhow::Result<Value> {
    let rev = cli(&["rig", "resolve", recipe.to_str().unwrap()]).unwrap()["revision"].as_str().unwrap().to_string();
    let ops_path = recipe.with_extension(format!("ops{}.json", std::process::id()));
    write_json(&ops_path, ops);
    let mut args = vec!["rig", "resolve", recipe.to_str().unwrap(), "--ops", ops_path.to_str().unwrap(), "--revision", rev.as_str()];
    if let Some(o) = out { args.extend(["--out", o.to_str().unwrap()]); }
    cli(&args)
}

fn rest_of(recipe: &Path) -> BTreeMap<String, V3> {
    let r = gb_core::Recipe::load(recipe).unwrap();
    gb_rig::layout(&r).unwrap().bones.iter().map(|b| (b.name.clone(), b.position)).collect()
}

fn reflect(p: V3, o: V3, n: V3) -> V3 { sub(p, scale(n, 2.0 * dot(sub(p, o), n))) }

/// Phase 3 deferral (phase 4 item 1): a socket on an authored joint is a
/// target for attach and swapTip. A tip seated there mirrors
/// locally on the bent trunk, follows a reparent with its world rest kept,
/// and the preview names the socket; an unknown tip is refused.
#[test]
fn authored_sockets_take_attach_and_swap_and_keep_rest_through_reparent() {
    let tmp = scratch("v4-socket");
    let mut r = finned();
    for j in r["skeleton"]["joints"].as_array_mut().unwrap() { if j["id"] == "fin_a_tip" { j["socket"] = json!("hand"); j["facing"] = json!([0.08, 0, 0.03]); } }
    let src = save(&tmp, "src.json", &r);
    let shape = save(&tmp, "claw.json", &{ let mut c = pincer(0.08); c["uid"] = json!("claw"); c });
    let seated = tmp.join("seated.json");
    cli(&["attach", src.to_str().unwrap(), shape.to_str().unwrap(), "--socket", "hand", "--out", seated.to_str().unwrap()]).unwrap();
    let rec = read_json(&seated);
    let claw = rec["parts"].as_array().unwrap().iter().find(|p| p["uid"] == "claw").unwrap();
    assert_eq!(claw["mount"], json!({"socket": "hand"}));

    // Seated on each side's joint, parented to it, local mirrors.
    let lay = gb_rig::layout(&gb_core::Recipe::load(&seated).unwrap()).unwrap();
    let bone = |n: &str| lay.bones.iter().find(|b| b.name == n).unwrap_or_else(|| panic!("no bone {n}"));
    for s in ["_L", "_R"] {
        assert_eq!(bone(&format!("claw{s}")).parent.as_deref(), Some(format!("fin_a_tip{s}").as_str()));
        let d = len(sub(bone(&format!("claw{s}")).position, bone(&format!("fin_a_tip{s}")).position));
        assert!(d < 0.02, "claw{s} sits {d:.4} from its socket");
        let inst = lay.anatomy.instances.iter().find(|i| i.id.uid == "claw" && i.id.side.suffix() == s).unwrap();
        assert_eq!(inst.socket.as_deref(), Some(format!("hand{s}").as_str()));
    }
    let (l, rr) = (bone("fin_a_tip_L").position, bone("fin_a_tip_R").position);
    let (o, n) = (lerp3(l, rr, 0.5), norm(sub(l, rr)));
    assert!(n[0] < 0.999, "the pair's lateral is turned on the bent trunk: {n:?}");
    let reflected = reflect(bone("claw_L").position, o, n);
    assert!(len(sub(bone("claw_R").position, reflected)) < 1e-6, "claw_R is not the local mirror of claw_L");
    build(&seated, &tmp.join("glb"));

    // swapTip: a tip file is accepted, an unknown id refused.
    let mitt = save(&tmp, "mitten.json", &mitten(0.07));
    let rev = cli(&["rig", "resolve", seated.to_str().unwrap()]).unwrap()["revision"].as_str().unwrap().to_string();
    let ok = cli(&["rig", "resolve", seated.to_str().unwrap(), "--limb", "claw", "--tip", mitt.to_str().unwrap(), "--revision", &rev]).unwrap();
    assert_eq!(ok["applicable"], true, "{}", ok["diagnostics"]);
    let swapped = ok["candidate"]["parts"].as_array().unwrap().iter().find(|p| p["uid"] == "claw").unwrap().clone();
    assert_eq!((swapped["part"].as_str(), &swapped["mount"]), (Some("prims"), &json!({"socket": "hand"})));
    let err = cli(&["rig", "resolve", seated.to_str().unwrap(), "--limb", "claw", "--tip", "bat_hindfoot", "--revision", &rev]).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"rig.unknownTip");let index=rec["parts"].as_array().unwrap().iter().position(|p|p["uid"]=="claw").unwrap();assert_eq!(d.path,format!("/parts/{index}/part"));assert_eq!(d.received.as_ref(),Some(&json!("bat_hindfoot")));

    // Reparent fin_a onto fin, keeping world rest: the claw stays put and
    // the preview names the socket it sits on.
    let before = rest_of(&seated);
    let out = tmp.join("reparented.json");
    let p = preview(&seated, &json!([{"op": "reparent", "joint": "fin_a", "parent": "fin"}]), Some(&out)).unwrap();
    assert_eq!(p["applicable"], true, "{}", p["diagnostics"]);
    let att = &p["changes"][0]["reach"]["attachments"];
    assert!(att["parts"].as_array().unwrap().contains(&json!("claw")), "{att}");
    let named: Vec<(&str, &str)> = att["seated"].as_array().unwrap().iter().map(|x| (x["socket"].as_str().unwrap(), x["joint"].as_str().unwrap())).collect();
    assert_eq!(named, [("hand_L", "fin_a_tip_L"), ("hand_R", "fin_a_tip_R")]);
    let after = rest_of(&out);
    for name in ["claw_L", "claw_R", "fin_a_tip_L", "fin_a_tip_R", "fin_a_L", "fin_a_R"] {
        assert!(len(sub(after[name], before[name])) < 1e-5, "{name} moved {:?} -> {:?}", before[name], after[name]);
    }
    assert_eq!(p["changedBones"], json!(["fin_a_L", "fin_a_R"]));
    build(&out, &tmp.join("glb2"));

    // Reparent the socket's own joint onto fin_b, which is off the line
    // from fin_a, in the same mirrored tree. The socket's frame is the
    // joint's own, so its world axes and the seated claw do not change.
    let moved = tmp.join("socket-reparented.json");
    let p = preview(&seated, &json!([{"op": "reparent", "joint": "fin_a_tip", "parent": "fin_b"}]), Some(&moved)).unwrap();
    assert_eq!(p["applicable"], true, "{}", p["diagnostics"]);
    let (a, b) = (gb_rig::layout(&gb_core::Recipe::load(&seated).unwrap()).unwrap(), gb_rig::layout(&gb_core::Recipe::load(&moved).unwrap()).unwrap());
    for s in ["_L", "_R"] {
        let owner = format!("fin_a_tip{s}");
        let (ja, jb) = (a.skeleton.get(&owner).unwrap(), b.skeleton.get(&owner).unwrap());
        assert_eq!(jb.parent, format!("fin_b{s}"));
        let line = |l: &gb_rig::Layout, p: &str| norm(sub(l.skeleton.get(&owner).unwrap().position, l.skeleton.get(p).unwrap().position));
        assert!(dot(line(&a, &format!("fin_a{s}")), line(&b, &format!("fin_b{s}"))) < 0.99, "fin_b{s} is collinear with the old parent");
        assert!(len(sub(ja.position, jb.position)) < 1e-6, "{owner} moved");
        for k in 0..3 { assert!(len(sub(ja.axes[k], jb.axes[k])) < 1e-6, "{owner} axis {k} turned {:?} -> {:?}", ja.axes[k], jb.axes[k]); }
        let socket = |l: &gb_rig::Layout| l.sockets.iter().find(|x| x.name == format!("hand{s}")).unwrap().clone();
        let (sa, sb) = (socket(&a), socket(&b));
        assert!(len(sub(sa.point, sb.point)) < 1e-6 && len(sub(sa.normal, sb.normal)) < 1e-6, "hand{s} socket turned {:?} -> {:?}", sa.normal, sb.normal);
        // The facing is in the joint's frame: [0.08, 0, 0.03] normalised,
        // with x mirrored on the right copy as `at` is.
        let f = norm([if s == "_L" { 0.08 } else { -0.08 }, 0.0, 0.03]);
        let want = norm(add(add(scale(ja.axes[0], f[0]), scale(ja.axes[1], f[1])), scale(ja.axes[2], f[2])));
        assert!(len(sub(sa.normal, want)) < 1e-9, "hand{s} faces {:?}, the joint's facing is {want:?}", sa.normal);
        let claw = format!("claw{s}");
        let bone = |l: &gb_rig::Layout| l.bones.iter().find(|x| x.name == claw).unwrap().clone();
        let (ba, bb) = (bone(&a), bone(&b));
        assert!(len(sub(ba.position, bb.position)) < 1e-6, "{claw} moved");
        assert_eq!(bb.parent.as_deref(), Some(owner.as_str()));
        // The seated clay: the same field at points around the claw.
        let field = |l: &gb_rig::Layout, q: V3| l.primitives.iter().filter(|x| x.bone_name() == Some(claw.as_str()) && !x.subtract).map(|x| x.sdf(q)).fold(f64::INFINITY, f64::min);
        let mut worst = 0.0f64;
        for i in 0..125 {
            let q = add(ba.position, [((i % 5) as f64 - 2.0) * 0.01, ((i / 5 % 5) as f64 - 2.0) * 0.01, ((i / 25) as f64 - 2.0) * 0.01]);
            worst = worst.max((field(&a, q) - field(&b, q)).abs());
        }
        assert!(worst < 1e-6, "{claw}'s clay changed by {worst:.2e}");
        eprintln!("evidence: socket reparent {owner} -> fin_b{s}: joint {:.1e}, normal {:.1e}, claw bone {:.1e}, claw field {worst:.1e}",
            len(sub(ja.position, jb.position)), len(sub(sa.normal, sb.normal)), len(sub(ba.position, bb.position)));
    }
    build(&moved, &tmp.join("glb3"));

    // A socket label nobody carries fails at the mount, naming the labels.
    let mut bad = rec.clone();
    bad["parts"][1]["mount"]["socket"] = json!("paw");
    let (code, path) = refused(&bad, &tmp, "unknown-socket");
    assert_eq!((code.as_str(), path.as_str()), ("socket.unknown", "/parts/1/mount/socket"));
}

/// A membrane's anchors follow a remap when the joint they name is removed,
/// and a host edit that moves an anchor reports it in the preview.
#[test]
fn host_edits_report_displaced_anchors_and_remap_rewrites_them() {
    let tmp = scratch("v4-anchor-edit");
    let src = save(&tmp, "src.json", &webbed());
    // A host edit that folds rail A behind the web's root fails at the
    // membrane and writes nothing.
    let out = tmp.join("inverted.json");
    let err = preview(&src, &json!([{"op": "reparent", "joint": "fin_a", "parent": "fin", "keep": "local"}]), Some(&out)).unwrap_err();
    let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("{err:#}"));
    assert!(d.code.starts_with("membrane.") && d.path == "/parts/1/params/rails", "{} {}", d.code, d.path);
    assert!(!out.exists());
    // keep: local moves fin_b's subtree out along fin_a, and with it the
    // web's rail B; the preview lists exactly those anchors.
    let p = preview(&src, &json!([{"op": "reparent", "joint": "fin_b", "parent": "fin_a", "keep": "local"}]), None).unwrap();
    assert_eq!(p["applicable"], true, "{}", p["diagnostics"]);
    let moved: BTreeMap<String, f64> = p["displacedAnchors"].as_array().unwrap().iter()
        .map(|x| (format!("{}{}", x["membrane"].as_str().unwrap(), x["anchor"].as_str().unwrap()), x["distance"].as_f64().unwrap())).collect();
    let want: Vec<String> = ["web_L", "web_R"].iter().flat_map(|m| ["/parts/1/params/rails/1/1", "/parts/1/params/rails/1/2"].map(|a| format!("{m}{a}"))).collect();
    assert_eq!(moved.keys().cloned().collect::<Vec<_>>(), want, "{moved:?}");
    assert!(moved.values().all(|d| *d > 0.05), "{moved:?}");
    assert!(p["changes"][0]["reach"]["attachments"]["anchored"].as_array().unwrap().iter().any(|a| a["anchor"] == "/parts/1/params/rails/1/1"));
    // A world-keeping reparent displaces nothing.
    let p = preview(&src, &json!([{"op": "reparent", "joint": "fin_a", "parent": "fin"}]), None).unwrap();
    assert_eq!(p["displacedAnchors"], json!([]), "{}", p["displacedAnchors"]);

    // Removing an anchored joint without a remap fails at the anchor;
    // remapping it onto its parent rewrites the anchor and builds.
    let err = preview(&src, &json!([{"op": "removeJoint", "joint": "fin_a_tip"}]), None).unwrap_err();
    let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("{err:#}"));
    assert_eq!((d.code, d.path.as_str()), ("rig.unknownAnchor", "/parts/1/params/rails/0/2/joint"));
    let remap = json!([{"op": "removeJoint", "joint": "fin_a_tip", "remap": {"fin_a_tip_L": "fin_a_L", "fin_a_tip_R": "fin_a_R"}}]);
    // Here the rewritten rail names fin_a twice: refused at that anchor.
    let err = preview(&src, &remap, None).unwrap_err();
    let d = err.root_cause().downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("{err:#}"));
    assert_eq!((d.code, d.path.as_str()), ("membrane.collapsedRail", "/parts/1/params/rails/0/2"));
    // A rail running straight from the root to the tip takes the remap.
    let mut r = webbed();
    r["parts"][1]["params"]["rails"][0] = json!([{"joint": "fin_mid", "at": [0.02, 0, 0.012]}, {"joint": "fin_a_tip"}]);
    let src = save(&tmp, "short.json", &r);
    let out = tmp.join("remapped.json");
    let p = preview(&src, &remap, Some(&out)).unwrap();
    assert_eq!(p["applicable"], true, "{}", p["diagnostics"]);
    assert_eq!(read_json(&out)["parts"][1]["params"]["rails"][0][1], json!({"joint": "fin_a"}));
    build(&out, &tmp.join("glb"));
}

/// A paired feature's right anchors are the local mirrors of its left ones,
/// also where `at` has a lateral component in an authored joint's own frame
/// or a socket's frame (the web's root anchor sits 0.02 along fin_mid's x).
#[test]
fn paired_anchors_with_lateral_offsets_mirror_locally() {
    let mut r = slice_swimmer();
    r["parts"].as_array_mut().unwrap().push(json!({"uid": "pin", "part": "volume", "mirror": true, "params": {
        "anchors": [{"joint": "fin_mid", "at": [0.02, 0.01, 0.012]}, {"socket": "claw", "at": [0.01, 0.004, 0.003]}], "width": 0.01, "depth": 0.01}}));
    let lay = gb_rig::layout(&gb_core::Recipe::from_value(r).unwrap()).unwrap();
    let j = |n: &str| lay.skeleton.get(n).unwrap().position;
    let (a, b) = (j("fin_L"), j("fin_R"));
    let (o, n) = (lerp3(a, b, 0.5), norm(sub(a, b)));
    let mut worst = 0f64;
    let mut count = 0;
    let web = |s: &str| lay.membranes.iter().find(|m| m.name == format!("web{s}")).unwrap().rails.iter().flatten().map(|x| x.point).collect::<Vec<_>>();
    let pin = |s: &str| lay.volumes.iter().find(|v| v.name == format!("pin{s}")).unwrap().anchors.iter().map(|x| x.point).collect::<Vec<_>>();
    for (l, rr) in [(web("_L"), web("_R")), (pin("_L"), pin("_R"))] {
        for (p, q) in l.iter().zip(&rr) {
            worst = worst.max(len(sub(reflect(*p, o, n), *q)));
            count += 1;
        }
    }
    assert!(worst < 1e-9, "a right anchor is {worst:.2e} off the left's local mirror");
    eprintln!("evidence: {count} paired anchors (web rails, a joint and a socket anchor with lateral offsets) mirror within {worst:.1e}");
}

/// A socket facing along its joint's up has no up across its normal: its
/// resolved basis (the joint's z, projected) is the one anchors use, on a
/// tilted, mirrored joint, with an offset on every axis.
#[test]
fn a_socket_facing_its_joints_up_shares_its_basis_with_anchors() {
    let mut r = slice_swimmer();
    let joints = r["skeleton"]["joints"].as_array_mut().unwrap();
    let tip = joints.iter_mut().find(|j| j["id"] == "fin_b_tip").unwrap();
    tip["socket"] = json!("barb");
    tip["facing"] = json!([0, 1, 0]);
    r["parts"].as_array_mut().unwrap().push(json!({"uid": "pin", "part": "volume", "mirror": true, "params": {
        "anchors": [{"joint": "fin_b"}, {"socket": "barb", "at": [0.01, 0.004, 0.003]}], "width": 0.01, "depth": 0.01}}));
    let lay = gb_rig::layout(&gb_core::Recipe::from_value(r).unwrap()).unwrap();
    let mut worst = 0f64;
    let mut points = vec![];
    for side in ["_L", "_R"] {
        let s = lay.sockets.iter().find(|s| s.name == format!("barb{side}")).unwrap();
        let up = s.up.expect("a joint socket carries its resolved up");
        // The joint is tilted, so the socket's normal is no world axis.
        assert!(s.normal.iter().all(|c| c.abs() < 0.999), "{:?}", s.normal);
        assert!(dot(up, s.normal).abs() < 1e-9 && (len(up) - 1.0).abs() < 1e-9);
        let a = &lay.volumes.iter().find(|v| v.name == format!("pin{side}")).unwrap().anchors[1];
        worst = worst.max(len(sub(a.axes[1], up))).max(len(sub(a.axes[2], s.normal)));
        // The offset is applied in that basis, x mirrored on the right.
        let x = if side == "_R" { -0.01 } else { 0.01 };
        let want = add(s.point, add(add(scale(a.axes[0], x), scale(a.axes[1], 0.004)), scale(a.axes[2], 0.003)));
        worst = worst.max(len(sub(a.point, want)));
        points.push(a.point);
    }
    let j = |n: &str| lay.skeleton.get(n).unwrap().position;
    let (a, b) = (j("fin_L"), j("fin_R"));
    let mirror = len(sub(reflect(points[0], lerp3(a, b, 0.5), norm(sub(a, b))), points[1]));
    assert!(worst < 1e-9 && mirror < 1e-9, "basis {worst:.2e}, mirror {mirror:.2e}");
    eprintln!("evidence: a socket facing its joint's up shares its basis with anchors within {worst:.1e}; the offset anchor mirrors within {mirror:.1e}");
}
