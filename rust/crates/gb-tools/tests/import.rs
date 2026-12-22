//! An outside model joins a recipe: fused, kept, mirrored and jointed.
use gb_core::Recipe;
use gb_tools::import::{import, Options};
use gb_tools::{build_asset, BuildOptions};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn horn() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/horn.obj") }
fn options() -> Options<'static> { Options { uid: "horn", node: None, size: Some(0.35), keep: false } }
fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("globberator-import-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn recipe(mut part: Value) -> Recipe {
    let mut r = gb_tools::ops::new_recipe("imported", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.014);
    part["mount"] = json!({"bind": ["r1", "r1", 0], "theta": 25, "depth": 1});
    part["mirror"] = json!(true);
    r["parts"] = json!([part]);
    Recipe::from_value(r).unwrap()
}
fn build(part: Value) -> gb_tools::BuildResult {
    build_asset(&recipe(part), &BuildOptions { anim: false, dense: true, ..Default::default() }).unwrap()
}

#[test]
fn a_closed_model_fuses_and_both_sides_match() {
    let (shape, report) = import(&horn(), &options()).unwrap();
    assert_eq!((report["mode"].as_str(), report["openEdges"].as_u64()), (Some("fuse"), Some(0)));
    assert!((report["size"][2].as_f64().unwrap() - 0.35).abs() < 1e-6);
    let a = build(shape).asset;
    let top = |s: f32| a.positions.chunks_exact(3).filter(|p| p[0] * s > 0.02).map(|p| p[1]).fold(0f32, f32::max);
    let trunk = 0.15 * 2.0;
    assert!(top(1.) > trunk + 0.1, "the horn stands above the trunk: {}", top(1.));
    assert!((top(1.) - top(-1.)).abs() < 0.005, "{} {}", top(1.), top(-1.));
    assert!(a.layout.meshes.is_empty());
}

#[test]
fn a_kept_model_keeps_every_triangle_facing_out_on_both_sides() {
    let (shape, report) = import(&horn(), &Options { keep: true, ..options() }).unwrap();
    let a = build(shape).asset;
    assert_eq!(a.layout.meshes.len(), 2);
    for m in &a.layout.meshes {
        assert_eq!(m.indices.len() / 3, report["triangles"].as_u64().unwrap() as usize);
        let p = |i: u32| [0, 1, 2].map(|k| m.positions[3 * i as usize + k] as f64);
        let volume: f64 = m.indices.chunks_exact(3).map(|t| { let (a, b, c) = (p(t[0]), p(t[1]), p(t[2])); gb_core::math::dot(a, gb_core::math::cross(b, c)) }).sum();
        assert!(volume > 0.);
    }
}

#[test]
fn a_model_bends_along_a_chain_in_either_mode() {
    for keep in [false, true] {
        let (mut shape, _) = import(&horn(), &Options { keep, ..options() }).unwrap();
        shape["params"]["chain"] = json!([[0, 0, 0], [0, 0.2, -0.03], [0, 0.27, -0.2]]);
        let a = build(shape).asset;
        let used = |name: &str| {
            let b = a.bones.iter().position(|b| b.name == name).unwrap() as u16;
            a.skin_index.iter().zip(&a.skin_weight).filter(|(i, w)| **i == b && **w > 0.5).count()
        };
        for bone in ["horn_L", "horn_1_L", "horn_R", "horn_1_R"] { assert!(used(bone) > 10, "{bone} keep={keep}: {}", used(bone)); }
    }
}

#[test]
fn an_open_model_is_kept_and_refused_as_clay() {
    let text = std::fs::read_to_string(horn()).unwrap();
    let at = text.rfind("\nf ").unwrap();
    let file = dir("open").join("open.obj");
    std::fs::write(&file, &text[..at + 1]).unwrap();
    let (mut shape, report) = import(&file, &options()).unwrap();
    assert_eq!(report["mode"], "keep");
    build(shape.clone());
    shape["params"]["shapes"][0].as_object_mut().unwrap().remove("keep");
    let e = build_asset(&recipe(shape), &BuildOptions { anim: false, dense: true, ..Default::default() }).err().unwrap().to_string();
    assert!(e.contains("not closed"), "{e}");
}

#[test]
fn an_exported_creature_comes_back_as_geometry() {
    let (shape, _) = import(&horn(), &options()).unwrap();
    let built = build(shape);
    let file = dir("glb").join("creature.glb");
    std::fs::write(&file, &built.glb).unwrap();
    let (_, report) = import(&file, &Options { size: None, ..options() }).unwrap();
    // The exported skin stands at rest, so its size is the build's own.
    let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for p in built.asset.positions.chunks_exact(3) { for k in 0..3 { lo[k] = lo[k].min(p[k]); hi[k] = hi[k].max(p[k]); } }
    for k in 0..3 { assert!((report["size"][k].as_f64().unwrap() - (hi[k] - lo[k]) as f64).abs() < 1e-3, "{k}: {}", report["size"]); }
    assert!(report["leftBehind"].as_array().unwrap().iter().any(|x| x == "rig and skin weights"));
}

#[test]
fn thin_pieces_are_flagged_only_when_fused() {
    let warned = |size: f64, keep: bool| !import(&horn(), &Options { size: Some(size), keep, ..options() }).unwrap().1["warnings"].as_array().unwrap().is_empty();
    assert!(!warned(0.35, false) && warned(0.03, false) && !warned(0.03, true));
}
