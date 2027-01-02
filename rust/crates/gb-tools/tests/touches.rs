//! `motion touch`: which parts touch in a clip, read from the exported file. What
//! is expected here is worked out from the file's own triangles, not by the tool.
mod common;
use common::{cli, scratch, write_json};
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// A bare trunk with an arm on each side that goes out and then back along it.
fn creature() -> Value {
    let mut r = gb_tools::ops::new_recipe("reacher", "blank").unwrap();
    r["clay"] = json!({"voxel": 0.012, "smoothing": 3, "weightFalloff": 0.012});
    r["spine"] = json!([{"id": "r0", "y": 0.5, "z": -0.5, "w": 0.15, "h": 0.15}, {"id": "r1", "y": 0.5, "z": 0.5, "w": 0.15, "h": 0.15}]);
    r["rig"] = json!({"spine": [{"name": "pelvis", "station": "r0"}, {"name": "chest", "station": "r1"}]});
    r["limbs"] = json!([{"uid": "arm", "generator": "chain", "role": "arm", "mirror": true, "mount": {"bind": ["r0", "r1", 0.8], "theta": 0},
        "segments": [[0.26, 0.0, 0.0], [0.02, 0.0, -0.22], [0.0, 0.0, -0.16]], "radii": [0.045, 0.035, 0.03, 0.03], "bendLimits": [[0, 150], null]}]);
    r["rig"]["constraints"]["arm_0_L"]=json!({"type":"hinge","axis":[0,1,0],"min":0,"max":DEEP});
    r["rig"]["constraints"]["arm_0_R"]=json!({"type":"hinge","axis":[0,1,0],"min":-DEEP,"max":0});
    r["motion"] = json!({"include": ["press"], "clips": {"press": swing([1.0, 1.0], DEEP)}});
    r
}
const DEEP: f64 = 23.0;
/// Both arms swing in to the flanks and out again, the left by `share[0]` of it.
fn swing(share: [f64; 2], degrees: f64) -> Value {
    let key = |d: f64| json!([[0, 0, 0, 0], [0.5, 0, d, 0], [1, 0, 0, 0]]);
    json!({"length": 1.0, "loop": false, "tracks": {"bone:arm_0_L.rotation": key(degrees * share[0]), "bone:arm_0_R.rotation": key(-degrees * share[1])}})
}

fn save(dir: &Path, name: &str, r: &Value) -> PathBuf { let p = dir.join(name); write_json(&p, r); p }
fn export(dir: &Path, name: &str, r: &Value) -> PathBuf {
    let b = gb_tools::build_asset(&Recipe::from_value(r.clone()).unwrap(), &gb_tools::BuildOptions { texture: 256, ao_rays: 4, triangles: vec![6000, 2500, 1200], ..Default::default() }).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, &b.glb).unwrap();
    p
}
fn touch_printed(file: &Path, more: &[&str]) -> anyhow::Result<Value> {
    let mut args = vec!["motion", "touch", file.to_str().unwrap()];
    args.extend(more);
    cli(&args)
}
// Geometry regressions compare all measured rows, not the compact console
// projection. Broad scans keep those exact rows in their saved report.
fn touch(file: &Path, more: &[&str]) -> anyhow::Result<Value> {
    if more.iter().any(|s| matches!(*s, "--between" | "--like" | "--list")) {
        return touch_printed(file,more);
    }
    let mut args=more.to_vec();
    let automatic=!args.contains(&"--out");
    let dir=file.with_extension("touch-review");
    if automatic { args.extend(["--out",dir.to_str().unwrap()]); }
    let shown=touch_printed(file,&args)?;
    let mut full=common::read_json(Path::new(shown["report"].as_str().unwrap()));
    full["seconds"]=shown["seconds"].clone();
    if automatic {
        for k in ["report","sheet"] { full.as_object_mut().unwrap().shift_remove(k); }
    }
    Ok(full)
}
fn findings(report: &Value) -> impl Iterator<Item = &Value> {
    report["pairs"].as_array().unwrap().iter().chain(report["estimates"].as_array().into_iter().flatten())
}
fn pair<'a>(report: &'a Value, a: &str, b: &str) -> Option<&'a Value> { findings(report).find(|p| p["between"] == json!([a, b])) }
fn num(v: &Value) -> f64 { v.as_f64().unwrap_or_else(|| panic!("not a number: {v}")) }

/// The triangles of one part at a time, in meters.
fn part(glb: &GlbAsset, lod: usize, name: &str, t: Option<f64>) -> Vec<[V3; 3]> {
    let j = &glb.glb.json;
    let id = j["scenes"][0]["extras"]["globberator"]["regions"].as_array().unwrap().iter().position(|r| r == name).unwrap() as f32;
    let mesh = j["nodes"][glb.mesh_nodes()[lod].0]["mesh"].as_u64().unwrap() as usize;
    let own = glb.glb.read(j["meshes"][mesh]["primitives"][0]["attributes"]["_REGION"].as_u64().unwrap() as usize).unwrap().0;
    let m = glb.scene(lod, t.map(|_| "press"), t.unwrap_or(0.0), false).unwrap().meshes.remove(0);
    m.indices.chunks_exact(3).filter(|c| c.iter().filter(|v| own[**v as usize] as f32 == id).count() >= 2)
        .map(|c| [0, 1, 2].map(|k| [0, 1, 2].map(|a| m.positions[3 * c[k] as usize + a] as f64))).collect()
}

/// Where an arm starts, and meters to a unit of the recipe.
fn root(glb: &GlbAsset, side: &str) -> (V3, f64) {
    let name = format!("arm_0_{side}");
    (glb.joint_positions(None, 0.0).unwrap().into_iter().find(|b| b.0 == name).unwrap().1, glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap())
}

/// How far a point is from a triangle: to its plane if it is over it, else to an edge.
fn off(p: V3, c: &[V3; 3]) -> f64 {
    let n = norm(cross(sub(c[1], c[0]), sub(c[2], c[0])));
    let edge = |k: usize| (c[k], sub(c[(k + 1) % 3], c[k]));
    if (0..3).all(|k| { let (a, e) = edge(k); dot(cross(e, sub(p, a)), n) >= 0.0 }) { return dot(sub(p, c[0]), n).abs(); }
    (0..3).map(|k| { let (a, e) = edge(k); let t = (dot(sub(p, a), e) / dot(e, e)).clamp(0.0, 1.0); len(sub(p, add(a, scale(e, t)))) }).fold(f64::INFINITY, f64::min)
}

