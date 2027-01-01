//! A real authored compression rule is measured on a valid exported build. A selected
//! overlap picture is not an evaluation of that unrelated declaration.
mod common;
#[path="common/bodies.rs"]
mod bodies;
use common::{scratch,write_json,cli};
use serde_json::{json,Value};

#[test]
fn authored_compression_is_reported_but_overlap_view_does_not_claim_it() {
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
    assert!(built.report["authoredContracts"]["violations"].as_array().unwrap().iter().any(|v|
        v["code"]=="deformation.declared"&&v["path"]=="/expectations/deformations/0"));
    let out=dir.join("published");
    let exported=cli(&["build",path.to_str().unwrap(),"--lods","6000,2500,1200","--texture","256","--ao-rays","4",
        "--out",out.to_str().unwrap()]).unwrap();
    common::assert_published_integrity(&exported);
    assert!(std::path::Path::new(exported["glb"].as_str().unwrap()).is_file());
    assert!(exported.get("authoredContracts").is_none(),"{exported}");
    let miss=exported["authoredMisses"].as_array().unwrap().iter().find(|v|
        v["code"]=="deformation.declared"&&v["path"]=="/expectations/deformations/0").unwrap();
    assert_eq!(miss["detail"]["rule"]["status"],"failed");
    assert_eq!(miss["detail"]["rule"]["pass"],false);
    assert!(miss["detail"]["event"]["declaration"]["measured"].as_f64().unwrap()>0.25,"{miss}");
    let full=common::read_json(std::path::Path::new(exported["report"].as_str().unwrap()));
    let saved=&full["authoredContracts"]["deformations"];
    assert_eq!(saved["rules"][0]["status"],"failed");
    assert_eq!(saved["rules"][0]["pass"],false);
    assert_eq!(saved["rules"][0]["clip"],"walk");
    assert_eq!(saved["rules"][0]["bone"],"fore_upper_L");
    assert!(saved["events"].as_array().unwrap().iter().any(|e|e["declaration"]["index"]==0&&
        e["declaration"]["measured"].as_f64().unwrap()>0.25),"{saved}");
    assert!(full["authoredContracts"]["violations"].as_array().unwrap().iter().any(|v|
        v["code"]=="deformation.declared"&&v["path"]=="/expectations/deformations/0"));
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

#[test]
fn undeclared_deformations_have_no_contract_report() {
    let r = bodies::walker("no deformation declarations");
    let recipe = gb_core::Recipe::from_value(r).unwrap();
    let opts = gb_tools::BuildOptions { triangles: vec![3000], texture: 64, ao_rays: 4, ..Default::default() };
    let built = gb_tools::build_asset(&recipe, &opts).unwrap();
    assert!(built.report["authoredContracts"].get("deformations").is_none(), "{}", built.report["authoredContracts"]);
}
