//! `rig mass`, against the exported skin worked out another way.
mod common;
use common::{cli, scratch, seal, sitter};
use gb_core::{math::*, Recipe};
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

fn mass(name: &str, r: &Value) -> anyhow::Result<Value> { with_columns(name, r, "240") }
fn with_columns(name: &str, r: &Value, n: &str) -> anyhow::Result<Value> {
    let path = scratch(&format!("mass-{name}")).join("r.json");
    common::write_json(&path, r);
    cli(&["rig", "mass", path.to_str().unwrap(), "--columns", n])
}
fn row<'a>(v: &'a Value, bone: &str) -> &'a Value { v["bones"].as_array().unwrap().iter().find(|b| b["bone"] == bone).unwrap_or_else(|| panic!("no {bone}")) }
fn n(v: &Value) -> f64 { v.as_f64().unwrap_or_else(|| panic!("{v}")) }
fn near(a: f64, b: f64, by: f64, what: &str) { assert!((a - b).abs() <= by * b.abs(), "{what}: {a} is not {b}"); }

/// Volume, centre and inertia of a closed mesh from its triangles alone.
fn solid(p: &[V3], tri: &[[usize; 3]]) -> (f64, V3, [f64; 3]) {
    let (mut v, mut c, mut q) = (0.0, [0.0; 3], [0.0; 3]);
    for t in tri {
        let [x, y, z] = t.map(|i| p[i]);
        let d = dot(x, cross(y, z)) / 6.0;
        v += d;
        for k in 0..3 { c[k] += d * (x[k] + y[k] + z[k]) / 4.0; q[k] += d / 10.0 * (x[k] * x[k] + y[k] * y[k] + z[k] * z[k] + x[k] * y[k] + y[k] * z[k] + z[k] * x[k]); }
    }
    let c = scale(c, 1.0 / v);
    let s = [0, 1, 2].map(|k| q[k] - v * c[k] * c[k]);
    (v, c, [s[1] + s[2], s[2] + s[0], s[0] + s[1]])
}

/// The bones together weigh, balance and turn as the exported full skin does, and each side as the other.
#[test]
fn the_bones_add_up_to_the_exported_body() {
    for (name, mut r, limb) in [("seal", seal(), "fin_0"), ("sitter", sitter(), "hind_1")] {
        r["scale"] = json!({"metersPerUnit": 0.8});
        let v = mass(name, &r).unwrap();
        let b = gb_tools::build_asset(&Recipe::from_value(r.clone()).unwrap(), &gb_tools::BuildOptions { texture: 64, ao_rays: 1, triangles: vec![400000], anim: false, ..Default::default() }).unwrap();
        let m = GlbAsset::load(&b.glb).unwrap().scene(0, None, 0.0, false).unwrap().meshes.remove(0);
        let p: Vec<V3> = m.positions.chunks_exact(3).map(|c| [c[0] as f64, c[1] as f64, c[2] as f64]).collect();
        let tri: Vec<[usize; 3]> = m.indices.chunks_exact(3).map(|c| [0, 1, 2].map(|k| c[k] as usize)).collect();
        let (vol, at, turn) = solid(&p, &tri);
        println!("{name}: {} kg by {vol:.5} m3, {} by {at:.4?}, {} by {turn:.4?}", v["kg"], v["centre"], v["inertia"]);
        near(n(&v["kg"]), 1000.0 * vol, 0.005, "weight");
        for k in 0..3 { assert!((n(&v["centre"][k]) * 0.8 - at[k]).abs() < 0.002, "{} {at:?}", v["centre"]); near(n(&v["inertia"][k]), 1000.0 * turn[k], 0.01, "inertia"); }
        let own: f64 = v["bones"].as_array().unwrap().iter().map(|b| n(&b["kg"])).sum();
        near(own, n(&v["kg"]), 0.002, "sum");
        let (l, o) = (row(&v, &format!("{limb}_L")), row(&v, &format!("{limb}_R")));
        near(n(&l["kg"]), n(&o["kg"]), 0.01, "sides");
        near(n(&l["weightTurnsNm"]), n(&o["weightTurnsNm"]), 0.01, "sides");
        near(-n(&l["centre"][0]), n(&o["centre"][0]), 0.01, "sides");
        assert!(v.get("notCounted").is_none(), "{v}");
        // Each part is measured well enough by its own word, and as well as with more columns.
        let fine = with_columns(name, &r, "360").unwrap();
        for b in v["bones"].as_array().unwrap().iter().filter(|b| n(&b["kg"]) > 0.0) {
            let was = n(&row(&fine, b["bone"].as_str().unwrap())["kg"]);
            assert!(n(&b["spread"]) < 0.05 && (n(&b["density"]) - 1000.0).abs() < 1.0, "{b}");
            near(n(&b["kg"]), was, 0.01 + n(&b["spread"]), "columns");
        }
        assert!(v["weighNothing"].as_array().unwrap().iter().any(|b| b == "root"), "{v}");
    }
}

