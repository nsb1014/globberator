//! The two public review regressions: rank the real moving overlap before
//! baseline contact/estimated depth, and print each clipping finding once.
mod common;
use common::{cli,read_json,scratch,write_json};
use serde_json::{json,Value};
use std::path::Path;

fn rank_recipe() -> Value {
    let mut r=gb_tools::ops::new_recipe("rank","blank").unwrap();
    r["scale"]=json!({"metersPerUnit":1});
    r["clay"]["voxel"]=json!(0.02);
    let part=|name:&str,offset:[f64;3],shape:Value| json!({
        "uid":name,"part":"prims","surface":"separate","orient":"native",
        "mount":{"bind":["r0","r1",0.5]},"params":{"offset":offset,"shapes":[shape]}
    });
    let ball=|name,offset| part(name,offset,json!({"type":"ellipsoid","center":[0,0,0],"radii":[0.1,0.1,0.1]}));
    let sheet=gb_parts::mesh_shape::MeshShape {
        verts:vec![[-0.5,0.,-0.12],[-0.5,0.,0.12],[0.5,0.,-0.12],[0.5,0.,0.12],[0.,0.,0.]],
        tris:vec![[0,1,4],[1,3,4],[3,2,4],[2,0,4]]
    }.to_json();
    r["parts"]=json!([ball("rest_a",[0.6,0.,0.]),ball("rest_b",[0.68,0.,0.]),
        ball("move_a",[-0.6,0.,0.]),ball("move_b",[-0.86,0.,0.]),
        ball("sheet_ball",[0.,0.7,0.]),part("sheet",[0.,0.7,0.],json!({"type":"mesh","keep":true,"mesh":sheet}))]);
    r["rig"]["constraints"]=json!({"move_a":{"translation":[[-0.12,0],[0,0],[0,0]]}});
    r["motion"]=json!({"include":["slide"],"clips":{"slide":{"from":"rest","length":1,"loop":false,
        "ground":false,"tracks":{"bone:move_a.translation":[[0,0,0,0],[0.5,-0.12,0,0],[1,-0.12,0,0]]}}}});
    r
}
fn n(v:&Value) -> f64 {v.as_f64().unwrap_or_else(||panic!("not a number: {v}"))}

