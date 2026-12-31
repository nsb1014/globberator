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

// Match each printed occurrence to a distinct saved warning. Only the
// summarized measurement is rounded; the worst row and non-grouped rows
// remain exactly the original evidence.
fn assert_same_findings(printed:&Value, mut expected:Vec<Value>) {
    for row in printed.as_array().unwrap() {
        if row["grouped"]!=true {
            let i=expected.iter().position(|v|v==row).unwrap_or_else(||panic!("missing warning {row}"));
            expected.remove(i);
            continue;
        }
        let worst=&row["worst"];
        let belongs=|v:&Value|v["code"]==row["code"] && v["severity"]==row["severity"]
            && v["blocking"]==false && v["units"]==row["units"] && v["clip"]==worst["clip"];
        let max=expected.iter().filter(|v|belongs(v)).map(|v|v["value"].as_f64().unwrap().abs()).fold(0.,f64::max);
        assert_eq!(worst["value"].as_f64().unwrap().abs(),max);
        let i=expected.iter().position(|v|v==worst).unwrap_or_else(||panic!("missing exact worst {worst}"));
        expected.remove(i);
        let cols=row["occurrenceColumns"].as_array().unwrap();
        let items=row["occurrences"].as_array().unwrap();
        assert_eq!(row["count"],items.len()+1);
        for item in items {
            let values=item.as_array().unwrap();
            assert_eq!(cols.len(),values.len());
            let matches=|v:&Value| belongs(v) && cols.iter().zip(values).all(|(k,x)| {
                let k=k.as_str().unwrap();
                if k=="value" { x.as_f64()==Some(gb_tools::jsfmt::to_precision(v[k].as_f64().unwrap(),4)) }
                else { &v[k]==x }
            }) && ["time","frame"].iter().all(|&k|cols.iter().any(|c|c==k)||v[k]==worst[k]);
            let i=expected.iter().position(matches).unwrap_or_else(||panic!("missing occurrence {item} in {expected:?}"));
            expected.remove(i);
        }
    }
    assert!(expected.is_empty(),"missing warnings: {expected:?}");
}

fn unchanged_evidence(printed: &Value, saved: &Value) {
    assert_eq!(printed["gates"],saved["gates"]["gates"]);
    assert_eq!(printed["pass"],saved["gates"]["pass"]);
    assert_eq!(printed["checks"],saved["checks"]);
    assert_eq!(printed["flags"],saved["flags"]);
    assert!(printed["diagnostics"].get("proportions").is_none());
    assert!(printed["observationsInReport"]["diagnostics.proportions"].is_string());
    assert!(!saved["diagnostics"]["proportions"].is_null());
    let mut expected=saved["diagnostics"].clone();
    expected.as_object_mut().unwrap().shift_remove("proportions");
    assert_eq!(printed["diagnostics"],expected);
    let full = &saved["gates"]["behavior"];
    for (name, clip) in full["clips"].as_object().unwrap() {
        let row = &printed["behavior"]["clips"][name];
        let findings: Vec<_> = clip["findings"].as_array().unwrap().iter()
            .filter(|f| f["blocking"]==true || matches!(f["severity"].as_str(), Some("warning" | "error"))).collect();
        assert_same_findings(&row["findings"], findings.into_iter().cloned().collect());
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

#[test]
fn focused_clips_prints_every_warning_without_unrequested_observations() {
    let (printed,saved)=check_selected("printed-clips-walker",&bodies::walker("compact clips"),"clips");
    assert_eq!(printed["checks"],saved["checks"]);
    assert_eq!(printed["gates"],saved["gates"]["gates"]);
    assert_eq!(printed["flags"],saved["flags"]);
    assert_eq!(printed["notRun"],saved["notRun"]);
    assert!(printed["coverage"].is_string());
    assert!(printed["diagnostics"].get("proportions").is_none());
    assert!(!saved["diagnostics"]["proportions"].is_null());
    assert!(printed["diagnostics"]["rom"].is_null());
    assert!(printed["observationsInReport"]["diagnostics.proportions"].is_string());
    assert!(printed["observationsInReport"]["gates.behavior.clips.*.findings"].as_str().unwrap().contains("4 significant digits"));
    for (name,clip) in saved["gates"]["behavior"]["clips"].as_object().unwrap() {
        let expected=clip["findings"].as_array().unwrap().iter().filter(|f|
            f["blocking"]==true || matches!(f["severity"].as_str(),Some("warning"|"error"))).cloned().collect();
        assert_same_findings(&printed["behavior"]["clips"][name]["findings"],expected);
        assert_eq!(printed["behavior"]["clips"][name]["sampling"],clip["sampling"]);
    }
    let printed_bytes=serde_json::to_string(&printed).unwrap().len();
    eprintln!("stock walker clips compact JSON without whitespace: {printed_bytes} bytes");
    assert!(printed_bytes<15000,"{printed_bytes} bytes; warning evidence must remain complete");
}
