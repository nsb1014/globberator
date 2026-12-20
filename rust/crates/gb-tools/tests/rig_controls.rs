//! Phase 3 controls: skeleton authoring must not move an existing rig. Pins
//! the resolver's world rest per bone and the exported GLB's joint parents
//! and world bind positions for the explicit quadruped, the spineless core,
//! two non-quadruped showcases (moth, ray) and the version 1 swimmer.
//!
//! The expectations were captured with the accepted phase 2 engine
//! (`5af4a80`). A missing fixture fails; `GB_BLESS_FIXTURES=1` writes it.
mod common;
use common::*;
use serde_json::{json, Value};
use std::path::PathBuf;

/// Resolver tolerance in recipe units.
const RESOLVER: f64 = 1e-5;
/// Tolerance for positions decoded from float32 GLB matrices.
const GLB: f64 = 1e-4;

fn controls() -> Vec<(&'static str, PathBuf)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let legacy = fixture_dir().join("legacy");
    vec![
        ("quadruped", legacy.join("quadruped.recipe.json")),
        ("native_core", legacy.join("native_core.recipe.json")),
        ("moth", root.join("examples/moth/recipe.json")),
        ("ray", root.join("examples/ray/recipe.json")),
        ("swimmer_v1", fixture_dir().join("rig_controls/swimmer_v1.recipe.json")),
    ]
}

fn observe(name: &str, recipe: &PathBuf) -> Value {
    let tmp = scratch(&format!("rig-control-{name}"));
    let rest = resolver_rest(recipe);
    let g = cli(&["rig", "resolve", recipe.to_str().unwrap()]).unwrap();
    let parents: serde_json::Map<String, Value> = g["bones"].as_array().unwrap().iter()
        .map(|b| (b["bone"].as_str().unwrap().to_string(), b["parent"].clone())).collect();
    let glb = build(recipe, &tmp.join("out"));
    json!({
        "rest": rest, "parents": parents,
        "bind": glb_bind_positions(&glb), "glbParents": glb_parents(&glb),
        "clips": glb_animations(&glb),
    })
}

fn close(what: &str, got: &Value, want: &Value, tol: f64) {
    let (g, w) = (got.as_object().unwrap(), want.as_object().unwrap());
    assert_eq!(g.keys().collect::<Vec<_>>(), w.keys().collect::<Vec<_>>(), "{what}: joint set changed");
    for (k, v) in g {
        for i in 0..3 {
            let (a, b) = (v[i].as_f64().unwrap(), w[k][i].as_f64().unwrap());
            assert!((a - b).abs() <= tol, "{what} {k}[{i}]: {a} != {b}");
        }
    }
}

#[test]
fn existing_rigs_keep_their_rest_binds_and_parents() {
    let expect = fixture_dir().join("rig_controls/expect.json");
    let swimmer = fixture_dir().join("rig_controls/swimmer_v1.recipe.json");
    if !swimmer.exists() && blessing() {
        // The integration-slice swimmer as a version 1 recipe.
        let mut r = gb_tools::ops::new_recipe("Swimmer", "blank").unwrap();
        r["clay"]["voxel"] = json!(0.016);
        r["spine"].as_array_mut().unwrap().insert(1, json!({"id": "mid", "y": 0.63, "z": 0, "w": 0.16, "h": 0.18}));
        r["rig"]["spine"].as_array_mut().unwrap().insert(1, json!({"name": "bend", "station": "mid"}));
        r["parts"] = json!([{"uid": "sail", "part": "prims", "mount": {"bind": ["r0", "mid", 1], "theta": 90, "depth": 0.15},
            "params": {"chain": [[0, 0, 0], [0, 0.12, 0], [0, 0.22, 0]], "shapes": [{"type": "cone", "a": [0, -0.05, 0], "b": [0, 0.22, 0], "r": [0.07, 0.015]}]}}]);
        r["motion"] = json!({"locomotion": "axial_lateral", "include": ["swim"]});
        write_json(&swimmer, &r);
    }
    let observed: serde_json::Map<String, Value> = controls().iter().map(|(n, p)| {
        assert!(p.exists(), "missing control {}", p.display());
        (n.to_string(), observe(n, p))
    }).collect();
    if blessing() && !expect.exists() { write_json(&expect, &Value::Object(observed.clone())); }
    assert!(expect.exists(), "missing {}; set GB_BLESS_FIXTURES=1 only to create it deliberately", expect.display());
    let want = read_json(&expect);
    for (name, got) in &observed {
        let w = &want[name];
        close(&format!("{name} rest"), &got["rest"], &w["rest"], RESOLVER);
        close(&format!("{name} bind"), &got["bind"], &w["bind"], GLB);
        assert_eq!(got["parents"], w["parents"], "{name}: resolver parents changed");
        assert_eq!(got["glbParents"], w["glbParents"], "{name}: GLB joint parents changed");
        assert_eq!(got["clips"], w["clips"], "{name}: clips changed");
    }
}
