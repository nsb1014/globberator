//! `try --paths`: where the points go, and that the picture shows it.
use gb_tools::{cmd::dispatch, try_edit::{Bench, TryArgs}};
use serde_json::{json, Value};

/// A pole standing on the chest that the clip turns by `bend` degrees about x and back.
fn recipe(bend: f64) -> Value {
    let mut r = gb_tools::ops::new_recipe("traced", "blank").unwrap();
    r["parts"] = json!([{"uid": "pole", "part": "prims", "mirror": true, "surface": "independent", "mount": {"bind": ["r0", "r1", 0.5], "theta": 45, "depth": 1},
        "params": {"joint": true, "shapes": [{"type": "cone", "a": [0, 0, 0], "b": [0, 0.3, 0], "r": [0.03, 0.03]}]}}]);
    r["motion"]["clips"] = json!({"nod": {"length": 1.0, "loop": true, "tracks": {"bone:pole_L.rotation": [[0, 0, 0, 0], [0.5, bend, 0, 0], [1, 0, 0, 0]]}}});
    r
}
fn args(paths: &[&str]) -> TryArgs {
    TryArgs { views: vec!["side".into()], clip: Some("nod".into()), frames: 3, paths: paths.iter().map(|s| s.to_string()).collect(), width: 480, height: 320, voxel: Some(0.02) }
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
fn wrong_names_are_told() {
    let say = |names: &[&str]| format!("{:#}", Bench::default().draw(None, &recipe(30.0), &args(names), false).err().unwrap());
    let e = say(&["tusk"]);
    assert!(e.contains("tusk") && e.contains("pole_L"), "{e}");
    assert!(say(&["pole", "root", "pelvis", "r0", "chest", "r1", "r2"]).contains("--paths"));
    let e = dispatch(&["try", "x.json", "--paths", "pole"].map(String::from)).unwrap_err().to_string();
    assert!(e.contains("--clip"), "{e}");
}
