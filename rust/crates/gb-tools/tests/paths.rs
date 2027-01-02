//! `try --paths`: where the points go, and that the picture shows it.
use gb_tools::{cmd::dispatch, try_edit::{Bench, TryArgs}};
use serde_json::{json, Value};

/// A pole standing on the chest that the clip turns by `bend` degrees about x and back.
fn recipe(bend: f64) -> Value {
    let mut r = gb_tools::ops::new_recipe("traced", "blank").unwrap();
    r["parts"] = json!([{"uid": "pole", "part": "prims", "mirror": true, "surface": "independent", "mount": {"bind": ["r0", "r1", 0.5], "theta": 45, "depth": 1},
        "params": {"joint": true, "shapes": [{"type": "cone", "a": [0, 0, 0], "b": [0, 0.3, 0], "r": [0.03, 0.03]}]}}]);
    // Fixed intent across comparison variants; the right pole stays rigid.
    r["rig"]["constraints"]["pole_L"] = json!({"type":"hinge","axis":[1,0,0],"min":0,"max":80});
    r["motion"]["clips"] = json!({"nod": {"length": 1.0, "loop": true, "tracks": {"bone:pole_L.rotation": [[0, 0, 0, 0], [0.5, bend, 0, 0], [1, 0, 0, 0]]}}});
    r
}
fn args(paths: &[&str]) -> TryArgs {
    TryArgs { views: vec!["side".into()], clip: Some("nod".into()), frames: 3, paths: paths.iter().map(|s| s.to_string()).collect(), width: 480, height: 320, voxel: Some(0.02), ..Default::default() }
}
fn count(i: &gb_render::Image, c: [u8; 3]) -> usize { i.px.iter().filter(|p| **p == c).count() }
const FIRST: [u8; 3] = [213, 60, 20];
const WHITE: [u8; 3] = [255, 255, 255];

#[test]
fn a_path_is_the_arc_its_point_moves_through() {
    let d = Bench::default().draw(None, &recipe(60.0), &args(&["pole"]), false).unwrap();
    let p = &d.report["paths"];
    assert_eq!(p.as_object().unwrap().len(), 2, "{p}");
    // The far end is the pole's length and its round end from the joint: out 60 degrees and back.
    let there = p["pole_L"]["length"].as_f64().unwrap();
    let arc = 2.0 * 60f64.to_radians() * 0.33;
    assert!((there / arc - 1.0).abs() < 0.12, "{there} {arc}");
    assert!(p["pole_L"]["fastest"]["speed"].as_f64().unwrap() >= there);
    assert_eq!(p["pole_R"]["length"], 0.0);
    // One picture for the clip, not one per frame.
    assert!(d.sheet.w < 2 * 480, "{}", d.sheet.w);
    assert!(count(&d.sheet, FIRST) > 150);
    let bare = Bench::default().draw(None, &recipe(60.0), &TryArgs { paths: vec![], ..args(&[]) }, false).unwrap();
    assert!(bare.report["paths"].is_null() && count(&bare.sheet, FIRST) == 0 && bare.sheet.w >= 3 * 480);
}

#[test]
fn an_edit_shows_the_earlier_path_too() {
    let (old, new, a) = (recipe(30.0), recipe(60.0), args(&["pole_L"]));
    let alone = Bench::default().draw(None, &new, &a, false).unwrap();
    let pair = Bench::default().draw(Some(&old), &new, &a, false).unwrap();
    assert!(pair.sheet.h > alone.sheet.h + 300);
    // The same path under itself is hidden; a different one shows.
    let same = Bench::default().draw(Some(&new), &new, &a, false).unwrap();
    assert!(count(&pair.sheet, WHITE) > count(&same.sheet, WHITE) + 20, "{} {}", count(&pair.sheet, WHITE), count(&same.sheet, WHITE));
    assert_eq!(same.report["changedPixels"]["side"], 0.0);
    // A clip the edit adds has no earlier path, and is still drawn.
    let mut none = old.clone();
    none["motion"]["clips"] = json!({});
    assert!(Bench::default().draw(Some(&none), &new, &a, false).unwrap().report["paths"]["pole_L"].is_object());
}

