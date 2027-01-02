//! The former priority regressions now retain separate raw requested
//! measurements, including estimates and actual authored disagreements,
//! without a creative ranking or aggregate quality verdict.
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
fn broad_scan_retains_measured_pairs_and_separate_estimates_without_ranking() {
    let dir=scratch("review-raw-pairs");
    let mut recipe=rank_recipe();
    let recipe_file=dir.join("rank.json");write_json(&recipe_file,&recipe);
    let built=cli(&["build",recipe_file.to_str().unwrap(),"--clips","slide","--lods","6000","--texture","128",
        "--out",dir.join("built").to_str().unwrap()]).unwrap();
    let file=built["glb"].as_str().unwrap();
    let report=cli(&["motion","touch",file,"--recipe",recipe_file.to_str().unwrap(),"--clips","slide","--lod","0",
        "--out",dir.join("review").to_str().unwrap()]).unwrap();
    let saved=read_json(Path::new(report["report"].as_str().unwrap()));
    let rows=saved["pairs"].as_array().unwrap();let estimates=saved["estimates"].as_array().unwrap();
    assert_eq!(rows.len(),2,"{report}");assert_eq!(estimates.len(),1,"{report}");
    let find=|names:[&str;2]|rows.iter().find(|r|r["between"]==json!(names)).unwrap();
    let moved=find(["move_a","move_b"]);let rest=find(["rest_a","rest_b"]);
    assert!(n(&moved["worst"]["depthM"])>0.04&&moved["worst"]["crosses"]==true);
    assert!(moved["worst"]["places"].as_array().is_some_and(|p|!p.is_empty()));
    assert!(moved["atRestM"].as_f64().is_none_or(|v|v==0.));
    // A separated rest pair need not have a measured inside depth; do not
    // invent a zero baseline solely to calculate a change.
    if let Some(delta)=moved["depthChangeFromRestM"].as_f64(){
        assert!((delta-n(&moved["worst"]["depthM"])).abs()<0.0001,"{moved}");
    }
    assert!(n(&rest["atRestM"])>n(&moved["worst"]["depthM"]));
    assert!(n(&rest["depthChangeFromRestM"]).abs()<0.0001,"{rest}");
    assert!(rows.iter().all(|row|row["worst"].get("estimate").is_none()));
    assert_eq!(estimates[0]["between"],json!(["sheet_ball","sheet"]));
    assert!(n(&estimates[0]["worst"]["depthM"])>n(&rest["worst"]["depthM"]));
    assert!(estimates[0]["worst"]["estimate"].as_str().unwrap().contains("sheet"));
    assert!(report.get("asMeant").is_none()&&saved.get("asMeant").is_none());
    assert!(rows.iter().chain(estimates).all(|r|r.get("reviewPriority").is_none()&&r.get("next").is_none()));
    assert!(Path::new(report["sheet"].as_str().unwrap()).is_file());
    let normalized=gb_tools::jsfmt::normalize(report.clone());
    assert_eq!(saved["pairs"],normalized["pairs"]);assert_eq!(saved["lods"],normalized["lods"]);
    let like=cli(&["motion","touch",file,"--recipe",recipe_file.to_str().unwrap(),"--like",report["report"].as_str().unwrap()]).unwrap();
    assert_eq!(like["pairs"].as_array().unwrap().len(),3);
    assert_eq!(like["comparison"].as_array().unwrap().len(),3);
    assert!(like["comparison"].as_array().unwrap().iter().any(|p|p["between"]==json!(["sheet_ball","sheet"])));
    assert!(like["pairs"].as_array().unwrap().iter().all(|p|p.get("reviewPriority").is_none()));
    let mut old=saved.clone();let estimates=old.as_object_mut().unwrap().shift_remove("estimates").unwrap();
    old["pairs"].as_array_mut().unwrap().extend(estimates.as_array().unwrap().iter().cloned());
    let old_file=dir.join("old-touch.json");write_json(&old_file,&old);
    let again=cli(&["motion","touch",file,"--recipe",recipe_file.to_str().unwrap(),"--like",old_file.to_str().unwrap()]).unwrap();
    assert_eq!(again["pairs"],like["pairs"]);assert_eq!(again["comparison"],like["comparison"]);
    let named=cli(&["motion","touch",file,"--between","rest_a,rest_b","--between","move_a,move_b"]).unwrap();
    assert_eq!(named["pairs"][0]["between"],json!(["rest_a","rest_b"]));
    assert_eq!(named["pairs"][1]["between"],json!(["move_a","move_b"]));
    let named_estimate=cli(&["motion","touch",file,"--between","sheet_ball,sheet"]).unwrap();
    assert_eq!(named_estimate["pairs"][0]["between"],json!(["sheet_ball","sheet"]));
    assert!(named_estimate["pairs"][0]["worst"]["estimate"].is_string());
    let err=cli(&["motion","touch",file,"--between","rest_a,rest_b","move_a,move_b"]).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("touch.arguments","arguments"));
    assert_eq!(d.received,Some(json!([file,"move_a,move_b"])));
    assert_eq!(d.allowed,json!({"type":"array","minItems":1,"maxItems":1}));
    // An explicit input declaration remains distinct from raw measurements:
    // forbidden rest contact and excessive press still report their actual
    // disagreement, without giving them an automatic review rank.
    for (kind,limit,wrong) in [("clear",json!({"gap":0}),"goes in"),("press",json!({"depth":0.01}),"too deep")] {
        let mut row=json!({"between":["rest_a","rest_b"],"as":kind});row.as_object_mut().unwrap().extend(limit.as_object().unwrap().clone());
        recipe["motion"]["touches"]=json!([row]);write_json(&recipe_file,&recipe);
        let authored=cli(&["motion","touch",file,"--recipe",recipe_file.to_str().unwrap(),
            "--between","rest_a,rest_b","--between","move_a,move_b"]).unwrap();
        let first=&authored["pairs"][0];let move_row=&authored["pairs"][1];
        assert_eq!(first["between"],json!(["rest_a","rest_b"]));
        assert_eq!(first["worst"]["wrong"],wrong);
        assert!(n(&first["worst"]["byM"])>n(&move_row["worst"]["depthM"]));
        assert!(first.get("reviewPriority").is_none()&&first.get("next").is_none(),"{authored}");
    }
}