/// How deep the arm is in the trunk, in meters, or less than 0 if it isn't. The
/// trunk's side bulges everywhere there, so a point is in it when it is behind the
/// face that is nearest.
fn deepest(glb: &GlbAsset, lod: usize, side: &str, t: f64) -> f64 {
    let (at, unit) = root(glb, side);
    let past = |p: &V3| (-0.6..-0.2).contains(&((p[2] - at[2]) / unit));
    let way = if side == "L" { 1.0 } else { -1.0 };
    let trunk: Vec<[V3; 3]> = part(glb, lod, "body", Some(t)).into_iter().zip(part(glb, lod, "body", None))
        .filter(|(c, r)| r.iter().all(|p| past(p) && p[0] * way > 0.0) && len(cross(sub(c[1], c[0]), sub(c[2], c[0]))) > 0.0).map(|x| x.0).collect();
    assert!(trunk.len() > 20, "{}", trunk.len());
    part(glb, lod, &format!("arm_{side}"), Some(t)).iter().zip(part(glb, lod, &format!("arm_{side}"), None)).flat_map(|(c, r)| (0..3).filter(|k| past(&r[*k])).map(|k| c[k]).collect::<Vec<_>>())
        .map(|p| {
            let (d, c) = trunk.iter().map(|c| (off(p, c), c)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            if dot(sub(p, c[0]), cross(sub(c[1], c[0]), sub(c[2], c[0]))) < 0.0 { d } else { -d }
        }).fold(f64::NEG_INFINITY, f64::max)
}

#[test]
fn a_hand_in_the_flank_is_as_deep_as_the_file_says_on_both_sides_at_every_detail_level() {
    let dir = scratch("touch-depth");
    let mut r = creature();
    r["motion"]["clips"]["press"] = swing([1.0, 0.9], DEEP);
    let file = export(&dir, "a.glb", &r);
    let glb = GlbAsset::load(&std::fs::read(&file).unwrap()).unwrap();
    let unit = root(&glb, "L").1;
    let report = touch(&file, &["--between", "arm,body", "--lod", "all"]).unwrap();
    let levels = report["lods"].as_array().unwrap();
    assert!(levels.iter().all(|l| num(&l["toleranceM"]) > 0.0));
    assert_eq!(levels.last().unwrap()["toleranceM"], report["toleranceM"]);
    assert!(report["note"].as_str().unwrap().contains("byM is the intent violation"));
    let rows = report["pairs"].as_array().unwrap();
    assert_eq!(rows.len(), 6, "each side at each level: {report}");
    for row in rows {
        let (side, lod) = (&row["between"][0].as_str().unwrap()[4..], row["lod"].as_u64().unwrap() as usize);
        let t = num(&row["worst"]["time"]);
        let want = deepest(&glb, lod, side, t);
        assert!(want > 0.01 * unit, "the fixture does press in: {want}");
        assert!((num(&row["worst"]["depthM"]) - want).abs() < 0.002 * unit, "{side} {lod}: {want} {}", row["worst"]);
        assert!((t - 0.5).abs() < 0.02 && row["worst"]["state"] == "inside" && row["worst"]["wrong"].is_null(), "{}", row["worst"]);
        // It begins and ends where the file does, to within the closest look.
        let span = &row["spans"][0];
        assert_eq!(row["spans"].as_array().unwrap().len(), 1);
        for (edge, away) in [("from", -1.0), ("to", 1.0)] {
            let t = num(&span[edge]);
            assert!(deepest(&glb, lod, side, t + away * 0.03) < 0.002 && deepest(&glb, lod, side, t - away * 0.03) > -0.002, "{side} {lod} {edge} {t}");
        }
        // The joint it names does undo it, by about as much as it says.
        let arm = row["worst"]["joints"].as_array().unwrap().iter().find(|j| j["bone"] == format!("arm_0_{side}")).unwrap();
        assert!((num(&arm["degrees"]) * num(&arm["mPerDegree"]) - want).abs() < 0.002 * unit, "{arm}");
    }
    let of = |s: &str, l: u64| num(&rows.iter().find(|r| r["between"][0] == s && r["lod"] == l).unwrap()["worst"]["depthM"]);
    for l in 0..3 { assert!(of("arm_L", l) > of("arm_R", l) + 0.002 * unit, "the left goes in further"); }
    assert!(report["lods"][0]["coverage"][0]["closerLooks"].as_u64().unwrap() > 0);
}

#[test]
fn a_joint_that_only_bends_is_not_an_overlap_and_a_hand_held_clear_says_how_far() {
    let dir = scratch("touch-clear");
    let mut r = creature();
    r["motion"]["clips"]["press"] = swing([1.0, 1.0], 5.0);
    let file = export(&dir, "a.glb", &r);
    let scan = touch(&file, &["--lod", "all"]).unwrap();
    assert!(scan.get("asMeant").is_none() && scan["pairs"] == json!([]), "{scan}");
    let named = touch(&file, &["--between", "arm_L,body"]).unwrap();
    let row = pair(&named, "arm_L", "body").unwrap();
    assert!(row["joined"] == true && row["worst"]["state"] == "apart", "{row}");
    let glb = GlbAsset::load(&std::fs::read(&file).unwrap()).unwrap();
    // Every corner of the hand to every corner of the flank can only be further.
    let (hand, flank) = (part(&glb, 0, "arm_L", Some(0.5)), part(&glb, 0, "body", Some(0.5)));
    let (at, unit) = root(&glb, "L");
    let least = hand.iter().zip(part(&glb, 0, "arm_L", None)).flat_map(|(c, r)| (0..3).filter(|k| r[*k][2] < at[2] - 0.2 * unit).map(|k| c[k]).collect::<Vec<_>>()).flat_map(|p| flank.iter().flatten().map(move |q| len(sub(p, *q)))).fold(f64::INFINITY, f64::min);
    let gap = num(&row["worst"]["gapM"]);
    assert!(gap > 0.0 && gap <= least + 1e-4 && gap > least - 0.05 * unit, "{gap} {least}");
}

#[test]
fn a_piece_set_into_the_flank_is_at_home_there_and_is_hit_by_the_hand_however_the_creature_is_turned() {
    let dir = scratch("touch-nested");
    let mut r = creature();
    // A separate ball half sunk in each flank, where the hand comes down.
    r["parts"] = json!([{"uid": "ball", "part": "prims", "surface": "separate", "orient": "surface", "mirror": true, "mount": {"bind": ["r0", "r1", 0.35], "theta": 0},
        "params": {"shapes": [{"type": "ellipsoid", "center": [0, 0, 0], "radii": [0.045, 0.045, 0.045]}]}}]);
    let still = export(&dir, "a.glb", &r);
    let mut turned = r.clone();
    // Deliberately rotate the whole fixture to test frame-invariant depth.
    turned["rig"]["constraints"]["pelvis"]=json!({"type":"free","forward":[0,0,1],"up":[0,1,0]});
    turned["motion"]["clips"]["press"]["tracks"]["bone:pelvis.rotation"] = json!([[0, 30, 70, 20], [1, 30, 70, 20]]);
    let turned = export(&dir, "b.glb", &turned);
    let (a, b) = (touch(&still, &["--lod", "all"]).unwrap(), touch(&turned, &["--lod", "all"]).unwrap());
    for side in ["L", "R"] {
        let (ball, arm) = (format!("ball_{side}"), format!("arm_{side}"));
        assert!(pair(&a, "body", &ball).is_none(), "it was set in there: {a}");
        assert_eq!(pair(&touch(&still, &["--between", &format!("{ball},body")]).unwrap(), &ball, "body").unwrap()["joined"], true);
        let deep = |r: &Value| num(&pair(r, &arm, &ball).unwrap_or_else(|| panic!("{ball}: {r}"))["worst"]["depthM"]);
        assert!(deep(&a) > 0.005 && (deep(&a) - deep(&b)).abs() < 1e-3, "{} {}", deep(&a), deep(&b));
    }
}

#[test]
fn the_same_input_gives_the_same_report_from_a_file_or_a_recipe_and_a_scan_agrees_with_a_named_pair() {
    let dir = scratch("touch-same");
    let recipe = save(&dir, "r.json", &creature());
    let file = export(&dir, "a.glb", &creature());
    let quiet = |mut v: Value| { v.as_object_mut().unwrap().remove("seconds"); v };
    for (path, more) in [(&file, vec![]), (&recipe, vec!["--between", "arm,body"])] {
        assert_eq!(quiet(touch(path, &more).unwrap()), quiet(touch(path, &more).unwrap()));
    }
    let scan = touch(&file, &[]).unwrap();
    let named = touch(&file, &["--between", "body,arm"]).unwrap();
    let clay = touch(&recipe, &["--between", "body,arm"]).unwrap();
    for side in ["arm_L", "arm_R"] {
        let of = |r: &Value| num(&pair(r, "body", side).unwrap_or_else(|| panic!("{side}: {r}"))["worst"]["depthM"]);
        assert!((of(&scan) - of(&named)).abs() < 5e-4 && (of(&clay) - of(&named)).abs() < 0.004, "{} {} {}", of(&scan), of(&named), of(&clay));
    }
    let e = touch(&recipe, &["--lod", "1"]).unwrap_err();
    let diag=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((diag.code,diag.path.as_str(),diag.received.clone()),("touch.recipeLod","--lod",Some(json!(1))));
    assert_eq!(diag.allowed["const"],0);
    let e = touch(&file, &["--between", "arm_L,wing"]).unwrap_err();
    let diag=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((diag.code,diag.path.as_str(),diag.received.clone()),("touch.unknownSelection","--between",Some(json!("wing"))));
    assert!(diag.allowed["examplesOfAvailableGroups"].as_array().unwrap().contains(&json!("arm_R")));
    let e = touch(&file, &["--between", "arm_L,bone:arm_1_L"]).unwrap_err();
    let diag=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((diag.code,diag.path.as_str(),diag.received.clone()),("touch.sharedSkin","--between",Some(json!(["arm_L","bone:arm_1_L"]))));
    assert_eq!(diag.allowed["disjointSkin"],true);
    let bone = touch(&file, &["--between", "bone:arm_2,body"]).unwrap();
    assert_eq!(bone["pairs"].as_array().unwrap().len(), 2, "{bone}");
}

#[test]
fn what_a_recipe_means_decides_what_is_wrong() {
    let dir = scratch("touch-meant");
    let file = export(&dir, "a.glb", &creature());
    let deep = num(&pair(&touch(&file, &["--between", "arm_L,body"]).unwrap(), "arm_L", "body").unwrap()["worst"]["depthM"]);
    let with = |rows: Value| -> Value {
        let mut r = creature();
        r["motion"]["touches"] = rows;
        let recipe = save(&dir, "meant.json", &r);
        pair(&touch(&file, &["--between", "arm_L,body", "--recipe", recipe.to_str().unwrap()]).unwrap(), "arm_L", "body").unwrap()["worst"].clone()
    };
    let at = [0.45, 0.55];
    let row = |kind: &str, more: Value| { let mut v = json!({"between": ["body", "arm"], "as": kind, "start": at[0], "end": at[1]}); for (k, x) in more.as_object().unwrap() { v[k] = x.clone(); } v };
    // Outside the declared interval the raw overlap remains measurable, but is not a declared discrepancy.
    let press = with(json!([row("press", json!({"depth": deep + 0.002}))]));
    assert!(press["outsideDeclaredContactWindow"] == true && press["wrong"].is_null() && num(&press["depthM"]) > 0.0 && num(&press["depthM"]) < deep, "{press}");
    let all = json!({"start": 0.0, "end": 1.0});
    let shallow = with(json!([{"between": ["arm", "body"], "as": "press", "depth": 0.5 * deep}]));
    assert!(shallow["wrong"] == "too deep" || shallow["wrong"] == "does not touch", "{shallow}");
    let short = with(json!([row("press", json!({"depth": 0.5 * deep, "clips": ["press"]}))]));
    assert!(short["byM"].as_f64().unwrap_or_else(|| {assert_eq!(short["outsideDeclaredContactWindow"],true);num(&short["depthM"])}) > 0.4 * deep, "{short}");
    assert_eq!(with(json!([row("rest", json!({}))]))["wrong"], "goes in");
    let clear = with(json!([row("clear", json!({"gap": 0.5, "start": 0.0, "end": 0.1}))]));
    assert_eq!(clear["wrong"], "too close", "{clear}");
    // The last row that fits has the last word.
    let last = with(json!([row("clear", all.clone()), {"between": ["arm", "body"], "as": "rest", "start": 0.0, "end": 0.05}]));
    assert!(last["wrong"] == "does not touch" || last["wrong"] == "goes in", "{last}");
}

#[test]
fn a_touch_that_cannot_be_read_says_where_and_what_to_write() {
    let refused = |row: Value| -> gb_core::diagnostic::Diagnostic {
        let mut r = creature();
        r["motion"]["touches"] = json!([row]);
        let e = gb_tools::build_asset(&Recipe::from_value(r).unwrap(), &gb_tools::BuildOptions { texture: 64, ao_rays: 4, voxel: Some(0.03), triangles: vec![1000], ..Default::default() }).err().expect("refused");
        let d = e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("{e:#}"));
        d.clone()
    };
    for (row,path,code,received) in [
        (json!({"between":["arm","body"],"as":"poke"}),"/motion/touches/0/as","motion.touchKind",Some(json!("poke"))),
        (json!({"between":["arm"],"as":"rest"}),"/motion/touches/0/between","motion.touchBetween",Some(json!(["arm"]))),
        (json!({"between":["arm","body"],"as":"press"}),"/motion/touches/0/depth","motion.touchPressDepth",None),
        (json!({"between":["arm","body"],"as":"rest","gap":0.1}),"/motion/touches/0/gap","motion.touchFieldKind",Some(json!(0.1))),
        (json!({"between":["arm","wing"],"as":"rest"}),"/motion/touches/0/between/1","rig.orphanBinding",Some(json!("wing"))),
        (json!({"between":["bone:arm_9","body"],"as":"rest"}),"/motion/touches/0/between/0","rig.orphanBinding",Some(json!("bone:arm_9"))),
        (json!({"between":["arm","body"],"as":"rest","clips":["nap"]}),"/motion/touches/0/clips/0","motion.unknownClip",Some(json!("nap"))),
        (json!({"between":["arm","body"],"as":"rest","depht":1}),"/motion/touches/0/depht","motion.touchField",Some(json!("depht"))),
    ] {
        let d=refused(row.clone());
        assert_eq!((d.code,d.path.as_str(),d.received.clone()),(code,path,received),"{row}");
        match code {
            "motion.touchKind"=>assert_eq!(d.allowed["enum"],json!(["clear","rest","press"])),
            "motion.touchBetween"=>assert_eq!((d.allowed["minItems"].as_u64(),d.allowed["maxItems"].as_u64()),(Some(2),Some(2))),
            "motion.touchPressDepth"=>assert_eq!(d.allowed["exclusiveMinimum"],0),
            "motion.touchFieldKind"=>assert_eq!(d.allowed["not"],json!({})),
            "rig.orphanBinding"=>assert!(d.allowed["partNames"].as_array().unwrap().contains(&json!("arm_L"))),
            "motion.unknownClip"=>assert!(d.allowed["enum"].as_array().unwrap().contains(&json!("press"))),
            "motion.touchField"=>assert!(d.allowed["enum"].as_array().unwrap().contains(&json!("depth"))),
            _=>unreachable!(),
        }
    }
}

