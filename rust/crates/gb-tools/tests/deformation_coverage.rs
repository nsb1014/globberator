//! Actual authored compression violation, and a limited inspect selection.
mod common;
#[path = "common/bodies.rs"]
mod bodies;
use common::{cli, scratch, write_json};
use serde_json::{json, Value};

#[test]
fn a_real_compression_limit_is_not_passed_by_overlap() {
    let dir = scratch("deformation-coverage");
    let mut r = bodies::walker("compression rule coverage");
    r["motion"]["include"] = json!(["walk"]);
    // Explicit deep shoulder fold seeds the same regional compression
    // fault without depending on a generated locomotion posture.
    r["motion"]["clips"]["walk"]=json!({"from":"rest","length":1.1,"loop":true,"ground":false,
        "tracks":{"bone:fore_upper_L.rotation":[[0,0,0,0],[0.55,55,0,0],[1.1,0,0,0]]}});
    r["expectations"]["clips"] = json!(["walk"]);
    r["expectations"]["deformations"] = json!([{
        "clip":"walk","bone":"fore_upper_L","kind":"compression","region":{
            "center":[0.11369760172192933,0.5903580078073318,0.02282234215180612],"radius":0.2},"limit":0.25
    }]);
    let path = dir.join("r.json");
    write_json(&path,&r);
    let check = |only: &str| {
        let out = dir.join(only);
        common::check_saved(&["check",path.to_str().unwrap(),"--only",only,"--fresh","--lods","6000,2500,1200",
            "--texture","256","--out",out.to_str().unwrap()]).unwrap()
    };
    let other = check("overlap");
    let summary = &other["diagnostics"]["declaredDeformations"];
    assert_eq!(other["pass"],Value::Null);
    assert_eq!(summary["pass"],Value::Null);
    assert_eq!(summary["events"],json!([]));
    let rule = &summary["rules"][0];
    assert_eq!(rule["status"],"not tested");
    assert_eq!(rule["check"],"stretch");
    assert_eq!(rule["clip"],"walk");
    assert_eq!(rule["bone"],"fore_upper_L");
    let measured = check("stretch");
    let summary = &measured["diagnostics"]["declaredDeformations"];
    assert_eq!(measured["pass"],false);
    assert_eq!(summary["pass"],false);
    assert_eq!(summary["rules"][0]["status"],"failed");
    assert!(summary["events"].as_array().unwrap().iter().any(|e|e["declaration"]["index"]==0 &&
        e["declaration"]["measured"].as_f64().unwrap()>0.25));
    // Inspect runs both samplers, but only for the selected clips.
    r["motion"]["include"] = json!(["walk","idle"]);
    let report = gb_tools::inspect::inspect(&gb_core::Recipe::from_value(r).unwrap(),
        &dir.join("inspect"),Some(vec!["idle".into()]),1).unwrap();
    assert_eq!(report["declaredDeformations"]["pass"],Value::Null);
    assert_eq!(report["declaredDeformations"]["rules"][0]["reason"],"clip not built");
}