#[test]
fn broad_scan_prioritizes_real_motion_without_dropping_rest_or_estimated_pairs() {
    let dir=scratch("review-priority");
    let mut recipe=rank_recipe();
    let recipe_file=dir.join("rank.json");write_json(&recipe_file,&recipe);
    let build=dir.join("rank-built");
    let built=cli(&["build",recipe_file.to_str().unwrap(),"--clips","slide","--lods","6000","--texture","128","--out",build.to_str().unwrap()]).unwrap();
    let file=built["glb"].as_str().unwrap();
    let out=dir.join("rank-review");
    let report=cli(&["motion","touch",file,"--recipe",recipe_file.to_str().unwrap(),"--clips","slide","--lod","0","--out",out.to_str().unwrap()]).unwrap();
    let rows=report["pairs"].as_array().unwrap();
    assert_eq!(rows.len(),2,"{report}");
    let saved=read_json(Path::new(report["report"].as_str().unwrap()));
    let estimates=saved["estimates"].as_array().unwrap();
    assert_eq!(report["reviewCounts"]["estimates"],1);
    assert!(report.get("estimates").is_none());
    assert_eq!(estimates.len(),1,"{report}");
    for (row,(names,priority)) in rows.iter().chain(estimates).zip([
        (["move_a","move_b"],"newOrWorsened"),
        (["rest_a","rest_b"],"existing"),
        (["sheet_ball","sheet"],"estimate")
    ]) {
        assert_eq!(row["between"],json!(names),"{row}");
        assert_eq!(row["reviewPriority"],priority,"{row}");
    }
    assert!(n(&rows[0]["worst"]["depthM"])>0.04 && rows[0]["worst"]["crosses"]==true);
    assert!(n(&rows[0]["worst"]["placesInside"])>0.);
    assert_eq!(rows[0]["worsenedByM"],rows[0]["worst"]["depthM"]);
    assert!(rows[0].get("atRestM").is_none());
    assert!(n(&rows[1]["atRestM"])>n(&rows[0]["worst"]["depthM"]));
    assert_eq!(rows[1]["worsenedByM"],0.);
    assert!(rows.iter().all(|row|row["worst"].get("estimate").is_none()));
    assert!(n(&estimates[0]["worst"]["depthM"])>n(&rows[1]["worst"]["depthM"]));
    assert!(estimates[0]["worst"]["estimate"].as_str().unwrap().contains("sheet"));
    assert!(report["estimateNote"].as_str().unwrap().contains("not verified inside"));
    assert_eq!(report["asMeant"],false);
    assert!(Path::new(report["sheet"].as_str().unwrap()).is_file());
    // Saved JSON deliberately prints integral floats as integers. Compare the
    // exact same numeric values, row order and witnesses in that format.
    let normalized=gb_tools::jsfmt::normalize(report.clone());
    assert_eq!(saved["pairs"],normalized["pairs"]);
    assert_eq!(saved["estimates"].as_array().unwrap().len(),1);
    assert_eq!(saved["lods"],normalized["lods"]);
    let like=cli(&["motion","touch",file,"--recipe",recipe_file.to_str().unwrap(),"--like",report["report"].as_str().unwrap()]).unwrap();
    // A receipt remeasures both lists by name, retaining the existing named-pair
    // result format. Old broad receipts put all rows in pairs.
    assert_eq!(like["pairs"].as_array().unwrap().len(),3);
    assert_eq!(like["comparison"].as_array().unwrap().len(),3);
    assert!(like["comparison"].as_array().unwrap().iter().any(|p|p["between"]==json!(["sheet_ball","sheet"])));
    assert!(like["pairs"].as_array().unwrap().iter().all(|p| p.get("reviewPriority").is_none()));
    assert!(like.get("estimates").is_none());
    let mut old=saved.clone();
    let old_estimates=old.as_object_mut().unwrap().shift_remove("estimates").unwrap();
    old["pairs"].as_array_mut().unwrap().extend(old_estimates.as_array().unwrap().iter().cloned());
    let old_file=dir.join("old-touch.json");write_json(&old_file,&old);
    let again=cli(&["motion","touch",file,"--recipe",recipe_file.to_str().unwrap(),"--like",old_file.to_str().unwrap()]).unwrap();
    assert_eq!(again["pairs"],like["pairs"]);
    assert_eq!(again["comparison"],like["comparison"]);
    let named=cli(&["motion","touch",file,"--between","rest_a,rest_b","--between","move_a,move_b"]).unwrap();
    assert_eq!(named["pairs"][0]["between"],json!(["rest_a","rest_b"]));
    assert_eq!(named["pairs"][1]["between"],json!(["move_a","move_b"]));
    assert!(named["pairs"].as_array().unwrap().iter().all(|p| p.get("reviewPriority").is_none()));
    let named_estimate=cli(&["motion","touch",file,"--between","sheet_ball,sheet"]).unwrap();
    assert!(named_estimate.get("estimates").is_none());
    assert_eq!(named_estimate["pairs"][0]["between"],json!(["sheet_ball","sheet"]));
    assert!(named_estimate["pairs"][0]["worst"]["estimate"].is_string());
    let err=cli(&["motion","touch",file,"--between","rest_a,rest_b","move_a,move_b"]).unwrap_err().to_string();
    assert!(err.contains("repeat --between A,B --between C,D"),"{err}");

    // A forbidden rest overlap or excessive declared press is an actual
    // violation, even if it was equally bad at rest. It outranks the lesser
    // genuine moving overlap by its actual byM.
    for (kind,limit,wrong) in [("clear",json!({"gap":0}),"goes in"),("press",json!({"depth":0.01}),"too deep")] {
        let mut row=json!({"between":["rest_a","rest_b"],"as":kind});
        row.as_object_mut().unwrap().extend(limit.as_object().unwrap().clone());
        recipe["motion"]["touches"]=json!([row]);
        write_json(&recipe_file,&recipe);
        let authored=cli(&["motion","touch",file,"--recipe",recipe_file.to_str().unwrap()]).unwrap();
        let first=&authored["pairs"][0];
        assert_eq!(first["between"],json!(["rest_a","rest_b"]),"{authored}");
        assert_eq!(first["reviewPriority"],"authoredViolation");
        assert_eq!(first["worst"]["wrong"],wrong);
        assert!(n(&first["worst"]["byM"])>n(&authored["pairs"][1]["worsenedByM"]));
        assert!(first.get("worsenedByM").is_none());
        assert_eq!(authored["pairs"].as_array().unwrap().len(),2);
        assert_eq!(authored["reviewCounts"]["estimates"],1);
        assert!(authored.get("estimates").is_none());
    }
}

