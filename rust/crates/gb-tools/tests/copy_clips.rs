//! `copy` clips: a mirror image, another pace, or part of a clip, read back from the exported file.
use gb_core::{math::*, Recipe};
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// A body with a pair of arms and a tail, and one arm that strikes. Nothing here is any one animal.
fn recipe(clips: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("striker", "blank").unwrap();
    let ids: Vec<Value> = r["spine"].as_array().unwrap().iter().map(|s| s["id"].clone()).collect();
    let bind = |t: f64| json!([ids[0], ids[ids.len() - 1], t]);
    r["clay"]["voxel"] = json!(0.025);
    r["limbs"] = json!([
        {"uid": "tail", "generator": "chain", "role": "tail", "mirror": false, "mount": {"bind": bind(0.05), "theta": 90}, "segments": [[0, 0, -0.15], [0, 0, -0.15], [0, 0, -0.15]], "radii": [0.05, 0.05, 0.04, 0.03]},
        {"uid": "feeler", "generator": "chain", "role": "appendage", "mirror": true, "mount": {"bind": bind(0.95), "theta": 60}, "segments": [[0.08, 0.05, 0.08], [0.02, 0.05, 0.08], [0, 0, 0.1]], "radii": [0.03, 0.03, 0.025, 0.02]}]);
    r["motion"] = json!({"clips": {"strike": {"length": 1.0, "tracks": {
        "bone:feeler_0_L.rotation": [[0, 0, 0, 0], [0.4, -20, 60, 10], [0.6, 30, -40, 0], [1, 10, 0, 0]],
        "bone:feeler_1_L.translation": [[0, 0, 0, 0], [0.5, 0.03, 0.02, 0.01], [1, 0, 0, 0]],
        "bone:chest.rotation": [[0, 0, 0, 0], [0.5, 5, 25, 8], [1, 0, 0, 0]],
        "bone:tail_1.rotation": [[0, 0, 0, 0], [0.5, 0, 30, 0], [1, 0, 5, 0]]}}}});
    for (k, v) in clips.as_object().unwrap() { r["motion"]["clips"][k] = v.clone(); }
    let names: Vec<&String> = r["motion"]["clips"].as_object().unwrap().keys().collect();
    r["motion"]["include"] = json!(names);
    r
}

struct Built { glb: GlbAsset, report: Value }
fn build(r: Value) -> anyhow::Result<Built> {
    let b = gb_tools::pipeline::build_asset(&Recipe::from_value(r)?, &gb_tools::BuildOptions { texture: 64, ao_rays: 4, ..Default::default() })?;
    Ok(Built { glb: GlbAsset::load(&b.glb)?, report: b.report })
}
impl Built {
    fn pose(&self, clip: &str, t: f64) -> BTreeMap<String, V3> { self.glb.joint_positions(Some(clip), t).unwrap().into_iter().collect() }
    fn lasts(&self, clip: &str) -> f64 { self.glb.animation_duration(clip).unwrap() }
    fn row(&self, clip: &str) -> &Value { self.report["clips"].as_array().unwrap().iter().find(|c| c["name"] == clip).unwrap() }
    /// The largest distance between two poses.
    fn apart(&self, a: (&str, f64), b: (&str, f64), flip: bool) -> f64 {
        let (p, q) = (self.pose(a.0, a.1), self.pose(b.0, b.1));
        p.iter().map(|(n, x)| {
            if !flip { return len(sub(*x, q[n])); }
            let y = q[&swapped(n)];
            len(sub(*x, [-y[0], y[1], y[2]]))
        }).fold(0.0, f64::max)
    }
}
fn swapped(n: &str) -> String {
    if let Some(s) = n.strip_suffix("_L") { format!("{s}_R") } else if let Some(s) = n.strip_suffix("_R") { format!("{s}_L") } else { n.replace("_L_", "_#_").replace("_R_", "_L_").replace("_#_", "_R_") }
}

#[test]
fn a_mirror_copy_is_the_other_side() {
    let b = build(recipe(json!({"other": {"copy": "strike", "mirror": true}, "back": {"copy": "other", "mirror": true}}))).unwrap();
    assert!((b.lasts("other") - b.lasts("strike")).abs() < 1e-6);
    // Joints fitted to the clay differ from side to side by a fraction of a voxel.
    for i in 0..=20 {
        let t = i as f64 / 20.0;
        let (flip, twice) = (b.apart(("other", t), ("strike", t), true), b.apart(("back", t), ("strike", t), false));
        assert!(flip < 2e-3 && twice < 1e-5, "{t}: {flip} {twice}");
    }
    // The other arm moves, and the first does not lead.
    assert!(b.apart(("other", 0.4), ("strike", 0.4), false) > 0.02);
    assert_eq!(b.row("other")["copyOf"], "strike");
    assert!(b.row("other")["dispatch"]["diagnostics"].as_array().unwrap().is_empty(), "{}", b.row("other"));
}

