//! Phase 1 legacy controls: pin what existing recipes and the explicit
//! quadruped template produce today, so changing the default template for
//! new projects cannot change them.
//!
//! A missing fixture or expectation fails the test: nothing is regenerated
//! silently. `GB_BLESS_FIXTURES=1` creates missing recipe fixtures (existing
//! ones are never rewritten, since they stand for recipes users already have)
//! and rewrites `legacy/expect.json`, for an intentional, reviewed change.
mod common;
use common::*;
use serde_json::{json, Value};
use std::path::Path;

const CONTACT_TOLERANCE: f64 = 1e-5;
const CONTROLS: [&str; 5] = ["quadruped", "old_blank", "native_core", "six_leg", "zero_radius"];

fn legacy(name: &str) -> std::path::PathBuf {
    fixture_dir().join("legacy").join(name)
}

/// Require every recipe fixture. Only an explicit bless creates a missing one.
fn ensure_recipes(tmp: &Path) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| if blessing() { create_recipes(tmp) });
    for name in CONTROLS {
        let path = legacy(&format!("{name}.recipe.json"));
        assert!(path.exists(), "missing legacy fixture {}; set GB_BLESS_FIXTURES=1 only to create it deliberately", path.display());
    }
}

fn create_recipes(tmp: &Path) {
    let quadruped = legacy("quadruped.recipe.json");
    if !quadruped.exists() {
        cli(&["new", "--template", "quadruped", "--out", quadruped.to_str().unwrap()]).unwrap();
    }
    let old_blank = legacy("old_blank.recipe.json");
    if !old_blank.exists() {
        // The blank template as generated before phase 1: no motion.include.
        let mut v = gb_tools::ops::new_recipe("Creature", "blank").unwrap();
        v.as_object_mut().unwrap().remove("motion");
        write_json(&old_blank, &v);
    }
    let core = legacy("native_core.recipe.json");
    if !core.exists() {
        write_json(&core, &json!({"format": "globberator3js.recipe", "version": 1, "name": "Core",
            "body": {"part": "urchin_test"}}));
    }
    let six = legacy("six_leg.recipe.json");
    if !six.exists() {
        // The quadruped plus a middle pair, as rust/docs/topology-edits.md adds it.
        let graph = cli(&["rig", "resolve", quadruped.to_str().unwrap()]).unwrap();
        let ops = tmp.join("six.ops.json");
        write_json(&ops, &json!([{"op": "addPair", "item": {"uid": "middle", "generator": "leg_digitigrade",
            "role": "foreleg", "mount": {"bind": ["r1", "r2", 0.85], "theta": -27, "depth": 0.8}}}]));
        cli(&["rig", "resolve", quadruped.to_str().unwrap(), "--ops", ops.to_str().unwrap(),
            "--revision", graph["revision"].as_str().unwrap(), "--out", six.to_str().unwrap()]).unwrap();
    }
    let zero = legacy("zero_radius.recipe.json");
    if !zero.exists() {
        // An explicit zero radius at a pointed tail station, which the
        // version 1 reader has always accepted.
        let mut v = read_json(&old_blank);
        v["name"] = json!("Zero radius");
        v["spine"].as_array_mut().unwrap().insert(0, json!({"id": "tip", "y": 0.5, "z": -0.9, "w": 0, "h": 0}));
        v["rig"]["spine"].as_array_mut().unwrap().insert(0, json!({"name": "tail_tip", "station": "tip"}));
        write_json(&zero, &v);
    }
}