#[test]
fn both_fold_pairs_have_separate_actual_visual_measurements() {
    let dir=scratch("review-explicit-fold");
    let mut recipe=read_json(&common::fixture_dir().join("bodies/walker.json"));
    recipe.as_object_mut().unwrap().remove("expectations");
    recipe["clay"]["voxel"]=json!(0.025);
    recipe["motion"]=json!({"fps":10,"include":["fold"],"clips":{"fold":{"from":"rest","length":1,
        "loop":false,"ground":false,"tracks":{"bone:hind_upper_L.rotation":[[0,0,0,0],[0.5,-80,0,0],[1,-80,0,0]]}}}});
    let p=dir.join("walker.json");write_json(&p,&recipe);
    let built=cli(&["build",p.to_str().unwrap(),"--out",dir.join("built").to_str().unwrap(),
        "--voxel",".025","--lods","3500,1500","--texture","128","--ao-rays","2"]).unwrap();
    let mut depths=vec![];
    for names in [["body","hind_L"],["fore_L","hind_L"]] {
        let pair=names.join(",");let out=dir.join(names[0]);
        let r=cli(&["render","--glb",built["glb"].as_str().unwrap(),"--show","overlap","--between",&pair,
            "--lod","0","--clip","fold","--time","0.5","--size","160x120","--out",out.to_str().unwrap()]).unwrap();
        let s=&r["show"];assert_eq!(s["measurement"]["peakParts"],json!(names));
        let depth=n(&s["measurement"]["peakDepth"]);assert!(depth>0.,"{s}");depths.push(depth);
        assert_eq!(s["time"],0.5);assert_eq!(s["sampling"]["sampledCount"],1);
        assert!(s["measurement"]["peakWitness"]["source"]["triangle"].is_u64());
        assert!(s["measurement"]["peakWitness"]["target"]["triangle"].is_u64());
        assert!(r.get("findings").is_none()&&r.get("pass").is_none()&&s.get("pass").is_none());
        assert!(Path::new(r["contactSheet"].as_str().unwrap()).is_file());
    }
    assert!(depths[0]>depths[1],"body hit deeper than foreleg hit: {depths:?}");
}
