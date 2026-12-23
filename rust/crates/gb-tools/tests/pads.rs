//! `pads` and the `settle` op: skin that flattens where a clip presses it into
//! the ground, and a body that comes down to rest. Read from the exported file.
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

const DEPTH: f64 = 0.04;

/// A bare trunk with a pad under it.
fn recipe(pads: Value, clip: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("seal", "blank").unwrap();
    r["version"] = json!(2);
    r["clay"]["voxel"] = json!(0.02);
    r["pads"] = pads;
    r["motion"] = json!({"include": ["act"], "clips": {"act": clip}});
    r
}
fn belly() -> Value { json!({"belly": {"depth": DEPTH}}) }

struct Built { glb: GlbAsset, bytes: Vec<u8>, recipe: Recipe, report: Value, validation: Value, scale: f64 }

fn build(r: Value) -> anyhow::Result<Built> {
    let recipe = Recipe::from_value(r)?;
    let b = gb_tools::build_asset(&recipe, &gb_tools::BuildOptions { texture: 64, ao_rays: 4, ..Default::default() })?;
    assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
    let glb = GlbAsset::load(&b.glb)?;
    let scale = glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    let report = b.report["clips"].as_array().unwrap().iter().find(|c| c["name"] == "act").unwrap().clone();
    Ok(Built { validation: b.report["validation"].clone(), bytes: b.glb, glb, recipe, report, scale })
}

impl Built {
    fn skin(&self, lod: usize, clip: Option<&str>, t: f64) -> Vec<V3> {
        self.glb.scene(lod, clip, t, false).unwrap().meshes[0].positions.chunks_exact(3).map(|p| [p[0], p[1], p[2]].map(|x| x as f64 / self.scale)).collect()
    }
    fn lowest(&self, lod: usize, t: f64) -> f64 { self.skin(lod, Some("act"), t).iter().map(|p| p[1]).fold(f64::INFINITY, f64::min) }
    fn ground(&self) -> Value { gb_tools::gates::check_some(&self.bytes, &self.recipe, &self.validation, None, &["ground"]).unwrap()["gates"][1].clone() }
}

/// How far the trunk of `blank` rests above the ground.
fn clearance() -> f64 { build(recipe(json!({}), json!({"length": 1, "tracks": {}}))).unwrap().lowest(0, 0.0) }

/// Down by `by` below touching, from half a second on.
fn drop(by: f64) -> Value {
    let y = -clearance() - by;
    json!({"length": 1, "ground": true, "tracks": {"bone:pelvis.translation": [[0, 0, 0, 0], [0.5, 0, y, 0], [1, 0, y, 0]]}})
}

#[test]
fn skin_pressed_into_the_ground_goes_flat_and_bulges_at_every_detail_level() {
    let b = build(recipe(belly(), drop(0.5 * DEPTH))).unwrap();
    assert_eq!(b.ground()["pass"], true, "{}", b.ground());
    let bare = build(recipe(json!({}), drop(0.5 * DEPTH))).unwrap();
    assert!(bare.ground()["pass"] == false, "without the pad it sinks in");
    let up = clearance();
    for lod in 0..3 {
        assert!(b.lowest(lod, 1.0).abs() < 0.002, "lod {lod}: {}", b.lowest(lod, 1.0));
        let (rest, now) = (b.skin(lod, None, 0.0), b.skin(lod, Some("act"), 1.0));
        let wide = |s: &[V3]| s.iter().zip(&rest).filter(|(_, r)| r[1] - up < DEPTH).map(|(p, _)| p[0].abs()).fold(0.0, f64::max);
        assert!(wide(&now) > wide(&rest) + 0.2 * DEPTH, "lod {lod}: {} {}", wide(&now), wide(&rest));
    }
    // Before it is pressed it keeps its own form.
    let most = bare.skin(0, Some("act"), 0.0).iter().zip(&b.skin(0, Some("act"), 0.0)).map(|(a, b)| len(sub(*a, *b))).fold(0.0, f64::max);
    assert!(most < 1e-5, "{most}");
    assert!((b.report["pads"]["belly"]["pressed"].as_f64().unwrap() - 0.5).abs() < 0.2, "{}", b.report["pads"]);
}

#[test]
fn pressing_deeper_than_the_pad_still_fails_and_a_clip_off_the_ground_is_left_alone() {
    let b = build(recipe(belly(), drop(2.0 * DEPTH))).unwrap();
    assert!((b.report["pads"]["belly"]["stillUnder"]["by"].as_f64().unwrap() - DEPTH).abs() < 0.1 * DEPTH, "{}", b.report["pads"]);
    assert_eq!(b.ground()["pass"], false);
    let mut swim = drop(0.5 * DEPTH);
    swim["ground"] = json!(false);
    let b = build(recipe(belly(), swim)).unwrap();
    assert_eq!(b.report["pads"]["belly"]["pressed"], 0.0);
    assert!((b.lowest(0, 1.0) + 0.5 * DEPTH).abs() < 0.002);
}

