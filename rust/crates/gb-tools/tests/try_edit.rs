//! `try` draws an edit beside what it replaced, and never shows a stale creature.
use gb_tools::cmd::dispatch;
use gb_tools::try_edit::{folder, watch, Bench, TryArgs};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("globberator-try-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn recipe(bend: f64) -> Value {
    let mut r = gb_tools::ops::new_recipe("tried", "blank").unwrap();
    r["motion"]["clips"] = json!({"nod": {"length": 1.0, "loop": true, "tracks": {"bone:chest.rotation": [[0, 0, 0, 0], [0.5, bend, 0, 0], [1, 0, 0, 0]]}}});
    r
}
fn bump() -> Value {
    json!({"uid": "bump", "part": "prims", "mount": {"bind": ["r1", "r1", 0], "theta": 0, "depth": 1}, "mirror": false,
        "params": {"shapes": [{"type": "ellipsoid", "center": [0, 0.05, 0], "radii": [0.1, 0.1, 0.1]}]}})
}
fn args(clip: Option<&str>) -> TryArgs { TryArgs { views: vec!["side".into()], clip: clip.map(String::from), width: 240, height: 160, voxel: Some(0.02), ..Default::default() } }
fn run(argv: &[&str]) -> Value { dispatch(&argv.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap() }
fn write(p: &Path, v: &Value) { std::fs::write(p, v.to_string()).unwrap(); }

#[test]
fn a_motion_edit_reuses_the_creature_and_draws_the_same_image_as_a_fresh_build() {
    let (old, new, a) = (recipe(10.0), recipe(35.0), args(Some("nod")));
    let mut warm = Bench::default();
    warm.draw(None, &old, &a, false).unwrap();
    let edit = warm.draw(Some(&old), &new, &a, false).unwrap();
    let fresh = Bench::default().draw(Some(&old), &new, &a, false).unwrap();
    assert_eq!((edit.report["reusedCreature"].as_bool(), fresh.report["reusedCreature"].as_bool()), (Some(true), Some(false)));
    assert!(edit.sheet.px == fresh.sheet.px, "a reused creature drew differently");
    assert!(edit.report["changedPixels"]["side"].as_f64().unwrap() > 0.0, "{}", edit.report);
}

#[test]
fn an_edit_is_drawn_alone_unless_a_comparison_is_asked_for() {
    let d = dir("alone");
    let (r, ops) = (d.join("r.json"), d.join("ops.json"));
    write(&r, &recipe(10.0));
    write(&ops, &json!([{"op": "set", "path": "/parts", "value": [bump()]}]));
    let (r, ops) = (r.to_str().unwrap(), ops.to_str().unwrap());
    let small = ["--views", "side", "--voxel", "0.02", "--size", "240x160"];
    let height = |v: &Value| gb_render::Image::load_png(&std::fs::read(v["sheet"].as_str().unwrap()).unwrap()).unwrap().1;
    let alone = run(&[&["try", r, ops][..], &small].concat());
    let pair = run(&[&["try", r, ops, "--compare"][..], &small].concat());
    assert!(alone["changedPixels"].is_null() && pair["changedPixels"]["side"].as_f64().unwrap() > 0.0, "{alone} {pair}");
    assert!(height(&pair) > height(&alone) + 150);
    let bare: Vec<String> = ["try", r, "--compare"].map(String::from).to_vec();
    assert!(dispatch(&bare).unwrap_err().to_string().contains("--against"));
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn a_one_shot_action_is_drawn_through_its_last_pose() {
    // Only the key at the very end differs, so only the last frame can show it.
    let reach = |end: f64, length: f64, looped: bool| {
        let mut r = recipe(0.0);
        r["motion"]["clips"]["nod"] = json!({"length": length, "loop": looped, "tracks": {"bone:chest.rotation":
            [[0, 0, 0, 0], [0.8 * length, 0, 0, 0], [length, end, 0, 0]]}});
        r
    };
    let a = args(Some("nod"));
    let changed = |old: &Value, new: &Value| {
        let d = Bench::default().draw(Some(old), new, &a, false).unwrap().report;
        (d["changedPixels"]["side"].as_f64().unwrap(), d["notes"].to_string())
    };
    assert!(changed(&reach(0.0, 1.0, false), &reach(35.0, 1.0, false)).0 > 0.0);
    let (_, notes) = changed(&reach(35.0, 1.0, false), &reach(35.0, 1.5, false));
    assert!(notes.contains("lasts 1.00s before and 1.50s after"), "{notes}");
    // A loop's last pose repeats its first, so it is not drawn twice.
    let sheet = |r: &Value| Bench::default().draw(None, r, &a, false).unwrap().sheet.px;
    assert!(sheet(&recipe(10.0)) != sheet(&{ let mut r = recipe(10.0); r["motion"]["clips"]["nod"]["loop"] = json!(false); r }));
}

#[test]
fn any_change_outside_motion_rebuilds() {
    let a = args(None);
    let base = recipe(10.0);
    let edits: Vec<(&str, Box<dyn Fn(&mut Value)>)> = vec![
        ("parts", Box::new(|r| r["parts"] = json!([bump()]))),
        ("spine", Box::new(|r| *r = gb_tools::ops::apply_ops(r, &[json!({"op": "scale", "path": "/spine/1/h", "factor": 1.3})]).unwrap().0)),
        ("clay", Box::new(|r| r["clay"]["smoothing"] = json!(6))),
        ("skin", Box::new(|r| r["skin"] = json!({"transfer": "connected"}))),
        ("name", Box::new(|r| r["name"] = json!("other"))),
    ];
    for (what, edit) in edits {
        let mut bench = Bench::default();
        bench.draw(None, &base, &a, false).unwrap();
        let mut next = base.clone();
        edit(&mut next);
        assert_ne!(next, base, "{what}");
        let warm = bench.draw(Some(&base), &next, &a, false).unwrap();
        assert_eq!(warm.report["reusedCreature"], false, "{what} edit reused a creature");
        assert!(warm.sheet.px == Bench::default().draw(Some(&base), &next, &a, false).unwrap().sheet.px, "{what}");
    }
}

#[test]
fn tries_are_numbered_reopened_and_leave_the_recipe_alone() {
    let d = dir("cli");
    let (r, ops) = (d.join("r.json"), d.join("ops.json"));
    write(&r, &recipe(10.0));
    write(&ops, &json!([{"op": "set", "path": "/parts", "value": [bump()]}]));
    let before = std::fs::read(&r).unwrap();
    let (r, ops) = (r.to_str().unwrap(), ops.to_str().unwrap());
    let first = run(&["try", r, ops, "--compare", "--views", "side,part:bump", "--voxel", "0.02", "--size", "240x160"]);
    assert_eq!((first["try"].as_u64(), first["checked"].as_bool()), (Some(1), Some(false)));
    assert!(first["changedPixels"]["side"].as_f64().unwrap() > 0.0);
    let saved = first["recipe"].as_str().unwrap();
    assert_eq!(folder(Path::new(saved)), d.join("tries"));
    // Branch from a saved try: the next number, in the same folder.
    let second = run(&["try", saved, "--against", r, "--views", "side", "--voxel", "0.02", "--size", "240x160"]);
    assert_eq!(second["try"], 2);
    assert_eq!(second["changedPixels"]["side"], first["changedPixels"]["side"]);
    assert!(Path::new(second["sheet"].as_str().unwrap()).starts_with(d.join("tries")));
    assert_eq!(std::fs::read(r).unwrap(), before);
    // A clip the edit adds has nothing to stand beside it.
    let still = d.join("still.json");
    let mut plain = recipe(0.0);
    plain["motion"]["clips"] = json!({});
    write(&still, &plain);
    let added = run(&["try", r, "--against", still.to_str().unwrap(), "--clip", "nod", "--views", "side", "--voxel", "0.02", "--size", "240x160"]);
    assert!(added["notes"][0].as_str().unwrap().contains("drawn at rest"), "{added}");
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn watch_survives_a_broken_save_then_redraws_coarse_and_normal() {
    let d = dir("watch");
    let path = d.join("r.json");
    write(&path, &recipe(10.0));
    let mut a = args(Some("nod"));
    a.voxel = None;
    let mut seen: Vec<Value> = vec![];
    let end = watch(&path, &d.join("tries"), &a, false, true, &mut |v| {
        seen.push(v.clone());
        match seen.len() {
            1 => std::fs::write(&path, "{ half a sav").unwrap(),
            2 => write(&path, &recipe(35.0)),
            3 => {}                              // wait for normal clay
            4 => write(&path, &recipe(50.0)),    // normal clay is ready to reuse
            _ => anyhow::bail!("done"),
        }
        Ok(())
    });
    assert_eq!(end.unwrap_err().to_string(), "done");
    assert!(seen[1]["error"].as_str().unwrap().contains("not valid JSON"), "{}", seen[1]);
    assert_eq!((seen[2]["voxel"].as_f64(), seen[2]["reusedCreature"].as_bool(), seen[2]["try"].as_u64()), (Some(0.016), Some(true), Some(2)));
    assert_eq!((seen[3]["voxel"].as_f64(), seen[3]["replaces"].as_str(), seen[3]["try"].as_u64()), (Some(0.008), Some("coarse sheet"), Some(2)));
    assert_eq!((seen[4]["voxel"].as_f64(), seen[4]["reusedCreature"].as_bool(), seen[4]["try"].as_u64()), (Some(0.008), Some(true), Some(3)));
    std::fs::remove_dir_all(d).unwrap();
}

/// An option that isn't there does nothing, and the drawing would look like the answer to it.
#[test]
fn an_option_that_is_not_there_is_named() {
    let ask = |args: &[&str]| dispatch(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap_err().to_string();
    for (args, option, real) in [(&["try", "none.json", "--skeleton"][..], "--skeleton", "--paths"), (&["render", "none.json", "--width", "64"], "--width", "--size"), (&["check", "none.json", "--texture", "64", "--voxle", "0.03"], "--voxle", "--voxel"),
        // One that another of the same family takes, and a command that takes none.
        (&["motion", "deform", "none.glb", "--gap", "0.1"], "--gap", "motion deform has no option --gap. It takes --against"), (&["surface", "none.json", "0", "1", "0", "--skeleton"], "--skeleton", "surface has no option --skeleton. It takes none"),
        (&["motion", "list", "none.json", "--clips", "walk"], "--clips", "motion list has no"), (&["rig", "fit", "none.json", "--bone", "a"], "--bone", "--spec")] {
        let e = ask(args);
        assert!(e.contains(&format!("no option {option}")) && e.contains(real), "{e}");
    }
    // The help gives these to the command, one of them through the options of a build.
    for args in [&["try", "none.json", "--fine"][..], &["check", "none.json", "--lods", "500"], &["keep", "none.json", "--voxel", "0.03"], &["surface", "none.json", "0", "-1", "0"],
        &["motion", "clear", "none.json", "--clip", "walk", "--gap", "0.1"], &["motion", "deform", "none.glb", "--diagnose", "none", "--lod", "1"], &["reference", "promote", "none", "--project", "none"],
        &["preset", "apply", "none.json", "none.json", "--project", "none"], &["reference", "render", "--glb", "none.glb", "--lod", "1"], &["reference", "compare", "none.json", "--voxel", "0.03"], &["video", "none.json", "--out", "none.mp4", "--voxel", "0.03"]] { assert!(!ask(args).contains("no option"), "{args:?}"); }
}
