//! Phase 4 weight transfer: `skin.transfer: "connected"` keeps each export
//! region's weights within the regions the connection graph links (each
//! instance with its host, plus authored weld and overlap targets), and the
//! build reports the unconnected influence it pruned, or would prune, either
//! way.
mod common;
use common::*;
use serde_json::{json, Value};
use std::path::Path;

/// Barbel b moved beside barbel a, which declares `clear` from it: the clay
/// joins them, so proximity weights cross between the two.
fn crowded() -> Value {
    let mut r = slice_swimmer();
    r["limbs"][1]["mount"]["bind"][2] = json!(0.36);
    r
}

fn built(dir: &Path, name: &str, r: &Value) -> (Value, Skinned) {
    let path = dir.join(format!("{name}.json"));
    // Skin transfer comparisons measure exported rest vertices and
    // their weights only. No unrelated locomotion is needed.
    let mut static_r=r.clone();
    static_r["motion"]=json!({});
    write_json(&path, &static_r);
    let out = dir.join(name);
    cli(&["build", path.to_str().unwrap(), "--out", out.to_str().unwrap(), "--lods", "4000,1600"]).unwrap();
    (read_json(&out.join("swimmer.report.json")), glb_skinned(&out.join("swimmer.glb")))
}

/// Largest weight any `region` vertex takes from bones named `prefix*`, per LOD.
fn borrowed(s: &Skinned, region: &str, prefix: &str) -> Vec<f64> {
    s.meshes.iter().map(|m| (0..m.positions.len()).filter(|&v| m.regions[v] == region).map(|v| {
        (0..4).filter(|&k| s.joints[m.joints[v][k]].starts_with(prefix)).map(|k| m.weights[v][k]).sum::<f64>()
    }).fold(0.0, f64::max)).collect()
}

fn lost<'a>(report: &'a Value, region: &str, from: &str) -> Option<&'a Value> {
    report["skinTransfer"]["lost"].as_array().unwrap().iter().find(|l| l["region"] == region && l["from"] == from)
}

#[test]
fn connected_transfer_prunes_and_reports_unconnected_influence() {
    let tmp = scratch("v4-transfer");
    let (near, near_skin) = built(&tmp, "proximity", &crowded());
    assert_eq!(near["skinTransfer"]["mode"], "proximity");
    assert_eq!(near["skinTransfer"]["pruned"], false);
    let crossed = lost(&near, "barbel_a", "barbel_b").expect("proximity reports what connected would prune");
    assert!(crossed["vertices"].as_u64().unwrap() > 0 && crossed["maxShare"].as_f64().unwrap() > 0.01, "{crossed}");
    let before = borrowed(&near_skin, "barbel_a", "barbel_b");
    assert!(before.iter().all(|&w| w > 0.01), "proximity shares barbel b's weights onto barbel a: {before:?}");

    let mut r = crowded();
    r["skin"] = json!({"transfer": "connected", "diffusion": {}});
    let (kept, kept_skin) = built(&tmp, "connected", &r);
    assert_eq!(kept["skinTransfer"]["mode"], "connected");
    assert_eq!(kept["skinTransfer"]["pruned"], true);
    assert!(lost(&kept, "barbel_a", "barbel_b").is_some(), "the pruned influence stays in the report");
    let after = borrowed(&kept_skin, "barbel_a", "barbel_b");
    assert!(after.iter().all(|&w| w == 0.0), "no barbel b weight left on barbel a on any LOD: {after:?}");
    // Connected regions still share: the fin keeps the body's weight at its root.
    assert!(borrowed(&kept_skin, "fin_L", "bend").iter().all(|&w| w > 0.0));
    assert!(borrowed(&kept_skin, "fin_L", "fin_L").iter().all(|&w| w > 0.5));
}

#[test]
fn the_default_leaves_a_connected_slice_unchanged() {
    let tmp = scratch("v4-transfer-default");
    let (a, sa) = built(&tmp, "a", &slice_swimmer());
    let mut r = slice_swimmer();
    r["skin"] = json!({"transfer": "connected"});
    let (b, sb) = built(&tmp, "b", &r);
    // The base slice has nothing unconnected within reach, so both modes agree.
    assert_eq!(a["skinTransfer"]["lost"], json!([]));
    assert_eq!(b["skinTransfer"]["lost"], json!([]));
    // Shared skin past a clay join's root is listed per appendage; the web
    // hanging from each fin tree is the fin's own surface, not shared skin.
    for row in a["skinTransfer"]["beyondRoot"].as_array().unwrap() {
        assert!(row["vertices"].as_u64().unwrap() > 0 && row["maxWeight"].as_f64().unwrap() >= 0.05, "{row}");
        for r in row["regions"].as_array().unwrap() { assert!(!r.as_str().unwrap().starts_with("web"), "{row}"); }
    }
    for (x, y) in sa.meshes.iter().zip(&sb.meshes) {
        assert_eq!(x.weights, y.weights, "{}", x.name);
        assert_eq!(x.joints, y.joints, "{}", x.name);
    }
}

#[test]
fn an_unknown_transfer_mode_fails_at_its_pointer() {
    let tmp = scratch("v4-transfer-bad");
    let mut r = slice_swimmer();
    r["skin"] = json!({"transfer": "nearest"});
    let path = tmp.join("bad.json");
    write_json(&path, &r);
    let err = cli(&["build", path.to_str().unwrap(), "--out", tmp.join("bad").to_str().unwrap()]).unwrap_err();
    let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().expect("a diagnostic");
    assert_eq!(d.code, "recipe.invalidField");
    assert_eq!(d.path, "/skin/transfer");
}