#[test]
fn a_copy_runs_at_another_pace_or_backwards() {
    let b = build(recipe(json!({"fast": {"copy": "strike", "speed": 2}, "slow": {"copy": "strike", "length": 2.5}, "undo": {"copy": "strike", "speed": -1},
        "snap": {"copy": "strike", "timing": [[0, 0], [0.8, 0.4], [1.2, 0.4], [1.3, 0.6], [2.0, 1.0]]},
        "part": {"copy": "strike", "timing": [[0, 0.4], [0.4, 0.8]]},
        "wave": {"copy": "strike", "timing": [[0, 0], [0.5, 0.5], [1, 0]], "loop": true}}))).unwrap();
    for (c, t) in [("fast", 0.5), ("slow", 2.5), ("undo", 1.0), ("snap", 2.0), ("part", 0.4), ("wave", 1.0)] { assert!((b.lasts(c) - t).abs() < 1e-5, "{c} {}", b.lasts(c)); }
    for i in 0..=30 {
        let s = i as f64 / 30.0;
        for (c, t) in [("fast", s / 2.0), ("slow", s * 2.5), ("undo", 1.0 - s)] { let d = b.apart((c, t), ("strike", s), false); assert!(d < 1e-4, "{c} {t}: {d}"); }
    }
    for (c, t, s) in [("snap", 0.0, 0.0), ("snap", 0.8, 0.4), ("snap", 1.0, 0.4), ("snap", 1.2, 0.4), ("snap", 1.3, 0.6), ("snap", 2.0, 1.0), ("part", 0.0, 0.4), ("part", 0.4, 0.8), ("wave", 0.5, 0.5), ("wave", 1.0, 0.0)] {
        let d = b.apart((c, t), ("strike", s), false);
        assert!(d < 1e-3, "{c} {t}: {d}");
    }
    assert_eq!((b.row("wave")["loop"].clone(), b.row("snap")["loop"].clone()), (json!(true), json!(false)));
}

#[test]
fn a_walk_keeps_its_footing_when_it_is_copied() {
    let mut r = gb_tools::ops::legacy_quadruped_fixture("walker");
    r["motion"]["clips"] = json!({"stroll": {"copy": "walk", "speed": 0.7}, "mirrored": {"copy": "walk", "mirror": true}, "later": {"copy": "walk", "timing": [[0, 0.2], [1, 1.2]]},
        "turn_R": {"copy": "turn_left_90", "mirror": true}, "return": {"copy": "turn_left_90", "speed": -1}});
    let walk = { let mut p = r.clone(); p["motion"]["include"] = json!(["walk"]); build(p).unwrap().lasts("walk") };
    r["motion"]["clips"]["later"]["timing"] = json!([[0, 0.25 * walk], [walk, 1.25 * walk]]);
    r["motion"]["include"] = json!(["walk", "stroll", "mirrored", "later", "turn_left_90", "turn_R", "return"]);
    let b = build(r).unwrap();
    let meta = |c: &str| b.glb.glb.json["animations"].as_array().unwrap().iter().find(|a| a["name"] == c).unwrap()["extras"]["globberator"].clone();
    let (w, s, m, l) = (meta("walk"), meta("stroll"), meta("mirrored"), meta("later"));
    let speed = |v: &Value| v["speed"].as_f64().unwrap();
    assert!(speed(&w) > 0.0 && (speed(&s) / speed(&w) - 0.7).abs() < 1e-3 && speed(&m) == speed(&w) && speed(&l) == speed(&w));
    for v in [&s, &m, &l] { assert_eq!(v["loop"], true); assert_eq!(v["events"].as_array().unwrap().len(), w["events"].as_array().unwrap().len(), "{v}"); }
    // Each footfall lands where the walk has it: later in seconds, on the other foot, or earlier in the cycle.
    for e in w["events"].as_array().unwrap() {
        let (ph, foot) = (e["phase"].as_f64().unwrap(), e["foot"].as_str().unwrap());
        for (v, foot, ph) in [(&s, foot.to_string(), ph), (&m, swapped(foot), ph), (&l, foot.to_string(), ph - 0.25)] {
            assert!(v["events"].as_array().unwrap().iter().any(|x| { let d = (x["phase"].as_f64().unwrap() - ph).rem_euclid(1.0); x["type"] == e["type"] && x["foot"] == foot.as_str() && d.min(1.0 - d) < 1e-3 }), "{foot} {ph} {v}");
        }
    }
    // A turn goes the other way in the mirror, and back again in reverse, from where it stands.
    let way = |c: &str| { let t = b.row(c)["travel"].as_array().unwrap().clone(); [&t[0], &t[t.len() - 1]].map(|r| [0, 1, 2, 3].map(|k| r[k].as_f64().unwrap())) };
    let (l, r, back) = (way("turn_left_90"), way("turn_R"), way("return"));
    assert!(l[1][3].abs() > 80.0 && (l[1][3] + r[1][3]).abs() < 1e-5 && (l[1][0] + r[1][0]).abs() < 1e-5, "{l:?} {r:?}");
    assert!((l[1][3] + back[1][3]).abs() < 1e-5 && back[0].iter().all(|x| x.abs() < 1e-6), "{l:?} {back:?}");
    let names = ["walk", "stroll", "mirrored", "later", "turn_left_90", "turn_R", "return"].map(String::from);
    let gates = gb_tools::gates::export_clip_gates(&b.glb, &names).unwrap();
    for n in &names { assert_eq!(gates["clips"][n]["pass"], true, "{n}: {}", gates["clips"][n]); }
}