#[test]
fn a_renamed_limb_keeps_its_touches() {
    let mut r = creature();
    r["motion"]["touches"] = json!([{"between": ["arm_L", "body"], "as": "rest"}, {"between": ["bone:arm_1+bone:arm_2_L", "body"], "as": "clear"}, {"between": ["armor", "body"], "as": "clear"}]);
    let next = gb_tools::ops::apply_ops(&r, &[json!({"op": "rename", "uid": "arm", "to": "wing"})]).unwrap().0;
    let names: Vec<&Value> = next["motion"]["touches"].as_array().unwrap().iter().map(|t| &t["between"][0]).collect();
    assert_eq!(names, ["wing_L", "bone:wing_1+bone:wing_2_L", "armor"]);
}

#[test]
fn a_shape_that_fills_the_flank_is_named_as_what_brings_it_there() {
    let dir = scratch("touch-shape");
    let mut r = creature();
    // The hand stays where it is, and the flank swells into it.
    r["shapes"] = json!({"fed": {"ops": [{"op": "inflate", "mask": {"capsule": [[0, 0.5, -0.35], [0, 0.5, 0.0]], "radius": 0.17}, "falloff": 0.06, "strength": 0.12}]}});
    r["motion"]["clips"]["press"] = json!({"length": 1.0, "loop": false, "tracks": {"shape:fed": [[0, 0], [0.5, 1], [1, 0]]}});
    let file = export(&dir, "a.glb", &r);
    let report = touch(&file, &["--between", "arm_L,body", "--lod", "all"]).unwrap();
    for row in report["pairs"].as_array().unwrap() {
        let w = &row["worst"];
        assert!(w["state"] == "inside" && (num(&w["time"]) - 0.5).abs() < 0.02, "{w}");
        let s = &w["shapes"].as_array().unwrap_or_else(|| panic!("{w}"))[0];
        assert!(s["shape"] == "fed" && num(&s["movesM"]) > 0.03, "{s}");
    }
    let rest=touch(&file,&["--between","arm_L,body","--to","0"]).unwrap();
    let w=&pair(&rest,"arm_L","body").unwrap()["worst"];
    assert!(w["depthM"].as_f64().unwrap_or(0.)==0. && w["wrong"].is_null(),"clear before it swells: {rest}");
}

