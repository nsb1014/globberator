//! `motion.clips.NAME.drift`: small irregular motion, read from the exported file.
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

/// A trunk with a tail of three joints.
fn recipe(clip: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("drifter", "blank").unwrap();
    r["version"] = json!(2);
    r["clay"]["voxel"] = json!(0.03);
    r["spine"] = json!((0..5).map(|i| json!({"id": format!("r{i}"), "y": 0.4, "z": -0.8 + 0.4 * i as f64, "w": 0.12, "h": 0.12})).collect::<Vec<_>>());
    r["rig"] = json!({"spine": [{"name": "pelvis", "station": "r0"}, {"name": "waist", "station": "r1"}, {"name": "ribs", "station": "r2"}, {"name": "chest", "station": "r3"}]});
    r["shapes"] = json!({"breath": {"ops": [{"op": "inflate", "mask": {"sphere": [0, 0.52, 0]}, "radius": 0.05, "falloff": 0.15, "strength": 0.05}]}});
    r["motion"] = json!({"include": ["act"], "clips": {"act": clip}});
    r
}

struct Built { glb: Vec<u8>, scene: GlbAsset, report: Value }

fn build(clip: Value) -> anyhow::Result<Built> {
    let b = gb_tools::build_asset(&Recipe::from_value(recipe(clip))?, &gb_tools::BuildOptions { texture: 64, ao_rays: 4, ..Default::default() })?;
    assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
    let report = b.report["clips"].as_array().unwrap().iter().find(|c| c["name"] == "act").unwrap().clone();
    Ok(Built { scene: GlbAsset::load(&b.glb)?, glb: b.glb, report })
}

impl Built {
    fn skin(&self, t: f64) -> Vec<V3> {
        self.scene.scene(0, Some("act"), t, false).unwrap().meshes[0].positions.chunks_exact(3).map(|p| [p[0], p[1], p[2]].map(|x| x as f64)).collect()
    }
    fn apart(&self, a: f64, b: f64) -> f64 { self.skin(a).iter().zip(self.skin(b)).map(|(a, b)| len(sub(*a, b))).fold(0.0, f64::max) }
}

fn sway() -> Value { json!({"length": 6, "loop": true, "drift": {"bone:chest.rotation": {"by": [3, 5, 0], "every": 1}}}) }

#[test]
fn a_loop_wanders_closes_and_comes_out_the_same_every_time() {
    let b = build(sway()).unwrap();
    assert!(b.apart(0.0, 6.0) < 1e-5);
    // It never settles, and no second repeats another.
    let still = build(json!({"length": 6, "loop": true, "tracks": {"bone:chest.rotation": [[0, 0, 0, 0], [6, 0, 0, 0]]}})).unwrap();
    let off = |t: f64| -> f64 { b.skin(t).iter().zip(still.skin(t)).map(|(a, b)| len(sub(*a, b))).fold(0.0, f64::max) };
    let row: Vec<f64> = (0..12).map(|i| off(i as f64 / 2.0)).collect();
    assert!(row.iter().copied().fold(0.0, f64::max) > 0.01, "{row:?}");
    assert!((1..6).all(|k| (0..12).any(|i| (row[i] - row[(i + 2 * k) % 12]).abs() > 0.002)), "{row:?}");
    // The seam is as smooth as anywhere else.
    let step = |t: f64| b.apart(t, t + 1.0 / 30.0);
    let usual = (0..60).map(|i| step(i as f64 / 10.0)).fold(0.0, f64::max);
    assert!(b.apart(5.9667, 6.0) <= 1.2 * usual);
    assert_eq!(b.glb, build(sway()).unwrap().glb);
    let mut other = sway();
    other["drift"]["bone:chest.rotation"]["seed"] = json!(4);
    assert_ne!(b.glb, build(other).unwrap().glb);
    assert_eq!(b.report["drift"]["bone:chest.rotation"]["every"], 1);
}

#[test]
fn an_action_keeps_its_ends_its_own_keys_and_a_shape_above_nothing() {
    let tracks = json!({"bone:chest.rotation": [[0, 0, 0, 0], [1.5, 20, 0, 0], [3, 0, 0, 0]]});
    let plain = build(json!({"length": 3, "loop": false, "tracks": tracks})).unwrap();
    let b = build(json!({"length": 3, "loop": false, "tracks": tracks, "drift": {
        "bone:chest.rotation": {"by": [1, 1, 0], "every": 0.5, "chain": []}, "shape:breath": {"by": 0.4, "every": 0.5}}})).unwrap();
    let off = |t: f64| b.skin(t).iter().zip(plain.skin(t)).map(|(a, b)| len(sub(*a, b))).fold(0.0, f64::max);
    assert!(off(0.0) < 1e-4 && off(3.0) < 1e-4, "{} {}", off(0.0), off(3.0));
    assert!((1..30).any(|i| off(i as f64 / 10.0) > 0.003));
    let on: [f64; 2] = serde_json::from_value(b.report["shapes"]["breath"].clone()).unwrap();
    assert!(on[0] >= 0.0 && on[1] > 0.1 && on[1] <= 0.4 + 1e-6, "{on:?}");
}

#[test]
fn a_mistake_in_a_drift_is_named() {
    for (drift, says) in [
        (json!({"bone:chest.rotation": {"by": 3, "every": 1}}), "[x, y, z]"),
        (json!({"bone:chest.rotation": {"by": [3, 0, 0]}}), "every is about how long"),
        (json!({"bone:chest.rotation": {"by": [3, 0, 0], "every": 4}}), "too long"),
        (json!({"bone:chest.rotation": {"by": [3, 0, 0], "every": 1, "speed": 2}}), "unknown field \"speed\""),
        (json!({"shape:breath": {"by": 0.3, "every": 1, "chain": ["chest"]}}), "chain is for bone tracks"),
        (json!({"bone:nope.rotation": {"by": [3, 0, 0], "every": 1}}), "nope"),
    ] {
        let e = format!("{:#}", build(json!({"length": 6, "loop": true, "drift": drift})).err().expect("it built"));
        assert!(e.contains(says), "{e}");
    }
}