#[test]
fn a_body_settles_from_any_height_and_tilts_until_both_ends_rest() {
    // High up, with its nose raised.
    let clip = |tilt: bool| json!({"length": 2, "ground": [[1, 2]], "tracks": {"bone:pelvis.translation": [[0, 0, 0.3, 0]], "bone:pelvis.rotation": [[0, -12, 0, 0]]},
        "ops": [{"op": "settle", "id": "down", "start": 0.1, "end": 2, "ramp": 0.5, "tilt": tilt}]});
    let low = |b: &Built, front: bool| b.skin(0, Some("act"), 1.2).iter().zip(b.skin(0, None, 0.0)).filter(|(_, r)| (r[2] > 0.0) == front).map(|(p, _)| p[1]).fold(f64::INFINITY, f64::min);
    let b = build(recipe(belly(), clip(true))).unwrap();
    assert_eq!(b.ground()["pass"], true, "{}", b.ground());
    assert!(low(&b, true) < 0.002 && low(&b, false) < 0.002, "{} {}", low(&b, true), low(&b, false));
    assert!(b.report["settled"][0]["tiltDeg"].as_f64().unwrap().abs() > 5.0, "{}", b.report["settled"]);
    // Only down: one end stays up, as posed.
    let b = build(recipe(belly(), clip(false))).unwrap();
    assert!(low(&b, true).min(low(&b, false)) < 0.002 && low(&b, true).max(low(&b, false)) > 0.02, "{} {}", low(&b, true), low(&b, false));
    // Before the op's ramp it is where the clip has it.
    assert!(b.lowest(0, 0.0) > 0.2);
    // It runs to the clip's end, so it stays down.
    assert!(b.lowest(0, 2.0).abs() < 0.03 && b.lowest(0, 1.99) - b.lowest(0, 1.2) < 1e-3);
}

#[test]
fn a_flank_pad_carries_a_body_lying_on_its_side() {
    let pads = json!({"flank": {"depth": DEPTH, "down": [1, 0, 0]}});
    let b = build(recipe(pads, json!({"length": 1, "ground": true, "tracks": {"bone:pelvis.rotation": [[0, 0, 0, -90]]}, "ops": [{"op": "settle", "id": "lie", "on": "flank", "press": 1}]}))).unwrap();
    assert_eq!(b.ground()["pass"], true, "{}", b.ground());
    assert!(b.lowest(0, 0.5).abs() < 0.002, "{}", b.lowest(0, 0.5));
    let flat = b.skin(0, Some("act"), 0.5).iter().filter(|p| p[1] < 0.003).count();
    assert!(flat > 20, "{flat} vertices on the ground");
}

#[test]
fn mistakes_are_named() {
    let fails = |pads: Value, op: Value| { let mut c = json!({"length": 1, "tracks": {}}); if !op.is_null() { c["ops"] = json!([op]); } format!("{:#}", build(recipe(pads, c)).err().expect("it built")) };
    for (pads, op, says) in [
        (json!({"belly": {}}), Value::Null, "needs a depth"),
        (json!({"belly": {"depth": 0.04, "dept": 1}}), Value::Null, "dept"),
        (json!({"belly": {"depth": 0.04, "mask": {"sphere": [0, 9, 0]}}}), Value::Null, "misses the skin"),
        (json!({"belly": {"depth": 0.3}}), Value::Null, "Lower depth"),
        (belly(), json!({"op": "settle", "id": "a", "on": "chin"}), "no pad \"chin\"; pads: belly"),
        (json!({}), json!({"op": "settle", "id": "a"}), "recipe has none"),
    ] {
        let e = fails(pads, op);
        assert!(e.contains(says), "{e}");
    }
}

#[test]
fn the_root_of_a_limb_does_not_hold_the_body_up() {
    let mut r = recipe(belly(), json!({"length": 1, "ground": true, "tracks": {}, "ops": [{"op": "settle", "id": "rest", "press": 0.5}]}));
    let bare = build(r.clone()).unwrap().report["settled"][0]["moves"].as_f64().unwrap();
    r["limbs"] = json!([{"uid": "fin", "role": "arm", "mount": {"bind": ["r0", "r1", 0.5], "theta": -45, "depth": 0.8}, "terminal": "tip", "segments": [[0.1, -0.09, 0], [0.13, -0.07, 0]], "radii": [0.05, 0.045, 0.025]}]);
    let b = build(r).unwrap();
    // The fins lift the resting body off the ground, so it has further to go down.
    let raised = b.skin(0, None, 0.0).iter().filter(|p| p[0].abs() < 0.02).map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let moves = b.report["settled"][0]["moves"].as_f64().unwrap();
    assert!(raised > 0.02 && (moves - (bare - raised)).abs() < 0.3 * raised, "{moves} {bare} {raised}");
}

/// Bent, rolled and tilted at once, with a shape playing and the weight moving
/// from one end to the other. The exported file is what is judged.
#[test]
fn a_rolled_bent_body_with_another_shape_on_stays_out_of_the_ground() {
    let act = |ground: bool| json!({"length": 2, "ground": ground, "loop": false, "tracks": {
        "bone:pelvis.rotation": [[0, 0, 0, -20], [1, 12, 0, 25], [2, -10, 0, 10]], "bone:chest.rotation": [[0, 15, 0, 0], [1, -20, 10, 0], [2, 18, 0, 15]],
        "shape:breath": [[0, 0], [1, 1], [2, 0]]},
        "ops": [{"op": "settle", "id": "rest", "press": 0.4}]});
    let made = |pads: Value, ground: bool| {
        let mut clip = act(ground);
        if pads.as_object().unwrap().is_empty() { clip["ops"] = json!([]); }
        let mut r = recipe(pads, clip);
        r["shapes"] = json!({"breath": {"ops": [{"op": "inflate", "strength": 0.03, "mask": {"region": "body"}, "falloff": 0.1}]}});
        build(r).unwrap()
    };
    let b = made(belly(), true);
    assert_eq!(b.ground()["pass"], true, "{}\n{}", b.ground(), b.report["pads"]);
    for i in 0..=20 { let t = i as f64 / 10.0; assert!(b.lowest(0, t).abs() < 0.004, "{t}: {}", b.lowest(0, t)); }
    assert_eq!(made(json!({}), true).ground()["pass"], false);
    assert_eq!(made(belly(), false).report["pads"]["belly"]["pressed"], 0.0);
}