#[test]
fn an_edit_is_measured_at_the_same_places_or_says_they_are_stale() {
    let dir = scratch("touch-like");
    let file = export(&dir, "a.glb", &creature());
    let out = dir.join("before");
    let before = touch(&file, &["--between", "arm_L,body", "--out", out.to_str().unwrap()]).unwrap();
    assert!(Path::new(before["sheet"].as_str().unwrap()).exists());
    let like = out.join("touch.json");
    let mut eased = creature();
    eased["motion"]["clips"]["press"] = swing([0.6, 1.0], DEEP);
    let c = touch(&export(&dir, "b.glb", &eased), &["--like", like.to_str().unwrap()]).unwrap()["comparison"][0].clone();
    assert!(num(&c["sameTime"]["depthM"]) < num(&c["before"]["depthM"]) && num(&c["changeM"]) < 0.0 && c["samePlacesApartM"].is_number(), "{c}");
    assert!(c.get("coverageChanged").is_none() && c.get("intentChanged").is_none(), "{c}");
    let mut fatter = creature();
    fatter["spine"][0]["w"] = json!(0.17);
    let c = touch(&export(&dir, "c.glb", &fatter), &["--like", like.to_str().unwrap()]).unwrap()["comparison"][0].clone();
    assert!(c["samePlaces"].as_str().unwrap().contains("stale") && c.get("samePlacesApartM").is_none(), "{c}");
    // The hand goes in later instead: what was worst is clear, and something else is not.
    let mut later = creature();
    later["motion"]["clips"]["press"]["tracks"]["bone:arm_0_L.rotation"] = json!([[0, 0, 0, 0], [0.5, 0, 0, 0], [0.8, 0, DEEP, 0], [1, 0, 0, 0]]);
    let c = touch(&export(&dir, "d.glb", &later), &["--to", "0.9", "--like", like.to_str().unwrap()]).unwrap()["comparison"][0].clone();
    assert!(num(&c["sameTime"]["depthM"]) == 0.0 && num(&c["changeM"]) < -0.01, "{c}");
    assert!((num(&c["worstNow"]["time"]) - 0.8).abs() < 0.02 && num(&c["worstChangeM"]).abs() < 0.002 && c["coverageChanged"].is_object(), "{c}");
}

fn meant(r: &Value, rows: Value) -> Value { let mut r = r.clone(); r["motion"]["touches"] = rows; r }

