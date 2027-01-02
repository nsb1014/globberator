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
    // Keep intent identical for old/new angle edits, so the cache test
    // still changes motion only. The largest exercised nod is 50 degrees.
    r["rig"]["constraints"]["chest"] = json!({"type":"hinge","axis":[1,0,0],"min":0,"max":50});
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
    let e=dispatch(&bare).unwrap_err();let diag=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((diag.code,diag.path.as_str()),("try.compareSource","--compare"));assert!(diag.received.is_some());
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
    assert_eq!(first["try"].as_u64(), Some(1));
    assert!(first.get("checked").is_none());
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
    assert_eq!(seen[1]["diagnostic"]["code"],"recipe.invalidJson");assert!(seen[1]["diagnostic"]["received"]["column"].as_u64().unwrap()>0);
    assert_eq!((seen[2]["voxel"].as_f64(), seen[2]["reusedCreature"].as_bool(), seen[2]["try"].as_u64()), (Some(0.016), Some(true), Some(2)));
    assert_eq!((seen[3]["voxel"].as_f64(), seen[3]["replaces"].as_str(), seen[3]["try"].as_u64()), (Some(0.008), Some("coarse sheet"), Some(2)));
    assert_eq!((seen[4]["voxel"].as_f64(), seen[4]["reusedCreature"].as_bool(), seen[4]["try"].as_u64()), (Some(0.008), Some(true), Some(3)));
    std::fs::remove_dir_all(d).unwrap();
}

/// An option that isn't there does nothing, and the drawing would look like the answer to it.
#[test]
fn an_option_that_is_not_there_is_named() {
    let ask = |args: &[&str]| dispatch(&args.iter().map(|s|s.to_string()).collect::<Vec<_>>()).unwrap_err();
    for (args, option, real) in [(&["try", "none.json", "--skeleton"][..], "--skeleton", "--paths"), (&["render", "none.json", "--width", "64"], "--width", "--size"), (&["build", "none.json", "--texture", "64", "--voxle", "0.03"], "--voxle", "--voxel"),
        // One that another of the same family takes, and a command that takes none.
        (&["motion", "deform", "none.glb", "--gap", "0.1"], "--gap", "motion deform has no option --gap. It takes --against"), (&["surface", "none.json", "0", "1", "0", "--skeleton"], "--skeleton", "surface has no option --skeleton. It takes none"),
        (&["motion", "list", "none.json", "--clips", "walk"], "--clips", "motion list has no"), (&["rig", "fit", "none.json", "--bone", "a"], "--bone", "--spec")] {
        let e=ask(args);let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"argument.unknown");assert_eq!(d.path,option);assert_eq!(d.received.as_ref(),Some(&json!(option.trim_start_matches("--"))));assert!(d.allowed["enum"].is_array(),"{real}");
    }
    // The help gives these to the command, one of them through the options of a build.
    for args in [&["try", "none.json", "--fine"][..], &["build", "none.json", "--lods", "500"], &["keep", "none.json", "--voxel", "0.03"], &["surface", "none.json", "0", "-1", "0"],
        &["motion", "clear", "none.json", "--clip", "walk", "--gap", "0.1"], &["motion", "deform", "none.glb", "--diagnose", "none", "--lod", "1"], &["reference", "promote", "none", "--project", "none"],
        &["preset", "apply", "none.json", "none.json", "--project", "none"], &["reference", "render", "--glb", "none.glb", "--lod", "1"], &["reference", "compare", "none.json", "--voxel", "0.03"], &["video", "none.json", "--out", "none.mp4", "--voxel", "0.03"]] { let e=ask(args);assert_ne!(e.downcast_ref::<gb_core::diagnostic::Diagnostic>().map(|d|d.code),Some("argument.unknown"),"{args:?}"); }
}

