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