/// Only an edit that brings a pair nearer to what was asked has a lesser number.
#[test]
fn a_space_to_keep_and_a_touch_to_make_are_compared_as_what_is_still_missing() {
    let dir = scratch("touch-residual");
    let at = |degrees: f64| { let mut r = creature(); r["motion"]["clips"]["press"] = swing([1.0, 1.0], degrees); r };
    let (near, far) = (at(12.0), at(4.0));
    let files = [export(&dir, "near.glb", &near), export(&dir, "far.glb", &far)];
    let gap = |f: &Path| num(&pair(&touch(f, &["--between", "arm_L,body"]).unwrap(), "arm_L", "body").unwrap()["worst"]["gapM"]);
    let gaps = [gap(&files[0]), gap(&files[1])];
    assert!(gaps[0] > 0.01 && gaps[1] > gaps[0] + 0.01, "{gaps:?}");
    let unit = root(&GlbAsset::load(&std::fs::read(&files[0]).unwrap()).unwrap(), "L").1;
    let half = 0.5 * (gaps[0] + gaps[1]);
    let run = |file: &Path, row: Value, like: Option<&Path>, out: &str| {
        let (recipe, out) = (save(&dir, "meant.json", &meant(&near, json!([row]))), dir.join(out));
        let mut args = vec!["--recipe", recipe.to_str().unwrap(), "--out", out.to_str().unwrap()];
        match like { Some(l) => args.extend(["--like", l.to_str().unwrap()]), None => args.extend(["--between", "arm_L,body"]) }
        touch(file, &args).unwrap()
    };
    let keep = json!({"between": ["arm", "body"], "as": "clear", "gap": half / unit, "start": 0.45, "end": 0.55});
    run(&files[0], keep.clone(), None, "a");
    let c = run(&files[1], keep, Some(&dir.join("a/touch.json")), "b")["comparison"][0].clone();
    assert!(num(&c["before"]["depthM"]) == 0.0 && num(&c["sameTime"]["depthM"]) == 0.0, "{c}");
    assert!((num(&c["before"]["byM"]) - (half - gaps[0])).abs() < 1e-3 && num(&c["worstNow"]["byM"]) == 0.0 && num(&c["changeM"]) < -0.004, "{c}");
    // Together where they should touch: nearer is better, though neither is in the other.
    let rest = json!({"between": ["arm", "body"], "as": "rest", "start": 0.45, "end": 0.55});
    run(&files[1], rest.clone(), None, "c");
    let c = run(&files[0], rest, Some(&dir.join("c/touch.json")), "d")["comparison"][0].clone();
    assert!(num(&c["changeM"]) < -0.01 && c["worstNow"]["wrong"] == "does not touch", "{c}");
    // Asked for something else, the two numbers are not of the same thing.
    let c = run(&files[0], json!({"between": ["arm", "body"], "as": "clear"}), Some(&dir.join("c/touch.json")), "e")["comparison"][0].clone();
    assert!(c["intentChanged"]["before"]["as"] == "rest" && c["intentChanged"]["now"]["as"] == "clear", "{c}");
}

/// A look through everything finds what a named pair does, where something is meant of it.
#[test]
fn a_scan_does_not_leave_out_a_touch_that_is_missing_or_a_space_that_is_too_small() {
    let dir = scratch("touch-scan-meant");
    let mut r = creature();
    r["motion"]["clips"]["press"] = swing([1.0, 1.0], 12.0);
    let file = export(&dir, "a.glb", &r);
    let gap = num(&pair(&touch(&file, &["--between", "arm_L,body"]).unwrap(), "arm_L", "body").unwrap()["worst"]["gapM"]);
    let unit = root(&GlbAsset::load(&std::fs::read(&file).unwrap()).unwrap(), "L").1;
    let both = |r: &Value, pairs: &str| { let p = save(&dir, "m.json", r); [vec![], vec!["--between", pairs]].map(|mut a| { a.extend(["--recipe", p.to_str().unwrap()]); touch(&file, &a).unwrap() }) };
    for (row, names, wrong) in [
        (json!({"between": ["arm_L", "body"], "as": "rest", "start": 0.45, "end": 0.55}), ["arm_L", "body"], Some("does not touch")),
        (json!({"between": ["arm_L", "body"], "as": "clear", "gap": 1.5 * gap / unit}), ["arm_L", "body"], Some("too close")),
        // A side that is no part of its own.
        (json!({"between": ["bone:arm_2_L", "body"], "as": "press", "depth": 0.01, "start": 0.45, "end": 0.55}), ["bone:arm_2_L", "body"], Some("does not touch")),
        (json!({"between": ["arm_L", "arm_R"], "as": "rest", "start": 0.0, "end": 0.1}), ["arm_L", "arm_R"], Some("does not touch")),
        (json!({"between": ["arm_L", "body"], "as": "clear", "gap": 0.5 * gap / unit}), ["arm_L", "body"], None),
    ] {
        let [scan, named] = both(&meant(&r, json!([row])), &names.join(","));
        assert!(scan.get("asMeant").is_none() && named.get("asMeant").is_none(), "{row}: {scan}");
        let (one, two) = (pair(&scan, names[0], names[1]).or(pair(&scan, names[1], names[0])), pair(&named, names[0], names[1]).unwrap());
        match wrong { Some(w) => { let one = one.unwrap_or_else(|| panic!("{row}: {scan}")); assert!(one["worst"]["wrong"] == w && one["worst"]["byM"] == two["worst"]["byM"], "{one} {two}"); assert!(one.get("reviewPriority").is_none() && two.get("reviewPriority").is_none()); } None => assert!(one.is_none() && two["worst"]["wrong"].is_null(), "{scan} {two}") }
    }
    // Two that share skin can't be measured, so nobody knows.
    let [scan, _] = both(&meant(&r, json!([{"between": ["bone:arm_2_L", "arm_L"], "as": "rest"}])), "arm_L,body");
    assert!(scan.get("asMeant").is_none() && scan["unmeasured"][0]["path"] == "/motion/touches/0" && scan["unmeasured"][0]["why"].as_str().unwrap().contains("share skin"), "{scan}");
}

/// A hold is only a limb resting on a part while it is firm, in seconds, and without a gap.
#[test]
fn a_hold_counts_as_a_touch_only_where_it_says_so_of_the_whole_limb() {
    let dir = scratch("touch-hold");
    let file = export(&dir, "a.glb", &{ let mut r = creature(); r["motion"]["clips"]["press"] = swing([1.0, 1.0], 4.0); r });
    let with = |more: Value, clip: Value| {
        let mut r = creature();
        let mut op = json!({"id": "grip", "op": "hold", "limb": "arm_L", "to": "skin:body", "start": 0.2, "end": 0.8, "ramp": 0.1});
        for (k, v) in more.as_object().unwrap() { op[k] = v.clone(); }
        for (k, v) in clip.as_object().unwrap() { r["motion"]["clips"]["press"][k] = v.clone(); }
        r["motion"]["clips"]["press"]["ops"] = json!([op]);
        let p = save(&dir, "h.json", &r);
        touch(&file, &["--recipe", p.to_str().unwrap()]).unwrap()
    };
    let firm = with(json!({}), json!({}));
    let row = pair(&firm, "arm_L", "body").or(pair(&firm, "body", "arm_L")).unwrap_or_else(|| panic!("{firm}"));
    assert!(firm.get("asMeant").is_none() && row["worst"]["wrong"] == "does not touch" && row["worst"]["byM"].as_f64().unwrap()>0., "{row}");
    assert!(row.get("reviewPriority").is_none());
    for s in row["spans"].as_array().unwrap() { assert!(num(&s["from"]) >= 0.3 - 1e-6 && num(&s["to"]) <= 0.7 + 1e-6, "only while it is firm: {row}"); }
    for (more, why) in [(json!({"gap": 0.02}), "gap"), (json!({"ramp": 0.3}), "firm"), (json!({"weight": 0.5}), "firm")] {
        let v = with(more, json!({}));
        assert!(v.get("asMeant").is_none() && v["unmeasured"][0]["path"] == "/motion/clips/press/ops/0" && v["unmeasured"][0]["why"].as_str().unwrap().contains(why), "{v}");
    }
}