/// Verify the pixels actually drawn for each tile against independent rendering
/// using the union of the displayed poses (rather than rest), including a final
/// one-shot, fraction vs clock matching and the missing earlier clip.
#[test]
fn a_traveling_clip_fits_each_drawn_pose_in_one_camera() {
    use gb_core::math::*;
    use gb_tools::render::{render_at, RenderArgs, Source};
    let shift = |length: f64, y: f64, z: f64| {
        let mut r = recipe(0.0);
        // Large lift/travel is an intentional camera-framing stress test,
        // not permission for arbitrary bone translation.
        r["rig"]["constraints"]["pelvis"] = json!({"translation":[[0,0],[0,2.8],[0,2.4]]});
        r["motion"]["clips"]["nod"] = json!({"length": length, "loop": false, "ground": false,
            "tracks": {"bone:pelvis.translation": [[0, 0, 0, 0], [length, 0, y, z]]}});
        r
    };
    let old = shift(1.0, 2.8, 0.0);
    let new = shift(2.0, 0.0, 2.4);
    let mut absent = recipe(0.0);
    absent["motion"]["clips"] = json!({});
    let mut a = args(Some("nod"));
    a.frames = 3;

    // Reconstruct the expected camera from the known times. For each
    // actual rendered tile, compare pixels outside the contact-sheet caption.
    // The stationary sample's mesh, unlike a clipped pose, fits entirely inside.
    let check = |before: Option<&Value>, old_times: Vec<f64>, before_clip: Option<&str>,
                 newer: &Value, new_times: Vec<f64>, clock: bool, a: &TryArgs| {
        let mut a = a.clone();
        a.clock = clock;
        let source = |r: &Value, c: Option<&str>| {
            let r = gb_core::Recipe::from_value(r.clone()).unwrap();
            let asset = gb_rig::assemble(&r, &gb_rig::AssembleOptions { voxel: a.voxel, ..Default::default() }).unwrap();
            let clips = c.map(|n| gb_motion::build_clips(&asset, &r, Some(&[n.to_string()])).unwrap()).unwrap_or_default();
            Source::Asset { asset, clips, scenes:Default::default(),mpu:1. }
        };
        let after = source(newer, Some("nod"));
        let earlier = before.map(|r| source(r, before_clip));
        let mut poses: Vec<(&Source, Option<&str>, f64)> = Vec::new();
        if let Some(b) = &earlier { poses.extend(old_times.into_iter().map(|t| (b, before_clip, t))); }
        poses.extend(new_times.into_iter().map(|t| (&after, Some("nod"), t)));
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for (src, c, t) in &poses {
            let (l, h) = src.scene(*c, *t, None).unwrap().bounds();
            for k in 0..3 { lo[k] = lo[k].min(l[k]); hi[k] = hi[k].max(h[k]); }
        }
        let aspect = a.width as f64 / a.height as f64;
        let mut cam = gb_render::camera_for("side", lo, hi, None, None, aspect);
        let dir = norm(sub(cam.eye, cam.target));
        let fill = (1.0 - 48.0 / a.height as f64).clamp(0.05, 0.92);
        let dist = gb_render::fit_box(lo, hi, cam.target, dir, cam.fov_deg, aspect, fill);
        cam.eye = add(cam.target, scale(dir, dist));
        cam.near = dist / 100.0;
        cam.far = dist * 10.0;
        let drawn = Bench::default().draw(before, newer, &a, false).unwrap();
        let ra = RenderArgs { width: a.width, height: a.height, ..Default::default() };
        assert_eq!(drawn.sheet.w, a.width * a.frames);
        for (i, (src, c, t)) in poses.iter().enumerate() {
            let expected = render_at(src, &cam, *c, *t, &ra).unwrap();
            let (ox, oy) = (a.width * (i % a.frames), 28 + a.height * (i / a.frames));
            for y in 22..a.height {
                for x in 0..a.width {
                    assert_eq!(drawn.sheet.get(ox + x, oy + y), expected.get(x, y), "tile {i}, time {t}");
                }
            }
        }
    };
    check(None, vec![], None, &old, vec![0.0, 0.5, 1.0], false, &a);
    check(Some(&old), vec![0.0, 0.5, 1.0], Some("nod"), &new, vec![0.0, 1.0, 2.0], false, &a);
    check(Some(&old), vec![0.0, 1.0, 1.0], Some("nod"), &new, vec![0.0, 1.0, 2.0], true, &a);
    check(Some(&absent), vec![0.0; 3], None, &new, vec![0.0, 1.0, 2.0], false, &a);
    a.frames = 1;
    check(None, vec![], None, &new, vec![2.0], false, &a);
}

