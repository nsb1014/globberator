//! Three small bodies pass every hard gate through the build the CLI uses, and
//! deliberate defects in them are found.
use gb_core::Recipe;
use serde_json::json;
use std::path::PathBuf;

#[path = "common/bodies.rs"]
mod bodies;

#[path = "../examples/three_playback.rs"]
mod playback;

/// A body with the proportions it is required to keep. The outline is taken
/// from the sound body, so a defect has to change it to be found.
fn measured(name: &str) -> Recipe {
    let (mut v, view, checks) = match name {
        "walker" => (bodies::walker(name), "front", json!([
            {"name": "shoulder / ribs L", "metric": "width_ratio", "side": "L", "band": [0.05, 0.2], "reference": [-0.35, -0.25],
                "height": [0.55, 0.85], "target": 1.14, "tolerance": 0.09},
            {"name": "shoulder / ribs R", "metric": "width_ratio", "side": "R", "band": [0.05, 0.2], "reference": [-0.35, -0.25],
                "height": [0.55, 0.85], "target": 1.14, "tolerance": 0.09},
            {"name": "elbow behind shoulder", "metric": "offset", "axis": "z", "bones": ["fore_upper_L", "fore_lower_L"], "target": -0.12, "tolerance": 0.03},
            {"name": "forelegs", "metric": "limb_count", "role": "foreleg", "target": 2, "tolerance": 0.1}
        ])),
        "flyer" => (bodies::flyer(name), "top", json!([
            {"name": "span / body", "metric": "landmark_ratio", "axis": "x", "bones": ["forewing_tip_L", "forewing_tip_R"], "baseline": "spine", "target": 2.5, "tolerance": 0.14},
            {"name": "hind span / span", "metric": "landmark_ratio", "axis": "x", "bones": ["hindwing_tip_L", "hindwing_tip_R"], "baseline": "joints",
                "reference": ["forewing_tip_L", "forewing_tip_R"], "target": 0.7, "tolerance": 0.035},
            {"name": "wings", "metric": "limb_count", "role": "wing", "target": 4, "tolerance": 0.1}
        ])),
        _ => (bodies::swimmer(name), "top", json!([
            {"name": "fins meet the disc", "metric": "coverage", "axes": "xz", "points": [[0.38, 0.4], [-0.38, 0.4]], "target": 1, "tolerance": 0.05},
            {"name": "paired eye", "metric": "paired_part", "tag": "eye", "target": 2, "tolerance": 0.1},
            {"name": "fins", "metric": "limb_count", "role": "fin", "target": 2, "tolerance": 0.1}
        ])),
    };
    let asset = gb_rig::assemble(&Recipe::from_value(v.clone()).unwrap(), &Default::default()).unwrap();
    let mut checks = checks;
    checks.as_array_mut().unwrap().push(json!({"name": "outline", "metric": "silhouette", "view": view,
        "profile": gb_tools::silhouette::profile(&asset, view).unwrap(), "target": 0, "tolerance": 0.025}));
    for check in checks.as_array_mut().unwrap() {
        check["source"] = json!("the sound body");
        check["confidence"] = json!("design");
    }
    v["anatomy"] = json!({"checks": checks});
    Recipe::from_value(v).unwrap()
}