/// Balls on the flank whose sizes and distances say how far each is in another.
fn balls() -> Value {
    let mut r = creature();
    r["motion"]["clips"]["press"] = swing([1.0, 1.0], 0.0);
    let ball = |uid: &str, out: f64, along: f64, radius: f64| json!({"uid": uid, "part": "prims", "surface": "separate", "mirror": true, "mount": {"bind": ["r0", "r1", 0.2], "theta": 0, "depth": 0},
        "params": {"shapes": [{"type": "ellipsoid", "center": [0.14 + out, 0, along], "radii": [radius, radius, radius]}]}});
    // The first is set into the flank. The others were only put where they are.
    r["parts"] = json!([ball("host", 0.0, 0.0, 0.05), ball("stray", 0.04, 0.05, 0.04), ball("seed", 0.0, 0.0, 0.02)]);
    r
}

#[test]
fn an_overlap_that_was_there_from_the_start_is_wrong_unless_one_was_built_onto_the_other() {
    let dir = scratch("touch-rest");
    let r = balls();
    let file = export(&dir, "a.glb", &r);
    let unit = root(&GlbAsset::load(&std::fs::read(&file).unwrap()).unwrap(), "L").1;
    let scan = touch(&file, &["--lod", "all"]).unwrap();
    for lod in 0..3 { for side in ["L", "R"] {
        let row = |a: &str, b: &str| { let of = |n: &str| if n == "body" { n.to_string() } else { format!("{n}_{side}") };
            findings(&scan).find(|p| p["lod"] == lod && (p["between"] == json!([of(a), of(b)]) || p["between"] == json!([of(b), of(a)]))).cloned() };
        assert!(row("host", "body").is_none(), "it is mounted there: {scan}");
        // How far two balls are into each other, and how deep one that is wholly in another is.
        for (a, b, deep) in [("host", "stray", 0.05 + 0.04 - 0.04f64.hypot(0.05)), ("host", "seed", 0.05)] {
            let row = row(a, b).unwrap_or_else(|| panic!("{a} {b} {side} {lod}: {scan}"));
            // A ball of few triangles is smaller than the ball it stands for. The seed's corners are 0.02 from its middle.
            let got = num(&row["worst"]["depthM"]) / unit + if b == "seed" { 0.02 } else { 0.0 };
            assert!(got < deep + 0.003 && got > deep * if lod == 0 { 0.75 } else { 0.5 }, "{got} {deep} {row}");
            assert!(row["worst"]["wrong"].is_null() && num(&row["atRestM"]) > 0.0 && num(&row["depthChangeFromRestM"]).abs()<0.001*unit, "{row}");
            assert_eq!(row["worst"].get("wholly").is_some(), b == "seed", "{row}");
        }
    } }
    // What is asked of a mount holds there too.
    for (row, wrong) in [(json!({"between": ["host", "body"], "as": "clear"}), Some("goes in")), (json!({"between": ["host", "body"], "as": "press", "depth": 0.01}), Some("too deep")), (json!({"between": ["host", "body"], "as": "press", "depth": 0.08}), None)] {
        let p = save(&dir, "m.json", &meant(&r, json!([row])));
        let v = touch(&file, &["--between", "host,body", "--recipe", p.to_str().unwrap()]).unwrap();
        for p in v["pairs"].as_array().unwrap() { assert!(p["worst"].get("wrong").and_then(Value::as_str) == wrong && num(&p["worst"]["setInM"]) > 0.02 * unit, "{row}: {p}"); }
    }
}

#[test]
fn a_thing_that_moves_by_itself_meets_the_body_at_every_level_and_again_with_like() {
    let dir = scratch("touch-object");
    let mut r = creature();
    // Out beside the flank at rest, and through it at 0.5 s.
    r["parts"] = json!([{"uid": "ball", "part": "prims", "surface": "separate", "mount": {"bind": ["r0", "r1", 0.2], "theta": 0, "depth": 0},
        "params": {"shapes": [{"type": "ellipsoid", "center": [0.2, 0, 0], "radii": [0.05, 0.05, 0.05]}]}}]);
    r["rig"]["constraints"]["ball"]=json!({"translation":[[-0.1,0],[0,0],[0,0]]});
    r["motion"]["clips"]["press"] = json!({"length": 1.0, "loop": false, "tracks": {"bone:ball.translation": [[0, 0, 0, 0], [0.5, -0.1, 0, 0], [1, 0, 0, 0]]}});
    let file = export(&dir, "a.glb", &r);
    let out = dir.join("before");
    let v = touch(&file, &["--lod", "all", "--out", out.to_str().unwrap()]).unwrap();
    assert_eq!(v["lods"].as_array().unwrap().len(), 3, "an object is no level of its own: {}", v["lods"]);
    let rows: Vec<&Value> = findings(&v).filter(|p| p["between"] == json!(["body", "ball"])).collect();
    assert_eq!(rows.len(), 3, "{v}");
    for p in &rows { assert!((num(&p["worst"]["time"]) - 0.5).abs() < 0.02 && num(&p["worst"]["depthM"]) > 0.02 && p["joined"] == false, "{p}"); }
    let again = touch(&file, &["--like", out.join("touch.json").to_str().unwrap()]).unwrap();
    let c = again["comparison"].as_array().unwrap();
    assert_eq!(c.iter().map(|c| c["lod"].as_u64().unwrap()).collect::<Vec<_>>(), [0, 1, 2], "{again}");
    for c in c { assert!(num(&c["changeM"]) == 0.0 && c.get("gone").is_none(), "{c}"); }
    // Meshes that don't say what they are may be anything.
    let bytes = std::fs::read(&file).unwrap();
    let size = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let mut j: Value = serde_json::from_slice(&bytes[20..20 + size]).unwrap();
    j["scenes"][0].as_object_mut().unwrap().remove("extras");
    for n in j["nodes"].as_array_mut().unwrap().iter_mut().filter(|n| n.get("mesh").is_some()) { n.as_object_mut().unwrap().remove("extras"); let name = n["name"].as_str().unwrap().replace("_LOD", "-"); n["name"] = json!(name); }
    let mut text = serde_json::to_vec(&j).unwrap();
    while text.len() % 4 != 0 { text.push(b' '); }
    let mut other = bytes[..12].to_vec();
    other.extend((text.len() as u32).to_le_bytes());
    other.extend(&bytes[16..20]);
    other.extend(&text);
    other.extend(&bytes[20 + size..]);
    let n = other.len() as u32;
    other[8..12].copy_from_slice(&n.to_le_bytes());
    let foreign = dir.join("foreign.glb");
    std::fs::write(&foreign, other).unwrap();
    let e = touch(&foreign, &[]).unwrap_err();
    let diag=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((diag.code,diag.path.as_str()),("touch.ambiguousLods","input"));
    assert!(diag.received.as_ref().unwrap().as_array().unwrap().contains(&json!("ball-0")));
    assert_eq!(diag.allowed["anyOf"][0]["maxItems"],1);
}

