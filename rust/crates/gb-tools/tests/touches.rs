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
    r["version"] = json!(2);
    r["clay"] = json!({"voxel": 0.012, "smoothing": 3, "weightFalloff": 0.012});
    r["spine"] = json!([{"id": "r0", "y": 0.5, "z": -0.5, "w": 0.15, "h": 0.15}, {"id": "r1", "y": 0.5, "z": 0.5, "w": 0.15, "h": 0.15}]);
    r["rig"] = json!({"spine": [{"name": "pelvis", "station": "r0"}, {"name": "chest", "station": "r1"}]});
    r["limbs"] = json!([{"uid": "arm", "generator": "chain", "role": "arm", "mirror": true, "mount": {"bind": ["r0", "r1", 0.8], "theta": 0},
        "segments": [[0.26, 0.0, 0.0], [0.02, 0.0, -0.22], [0.0, 0.0, -0.16]], "radii": [0.045, 0.035, 0.03, 0.03], "bendLimits": [[0, 150], null]}]);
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
    let b = gb_tools::build_asset(&Recipe::from_value(r.clone()).unwrap(), &gb_tools::BuildOptions { texture: 64, ao_rays: 4, triangles: vec![6000, 2500, 1200], ..Default::default() }).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, &b.glb).unwrap();
    p
}
fn touch(file: &Path, more: &[&str]) -> anyhow::Result<Value> {
    let mut args = vec!["motion", "touch", file.to_str().unwrap()];
    args.extend(more);
    cli(&args)
}
fn pair<'a>(report: &'a Value, a: &str, b: &str) -> Option<&'a Value> { report["pairs"].as_array().unwrap().iter().find(|p| p["between"] == json!([a, b])) }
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
    let rows = report["pairs"].as_array().unwrap();
    assert_eq!(rows.len(), 6, "each side at each level: {report}");
    for row in rows {
        let (side, lod) = (&row["between"][0].as_str().unwrap()[4..], row["lod"].as_u64().unwrap() as usize);
        let t = num(&row["worst"]["time"]);
        let want = deepest(&glb, lod, side, t);
        assert!(want > 0.01 * unit, "the fixture does press in: {want}");
        assert!((num(&row["worst"]["depthM"]) - want).abs() < 0.002 * unit, "{side} {lod}: {want} {}", row["worst"]);
        assert!((t - 0.5).abs() < 0.02 && row["worst"]["wrong"] == "overlap", "{}", row["worst"]);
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
    assert!(scan["asMeant"] == true && scan["pairs"] == json!([]), "{scan}");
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
    let e = touch(&recipe, &["--lod", "1"]).unwrap_err().to_string();
    assert!(e.contains("Build it"), "{e}");
    let e = touch(&file, &["--between", "arm_L,wing"]).unwrap_err().to_string();
    assert!(e.contains("wing") && e.contains("arm_R"), "{e}");
    let e = touch(&file, &["--between", "arm_L,bone:arm_1_L"]).unwrap_err().to_string();
    assert!(e.contains("share skin"), "{e}");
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
    // Outside the time that it is meant, the overlap is still wrong, but less.
    let press = with(json!([row("press", json!({"depth": deep + 0.002}))]));
    assert!(press["wrong"] == "overlap" && num(&press["byM"]) < deep, "{press}");
    let all = json!({"start": 0.0, "end": 1.0});
    let shallow = with(json!([{"between": ["arm", "body"], "as": "press", "depth": 0.5 * deep}]));
    assert!(shallow["wrong"] == "too deep" || shallow["wrong"] == "does not touch", "{shallow}");
    let short = with(json!([row("press", json!({"depth": 0.5 * deep, "clips": ["press"]}))]));
    assert!(num(&short["byM"]) > 0.4 * deep, "{short}");
    assert_eq!(with(json!([row("rest", json!({}))]))["wrong"], "goes in");
    let clear = with(json!([row("clear", json!({"gap": 0.5, "start": 0.0, "end": 0.1}))]));
    assert_eq!(clear["wrong"], "too close", "{clear}");
    // The last row that fits has the last word.
    let last = with(json!([row("clear", all.clone()), {"between": ["arm", "body"], "as": "rest", "start": 0.0, "end": 0.05}]));
    assert!(last["wrong"] == "does not touch" || last["wrong"] == "goes in", "{last}");
}

#[test]
fn a_touch_that_cannot_be_read_says_where_and_what_to_write() {
    let refused = |row: Value| -> (String, String) {
        let mut r = creature();
        r["motion"]["touches"] = json!([row]);
        let e = gb_tools::build_asset(&Recipe::from_value(r).unwrap(), &gb_tools::BuildOptions { texture: 64, ao_rays: 4, voxel: Some(0.03), triangles: vec![1000], ..Default::default() }).err().expect("refused");
        let d = e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("{e:#}"));
        (d.path.clone(), format!("{} {}", d.message, d.fix))
    };
    for (row, path, says) in [
        (json!({"between": ["arm", "body"], "as": "poke"}), "/motion/touches/0/as", "press"),
        (json!({"between": ["arm"], "as": "rest"}), "/motion/touches/0/between", "two parts"),
        (json!({"between": ["arm", "body"], "as": "press"}), "/motion/touches/0/depth", "depth"),
        (json!({"between": ["arm", "body"], "as": "rest", "gap": 0.1}), "/motion/touches/0/gap", "clear"),
        (json!({"between": ["arm", "wing"], "as": "rest"}), "/motion/touches/0/between/1", "arm_L"),
        (json!({"between": ["bone:arm_9", "body"], "as": "rest"}), "/motion/touches/0/between/0", "bone:NAME"),
        (json!({"between": ["arm", "body"], "as": "rest", "clips": ["nap"]}), "/motion/touches/0/clips/0", "motion.clips"),
        (json!({"between": ["arm", "body"], "as": "rest", "depht": 1}), "/motion/touches/0/depht", "depth"),
    ] {
        let (at, text) = refused(row.clone());
        assert!(at == path && text.contains(says), "{row}: {at} {text}");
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
    assert_eq!(touch(&file, &["--between", "arm_L,body", "--to", "0"]).unwrap()["asMeant"], true, "clear before it swells");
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
    assert!(num(&c["afterM"]) < num(&c["beforeM"]) && c["samePlacesApartM"].is_number(), "{c}");
    let mut fatter = creature();
    fatter["spine"][0]["w"] = json!(0.17);
    let c = touch(&export(&dir, "c.glb", &fatter), &["--like", like.to_str().unwrap()]).unwrap()["comparison"][0].clone();
    assert!(c["samePlaces"].as_str().unwrap().contains("stale") && c.get("samePlacesApartM").is_none(), "{c}");
}
