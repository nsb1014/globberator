//! Phase 8 mounting pilot: `mount review` reports seating and tip direction as
//! separate numbers, so an inset edit moves one and a rotation edit the other.
mod common;
use common::{cli, read_json, scratch, write_json};
use serde_json::{json, Value};

fn host_with(tag: &str, parts: Value) -> std::path::PathBuf {
    let dir = scratch(&format!("mount_review_{tag}"));
    let base = dir.join("blank.json");
    cli(&["new", "--out", base.to_str().unwrap(), "--template", "blank"]).unwrap();
    let mut r = read_json(&base);
    r["parts"] = parts;
    let out = dir.join("host.json");
    write_json(&out, &r);
    out
}

/// A plain spike that starts below its own seat.
fn spike() -> Value {
    json!({"blend": 0.005, "shapes": [{"type": "cone", "a": [0, -0.02, 0], "b": [0, 0.22, 0], "r": [0.035, 0.006]}]})
}

fn horn(extra: Value) -> Value {
    let mut p = json!({"part": "prims", "uid": "horn", "surface": "independent", "orient": "surface", "inset": 0.03,
        "mount": {"bind": ["r0", "r1", 0.9], "theta": 90}, "params": spike()});
    for (k, v) in extra.as_object().unwrap() {
        if k == "params" { for (a, b) in v.as_object().unwrap() { p["params"][a] = b.clone(); } } else { p[k] = v.clone(); }
    }
    p
}

fn review(recipe: &std::path::Path, uid: &str, tag: &str) -> Value {
    let out = recipe.parent().unwrap().join(tag);
    std::fs::create_dir_all(&out).unwrap();
    let r = cli(&["mount", "review", recipe.to_str().unwrap(), uid, "--out", out.to_str().unwrap()]).unwrap();
    let png = std::fs::read_dir(&out).unwrap().filter_map(|e| e.ok()).any(|e| e.file_name().to_string_lossy().starts_with("section_") && e.file_name().to_string_lossy().ends_with(".png"));
    assert!(png, "a cross-section image is written beside the numbers");
    r["parts"][0].clone()
}

fn num(v: &Value, a: &str, b: &str) -> f64 { v[a][b].as_f64().unwrap() }

#[test]
fn an_independent_shell_reports_seating_and_a_tip_direction() {
    let r = review(&host_with("base", json!([horn(json!({}))])), "horn", "base");
    assert_eq!(r["seating"]["separateShell"], true);
    let seated = num(&r, "seating", "seatedAreaFraction");
    let exposed = num(&r, "seating", "exposedAreaFraction");
    assert!(seated > 0.05 && seated < 0.95, "part is partly inside the host: {seated}");
    assert!((seated + exposed - 1.0).abs() < 1e-3, "seated + exposed covers the surface");
    assert!(num(&r, "tip", "angleFromNormalDeg") < 20.0, "an upright horn on the top of the trunk");
}

#[test]
fn an_inset_edit_moves_seating_and_a_rotation_edit_moves_the_tip() {
    let base = review(&host_with("a", json!([horn(json!({}))])), "horn", "a");
    let inset = review(&host_with("b", json!([horn(json!({"inset": 0.0}))])), "horn", "b");
    let turned = review(&host_with("c", json!([horn(json!({"params": {"pitch": 25}}))])), "horn", "c");
    let seat = |r: &Value| num(r, "seating", "seatedAreaFraction");
    let ang = |r: &Value| num(r, "tip", "angleFromNormalDeg");
    assert!(seat(&base) - seat(&inset) > 0.05, "less inset seats less of the shell: {} vs {}", seat(&base), seat(&inset));
    assert!((ang(&base) - ang(&inset)).abs() < 1.0, "an inset leaves the tip direction alone");
    assert!(ang(&turned) - ang(&base) > 15.0, "a rotation tilts the tip: {} vs {}", ang(&base), ang(&turned));
    assert!((seat(&base) - seat(&turned)).abs() < 0.05, "a rotation leaves seating about where it was");
}

#[test]
fn a_fused_part_says_it_has_no_separate_shell() {
    let fused = json!({"part": "prims", "uid": "horn", "orient": "surface", "inset": 0.03, "mount": {"bind": ["r0", "r1", 0.9], "theta": 90}, "params": spike()});
    let r = review(&host_with("fused", json!([fused])), "horn", "fused");
    assert_eq!(r["seating"]["separateShell"], false);
    assert!(r["seating"]["seamTriangles"].as_u64().is_some());
}

