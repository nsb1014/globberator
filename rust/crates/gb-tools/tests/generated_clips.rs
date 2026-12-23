//! Generated clips: pace from the creature's real size and stated speed.
use gb_core::Recipe;
use serde_json::{json, Value};

/// A trunk on `pairs` pairs of two-jointed legs.
fn walker(pairs: usize, scale: Value, motion: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("walker", "blank").unwrap();
    r["version"] = json!(2);
    r["clay"]["voxel"] = json!(0.03);
    r["spine"] = json!((0..5).map(|i| json!({"id": format!("r{i}"), "y": 0.4, "z": -0.6 + 0.3 * i as f64, "w": 0.12, "h": 0.1})).collect::<Vec<_>>());
    r["rig"] = json!({"spine": [{"name": "pelvis", "station": "r0"}, {"name": "waist", "station": "r1"}, {"name": "ribs", "station": "r2"}, {"name": "chest", "station": "r3"}]});
    r["limbs"] = json!((0..pairs).map(|i| json!({"uid": format!("leg{i}"), "role": "leg", "mount": {"bind": ["r0", "r3", i as f64 / (pairs - 1).max(1) as f64], "theta": -20},
        "segments": [[0.08, -0.16, 0.03], [0, -0.2, -0.03]], "radii": [0.04, 0.03, 0.03]})).collect::<Vec<_>>());
    if !scale.is_null() { r["scale"] = scale; }
    r["motion"] = motion;
    r
}

fn clip(r: Value, name: &str) -> gb_motion::clip::Clip {
    let r = Recipe::from_value(r).unwrap();
    let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    gb_motion::quadruped::build_clips(&asset, &r, None).unwrap().into_iter().find(|c| c.name == name).unwrap()
}

#[test]
fn a_stated_size_sets_how_fast_the_legs_step_and_a_stated_speed_slows_them() {
    let walk = |scale: Value, speed: Value| {
        let mut m = json!({"include": ["walk"]});
        if !speed.is_null() { m["walkSpeed"] = speed; }
        let c = clip(walker(2, scale, m), "walk");
        (c.duration, c.report["speed"].as_f64().unwrap())
    };
    let plain = walk(Value::Null, Value::Null);
    let small = walk(json!({"metersPerUnit": 0.04}), Value::Null);
    let large = walk(json!({"metersPerUnit": 4}), Value::Null);
    assert!((small.0 / plain.0 - 0.2).abs() < 0.02 && (large.0 / plain.0 - 2.0).abs() < 0.1, "{plain:?} {small:?} {large:?}");
    // A quarter of the speed: half as often, half as far.
    let slow = walk(Value::Null, json!(plain.1 / 4.0));
    assert!((slow.0 / plain.0 - 2.0).abs() < 0.1 && (slow.1 / plain.1 - 0.25).abs() < 0.02, "{plain:?} {slow:?}");
}

#[test]
fn a_body_on_many_legs_moves_and_bob_zero_stills_it() {
    let ride = |bob: f64| {
        let c = clip(walker(4, Value::Null, json!({"include": ["walk"], "style": {"bob": bob}})), "walk");
        let mut y = vec![];
        for t in &c.tracks { if let gb_motion::clip::Channel::Translation(v) = &t.channel { let col: Vec<f32> = v.iter().map(|p| p[1]).collect(); y.push(col.iter().copied().fold(f32::MIN, f32::max) - col.iter().copied().fold(f32::MAX, f32::min)); } }
        y.into_iter().fold(0.0, f32::max)
    };
    let (on, off) = (ride(1.0), ride(0.0));
    assert!(on > 0.012 && off < 0.002, "{on} {off}");
}