/// Studs along the flank, each a part, some of them into the next.
fn studs(count: usize) -> Value {
    let mut r = creature();
    let stud = |uid: String, at: f64| json!({"uid": uid, "part": "prims", "surface": "separate", "orient": "surface", "mount": {"bind": ["r0", "r1", at], "theta": 90},
        "params": {"shapes": [{"type": "ellipsoid", "center": [0, 0, 0], "radii": [0.01, 0.03, 0.01]}]}});
    r["parts"] = (0..count).map(|k| stud(format!("stud_{}", k + 1), 0.05 + 0.9 * (k - k % 2) as f64 / count as f64 + 0.012 * (k % 2) as f64)).collect();
    r
}

#[test]
fn a_number_in_a_name_is_not_a_row() {
    let dir = scratch("touch-rows");
    let mut r = studs(2);
    r["parts"].as_array_mut().unwrap().push(json!({"uid": "bead", "part": "prims", "surface": "separate", "orient": "surface", "mount": {"bind": ["r0", "r1", 0.3], "theta": 90},
        "params": {"shapes": [{"type": "ellipsoid", "center": [0, 0, 0], "radii": [0.02, 0.02, 0.02]}]}, "row": {"count": 3, "to": {"mount": {"bind": ["r0", "r1", 0.4]}}}}));
    let r = meant(&r, json!([{"between": ["bead", "arm_L"], "as": "clear"}]));
    let file = export(&dir, "a.glb", &r);
    let scan = touch(&file, &[]).unwrap();
    assert!(pair(&scan, "stud_1", "stud_2").is_some(), "two parts, each with its own name: {scan}");
    let e = touch(&file, &["--between", "stud,body"]).unwrap_err();
    let diag=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((diag.code,diag.path.as_str(),diag.received.clone()),("touch.unknownSelection","--between",Some(json!("stud"))));
    let groups=diag.allowed["examplesOfAvailableGroups"].as_array().unwrap();
    assert!(groups.contains(&json!("stud_1")) && groups.contains(&json!("bead")) && !groups.contains(&json!("bead_2")));
    assert_eq!(diag.allowed["listCommand"],"motion touch --list");
    let listed = touch(&file, &["--list","--lod","all"]).unwrap();
    assert!(listed.get("pairs").is_none() && listed.get("asMeant").is_none(),"{listed}");
    assert_eq!(listed["lods"].as_array().unwrap().len(),3);
    for lod in listed["lods"].as_array().unwrap() {
        let row=lod["groups"].as_array().unwrap().iter().find(|g|g["name"]=="bead").unwrap();
        assert_eq!(row["parts"],json!(["bead_1","bead_2","bead_3"]));
        assert!(lod["parts"].as_array().unwrap().contains(&json!("bead_2")));
        assert!(lod["bones"].as_array().unwrap().contains(&json!("bone:arm_1_L")));
        assert_eq!(lod["aliases"]["arm"],json!(["arm_L","arm_R"]));
        assert_eq!(lod["aliases"]["bone:arm_1"],json!(["bone:arm_1_L","bone:arm_1_R"]));
    }
    // Listing works before any motion exists, and rejects measurement options.
    let mut static_recipe = r.clone();
    static_recipe["motion"] = json!({"clips":{}});
    let recipe = save(&dir,"static.json",&static_recipe);
    assert_eq!(touch(&recipe,&["--list"]).unwrap()["lods"][0]["name"],"clay");
    for args in [["--between","arm_L,body"],["--clips","press"],["--from","0"],["--to","1"],["--seat","0.1"],["--tolerance","0.1"],["--like","not-opened.json"],["--out","not-written"]] {
        let error=touch(&recipe,&["--list",args[0],args[1]]).unwrap_err();
        let diag=error.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((diag.code,diag.path.as_str()),("touch.listOptions","--list"));
        assert_eq!(diag.received.as_ref().unwrap()[args[0]],json!([args[1]]));
    }
    let error=touch(&recipe,&["--list","--video"]).unwrap_err();
    let diag=error.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((diag.code,diag.path.as_str()),("touch.listOptions","--list"));
    // A row is one part, and each of its pieces can still be named.
    for (side, all) in [("bead", "bead"), ("bead_2", "bead_2"), ("bead_1+bead_2+bead_3", "bead")] {
        assert!(pair(&touch(&file, &["--between", &format!("{side},arm_L")]).unwrap(), all, "arm_L").is_some(), "{side}");
    }
}