#[test]
fn adding_a_scene_during_path_comparison_draws_new_only_and_next_save_compares() {
    let before=recipe(30.0);
    let mut after=before.clone();
    after["motion"]["clips"]["nod"]["scene"]=json!({"objects":{"post":{"shape":{"type":"box","size":[0.1,0.3,0.1]},"keys":[{"time":0,"position":[0,0.3,0]}]}}});
    let a=args(&["pole_L"]);
    let mut bench=Bench::default();
    bench.draw(None,&before,&a,false).unwrap();
    let added=bench.draw(Some(&before),&after,&a,false).unwrap();
    let alone=bench.draw(None,&after,&a,false).unwrap();
    assert_eq!(added.sheet.png(),alone.sheet.png());
    assert!(added.report["notes"][0].as_str().unwrap().contains("only one version has a scene"));
    assert!(added.report["pathsBefore"].is_null()&&added.report["changedPixels"].is_null());
    assert_eq!(added.report["pathFrame"],"world, grounded recipe units");
    // watch advances its previous recipe only after a successful draw.
    let mut next=after.clone();
    next["motion"]["clips"]["nod"]["tracks"]["bone:pole_L.rotation"][1][1]=json!(60);
    let compared=bench.draw(Some(&after),&next,&a,false).unwrap();
    assert!(compared.report["pathsBefore"]["pole_L"].is_object());
    assert!(compared.report["changedPixels"]["side"].as_f64().unwrap()>0.0);
    // Removing the scene likewise draws the new version alone.
    let removed=bench.draw(Some(&after),&before,&a,false).unwrap();
    assert!(removed.report["notes"][0].as_str().unwrap().contains("only one version has a scene"));
    assert!(removed.report["pathsBefore"].is_null());
}

#[test]
fn wrong_names_are_told() {
    let say = |names:&[&str]| Bench::default().draw(None,&recipe(30.0),&args(names),false).err().unwrap();
    let e=say(&["tusk"]);
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("paths.name","--paths"));
    assert_eq!(d.received,Some(json!("tusk")));
    assert!(d.allowed["bones"].as_array().unwrap().contains(&json!("pole_L")));
    let e=say(&["pole","pole:side","pole:top","pole:front"]);
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("paths.count","--paths"));
    assert_eq!(d.received.as_ref().unwrap()["count"],8);
    assert_eq!(d.allowed["count"]["maximum"],6);
    // A name that only begins like an earlier one is still a mistake; a repeated one is not.
    let e=say(&["pole","pole_typo"]);
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!(d.code,"paths.name");
    assert_eq!(d.received,Some(json!("pole_typo")));
    let twice=Bench::default().draw(None,&recipe(30.0),&args(&["pole","pole_L"]),false).unwrap();
    assert_eq!(twice.report["paths"].as_object().unwrap().len(),2);
    let e=say(&["pole:left"]);
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("paths.marker","--paths"));
    assert_eq!(d.received,Some(json!("left")));
    assert_eq!(d.allowed["enum"],json!(["side","top","front"]));
    let e=dispatch(&["try","x.json","--paths","pole"].map(String::from)).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("try.pathSelection","--paths"));
    assert_eq!(d.received.as_ref().unwrap()["paths"],json!(["pole"]));
    assert_eq!(d.allowed["required"],json!(["--clip"]));
    assert_eq!(d.allowed["paths"]["minItems"],1);
    let e=dispatch(&["try","x.json","--paths",",","--clip","nod"].map(String::from)).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("try.pathSelection","--paths"));
    assert_eq!(d.received.as_ref().unwrap()["paths"],json!([]));
    assert_eq!(d.received.as_ref().unwrap()["clip"],"nod");
    assert_eq!(d.allowed["paths"]["minItems"],1);
}

