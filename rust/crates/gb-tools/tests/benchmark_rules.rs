//! The frozen benchmark rules and briefs (docs/benchmarks) stay complete and
//! consistent with the roadmap's matrix, so a baseline cannot be recorded
//! against a partial protocol.
mod common;
use common::read_json;
use std::path::Path;

fn docs(name: &str) -> serde_json::Value {
    read_json(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/benchmarks").join(name))
}

#[test]
fn rules_pin_scoring_limits_and_assistance() {
    let r = docs("rules.json");
    assert_eq!(r["format"], "globberator.benchmark-rules");
    for key in ["model", "effort", "context", "excluded"] { assert!(!r["agent"][key].is_null(), "agent.{key}"); }
    assert!(r["limits"]["wall_clock_minutes"].as_u64().unwrap() > 0);
    assert_eq!(r["limits"]["attempts"], 1);
    assert_eq!(r["limits"]["timeout_scores_as"], "fail");
    for key in ["scored_run", "evidence", "denominator", "assisted_runs", "corrected_runs", "holdouts", "regression_reruns"] {
        assert!(r["scoring"][key].is_string(), "scoring.{key}");
    }
    assert!(r["tools"]["assisted_if_used"].as_array().unwrap().len() >= 4);
}

#[test]
fn briefs_cover_the_roadmap_matrix() {
    let b = docs("briefs.json");
    let briefs = b["briefs"].as_array().unwrap();
    let ids: Vec<&str> = briefs.iter().map(|x| x["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["cat", "elephant", "horse", "frog", "crocodile", "snake", "bat", "octopus", "spider",
        "mantis", "jellyfish", "six_legged_dragon"]);
    let roadmap = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/construction-roadmap.md")).unwrap();
    for x in briefs {
        let id = x["id"].as_str().unwrap();
        let challenge = x["challenge"].as_str().unwrap();
        assert!(roadmap.contains(challenge), "{id}: challenge not in the roadmap matrix");
        assert!(!x["required_features"].as_array().unwrap().is_empty(), "{id}");
        let actions = x["actions"].as_array().unwrap();
        assert_eq!(actions[0], "idle", "{id}: actions start with idle");
        assert!(actions.len() >= 2, "{id}");
        assert!(x["scale"]["body_length_m"].as_f64().unwrap() > 0.0, "{id}");
        assert!(x["references"]["text_only"].is_boolean(), "{id}");
        for m in x["acceptance"].as_array().unwrap() {
            let r = m["range"].as_array().unwrap();
            assert!(r[0].as_f64().unwrap() <= r[1].as_f64().unwrap(), "{id}/{}", m["id"]);
            assert!(m["tolerance"].as_f64().unwrap() >= 0.0, "{id}/{}", m["id"]);
        }
    }
}
