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

fn horn(extra: Value) -> Value {
    let mut p = json!({"part": "unicorn_spiral_horn", "uid": "horn", "surface": "independent",
        "mount": {"bind": ["r0", "r1", 0.9], "theta": 90, "depth": 0.1}});
    for (k, v) in extra.as_object().unwrap() { p[k] = v.clone(); }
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
    let inset = review(&host_with("b", json!([horn(json!({"inset": 0.06}))])), "horn", "b");
    let turned = review(&host_with("c", json!([horn(json!({"rot": [25, 0, 0]}))])), "horn", "c");
    let seat = |r: &Value| num(r, "seating", "seatedAreaFraction");
    let ang = |r: &Value| num(r, "tip", "angleFromNormalDeg");
    assert!(seat(&base) - seat(&inset) > 0.05, "less inset seats less of the shell: {} vs {}", seat(&base), seat(&inset));
    assert!((ang(&base) - ang(&inset)).abs() < 1.0, "an inset leaves the tip direction alone");
    assert!(ang(&turned) - ang(&base) > 15.0, "a rotation tilts the tip: {} vs {}", ang(&base), ang(&turned));
    assert!((seat(&base) - seat(&turned)).abs() < 0.05, "a rotation leaves seating about where it was");
}

#[test]
fn a_fused_part_says_it_has_no_separate_shell() {
    let fused = json!({"part": "unicorn_spiral_horn", "uid": "horn", "mount": {"bind": ["r0", "r1", 0.9], "theta": 90, "depth": 0.1}});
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
