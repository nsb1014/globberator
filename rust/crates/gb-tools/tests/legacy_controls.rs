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
        write_json(&quadruped, &gb_tools::ops::legacy_quadruped_fixture("Creature"));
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
fn removed_quadruped_template_is_rejected_while_legacy_fixture_remains_pinned() {
    let tmp = scratch("legacy-template");
    ensure_recipes(&tmp);
    let out = tmp.join("q.json");
    let err = format!("{:#}", cli(&["new", "--template", "quadruped", "--out", out.to_str().unwrap()]).unwrap_err());
    assert!(err.contains("was removed") && err.contains("new --template blank"), "{err}");
    assert!(!out.exists(), "removed quadruped template must not write output");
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

/// World positions of every node at every key of `gallop`.
fn gallop_positions(glb: &Path) -> Value {
    let times = glb_clip_times(glb, "gallop");
    let mut bones = serde_json::Map::new();
    for &t in &times {
        // Rig nodes only: the mesh nodes depend on the LOD settings.
        for (name, (p, _)) in glb_world_at(glb, Some("gallop"), t).into_iter().filter(|(n, _)| !n.starts_with("Creature_")) {
            let row = bones.entry(name).or_insert_with(|| json!([]));
            row.as_array_mut().unwrap().push(json!(p.map(|x| (x * 1e7).round() / 1e7)));
        }
    }
    json!({"times": times, "positions": bones})
}

/// Compatibility control: before support groups (bf874d9), an unversioned
/// recipe with foreleg and hindleg roles could bake the stock gallop on the
/// quadruped engine even with extra supports. The phase 1 six-leg recipe,
/// with gallop requested, still does, with the same warnings, and its gallop
/// matches the capture made with the bf874d9 engine.
#[test]
fn six_leg_gallop_keeps_the_legacy_fallback() {
    let tmp = scratch("legacy-gallop");
    ensure_recipes(&tmp);
    let mut v = read_json(&legacy("six_leg.recipe.json"));
    v["motion"]["include"].as_array_mut().unwrap().push(json!("gallop"));
    let r = tmp.join("six_gallop.json");
    write_json(&r, &v);
    let plan = cli(&["motion", "plan", r.to_str().unwrap()]).unwrap();
    let g = plan["clips"].as_array().unwrap().iter().find(|c| c["name"] == "gallop").unwrap();
    assert_eq!((g["engine"].as_str(), g["reason"].as_str()), (Some("quadruped"), Some("quadruped fallback")), "{g}");
    let codes: Vec<&str> = g["diagnostics"].as_array().unwrap().iter().filter_map(|d| d["code"].as_str()).collect();
    assert!(codes.contains(&"motion.legacyFallback") && codes.contains(&"motion.legacyFallbackSharedRole"), "{codes:?}");
    assert_eq!(plan["capability"]["legacy"]["fallbackClips"], json!(["gallop", "sniff"]));
    let pinned = legacy("six_leg_gallop.expect.json");
    if let (true, Ok(old)) = (blessing(), std::env::var("GB_GALLOP_CAPTURE")) {
        // Written only from a GLB built by the bf874d9 engine.
        let mut e = gallop_positions(Path::new(&old));
        e["capturedWith"] = json!("bf874d9");
        write_json(&pinned, &e);
    }
    let glb = build(&r, &tmp.join("b"));
    assert!(glb_animations(&glb).contains(&"gallop".to_owned()));
    let mut want = read_json(&pinned);
    assert_eq!(want["capturedWith"], "bf874d9");
    want.as_object_mut().unwrap().remove("capturedWith");
    assert_close("gallop", &gallop_positions(&glb), &want);
}