/// What a control resolves to, plans and exports, read through the CLI handler.
fn observe(name: &str, tmp: &Path) -> Value {
    let recipe = legacy(&format!("{name}.recipe.json"));
    let r = recipe.to_str().unwrap();
    let graph = cli(&["rig", "resolve", r]).unwrap();
    let bones: Vec<Value> = graph["bones"].as_array().unwrap().iter()
        .map(|b| json!([b["bone"], b["parent"]])).collect();
    let plan = cli(&["motion", "plan", r]).unwrap();
    let plan: Vec<Value> = plan["clips"].as_array().unwrap().iter()
        .map(|c| json!([c["name"].as_str().or(c["dispatch"]["name"].as_str()), c["engine"], c["reason"]])).collect();
    let archetypes = cli(&["animations", "list", r]).map(|v| v["archetypes"].clone()).unwrap_or(Value::Null);
    let glb = build(&recipe, &tmp.join(name));
    json!({
        "bones": bones,
        "contacts": graph["contacts"],
        "plan": plan,
        "archetypes": archetypes,
        "exportedClips": glb_animations(&glb),
        "skins": glb_skins(&glb),
    })
}

fn assert_close(path: &str, got: &Value, want: &Value) {
    match (got, want) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            assert!((a - b).abs() <= CONTACT_TOLERANCE, "{path}: {a} != {b}");
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{path}: length {} != {}", a.len(), b.len());
            for (i, (x, y)) in a.iter().zip(b).enumerate() { assert_close(&format!("{path}/{i}"), x, y); }
        }
        (Value::Object(a), Value::Object(b)) => {
            assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>(), "{path}: keys");
            for (k, x) in a { assert_close(&format!("{path}/{k}"), x, &b[k]); }
        }
        _ => assert_eq!(got, want, "{path}"),
    }
}

#[test]
fn explicit_quadruped_template_is_byte_identical() {
    let tmp = scratch("legacy-template");
    ensure_recipes(&tmp);
    let out = tmp.join("q.json");
    let r = cli(&["new", "--template", "quadruped", "--out", out.to_str().unwrap()]).unwrap();
    assert_eq!(r["template"], "quadruped");
    assert_eq!(std::fs::read(&out).unwrap(), std::fs::read(legacy("quadruped.recipe.json")).unwrap(),
        "explicit --template quadruped output changed");
}

#[test]
fn legacy_controls_resolve_plan_and_export_as_pinned() {
    let tmp = scratch("legacy-controls");
    ensure_recipes(&tmp);
    let observed: serde_json::Map<String, Value> =
        CONTROLS.iter().map(|n| (n.to_string(), observe(n, &tmp))).collect();
    let observed = Value::Object(observed);
    let expect = legacy("expect.json");
    if blessing() {
        write_json(&expect, &observed);
    }
    assert!(expect.exists(), "missing {}; set GB_BLESS_FIXTURES=1 only to create it deliberately", expect.display());
    assert_close("", &observed, &read_json(&expect));

    // Named properties the roadmap relies on, stated directly.
    let e = read_json(&expect);
    assert_eq!(e["old_blank"]["exportedClips"], json!(["idle", "walk", "run", "roar"]));
    assert_eq!(e["quadruped"]["exportedClips"], json!(["idle", "walk", "trot", "run", "sniff"]));
    assert_eq!(e["native_core"]["bones"], json!([["root", null], ["core", "root"]]));
    // Six legs trot on support groups (phase 7); sniff keeps the reported
    // quadruped fallback, and a true quadruped keeps it for trot.
    let six_plan = e["six_leg"]["plan"].as_array().unwrap();
    assert!(six_plan.contains(&json!(["trot", "animator", "support groups"])));
    assert!(six_plan.contains(&json!(["sniff", "quadruped", "quadruped fallback"])));
    assert!(e["quadruped"]["plan"].as_array().unwrap().contains(&json!(["trot", "quadruped", "quadruped fallback"])));
    assert_eq!(e["six_leg"]["archetypes"], json!(["hexapod"]));
    // Captured with the engine before phase 1 (38a27c6): a version 1 recipe
    // with an explicit zero radius still loads, resolves and exports.
    assert_eq!(e["zero_radius"]["bones"], json!([["root", null], ["tail_tip", "root"], ["pelvis", "tail_tip"], ["chest", "pelvis"]]));
    assert_eq!(e["zero_radius"]["exportedClips"], json!(["idle", "walk", "run", "roar"]));
}