#[test]
fn a_grip_comes_along() {
    let b = build(recipe(json!({
        "grab": {"length": 2, "ops": [{"op": "hold", "limb": "feeler_L", "to": "scene", "start": 0.5, "end": 1.5, "ramp": 0.1}]},
        "grab_R": {"copy": "grab", "mirror": true, "speed": 2}}))).unwrap();
    let (l, r) = (&b.row("grab")["holds"][0], &b.row("grab_R")["holds"][0]);
    assert_eq!(swapped(l["by"].as_str().unwrap()), r["by"].as_str().unwrap());
    for (x, y) in [(0, 0), (0, 1)] {
        let (a, c) = (l["firmKeys"][x][y].as_f64().unwrap(), r["firmKeys"][x][y].as_f64().unwrap());
        assert!((a / 2.0 - c).abs() < 1e-6, "{l} {r}");
    }
    assert!((l["firmAt"].as_f64().unwrap() / 2.0 - r["firmAt"].as_f64().unwrap()).abs() < 1e-6);
}

#[test]
fn what_cannot_be_mirrored_is_told() {
    let mut r = recipe(json!({"other": {"copy": "strike", "mirror": true}}));
    r["limbs"][1]["mirror"] = json!(false);
    // One arm alone, off to the side, has nothing to give its motion to.
    for t in ["bone:feeler_0", "bone:feeler_1"] {
        let kind = if t.ends_with('0') { "rotation" } else { "translation" };
        let v = r["motion"]["clips"]["strike"]["tracks"].as_object_mut().unwrap().shift_remove(&format!("{t}_L.{kind}")).unwrap();
        r["motion"]["clips"]["strike"]["tracks"][format!("{t}.{kind}")] = v;
    }
    let b = build(r).unwrap();
    let told = b.row("other")["dispatch"]["diagnostics"].as_array().unwrap();
    assert!(told.iter().any(|d| d["code"] == "motion.mirrorUneven" && d["names"].as_array().unwrap().iter().any(|n| n == "feeler_0")), "{told:?}");
}

#[test]
fn mistakes_are_named() {
    for (spec, say) in [
        (json!({"copy": "nothing"}), "nothing"),
        (json!({"copy": "bad"}), "circle"),
        (json!({"copy": "strike", "speed": 0}), "speed"),
        (json!({"copy": "strike", "speed": 2, "length": 1}), "one of speed, length and timing"),
        (json!({"copy": "strike", "timing": [[0, 0], [0, 1]]}), "must go up"),
        (json!({"copy": "strike", "timing": [[0, 0], [1, 3]]}), "does not loop"),
        (json!({"copy": "strike", "loop": true}), "another pose"),
        (json!({"copy": "strike", "ops": []}), "takes only"),
    ] {
        let e = format!("{:#}", build(recipe(json!({"bad": spec}))).err().unwrap());
        assert!(e.contains(say), "{say}: {e}");
    }
}