/// A look through many parts keeps little of what it saw, and finds the same as each pair by itself.
#[test]
fn many_parts_are_looked_through_as_well_as_each_pair_alone() {
    let dir = scratch("touch-many");
    let count = 40;
    let file = export(&dir, "a.glb", &studs(count));
    let out=dir.join("review");
    let shown=touch_printed(&file,&["--out",out.to_str().unwrap()]).unwrap();
    let scan=common::read_json(&out.join("touch.json"));
    assert!(scan["pairs"].as_array().unwrap().len()>12,"not enough real pairs to exercise the limit");
    assert_eq!(gb_tools::jsfmt::normalize(shown["pairs"].clone()),json!(&scan["pairs"].as_array().unwrap()[..12]));
    assert_eq!(shown["pairCount"],scan["pairs"].as_array().unwrap().len());
    let estimates=scan["estimates"].as_array().unwrap();
    assert_eq!(shown["estimateCount"],estimates.len());
    assert_eq!(gb_tools::jsfmt::normalize(shown["estimates"].clone()),json!(&estimates[..estimates.len().min(12)]));
    assert_eq!(gb_tools::jsfmt::normalize(shown["lods"].clone()),scan["lods"]);
    assert!(shown.to_string().len()<scan.to_string().len());
    assert!(shown["reviewOutput"].as_str().unwrap().contains("touch.json"));
    let mut names: Vec<String> = (1..=count).map(|k| format!("stud_{k}")).collect();
    names.extend(["body", "arm_L", "arm_R"].map(String::from));
    let list=touch(&file,&["--list"]).unwrap();
    let groups=list["lods"][0]["groups"].as_array().unwrap();
    assert_eq!(groups.len(),names.len());
    assert!(names.iter().all(|n| groups.iter().any(|g|g["name"]==n.as_str())));
    let e=touch(&file,&["--between","missing,body"]).unwrap_err();
    let diag=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((diag.code,diag.path.as_str(),diag.received.clone()),("touch.unknownSelection","--between",Some(json!("missing"))));
    let previews=diag.allowed["examplesOfAvailableGroups"].as_array().unwrap();
    assert_eq!(previews.len(),6);assert_eq!(diag.allowed["groupCount"],43);assert_eq!(diag.allowed["listCommand"],"motion touch --list");
    // The error is bounded; all omitted names remain available in the list result.
    assert!(groups.iter().skip(6).any(|g|!previews.contains(&g["name"])));
    assert_eq!(scan["sampledPairMeasurements"].as_u64().unwrap() as usize, names.len() * (names.len() + 1) / 2, "every pair is sampled");
    assert_eq!(shown["sampledPairMeasurements"], scan["sampledPairMeasurements"]);
    for k in ["pairsWithoutInsideOrDeclaredViolation", "sampledPairsWithoutInsideOrDeclaredViolation"] {
        assert!(scan.get(k).is_none() && shown.get(k).is_none(), "{k}");
    }
    for k in (1..count).step_by(2) { assert!(pair(&scan, &format!("stud_{k}"), &format!("stud_{}", k + 1)).is_some(), "{k}"); }
    // Every pair by name, which keeps every moment of each.
    let all: Vec<String> = (0..names.len()).flat_map(|a| (a..names.len()).map(move |b| (a, b))).map(|(a, b)| format!("{},{}", names[a], names[b])).collect();
    let named = touch(&file, &all.iter().flat_map(|p| ["--between", p.as_str()]).collect::<Vec<_>>()).unwrap();
    assert_eq!(scan["sampledPairMeasurements"].as_u64().unwrap() as usize, named["pairs"].as_array().unwrap().len());
    for p in named["pairs"].as_array().unwrap() {
        let (a, b) = (p["between"][0].as_str().unwrap(), p["between"][1].as_str().unwrap());
        let one = pair(&scan, a, b).or(pair(&scan, b, a));
        assert_eq!(one.is_some(), p["worst"]["state"] == "inside", "{p}");
        if let Some(one) = one { assert!((num(&one["worst"]["depthM"]) - num(&p["worst"]["depthM"])).abs() < 1e-3, "{one} {p}"); }
    }
}

/// Whether faces go around a point: the angle they all cover, seen from there.
fn inside(p: V3, faces: &[[V3; 3]]) -> bool {
    faces.iter().map(|c| { let [a, b, c] = c.map(|x| sub(x, p)); let (x, y, z) = (len(a), len(b), len(c));
        2.0 * dot(a, cross(b, c)).atan2(x * y * z + dot(a, b) * z + dot(b, c) * x + dot(c, a) * y) }).sum::<f64>() > 2.0 * std::f64::consts::PI
}

/// A post set into the back, which leans over beside its own seat.
#[test]
fn skin_that_a_bend_buries_beside_a_mount_is_seen_and_held_to_what_was_asked() {
    let dir = scratch("touch-seat");
    let lean = |degrees: f64| {
        let mut r = creature();
        r["parts"] = json!([{"uid": "post", "part": "prims", "surface": "independent", "mount": {"bind": ["r0", "r1", 0.3], "theta": 90},
            "params": {"joint": true, "shapes": [{"type": "ellipsoid", "center": [0, 0.09, 0], "radii": [0.05, 0.13, 0.05]}]}}]);
        r["rig"]["constraints"]["post"]=json!({"type":"hinge","axis":[1,0,0],"min":0,"max":degrees});
        r["motion"]["clips"]["press"] = json!({"length": 1.0, "loop": false, "tracks": {"bone:post.rotation": [[0, 0, 0, 0], [0.5, degrees, 0, 0], [1, 0, 0, 0]]}});
        r
    };
    let mut seats = vec![];
    for (name, degrees) in [("mild", 4.0), ("bent", 20.0)] {
        let r = lean(degrees);
        let file = export(&dir, &format!("{name}.glb"), &r);
        let glb = GlbAsset::load(&std::fs::read(&file).unwrap()).unwrap();
        let unit = root(&glb, "L").1;
        for lod in 0..3 {
            // Every corner of either that is in the other, as `depth` counts them.
            let deep = |t: Option<f64>| {
                let two = ["post", "body"].map(|n| part(&glb, lod, n, t));
                let solid = |k: usize| two[k].iter().copied().filter(|c| len(cross(sub(c[1], c[0]), sub(c[2], c[0]))) > 0.0).collect::<Vec<_>>();
                (0..2).flat_map(|k| { let other = solid(1 - k); two[k].iter().flatten().map(|p| if inside(*p, &other) { other.iter().map(|c| off(*p, c)).fold(f64::INFINITY, f64::min) } else { 0.0 }).collect::<Vec<_>>() }).collect::<Vec<_>>()
            };
            let was = deep(None);
            // What lies deepest there can be so before the bend is at its most.
            let (all, more) = (0..=10).map(|i| deep(Some(0.05 * i as f64))).fold((0.0f64, 0.0f64), |(a, m), now| (now.iter().copied().fold(a, f64::max), now.iter().zip(&was).map(|(x, y)| x - y).fold(m, f64::max)));
            let v = lod.to_string();
            let scan = touch(&file, &["--lod", &v]).unwrap();
            assert!(pair(&scan, "body", "post").is_none() && scan.get("asMeant").is_none(), "nothing was asked: {scan}");
            let fold = scan["seatFolds"]["deepest"].as_array().unwrap().iter().find(|f| f["between"] == json!(["body", "post"])).unwrap_or_else(|| panic!("{scan}"));
            assert!((num(&fold["seatM"]) - more).abs() < 0.003 * unit && fold["places"][1]["part"] == "post", "{more} {fold}");
            if lod == 0 { seats.push((all, more)); }
            // What is allowed is of the depth that is there, seat and all.
            for (allowed, wrong) in [(all + 0.004 * unit, false), (all - 0.004 * unit, true)] {
                let p = save(&dir, "m.json", &meant(&r, json!([{"between": ["post", "body"], "as": "press", "depth": allowed / unit}])));
                for named in [vec![], vec!["--between", "post,body"]] {
                    let mut args = vec!["--lod", &v, "--recipe", p.to_str().unwrap()];
                    args.extend(named);
                    let got = touch(&file, &args).unwrap();
                    let measured=pair(&got,"body","post").or(pair(&got,"post","body"));
                    assert_eq!(measured.is_some_and(|p|p["worst"]["wrong"].is_string()),wrong,"{name} {lod} {allowed}: {got}");
                    if wrong && name=="bent" && lod==0 {assert!(measured.unwrap()["worst"]["byM"].as_f64().unwrap()>0.,"{got}");}
                }
            }
        }
    }
    assert!(seats[1].1 > seats[0].1 + 0.02, "the bend buries much more: {seats:?}");
}
