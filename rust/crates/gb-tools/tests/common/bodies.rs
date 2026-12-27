//! Three small bodies for tests: legs, wings and fins. Tests change the copy
//! they get to isolate one thing. The Blender tests read the same files.
use serde_json::{json, Value};

fn read(text: &str, name: &str) -> Value {
    let mut v: Value = serde_json::from_str(text).unwrap();
    v["name"] = json!(name);
    v
}

/// Two pairs of legs with paws, a neck, a head and a tail.
pub fn walker(name: &str) -> Value {
    read(include_str!("../fixtures/bodies/walker.json"), name)
}

/// Two pairs of thin wings. The hind pair has springs. Its clip is `flap`.
#[allow(dead_code)]
pub fn flyer(name: &str) -> Value {
    read(include_str!("../fixtures/bodies/flyer.json"), name)
}

/// A flat body with a pair of three-joint fins and a tail. Its clip is `cruise`.
#[allow(dead_code)]
pub fn swimmer(name: &str) -> Value {
    read(include_str!("../fixtures/bodies/swimmer.json"), name)
}

/// The walker with a third pair of legs, a copy of the front pair.
#[allow(dead_code)]
pub fn six_legs(name: &str) -> Value {
    let mut v = walker(name);
    let mut middle = v["limbs"][0].clone();
    middle["uid"] = json!("middle");
    middle["mount"]["bind"] = json!(["r3", "r4", 0]);
    v["limbs"].as_array_mut().unwrap().push(middle);
    // This fixture has its own authored timing and three pairs of supports.
    // Do not infer gait groups from leg count or borrow the four-leg schedule.
    for name in ["walk", "trot", "run"] {
        let s = &mut v["motion"]["clips"][name]["supportSchedule"];
        s["groups"] = json!([["hind_L", "middle_R", "fore_L"], ["hind_R", "middle_L", "fore_R"]]);
        s["touchdownPhases"] = json!([0.0, 0.5]);
    }
    v
}
