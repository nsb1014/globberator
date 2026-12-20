//! Phase 4 membrane tests from docs/construction-roadmap.md: the phase 4 row
//! of the swimmer integration slice (an anchored, mirrored web between the
//! branched fin's tips, exported and reimported on every game LOD at rest,
//! folded and extended) and the membrane and anchor faults, which fail at
//! their pointer and write nothing.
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
    r["version"] = json!(2);
    r["clay"]["voxel"] = json!(0.016);
    r["spine"].as_array_mut().unwrap().insert(1, json!({"id": "mid", "x": 0.35, "y": 0.63, "z": 0, "w": 0.16, "h": 0.18}));
    r["rig"]["spine"].as_array_mut().unwrap().insert(1, json!({"name": "bend", "station": "mid"}));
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
    r["motion"] = json!({"locomotion": "axial_lateral", "include": ["swim"]});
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
        tracks.insert(key.clone(), json!([[0.0, 0, 0, 0], [0.5, f[0], f[1], f[2]], [1.0, e[0], e[1], e[2]], [1.5, 0, 0, 0]]));
    }
    json!({"loop": false, "tracks": tracks})
}

fn with_spread(dir: &Path, name: &str, r: &mut Value, fold: f64) -> PathBuf {
    let path = save(dir, name, r);
    r["motion"]["include"] = json!(["swim", "spread"]);
    r["motion"]["clips"] = json!({"spread": spread_clip(&path, fold)});
    save(dir, name, r)
}

fn build_lods(recipe: &Path, out: &Path) -> (PathBuf, Value) {
    let r = cli(&["build", recipe.to_str().unwrap(), "--out", out.to_str().unwrap(), "--lods", LODS])
        .unwrap_or_else(|e| panic!("build {}: {e:#}", recipe.display()));
    assert_eq!(r["validation"]["errors"], 0, "{r}");
    let report = read_json(Path::new(r["report"].as_str().unwrap()));
    (PathBuf::from(r["glb"].as_str().unwrap()), report)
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
/// membrane, fault, grid cell and clip time; the export still writes, so
/// the asset can be inspected, and the delivery check fails on it.
#[test]
fn folding_a_web_past_its_rails_is_reported_with_its_time() {
    let tmp = scratch("v4-membrane-overfold");
    let mut r = webbed();
    // Wide hinges so the clip can drive the branches across each other.
    for j in r["skeleton"]["joints"].as_array_mut().unwrap() {
        if j.get("constraint").is_some() { j["constraint"]["min"] = json!(-90); j["constraint"]["max"] = json!(90); }
    }
    let recipe = with_spread(&tmp, "overfold.json", &mut r, 70.0);
    let (_, report) = build_lods(&recipe, &tmp.join("out"));
    let m = &report["membranes"][0];
    assert_eq!(m["pass"], false, "{m}");
    assert_eq!(m["rest"]["faults"], json!([]), "{m}");
    let faults = m["clips"]["spread"]["faults"].as_array().unwrap();
    assert!(!faults.is_empty(), "{m}");
    for f in faults {
        assert!(["membrane.crossedRails", "membrane.collapsedSpan", "membrane.invertedFace"].contains(&f["code"].as_str().unwrap()), "{f}");
        let t = f["time"].as_f64().unwrap();
        assert!(t > 0.0 && t < 1.5, "{f}");
    }
    assert_eq!(m["clips"]["swim"]["faults"], json!([]), "{m}");
    let check = cli(&["check", recipe.to_str().unwrap(), "--out", tmp.join("check").to_str().unwrap()]).unwrap();
    assert_eq!(check["pass"], false, "{check}");
    assert!(check.to_string().contains("membrane"), "{check}");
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

    // Version 1 cannot carry anchored membranes.
    let mut v1 = webbed();
    v1["version"] = json!(1);
    v1.as_object_mut().unwrap().remove("skeleton");
    let (code, _) = refused(&v1, &tmp, "v1");
    assert!(code.starts_with("recipe.") || code.starts_with("rig."), "{code}");
}