#[test]
fn an_edit_of_timing_alone_shows_by_the_clock() {
    // The same turn, once in one second and once in two. Loops this short
    // hold their breath, and an action does not, so only a loop is the same by fraction.
    let turn = |length: f64, looped: bool| {
        let mut r = recipe(0.0);
        r["motion"]["clips"]["nod"] = json!({"length": length, "loop": looped, "tracks": {"bone:pole_L.rotation": [[0, 0, 0, 0], [0.2 * length, 60, 0, 0], [length, if looped { 0 } else { 80 }, 0, 0]]}});
        r
    };
    let draw = |looped: bool, clock: bool, paths: &[&str]| Bench::default().draw(Some(&turn(1.0, looped)), &turn(2.0, looped), &TryArgs { clock, ..args(paths) }, false).unwrap();
    for paths in [&["pole_L"][..], &[]] {
        // White paths are not a change to the creature.
        let (phase, clock) = (draw(true, false, paths).report, draw(true, true, paths).report);
        assert_eq!(phase["changedPixels"]["side"], 0.0, "{phase}");
        assert!(phase["notes"][0].as_str().unwrap().contains("--clock"));
        assert!(clock["changedPixels"]["side"].as_f64().unwrap() > 0.0 && clock["notes"].is_null(), "{clock}");
        assert_eq!(clock["clipSeconds"], json!({"before": 1.0, "after": 2.0}));
    }
    // The quicker action waits in its last pose: its last two frames, at one and two seconds, are the same.
    let sheet = draw(false, true, &[]).sheet;
    let frame = |k: usize| -> Vec<[u8; 3]> { (100..320).flat_map(|y| (k * 480 + 5..k * 480 + 475).map(move |x| (x, y))).map(|(x, y)| sheet.get(x, y)).collect() };
    assert!(frame(1) == frame(2) && frame(0) != frame(1));
    let r = draw(true, true, &["pole_L"]).report;
    let speed = |k: &str| r[k]["pole_L"]["fastest"]["speed"].as_f64().unwrap();
    assert!((speed("pathsBefore") / speed("paths") - 2.0).abs() < 0.1, "{r}");
    let length = |k: &str| r[k]["pole_L"]["length"].as_f64().unwrap();
    assert!((length("pathsBefore") / length("paths") - 1.0).abs() < 0.01, "{r}");
}

#[test]
fn a_marker_shows_a_turn_that_the_far_end_does_not() {
    // The pole turns about its own length while the chest swings under it.
    let mut r = recipe(0.0);
    r["parts"][0]["mount"]["theta"] = json!(90);
    // This distinct marker control twists the pole about Y, instead of the
    // path-arc fixture's X hinge, while its trunk turns about X.
    r["rig"]["constraints"]["pole_L"] = json!({"type":"hinge","axis":[0,1,0],"min":0,"max":60});
    r["rig"]["constraints"]["pelvis"] = json!({"type":"hinge","axis":[1,0,0],"min":0,"max":25});
    r["motion"]["clips"]["nod"]["tracks"] = json!({"bone:pole_L.rotation": [[0, 0, 0, 0], [0.5, 0, 60, 0], [1, 0, 0, 0]], "bone:pelvis.rotation": [[0, 0, 0, 0], [0.5, 25, 0, 0], [1, 0, 0, 0]]});
    let go = |names: &[&str], hold: Option<&str>| Bench::default().draw(None, &r, &TryArgs { hold_still: hold.map(String::from), ..args(names) }, false).unwrap().report["paths"].clone();
    let length = |p: &Value, n: &str| p[n]["length"].as_f64().unwrap();
    let free = go(&["pole_L"], None);
    assert!(length(&free, "pole_L") > 0.05, "{free}");
    let parent = |r: &Value| gb_rig::assemble(&gb_core::Recipe::from_value(r.clone()).unwrap(), &gb_rig::AssembleOptions { voxel: Some(0.02), ..Default::default() }).map(|a| a.bones[a.bones[a.bone_index["pole_L"]].parent.unwrap()].name.clone()).unwrap();
    let held = go(&["pole_L", "pole_L:side", "pole_L:front"], Some(&parent(&r)));
    let still = length(&held, "pole_L");
    for m in ["pole_L:side", "pole_L:front"] { assert!(length(&held, m) > 5.0 * still && length(&held, m) > 0.05, "{held}"); }
    let e=Bench::default().draw(None,&r,&TryArgs{hold_still:Some("neck9".into()),..args(&["pole"])},false).err().unwrap();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("paths.holdBone","--hold-still"));
    assert_eq!(d.received,Some(json!("neck9")));
    assert!(!d.allowed["enum"].as_array().unwrap().contains(&json!("neck9")));
}

#[test]
fn a_short_clip_is_timed_to_its_end() {
    let mut r = recipe(0.0);
    r["motion"]["clips"]["nod"] = json!({"length": 0.05, "loop": false, "tracks": {"bone:pole_L.rotation": [[0, 0, 0, 0], [0.05, 60, 0, 0]]}});
    let d = Bench::default().draw(None, &r, &args(&["pole_L"]), false).unwrap();
    let p = &d.report["paths"]["pole_L"];
    assert!((p["length"].as_f64().unwrap() / (60f64.to_radians() * 0.33) - 1.0).abs() < 0.12, "{p}");
    assert_eq!(d.report["clipSeconds"]["after"], 0.05);
    // One dot at 1/30 s between the three drawn poses, and none at an even split of the clip.
    assert!(p["fastest"]["at"].as_f64().unwrap() < 0.05);
}