/// Twice the size is eight times the weight and 32 times as hard to turn. A part can be lighter, or be weighed.
#[test]
fn size_density_and_a_weighed_part() {
    let with = |s: f64, physics: Value| { let mut r = sitter(); r["scale"] = json!({"metersPerUnit": s}); r["physics"] = physics; r };
    let one = mass("one", &with(1.0, json!({}))).unwrap();
    let two = mass("two", &with(2.0, json!({"density": 500}))).unwrap();
    near(n(&two["kg"]), 4.0 * n(&one["kg"]), 0.001, "weight");
    near(n(&two["inertia"][0]), 16.0 * n(&one["inertia"][0]), 0.001, "inertia");
    let v = mass("parts", &with(1.0, json!({"parts": [{"on": "hind", "mass": 6}, {"on": "head", "density": 300}]}))).unwrap();
    let legs: f64 = v["bones"].as_array().unwrap().iter().filter(|b| b["bone"].as_str().unwrap().starts_with("hind")).map(|b| n(&b["kg"])).sum();
    near(legs, 6.0, 0.001, "both legs");
    near(n(&row(&v, "head")["kg"]), 0.3 * n(&row(&one, "head")["kg"]), 0.001, "head");
    let trunk = |v: &Value| v["bones"].as_array().unwrap().iter().filter(|b| { let b = b["bone"].as_str().unwrap(); !b.starts_with("hind") && b != "head" }).map(|b| n(&b["kg"])).sum::<f64>();
    assert!(trunk(&one) > 10.0);
    near(trunk(&v), trunk(&one), 1e-9, "the rest");
}

/// It is only read when asked for: the built file is the same with it or without.
#[test]
fn it_changes_no_built_file_and_says_what_is_wrong() {
    let build = |r: &Value| gb_tools::build_asset(&Recipe::from_value(r.clone()).unwrap(), &gb_tools::BuildOptions { texture: 64, ao_rays: 1, triangles: vec![3000], ..Default::default() }).unwrap();
    let mut r = sitter();
    let plain = build(&r);
    r["physics"] = json!({"density": 900, "parts": [{"on": "head", "mass": 4}]});
    let set = build(&r);
    let scene = |b: &gb_tools::BuildResult| GlbAsset::load(&b.glb).unwrap().scene(0, Some("press"), 1.0, false).unwrap().meshes.remove(0).positions;
    assert!(scene(&plain) == scene(&set));
    for (physics, at, what) in [
        (json!(4), "/physics", "an object"),
        (json!({"parts": {"on": "head", "mass": 4}}), "/physics/parts", "a list"),
        (json!({"parts": ["head"]}), "/physics/parts/0/on", "names no part"),
        (json!({"parts": [{"on": "root", "mass": 4}]}), "/physics/parts/0/on", "nothing to weigh"),
        (json!({"density": 0}), "/physics/density", "above 0"),
        (json!({"weight": 4}), "/physics/weight", ""),
        (json!({"parts": [{"on": "wing", "mass": 4}]}), "/physics/parts/0/on", "Bones are"),
        (json!({"parts": [{"on": "head"}]}), "/physics/parts/0", "one of them"),
        (json!({"parts": [{"on": "head", "mass": 4, "density": 4}]}), "/physics/parts/0", "one of them"),
        (json!({"parts": [{"on": "hind", "mass": 4}, {"on": "hind_1", "mass": 1}]}), "/physics/parts/1/on", "parts/0"),
    ] {
        r["physics"] = physics;
        let e=mass("wrong",&r).unwrap_err();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.path,at);assert!(matches!(d.code,"recipe.invalidField"|"recipe.unknownField"));assert!(d.allowed.is_object());if what=="above 0"{assert_eq!(d.received.as_ref().unwrap().as_f64(),Some(0.));assert_eq!(d.allowed["exclusiveMinimum"].as_f64(),Some(0.));}
    }
}
