//! `surface: separate`: a thing the creature could be without, read back from
//! the exported file.
#[allow(dead_code)]
mod common;
use gb_core::Recipe;
use gb_gltf::Glb;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

/// A worm in a hollow shell bigger than itself, with a stalk growing on the
/// shell. It crawls out and leaves both behind.
fn worm() -> Value {
    let mut r = gb_tools::ops::new_recipe("worm", "blank").unwrap();
    r["version"] = json!(2);
    r["clay"]["voxel"] = json!(0.02);
    r["spine"] = json!([{"id": "tail", "y": 0.3, "z": -0.4, "w": 0.06, "h": 0.06}, {"id": "mid", "y": 0.3, "z": 0, "w": 0.08, "h": 0.08}, {"id": "front", "y": 0.3, "z": 0.4, "w": 0.07, "h": 0.07}]);
    r["rig"]["spine"] = json!([{"name": "pelvis", "station": "tail"}, {"name": "chest", "station": "mid"}]);
    r["parts"] = json!([
        {"uid": "shell", "part": "prims", "surface": "separate", "mount": {"bind": ["tail", "mid", 0], "theta": 90, "depth": 0}, "params": {"shapes": [
            {"type": "ellipsoid", "center": [0, 0, 0], "radii": [0.3, 0.29, 0.3]}, {"type": "ellipsoid", "subtract": true, "center": [0, 0, 0.02], "radii": [0.24, 0.23, 0.24]},
            {"type": "cone", "subtract": true, "a": [0, 0, 0.1], "b": [0, 0, 0.5], "r": [0.17, 0.17]}]}},
        {"uid": "stalk", "part": "prims", "on": "shell", "params": {"shapes": [{"type": "cone", "a": [0, 0.25, 0], "b": [0, 0.5, 0], "r": [0.04, 0.03]}]}}]);
    r["motion"] = json!({"include": ["leave"], "clips": {"leave": {"length": 1,
        "tracks": {"bone:pelvis.translation": [[0, 0, 0, 0], [1, 0, 0, 1.5]]}, "ops": [{"id": "stay", "op": "hold", "bone": "shell", "to": "scene"}]}}});
    r
}

fn build(r: &Value) -> anyhow::Result<gb_tools::pipeline::BuildResult> {
    gb_tools::build_asset(&Recipe::from_value(r.clone())?, &gb_tools::BuildOptions { texture: 256, ao_rays: 4, ..Default::default() })
}

fn pieces(r: &Value, name: &str) -> Value {
    let dir = std::env::temp_dir().join(format!("gb-objects-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("r.json");
    std::fs::write(&file, r.to_string()).unwrap();
    let v = common::cli(&["check", file.to_str().unwrap(), "--only", "pieces", "--out", dir.to_str().unwrap()]).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    v["checks"]["pieces"]["result"].clone()
}

#[test]
fn an_object_is_exported_as_its_own_mesh_and_can_be_left_behind() {
    let b = build(&worm()).unwrap();
    let file = Glb::parse(&b.glb).unwrap();
    let meshes: Vec<&Value> = file.json["nodes"].as_array().unwrap().iter().filter(|n| n.get("mesh").is_some()).collect();
    assert_eq!(meshes.iter().map(|n| n["name"].as_str().unwrap()).collect::<Vec<_>>(), ["worm_LOD0", "worm_LOD1", "worm_LOD2", "shell_LOD0", "shell_LOD1", "shell_LOD2"]);
    assert_eq!(file.json["scenes"][0]["extras"]["globberator"]["objects"], json!([{"name": "shell", "bone": "shell"}]));
    // The object's mesh follows its bone alone, and no other mesh does.
    let bone = file.json["skins"][0]["joints"].as_array().unwrap().iter().position(|j| file.json["nodes"][j.as_u64().unwrap() as usize]["name"] == "shell").unwrap();
    for n in &meshes {
        let a = &file.json["meshes"][n["mesh"].as_u64().unwrap() as usize]["primitives"][0]["attributes"];
        let read = |k: &str| file.read(a[k].as_u64().unwrap() as usize).unwrap().0;
        let (j, w) = (read("JOINTS_0"), read("WEIGHTS_0"));
        let object = n["name"].as_str().unwrap().starts_with("shell");
        assert!(j.chunks_exact(4).zip(w.chunks_exact(4)).all(|(j, w)| {
            let on: f64 = (0..4).filter(|&k| j[k] as usize == bone).map(|k| w[k]).sum();
            if object { on > 0.999 } else { on == 0.0 }
        }), "{}", n["name"]);
    }
    // Read back, each detail level is whole again.
    let g = GlbAsset::load(&b.glb).unwrap();
    assert_eq!(g.mesh_nodes().len(), 3);
    let at = |t: f64| { let s = g.scene(0, Some("leave"), t, false).unwrap(); assert_eq!(s.meshes.len(), 2); s };
    let (from, to) = (at(0.0), at(1.0));
    let moved = |k: usize| from.meshes[k].positions.iter().zip(&to.meshes[k].positions).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
    assert!(moved(0) > 1.0 && moved(1) < 1e-4, "{} {}", moved(0), moved(1));
    // The stalk is on the shell, so it is part of that object.
    let top = |k: usize| from.meshes[k].positions.chunks_exact(3).map(|p| p[1]).fold(f32::MIN, f32::max);
    assert!(top(1) > top(0) + 0.3);
}

#[test]
fn an_object_may_stand_apart_but_must_hold_together() {
    let mut r = worm();
    // Off to one side, touching nothing.
    r["parts"][0]["offset"] = json!([1.0, 0, 0]);
    assert_eq!(pieces(&r, "apart"), "passed");
    let mut fused = r.clone();
    fused["parts"][0]["surface"] = json!("independent");
    fused["parts"][0]["params"]["joint"] = json!(true);
    assert_eq!(pieces(&fused, "plain"), "failed");
    r["parts"][0]["params"]["shapes"].as_array_mut().unwrap().push(json!({"type": "ellipsoid", "center": [0.8, 0, 0], "radii": [0.1, 0.1, 0.1]}));
    assert_eq!(pieces(&r, "loose"), "failed");
}

#[test]
fn an_object_needs_a_bone() {
    let mut r = worm();
    r["parts"] = json!([{"uid": "ball", "part": "blob", "surface": "separate", "mount": {"bind": ["tail", "mid", 0], "theta": 90}, "params": {"radii": [0.1, 0.1, 0.1]}}]);
    let e = build(&r).err().unwrap().to_string();
    assert!(e.contains("ball") && e.contains("bone of its own"), "{e}");
}
