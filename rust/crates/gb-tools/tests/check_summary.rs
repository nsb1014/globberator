//! The printed review is a projection of the exact saved report, not a
//! different check. Preserve real warnings and failures and all raw evidence.
mod common;
#[path = "common/bodies.rs"]
mod bodies;
use common::{cli, scratch, write_json};
use serde_json::{json, Value};

fn check(label: &str, recipe: &Value) -> (Value, Value) { check_selected(label,recipe,"clips,ground,pieces") }
fn check_selected(label: &str, recipe: &Value, only:&str) -> (Value, Value) {
    let dir = scratch(label);
    let path = dir.join("walker.json");
    write_json(&path, recipe);
    let out = dir.join("checked");
    let result = cli(&["check",path.to_str().unwrap(),"--only",only,
        "--lods","7000,3000","--texture","128","--ao-rays","2","--fresh","--out",out.to_str().unwrap()]).unwrap();
    // As it is printed: the report has been written and read back the same way.
    let result: Value = serde_json::from_str(&gb_tools::jsfmt::pretty(&result)).unwrap();
    let saved: Value = serde_json::from_slice(&std::fs::read(result["report"].as_str().unwrap()).unwrap()).unwrap();
    (result, saved)
}

// A check reply no longer republishes the entire observation tree. The
// full saved report still contains the original gates, warnings, sampling,
// joint ranges and all contact rows. This validates the separation in both
// positive and negative fixtures, rather than treating a short reply as
// evidence that a measurement did not happen.
fn unchanged_evidence(printed: &Value, saved: &Value) {
    assert_eq!(printed["pass"],saved["gates"]["pass"]);
    for key in ["gates","flags","diagnostics","behavior","deformedContacts","notRun"] {
        assert!(printed.get(key).is_none(),"passed/measurement noise under {key}: {printed}");
    }
    assert!(saved["checks"].is_object());
    assert!(saved["gates"]["gates"].is_array());
    assert!(saved["flags"].is_array());
    assert!(!saved["diagnostics"]["proportions"].is_null());
    let full=&saved["gates"]["behavior"];
    for (name,clip) in full["clips"].as_object().unwrap() {
        assert!(clip["findings"].is_array(),"{name}");
        assert!(clip["jointLimitStatus"].is_string(),"{name}");
        assert!(clip["sampling"].is_object(),"{name}");
        assert!(!clip["joints"].as_array().unwrap().is_empty(),"{name}");
        assert!(!clip["jointLimits"].as_array().unwrap().is_empty(),"{name}");
    }
    assert!(full["jointLimitContract"]["status"].is_string());
    assert!(full["jointLimitContract"]["sourceMatch"].is_boolean());
    // Findings in the reply are actionable descriptions, never pass rows.
    for f in printed["findings"].as_array().into_iter().flatten() {
        assert!(matches!(f["severity"].as_str(),Some("warning"|"error"|"unmeasured")));
        for k in ["what","where","howBad","fix"] {
            assert!(f[k].as_str().is_some_and(|s|!s.is_empty()),"{f}");
        }
    }
}
#[test]
fn grounded_defect_stays_visible_and_airborne_foot_rows_stay_in_report() {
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
    assert!(saved["game"]["deformedContacts"].is_array());
    let ground = saved["gates"]["gates"].as_array().unwrap().iter().find(|g|g["gate"]=="planted feet neither slide nor sink").unwrap();
    assert_eq!(ground["pass"],false);
    assert_eq!(ground["detail"]["clips"]["sink"]["fore_L"]["pass"],false);
    let findings = saved["gates"]["behavior"]["clips"]["sink"]["findings"].as_array().unwrap();
    assert!(findings.iter().any(|f| f["code"]=="motion.groundPenetration" && f["clip"]=="sink" &&
        f["foot"]=="fore_L" && f["severity"]=="warning" && f["time"].is_number()),"{findings:?}");
    assert!(printed["findings"].as_array().unwrap().iter().any(|f|{
        let loc=f["where"].to_string();
        loc.contains("sink") && loc.contains("fore_L")
    }),"{printed}");

    recipe["motion"] = json!({"fps":30,"include":["air"],"clips":{"air":moving(false)}});
    recipe["expectations"]["clips"] = json!(["air"]);
    let (printed,saved) = check("printed-air-coverage",&recipe);
    unchanged_evidence(&printed,&saved);
    assert_eq!(printed["pass"],Value::Null);
    assert_eq!(saved["gates"]["behavior"]["clips"]["air"]["ground"]["status"],"inapplicable");
    assert!(saved["game"]["deformedContacts"].as_array().unwrap().iter().any(|r|r["state"]=="notApplicable"));
    assert!(printed.get("deformedContacts").is_none());
}

#[test]
fn focused_clips_saves_every_warning_without_printing_unrequested_observations() {
    let (printed,saved)=check_selected("printed-clips-walker",&bodies::walker("compact clips"),"clips");
    unchanged_evidence(&printed,&saved);
    assert_ne!(saved["checks"]["clips"]["result"],"not run");
    assert!(saved["checks"]["ground"]["result"]=="not run");
    assert!(saved["coverage"].is_string());
    assert!(saved["diagnostics"]["rom"].is_null());
    assert!(saved["notRun"].is_array());
    for (name,clip) in saved["gates"]["behavior"]["clips"].as_object().unwrap() {
        let warnings: Vec<_> = clip["findings"].as_array().unwrap().iter().filter(|f|
            f["blocking"]==true ||matches!(f["severity"].as_str(),Some("warning"|"error"))).collect();
        for f in warnings {
            assert!(f["code"].is_string(),"{name}: {f}");
            // Every individual row, including every seam occurrence,
            // stays in its original saved clip, with exact measurement.
            if f["code"]=="motion.velocitySeam" {
                assert!(f["bone"].is_string() && f["value"].is_number(),"{f}");
            }
        }
        assert!(!clip["sampling"].is_null());
    }
    let printed_bytes=serde_json::to_string(&printed).unwrap().len();
    eprintln!("stock walker clips compact JSON without whitespace: {printed_bytes} bytes");
    assert!(printed_bytes<15000,"{printed_bytes} bytes; warning evidence must remain complete");
}
