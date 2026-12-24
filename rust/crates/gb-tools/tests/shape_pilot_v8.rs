//! Phase 8 shape pilot: the existing reference tools, on a locked camera, with
//! an internal shift that whole-view IoU cannot see. No new command.
#[path = "common/bodies.rs"]
mod bodies;
mod common;
use common::{cli, read_json, scratch, write_json};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// A reference rendered from the stock quadruped, locked with an eye landmark.
fn locked(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = scratch(&format!("shape_pilot_{tag}"));
    let recipe = dir.join("ref.json");
    write_json(&recipe, &bodies::walker("Creature"));
    let refs = dir.join("refs");
    let mut sources = Vec::new();
    for (view, holdout) in [("side", false), ("front", true)] {
        let src = cli(&["reference", "render", recipe.to_str().unwrap(), "--view", view, "--scale", "400", "--out", refs.to_str().unwrap(), "--id", view]).unwrap();
        let mut s = src.clone();
        s["approved"] = json!(true);
        s["holdout"] = json!(holdout);
        // The eye's pixel centroid in the region image is the landmark.
        let (cx, cy) = centroid(&refs.join(format!("{view}_regions.png")), &src["regions"]["labels"]["eye_L"]["color"]);
        s["landmarks"] = json!({"eye": {"at": [cx, cy], "model": {"region": "eye_L"}}});
        sources.push(s);
    }
    let manifest = refs.join("manifest.json");
    write_json(&manifest, &json!({"format": "globberator.references", "version": 1, "brief": "stock quadruped pilot", "sources": sources}));
    let lock = dir.join("refs.lock.json");
    cli(&["reference", "lock", manifest.to_str().unwrap(), "--recipe", recipe.to_str().unwrap(), "--out", lock.to_str().unwrap()]).unwrap();
    (dir, recipe, lock)
}

fn centroid(png: &Path, color: &Value) -> (f64, f64) {
    let (w, _h, px) = gb_render::image::Image::load_png(&std::fs::read(png).unwrap()).unwrap();
    let c: Vec<u8> = color.as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u8).collect();
    let (mut n, mut sx, mut sy) = (0.0, 0.0, 0.0);
    for (i, p) in px.chunks(4).enumerate() {
        if p[3] > 0 && p[0] == c[0] && p[1] == c[1] && p[2] == c[2] { n += 1.0; sx += (i % w) as f64; sy += (i / w) as f64; }
    }
    assert!(n > 0.0, "the eye is in the region image");
    (sx / n, sy / n)
}

fn compare(dir: &Path, recipe: &Path, lock: &Path, name: &str, against: Option<&Path>) -> Value {
    let out = dir.join(name);
    let mut args = vec!["reference", "compare", recipe.to_str().unwrap(), "--lock", lock.to_str().unwrap(), "--out", out.to_str().unwrap()];
    if let Some(a) = against { args.extend(["--against", a.to_str().unwrap()]); }
    cli(&args).unwrap();
    read_json(&out.join("comparison.json"))
}

fn set_part(recipe: &Path, uid: &str, key: &str, value: Value, out: &Path) {
    let mut r = read_json(recipe);
    let p = r["parts"].as_array_mut().unwrap().iter_mut().find(|p| p["uid"] == uid).unwrap();
    p["params"][key] = value;
    write_json(out, &r);
}

fn iou(c: &Value, view: &str) -> f64 { c["sources"].as_array().unwrap().iter().find(|s| s["id"] == view).unwrap()["metrics"]["iou"].as_f64().unwrap() }

fn region_iou(c: &Value, view: &str, region: &str) -> Option<f64> {
    c["findings"].as_array().unwrap().iter()
        .find(|f| f["code"] == "reference.region" && f["source"] == view && f["region"] == region)
        .map(|f| f["measure"]["iou"].as_f64().unwrap())
}

#[test]
fn an_internal_eye_shift_leaves_the_silhouette_alone_and_the_region_reports_it() {
    let (dir, recipe, lock) = locked("eye");
    let base = compare(&dir, &recipe, &lock, "base", None);
    assert_eq!(iou(&base, "side"), 1.0);
    assert!(region_iou(&base, "side", "eye_L").is_none(), "an unchanged eye has no finding");

    let shifted = dir.join("shifted.json");
    set_part(&recipe, "eye", "offset", json!([0.07, 0.06, 0.19]), &shifted);
    let c = compare(&dir, &shifted, &lock, "shifted", None);
    for view in ["side", "front"] {
        assert_eq!(iou(&c, view), 1.0, "{view}: whole-view IoU is blind to the shift");
    }
    assert!(region_iou(&c, "side", "eye_L").unwrap() < 0.2, "the eye's own region has almost no overlap");
    let err = c["sources"][0]["metrics"]["landmarks"]["meanError"].as_f64().unwrap();
    assert!(err > 0.015, "the landmark moved: {err}");

    // The same edit, undone at the same lock, restores every measure.
    let fixed = dir.join("fixed.json");
    set_part(&shifted, "eye", "offset", json!([0.07, 0.06, 0.15]), &fixed);
    let back = compare(&dir, &fixed, &lock, "fixed", Some(&dir.join("shifted/comparison.json")));
    assert!(region_iou(&back, "side", "eye_L").is_none());
    assert!(back["sources"][0]["metrics"]["landmarks"]["meanError"].as_f64().unwrap() < 0.005);
    assert_eq!(back["lockId"], c["lockId"], "same calibration, same camera");
}

#[test]
fn a_long_snout_is_located_by_region_and_owner_and_one_edit_clears_it() {
    let (dir, recipe, lock) = locked("snout");
    let long = dir.join("long.json");
    set_part(&recipe, "snout", "radii", json!([0.065, 0.06, 0.16]), &long);
    let c = compare(&dir, &long, &lock, "long", None);
    assert!(iou(&c, "side") < 1.0 && iou(&c, "side") > 0.99, "a small whole-view change: {}", iou(&c, "side"));
    let f = c["findings"].as_array().unwrap().iter().find(|f| f["code"] == "reference.region" && f["source"] == "side" && f["region"] == "snout").unwrap();
    assert_eq!(f["owner"]["instances"][0], "/parts/1");
    assert!(f["detail"].as_str().unwrap().contains("longer along z"));
    assert!(f["suggest"].as_array().unwrap().iter().any(|s| s["path"] == "/parts/1/params/radii/2"));
    // The nose sits behind the longer snout, so it is reported as changed too.
    assert!(region_iou(&c, "side", "nose").unwrap() < 0.2);

    let fixed = dir.join("fixed.json");
    set_part(&long, "snout", "radii", json!([0.065, 0.06, 0.11]), &fixed);
    let back = compare(&dir, &fixed, &lock, "fixed", Some(&dir.join("long/comparison.json")));
    assert_eq!(iou(&back, "side"), 1.0);
    assert!(region_iou(&back, "side", "snout").is_none() && region_iou(&back, "side", "nose").is_none());
}

#[test]
fn propose_has_nothing_to_fit_when_only_the_inside_moved() {
    let (dir, recipe, lock) = locked("propose");
    let shifted = dir.join("shifted.json");
    set_part(&recipe, "eye", "offset", json!([0.07, 0.06, 0.19]), &shifted);
    let p = cli(&["reference", "propose", shifted.to_str().unwrap(), "--lock", lock.to_str().unwrap(), "--out", dir.join("prop").to_str().unwrap()]).unwrap();
    assert!(p["changes"].as_array().unwrap().is_empty(), "the search objective is the silhouette, which already matches");
}