#[test]
fn static_gate_check_reports_unbuilt_deformation_rules_as_not_tested() {
    let mut recipe = measured("walker");
    recipe.0["expectations"]["clips"] = json!([]);
    recipe.0["expectations"]["deformations"] = json!([{
        "clip":"walk", "bone":"fore_lower_L", "kind":"compression",
        "region":{"center":[0,0,0],"radius":0.1}, "limit":0.3
    }]);
    let opts = gb_tools::BuildOptions { anim: false, texture: 128, ao_rays: 4, ..Default::default() };
    let out = std::env::temp_dir().join(format!("gb-static-deformations-{}", std::process::id()));
    let result = gb_tools::cmd::write_build(&recipe, &opts, &out, Some("static"), true, false).unwrap();
    let report: serde_json::Value = serde_json::from_slice(
        &std::fs::read(result["report"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(report["gates"]["pass"], serde_json::Value::Null, "{}", report["gates"]);
    assert_eq!(report["gates"]["complete"], true, "every check that applies has run");
    assert_eq!(report["diagnostics"]["declaredDeformations"]["events"], json!([]));
    let row = &report["diagnostics"]["declaredDeformations"]["rules"][0];
    assert_eq!(row["status"],"not tested");
    assert_eq!(row["check"],"stretch");
    assert_eq!(row["reason"],"clip not built");
    assert_eq!(result["gates"]["notTested"],json!([row]));
    recipe.0["expectations"]["deformations"] = json!([]);
    let control = gb_tools::cmd::write_build(&recipe, &opts, &out, Some("static-control"), true, false).unwrap();
    assert_eq!(control["gates"]["pass"],true);
    let _ = std::fs::remove_dir_all(out);
}

/// `check` no longer builds twice to show this, so it is shown here.
#[test]
fn the_same_recipe_builds_the_same_file() {
    for name in ["walker", "flyer", "swimmer"] {
        let opts = gb_tools::BuildOptions { texture: 256, ao_rays: 8, checks: gb_tools::checks::Plan::none(), ..Default::default() };
        let build = || gb_tools::build_asset(&measured(name), &opts).unwrap().glb;
        assert!(build() == build(), "{name} came out different the second time");
    }
}

#[test]
fn small_bodies_pass_the_hard_gates() {
    let scratch = std::env::temp_dir().join(format!("gb-gates-{}", std::process::id()));
    for (name, texture) in [("walker", 256), ("flyer", 1024), ("swimmer", 1024)] {
        let opts = gb_tools::BuildOptions { texture, ao_rays: 8, ..Default::default() };
        let out = scratch.join(name);
        let v = gb_tools::cmd::write_build(&measured(name), &opts, &out, Some(name), true, false)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        // Keep the Rust-only suite usable without optional Node tooling.
        if PathBuf::from(playback::TOOLS).join("node_modules/three/package.json").is_file() {
            let path = PathBuf::from(v["glb"].as_str().unwrap());
            playback::check(&path).unwrap();
            if name == "walker" { playback::check_rejection(&path).unwrap(); }
        } else {
            eprintln!("Skipping Three.js playback: npm ci --prefix rust/tools --include=dev");
        }
        let report: serde_json::Value = serde_json::from_slice(
            &std::fs::read(v["report"].as_str().unwrap()).unwrap()).unwrap();
        let sidecar: serde_json::Value = serde_json::from_slice(
            &std::fs::read(out.join(format!("{name}.asset.json"))).unwrap()).unwrap();
        assert_eq!(sidecar["material"]["textureSize"], opts.texture);
        if name == "walker" {
            let contacts = report["game"]["deformedContacts"].as_array().unwrap();
            for level in 0..opts.triangles.len() {
                let walk: Vec<_> = contacts.iter().filter(|row| row["lod"] == level && row["clip"] == "walk").collect();
                assert_eq!(walk.len(), 4);
                assert!(walk.iter().all(|row| row["samples"].as_u64().unwrap() >= 33
                    && row["maximumMarkerGapM"].as_f64().unwrap().is_finite()));
            }
        }
        let anatomy = &report["anatomy"];
        assert_eq!(anatomy["pass"], true, "{name}: {anatomy}");
        let checks = anatomy["checks"].as_array().unwrap();
        assert!(checks.len() >= 4 && checks.iter().all(|c| c["pass"] == true), "{name}: {checks:?}");
        let gates = report["gates"]["gates"].as_array().expect("gates");
        // The walker's feet follow held paths, so its holds are checked too.
        let mut want = vec!["valid GLB", "clips exist and loop endpoints match", "planted feet neither slide nor sink",
            "no detached or missing geometry", "required anatomy"];
        if name == "walker" { want.push("holds"); }
        assert_eq!(gates.iter().map(|g| g["gate"].as_str().unwrap()).collect::<Vec<_>>(), want, "{name}");
        assert!(gates.iter().any(|g| g["gate"] == "required anatomy" && g["blocking"] == true), "{name}: {gates:?}");
        for gate in gates {
            assert_eq!(gate["pass"], true, "{name}: {}", serde_json::to_string_pretty(gate).unwrap());
        }
        let flags = report["flags"].as_array().expect("flags");
        for f in flags {
            assert!(f["severity"] == "warning" || f["severity"] == "info", "{name}: {f}");
            assert!(f["look"].as_str().is_some_and(|s| !s.trim().is_empty()), "{name}: {f}");
        }
    }
    let _ = std::fs::remove_dir_all(scratch);
}

#[test]
fn renders_the_body() {
    let src = gb_tools::render::Source::from_recipe(&measured("walker"), None, false).unwrap();
    let a = gb_tools::render::RenderArgs { width: 320, height: 200, ..Default::default() };
    let img = gb_tools::render::render_one(&src, "side", None, 0.0, &a).unwrap();
    // Clay is darker than the background/ground: a side view covers a fair share of the frame.
    let clay = img.px.iter().filter(|p| (p[0] as u32 + p[1] as u32 + p[2] as u32) < 3 * 170).count();
    let frac = clay as f64 / img.px.len() as f64;
    assert!(frac > 0.08 && frac < 0.6, "clay covers {frac} of the frame");
}

/// An explicitly requested range-of-motion sweep checks a closed surface (its
/// volume is exact), every joint that moves skin is swept, rest keeps its
/// volume, and a clean joint (the elbow) is not flagged while
/// a joint that folds its skin is.
#[test]
fn requested_range_of_motion_sweeps_every_joint() {
    let recipe = measured("walker");
    let opts = gb_tools::BuildOptions { anim: false, texture: 256, ao_rays: 4,
        checks: gb_tools::checks::Plan::of(Some(vec!["bend".into()]), false).unwrap(), ..Default::default() };
    let res = gb_tools::build_asset(&recipe, &opts).unwrap();
    let rom = &res.report["rom"];
    assert_eq!(rom["openEdges"], 0, "the clay surface must be closed");
    let joints = rom["joints"].as_array().unwrap();
    let row = |b: &str| joints.iter().find(|j| j["bone"] == b).unwrap_or_else(|| panic!("{b} not swept"));
    for b in ["fore_upper_L", "fore_lower_L", "hind_upper_L", "neck1", "head", "tail_1"] { row(b); }
    let elbow = row("fore_lower_L");
    assert!(elbow["worst"]["loss"].as_f64().unwrap().abs() < gb_tools::gates::ROM_INFO_VOLUME, "{elbow}");
    assert!(elbow["worstFold"]["share"].as_f64().unwrap() < gb_tools::gates::ROM_INFO_FOLD, "{elbow}");
    let flags = gb_tools::gates::rom_flags(rom);
    // Both hips fold their skin past the warning line, and say so. The elbow
    // and a tail joint don't, and are left alone.
    let creased = |bone: &str| flags.iter().find(|f| f["bone"] == bone && f["folded"].is_number());
    for name in ["hind_upper_L", "hind_upper_R"] {
        assert!(row(name)["worstFold"]["share"].as_f64().unwrap() >= gb_tools::gates::ROM_WARN_FOLD, "{}", row(name));
        assert_eq!(creased(name).unwrap()["severity"], "warning");
    }
    for name in ["fore_lower_L", "fore_lower_R", "tail_1"] { assert!(creased(name).is_none(), "{flags:?}"); }
    // Side-bending a hind leg under the body runs it into the other hind leg:
    // a collision with a neighbour, told apart from the joint's own crease.
    let hip = row("hind_upper_R");
    assert!(hip["contacts"].as_array().unwrap().iter().any(|c| c["kind"] == "collision" && c["into"] == "hind_upper_L"), "{hip}");
    assert!(flags.iter().any(|f| f["bone"] == "hind_upper_R" && f["kind"] == "collision"), "{flags:?}");
}

#[test]
fn painted_weights_reach_both_sides_and_give_a_girdle_its_skin() {
    let mut value = bodies::walker("painted");
    value["limbs"][0]["girdle"] = json!([-0.04, 0.16, -0.10]);
    value["skin"] = json!({"paint": [
        {"op": "set", "bone": "fore_girdle", "value": 0.6, "region": {"along": [-0.1, 1.0], "within": 0.45, "edge": 0.4}},
        {"op": "smooth", "region": {"bone": "fore_upper", "along": [-0.4, 1.1], "within": 1.5}, "iterations": 8}]});
    let recipe = gb_core::Recipe::from_value(value.clone()).unwrap();
    let opts = gb_tools::BuildOptions { anim: false, texture: 256, ao_rays: 4, ..Default::default() };
    let res = gb_tools::build_asset(&recipe, &opts).unwrap();
    let a = &res.asset;
    let strokes = res.report["paint"].as_array().expect("report.paint");
    assert!(strokes.iter().all(|s| s["vertices"].as_u64().unwrap() > 50), "{strokes:?}");
    // Each side's girdle now carries skin it had almost none of.
    for side in ["L", "R"] {
        let g = a.bone_index[&format!("fore_girdle_{side}")];
        let owned = (0..a.vertex_count()).filter(|&v| (0..4).any(|k| a.skin_index[4 * v + k] as usize == g && a.skin_weight[4 * v + k] > 0.4)).count();
        assert!(owned > 100, "fore_girdle_{side} owns {owned} vertices");
    }
    for v in 0..a.vertex_count() {
        let s: f32 = (0..4).map(|k| a.skin_weight[4 * v + k]).sum();
        assert!((s - 1.0).abs() < 1e-3, "vertex {v} sums to {s}");
    }
    // A malformed stroke is an error, never ignored.
    value["skin"] = json!({"paint": [{"op": "set", "bone": "fore_upper", "value": 0.5, "region": {"radius": 2}}]});
    let err = gb_tools::build_asset(&gb_core::Recipe::from_value(value).unwrap(), &opts).err().expect("unknown region key");
    assert!(err.to_string().contains("unknown key radius"), "{err}");
}

/// Each defect passes the bend tests and still looks wrong: a leg bolted on
/// outside the ribs, a hindwing that turns back, fins that miss the disc,
/// and a fin or an eye on one side only.
#[test]
fn required_proportions_find_seeded_defects() {
    for (name, missing) in [
        ("walker", &["shoulder / ribs L", "shoulder / ribs R", "outline"][..]),
        ("swimmer", &["fins"][..]),
        ("flyer", &["hind span / span"][..]),
        ("swimmer", &["paired eye", "fins meet the disc"][..]),
    ] {
        let mut recipe = measured(name);
        let r = &mut recipe.0;
        match (name, missing[0]) {
            ("walker", _) => r["limbs"][0]["rootOffset"] = json!([0.08, 0, 0]),
            (_, "fins") => r["limbs"][0]["mirror"] = json!(false),
            ("flyer", _) => r["limbs"][1]["segments"][1][0] = json!(-0.05),
            _ => {
                r["parts"][0]["mirror"] = json!(false);
                let fin = &mut r["limbs"][0];
                fin["shapes"][0]["rings"].as_array_mut().unwrap().remove(0);
                fin.as_object_mut().unwrap().remove("rootReach");
                fin["mount"]["depth"] = json!(1.3);
            }
        }
        let asset = gb_rig::assemble(&recipe, &Default::default()).unwrap();
        let report = gb_tools::anatomy::validate(&recipe, &asset).unwrap();
        assert_eq!(report["pass"], false, "{name}");
        for &key in missing {
            assert!(report["checks"].as_array().unwrap().iter().any(|c| c["name"] == key && c["pass"] == false), "{name} missed {key}: {}", report["checks"]);
        }
    }
}