#[test]
fn visible_check_lists_fold_overlap_events_once_but_keeps_raw_evidence() {
    let dir=scratch("review-printed-overlap");
    let mut recipe=read_json(&common::fixture_dir().join("bodies/walker.json"));
    recipe.as_object_mut().unwrap().remove("expectations");
    recipe["clay"]["voxel"]=json!(0.025);
    recipe["motion"]=json!({"fps":10,"include":["fold"],"clips":{"fold":{"from":"rest","length":1,
        "loop":false,"ground":false,"tracks":{"bone:hind_upper_L.rotation":[[0,0,0,0],[0.5,-80,0,0],[1,-80,0,0]]}}}});
    let p=dir.join("walker.json");write_json(&p,&recipe);
    let out=dir.join("checked");
    let checked=cli(&["check",p.to_str().unwrap(),"--only","overlap","--fresh","--out",out.to_str().unwrap(),
        "--voxel",".025","--lods","3500,1500","--texture","128","--ao-rays","2"]).unwrap();
    let saved=read_json(Path::new(checked["report"].as_str().unwrap()));
    let flags:Vec<_>=saved["flags"].as_array().unwrap().iter().filter(|f| f["source"]=="clipping").collect();
    assert_eq!(flags.len(),2,"{checked}");
    assert_eq!(flags[0]["between"],json!(["body","hind_L"]));
    assert_eq!(flags[1]["between"],json!(["fore_L","hind_L"]));
    assert!(n(&flags[0]["depth"])>n(&flags[1]["depth"]));
    assert!(flags.iter().all(|f| f["peakTime"]==0.5));
    // A concise answer lists actionable overlap evidence once, worst-first;
    // the complete clip measurements and witnesses stay in the report.
    assert!(checked.get("diagnostics").is_none() && checked.get("flags").is_none());
    let findings=checked["findings"].as_array().unwrap();
    let at=|other:&str| findings.iter().position(|f|{
        let where_=f["where"].to_string();
        where_.contains(other)&&where_.contains("hind_L")&&where_.contains("fold")
    }).expect("actionable overlap location");
    assert!(at("body")<at("fore_L"),"{findings:?}");
    for f in [ &findings[at("body")], &findings[at("fore_L")] ] {
        assert!(matches!(f["severity"].as_str(),Some("warning"|"error")));
        for key in ["what","where","howBad","fix"] {assert!(f[key].as_str().is_some_and(|s|!s.is_empty()),"{f}");}
    }
    let clip=&saved["diagnostics"]["clipping"]["clips"]["fold"];
    assert!(clip["exportedReview"]["coverage"].is_array());
    let events=saved["diagnostics"]["clipping"]["clips"]["fold"]["events"].as_array().unwrap();
    assert_eq!(events.len(),2);
    for (event,flag) in events.iter().zip(flags) {
        for key in ["depth","between","peakTime","kind"] { assert_eq!(event[key],flag[key]); }
        assert!(event["witnesses"].is_array());
    }
    assert_ne!(saved["checks"]["overlap"]["result"],"not run");
    assert_eq!(saved["gates"]["pass"],checked["pass"]);
}
