//! A real authored compression rule remains enforced on build. A selected
//! overlap picture is not an evaluation of that unrelated declaration.
mod common;
#[path="common/bodies.rs"]
mod bodies;
use common::{scratch,write_json,cli};
use serde_json::{json,Value};

#[test]
fn authored_compression_is_enforced_but_overlap_view_does_not_claim_it() {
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

    let overlap=cli(&["render",path.to_str().unwrap(),"--show","overlap","--clip","walk","--time","0.55",
        "--between","body,fore_L","--size","160x120","--out",dir.join("overlap").to_str().unwrap()]).unwrap();
    assert_eq!(overlap["show"]["metric"],"overlap");
    assert!(overlap.get("authoredContracts").is_none()&&overlap.get("pass").is_none(),
        "a selected overlap view cannot imply a compression rule was measured: {overlap}");
    let opts=gb_tools::BuildOptions{triangles:vec![6000,2500,1200],texture:256,ao_rays:4,..Default::default()};
    let recipe=gb_core::Recipe::from_value(r.clone()).unwrap();
    let built=gb_tools::build_asset(&recipe,&opts).unwrap();
    let summary=&built.report["authoredContracts"]["deformations"];
    let rule=&summary["rules"][0];
    assert_eq!(rule["status"],"failed");assert_eq!(rule["pass"],false);
    assert_eq!(rule["clip"],"walk");assert_eq!(rule["bone"],"fore_upper_L");
    assert!(summary["events"].as_array().unwrap().iter().any(|e|e["declaration"]["index"]==0 &&
        e["declaration"]["measured"].as_f64().unwrap()>0.25),"{summary}");
    assert!(gb_tools::pipeline::ensure_authored_contracts(&built.report).is_err());
    let out=dir.join("refused");
    assert!(cli(&["build",path.to_str().unwrap(),"--lods","6000,2500,1200","--texture","256",
        "--out",out.to_str().unwrap()]).is_err());
    assert!(!out.exists()||std::fs::read_dir(&out).unwrap().next().is_none(),"failed authored contract must not publish an export");
    // Omitted clip measurements remain explicitly untested in the authored
    // report; a requested different clip cannot resolve this rule.
    r["motion"]["include"]=json!(["walk","idle"]);
    let r=gb_core::Recipe::from_value(r).unwrap();
    let other=gb_tools::build_asset(&r,&gb_tools::BuildOptions{clips:Some(vec!["idle".into()]),..opts}).unwrap();
    let rule=&other.report["authoredContracts"]["deformations"]["rules"][0];
    assert_eq!(rule["status"],"not tested");
    assert_eq!(rule["pass"],Value::Null);
    assert_eq!(rule["reason"],"clip not built");
}