/// A dark clay body is not the pale ground or its shadow. Both the side and low
/// side must actually draw the body in the final, lifted pose, away from the
/// tile edges (captions occupy the first 22 rows).
#[test]
fn lifted_body_pixels_are_visible_in_side_and_low_side() {
    let mut r = recipe(0.0);
    r["rig"]["constraints"]["pelvis"] = json!({"translation":[[0,0],[0,2.8],[0,0]]});
    r["motion"]["clips"]["nod"] = json!({"length": 1.0, "loop": false, "ground": false,
        "tracks": {"bone:pelvis.translation": [[0, 0, 0, 0], [1, 0, 2.8, 0]]}});
    let a = TryArgs { views: vec!["side".into(), "low_side".into()], frames: 2, ..args(Some("nod")) };
    let sheet = Bench::default().draw(None, &r, &a, false).unwrap().sheet;
    assert_eq!((sheet.w, sheet.h), (a.width * 2, 28 + a.height * 2));
    for row in 0..2 {
        for col in 0..2 {
            let mut body = 0;
            for y in 22..a.height {
                for x in 0..a.width {
                    let p = sheet.get(col * a.width + x, 28 + row * a.height + y);
                    if *p.iter().max().unwrap() < 145 {
                        body += 1;
                        assert!(x >= 2 && x < a.width - 2 && y >= 24 && y < a.height - 2, "body at the edge of row {row}, frame {col}: {x},{y}");
                    }
                }
            }
            assert!(body > 40, "row {row}, frame {col}: only {body} dark body pixels");
        }
    }
}

#[test]
fn try_rejects_unknown_view_names_instead_of_drawing_another_view() {
    let r = recipe(0.0);
    for bad in ["back", "part:", "joint:"] {
        let a = TryArgs { views: vec![bad.into()], ..args(None) };
        let e = Bench::default().draw(None,&r,&a,false).err().unwrap();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("render.view","--views"));assert_eq!(d.received.as_ref(),Some(&json!(bad)));assert!(d.allowed["anyOf"][0]["enum"].as_array().unwrap().contains(&json!("rear")));
    }
    let a = TryArgs { views: vec!["joint:chest".into(), "low_side".into()], ..args(None) };
    Bench::default().draw(None, &r, &a, false).unwrap();
}

#[test]
fn ordinary_try_material_color_is_opt_out_and_never_mutates_cached_clay() {
    let base = recipe(10.0);
    let mut painted = base.clone();
    painted["material"] = json!({"accent":{"color":[1,0,0]}});
    let mut a = args(Some("nod"));
    a.frames = 2;
    let mut bench = Bench::default();
    let bare = bench.draw(None, &base, &a, false).unwrap();
    assert!(bare.report.get("previewColor").is_none() && bare.report.get("checked").is_none());
    a.clay = true;
    let bare_clay = bench.draw(None, &base, &a, false).unwrap();
    assert_eq!(bare.sheet.px, bare_clay.sheet.px);
    a.clay = false;
    let colored = bench.draw(None, &painted, &a, false).unwrap();
    assert!(colored.report["previewColor"].as_str().unwrap().contains("fine tiled"));
    assert!(colored.report.get("checked").is_none());
    let red = |p: &[u8;3]| p[0] > p[1].saturating_add(45) && p[0] > p[2].saturating_add(45);
    assert!(colored.sheet.px.iter().filter(|p|red(p)).count() > 100);
    a.clay = true;
    let clay = bench.draw(None, &painted, &a, false).unwrap();
    assert_eq!(clay.report["reusedCreature"], true);
    assert!(clay.report.get("previewColor").is_none());
    assert_eq!(clay.sheet.px, bare.sheet.px, "preview color leaked into cached asset");
    a.clay = false;
    let again = bench.draw(None, &painted, &a, false).unwrap();
    assert_eq!(again.sheet.px, colored.sheet.px);
}