#[test]
fn an_unknown_part_is_an_error_not_an_empty_report() {
    let host = host_with("none", json!([horn(json!({}))]));
    let out = host.parent().unwrap().join("none");
    std::fs::create_dir_all(&out).unwrap();
    assert!(cli(&["mount", "review", host.to_str().unwrap(), "nothing", "--out", out.to_str().unwrap()]).is_err());
}

#[test]
fn a_fully_buried_shell_has_a_seat_but_no_exposed_tip() {
    let r = review(&host_with("buried", json!([horn(json!({"inset": 0.12, "params": {"shapes": [{"type": "ellipsoid", "center": [0, 0, 0], "radii": [0.03, 0.04, 0.03]}]}}))])), "horn", "buried");
    assert_eq!(r["seating"]["separateShell"], true, "{r}");
    assert_eq!(r["seating"]["seatedAreaFraction"], 1.0, "{r}");
    assert_eq!(r["seating"]["exposedAreaFraction"], 0.0, "{r}");
    assert_eq!(r["seating"]["seatedVertices"], r["seating"]["vertices"], "{r}");
    assert!(r["tip"]["seat"][0].is_number());
    assert!(r["tip"]["point"].is_null());
    assert!(r["tip"]["direction"].is_null());
    assert!(r["tip"]["reason"].as_str().unwrap().contains("fully buried"));
}

#[test]
fn a_zero_area_shell_reports_an_error() {
    let recipe = gb_core::Recipe::load(&host_with("zero_area", json!([horn(json!({}))]))).unwrap();
    let mut asset = gb_rig::assemble(&recipe, &gb_rig::AssembleOptions::default()).unwrap();
    let region_id = asset.regions.iter().position(|r| r == "horn").unwrap() as u32;
    for (xyz, region) in asset.positions.chunks_exact_mut(3).zip(&asset.region) {
        if *region == region_id { xyz.fill(0.0); }
    }
    let out = scratch("degenerate_mount_review");
    let err = gb_tools::mount_review::review(&asset, &["horn".into()], None, &out).unwrap_err();
    assert!(format!("{err:#}").contains("horn: part has no finite positive surface area"), "{err:#}");
}

#[test]
fn a_cutaway_uses_canonical_axes_for_each_plane() {
    let recipe = host_with("axes", json!([horn(json!({}))]));
    let out = recipe.parent().unwrap().join("axes_renders");
    // Level with the horn's seat, so every plane passes through it.
    let seat = cli(&["mount", "review", recipe.to_str().unwrap(), "horn", "--out", out.to_str().unwrap()]).unwrap()["parts"][0]["tip"]["seat"][1].as_f64().unwrap();
    let level = format!("y={seat}");
    for (plane, right, up) in [("x=0", "z", "y"), (level.as_str(), "x", "z"), ("z=0", "x", "y")] {
        let r = cli(&["mount", "review", recipe.to_str().unwrap(), "horn", "--plane", plane, "--out", out.to_str().unwrap()]).unwrap();
        assert_eq!(r["section"]["axes"], json!({"right": right, "up": up}), "{plane}");
        assert!(std::path::Path::new(r["section"]["image"].as_str().unwrap()).is_file());
    }
}

#[test]
fn a_mirrored_pair_is_reported_per_side_with_non_midplane_seats() {
    let paired = json!({"part": "prims", "uid": "horn", "mirror": true, "surface": "independent", "orient": "surface", "inset": 0.03,
        "mount": {"bind": ["r0", "r1", 0.9], "theta": 45}, "params": spike()});
    let recipe = host_with("paired", json!([paired]));
    let out = recipe.parent().unwrap().join("paired_out");
    let r = cli(&["mount", "review", recipe.to_str().unwrap(), "horn", "--out", out.to_str().unwrap()]).unwrap();
    let parts = r["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 2, "mirrored pair should report _L and _R separately: {r}");
    assert_eq!(parts[0]["uid"], "horn_L");
    assert_eq!(parts[1]["uid"], "horn_R");
    let xl = parts[0]["tip"]["seat"][0].as_f64().unwrap();
    let xr = parts[1]["tip"]["seat"][0].as_f64().unwrap();
    assert!(xl.abs() > 0.05 && xr.abs() > 0.05, "seats must sit on each side, not collapsed onto x=0: {xl}, {xr}");
    assert!((xl + xr).abs() < 0.01, "paired seats must mirror across x=0: {xl}, {xr}");
    assert!((num(&parts[0], "seating", "seatedAreaFraction") - num(&parts[1], "seating", "seatedAreaFraction")).abs() < 0.02);
}
