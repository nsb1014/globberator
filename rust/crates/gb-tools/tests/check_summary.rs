//! The printed review is a projection of the exact saved report, not a
//! different check. Preserve real warnings and failures and all raw evidence.
mod common;
#[path = "common/bodies.rs"]
mod bodies;
use common::{cli, scratch, write_json};
use serde_json::{json, Value};

fn check(label: &str, recipe: &Value) -> (Value, Value) {
    let dir = scratch(label);
    let path = dir.join("walker.json");
    write_json(&path, recipe);
    let out = dir.join("checked");
    let result = cli(&["check",path.to_str().unwrap(),"--only","clips,ground,pieces",
        "--lods","7000,3000","--texture","128","--ao-rays","2","--fresh","--out",out.to_str().unwrap()]).unwrap();
    // As it is printed: the report has been written and read back the same way.
    let result: Value = serde_json::from_str(&gb_tools::jsfmt::pretty(&result)).unwrap();
    let saved: Value = serde_json::from_slice(&std::fs::read(result["report"].as_str().unwrap()).unwrap()).unwrap();
    (result, saved)
}

fn unchanged_evidence(printed: &Value, saved: &Value) {
    assert_eq!(printed["gates"],saved["gates"]["gates"]);
    assert_eq!(printed["pass"],saved["gates"]["pass"]);
    assert_eq!(printed["checks"],saved["checks"]);
    assert_eq!(printed["flags"],saved["flags"]);
    assert_eq!(printed["diagnostics"],saved["diagnostics"]);
    let full = &saved["gates"]["behavior"];
    for (name, clip) in full["clips"].as_object().unwrap() {
        let row = &printed["behavior"]["clips"][name];
        let findings: Vec<_> = clip["findings"].as_array().unwrap().iter()
            .filter(|f| f["blocking"]==true || matches!(f["severity"].as_str(), Some("warning" | "error"))).collect();
        assert_eq!(row["findings"],json!(findings));
        assert_eq!(row["jointLimitStatus"],clip["jointLimitStatus"]);
        assert_eq!(row["ground"]["status"],clip["ground"]["status"]);
        assert_eq!(row["sampling"],clip["sampling"]);
        assert!(!clip["joints"].as_array().unwrap().is_empty());
        assert!(!clip["jointLimits"].as_array().unwrap().is_empty());
        assert!(row.get("joints").is_none() && row.get("jointLimits").is_none());
        assert!(row.get("chains").is_none() && row.get("torso").is_none());
        assert!(row["ground"].get("feet").is_none());
    }
    assert!(printed["behavior"]["jointLimitContract"].get("clips").is_none());
    assert_eq!(printed["behavior"]["jointLimitContract"]["status"],full["jointLimitContract"]["status"]);
    assert_eq!(printed["behavior"]["jointLimitContract"]["sourceMatch"],full["jointLimitContract"]["sourceMatch"]);
    let all = saved["game"]["deformedContacts"].as_array().unwrap();
    let kept: Vec<_> = all.iter().filter(|v| v["state"]!="notApplicable").cloned().collect();
    assert_eq!(printed["deformedContacts"],json!(kept));
    let skipped = all.len() - kept.len();
    if skipped > 0 {
        assert_eq!(printed["deformedContactsNotApplicable"]["rows"],skipped);
    } else {
        assert!(printed.get("deformedContactsNotApplicable").is_none());
    }
}

#[test]
fn grounded_defect_stays_visible_and_airborne_foot_rows_are_only_counted() {
    let mut recipe = bodies::walker("compact review");
    // Use a real legal joint translation to push a planted paw below the
    // ground, just as the exported-contact coverage control does.
    recipe["rig"]["constraints"]["fore_upper_L"] = json!({"translation":[[0,0],[-0.18,0],[0,0]]});
    let moving = |ground| json!({"from":"rest","length":1,"loop":false,"ground":ground,
        "tracks":{"bone:fore_upper_L.translation":[[0,0,0,0],[0.5,0,-0.12,0],[1,0,0,0]]}});
    recipe["motion"] = json!({"fps":30,"include":["sink"],"clips":{"sink":moving(true)}});
    recipe["expectations"]["clips"] = json!(["sink"]);
    let (printed,saved) = check("printed-ground-fault",&recipe);
    unchanged_evidence(&printed,&saved);
    assert_eq!(printed["pass"],false);
    let ground = printed["gates"].as_array().unwrap().iter().find(|g|g["gate"]=="planted feet neither slide nor sink").unwrap();
    assert_eq!(ground["pass"],false);
    assert_eq!(ground["detail"]["clips"]["sink"]["fore_L"]["pass"],false);
    let findings = printed["behavior"]["clips"]["sink"]["findings"].as_array().unwrap();
    assert!(findings.iter().any(|f| f["code"]=="motion.groundPenetration" && f["clip"]=="sink" &&
        f["foot"]=="fore_L" && f["severity"]=="warning" && f["time"].is_number()),"{findings:?}");

    recipe["motion"] = json!({"fps":30,"include":["air"],"clips":{"air":moving(false)}});
    recipe["expectations"]["clips"] = json!(["air"]);
    let (printed,saved) = check("printed-air-coverage",&recipe);
    unchanged_evidence(&printed,&saved);
    assert_eq!(printed["pass"],Value::Null);
    assert_eq!(printed["behavior"]["clips"]["air"]["ground"]["status"],"inapplicable");
    assert!(saved["game"]["deformedContacts"].as_array().unwrap().iter().any(|r|r["state"]=="notApplicable"));
    assert!(printed["deformedContacts"].as_array().unwrap().is_empty());
}
