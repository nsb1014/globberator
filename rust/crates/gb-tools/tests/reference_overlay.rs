mod common;
#[path = "common/bodies.rs"]
mod bodies;
use gb_core::{math::*,Recipe};
use gb_render::Image;
use serde_json::{json,Value};
use std::path::{Path,PathBuf};

fn image(dir:&Path,name:&str,w:usize,h:usize)->PathBuf{
    let p=dir.join(name);
    let mut img=Image::new(w,h,[230,220,210]);
    img.fill(w/4,h/4,w/2,h/2,[34,45,56]);
    img.save(&p).unwrap();p
}
fn cli(report:&Path,image:&Path,view:&str,time:Option<&str>,out:&Path)->anyhow::Result<Value>{
    let mut args=vec!["reference","overlay","--fit",report.to_str().unwrap(),"--image",image.to_str().unwrap(),"--view",view,"--out",out.to_str().unwrap()];
    if let Some(t)=time{args.extend(["--time",t]);}
    common::cli(&args)
}
fn seed()->Value{
    let mut r=gb_tools::ops::new_recipe("overlay_control","blank").unwrap();
    r["scale"]=json!({"metersPerUnit":0.8});
    r["clay"]["voxel"]=json!(0.018);
    r["skeleton"]=json!({"joints":[
        {"id":"a","parent":"chest","at":[0.18,0.02,0.03],"constraint":{"type":"hinge","axis":[0,0,1],"min":-35,"max":35}},
        {"id":"a_tip","parent":"a","at":[0.17,-0.08,0.04]}
    ]});
    r["motion"]=json!({"fps":30,"include":["act"],"clips":{"act":{"from":"rest","length":0.5,"loop":false,"ground":false,
        "tracks":{"bone:a.rotation":[[0,0,0,0],[0.5,0,0,0]]}}}});
    r
}

#[test]
fn frozen_flipped_rest_overlay_uses_real_measurement_dimensions(){
    let dir=common::scratch("overlay-rest");let png=image(&dir,"source.png",360,220);
    let original=common::digest(&png);
    let spec=json!({"image":png,"view":"side","flipX":true,"mask":{"mode":"dark"},"baseline":["hip","rib"],
        "landmarks":{"hip":[70,100],"rib":[200,100],"elbow":[205,146]}});
    let measure=gb_tools::silhouette::measure(&spec).unwrap();assert_eq!(measure["size"],json!([360,220]));
    common::write_json(&dir.join("measure.json"),&measure);
    common::write_json(&dir.join("spec.json"),&json!({"mode":"pivot","assembled":true,"views":[{"measurement":"measure.json","baseline":["pelvis","chest"],"targets":{"a_tip":"elbow"}}]}));
    let r=Recipe::from_value(seed()).unwrap();
    let report=gb_tools::rig_fit::fit(&r,&dir.join("spec.json"),&dir.join("fit")).unwrap();
    assert_eq!(report["sources"][0]["imageSize"],json!([360,220]));
    let report_path=dir.join("fit/fit.json");let report_digest=common::digest(&report_path);
    let out=dir.join("annotated.png");let start=std::time::Instant::now();let v=cli(&report_path,&png,"side",None,&out).unwrap();
    println!("saved flipped rest overlay: {:.3}ms",start.elapsed().as_secs_f64()*1000.);
    assert_eq!(v["sourceImageSize"],json!([360,220]));assert_eq!(v["outputImageSize"],json!([360,268]));
    assert_eq!(v["evaluation"],"draft and assembled rest");
    let row=&v["points"][0];assert_eq!(row["landmark"],"elbow");assert_eq!(row["bone"],"a_tip");
    assert_eq!(row["target"]["positionPx"],json!([205.,146.]));
    let after: [f64;2]=serde_json::from_value(row["candidate"]["positionPx"].clone()).unwrap();
    assert!((after[0]-205.).abs()<1e-6&&(after[1]-146.).abs()<1e-6,"{after:?}");
    let assembled:[f64;2]=serde_json::from_value(row["assembled"]["positionPx"].clone()).unwrap();
    // This fixture pins the fitted tip, so its actual and draft projection
    // coincide; the overlay must still attach an actual, not inferred point.
    assert!((assembled[0]-205.).abs()<1e-6&&(assembled[1]-146.).abs()<1e-6);
    let s=&report["sources"][0];let b:V3=serde_json::from_value(report["observations"][0]["before"].clone()).unwrap();
    let p:V3=serde_json::from_value(s["origin"].clone()).unwrap();let scale=s["unitsPerPixel"].as_f64().unwrap();
    let prior:[f64;2]=serde_json::from_value(row["prior"]["positionPx"].clone()).unwrap();
    // +Z goes right on the flipped side; Y up maps to lower pixel rows.
    assert!((prior[0]-(70.+(b[2]-p[2])/scale)).abs()<1e-6);
    assert!((prior[1]-(100.-(b[1]-p[1])/scale)).abs()<1e-6);
    let bytes=std::fs::read(&out).unwrap();let (w,h,px)=Image::load_png(&bytes).unwrap();
    assert_eq!([w,h],[360,268]);assert_eq!(&px[..4],&[230,220,210,255]); // original background unchanged away from annotation
    assert_eq!(common::digest(&png),original);assert_eq!(common::digest(&report_path),report_digest);
    let d=common::digest(&out);
    let e=cli(&report_path,&png,"0",None,&out).unwrap_err();
    let diag=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((diag.code,diag.path.as_str()),("overlay.outputExists","--out"));
    assert_eq!(diag.received,Some(json!(out.display().to_string())));
    assert_eq!(common::digest(&out),d);
    let wrong=image(&dir,"wrong.png",220,360);
    let e=cli(&report_path,&wrong,"side",None,&dir.join("bad.png")).unwrap_err();
    let diag=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((diag.code,diag.path.as_str()),("image.pngDimensions","/image/dimensions"));
    assert_eq!(diag.received,Some(json!([220,360])));assert_eq!(diag.allowed["const"],json!([360,268]));
    assert!(!dir.join("bad.png").exists());
    assert!(cli(&report_path,&png,"side",Some("0"),&dir.join("bad.png")).is_err());
    assert!(cli(&report_path,&png,"missing",None,&dir.join("bad.png")).is_err());
    let mut bad=report.clone();bad["observations"][0]["before"]=json!([1.,"invalid",2.]);
    common::write_json(&dir.join("bad.json"),&bad);
    let e=cli(&dir.join("bad.json"),&png,"side",None,&dir.join("bad.png")).unwrap_err();
    let diag=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((diag.code,diag.path.as_str()),("overlay.coordinate","/before/1"));assert_eq!(diag.received,Some(json!("invalid")));
    assert!(!dir.join("bad.png").exists());
    bad=report.clone();bad["sources"][0]["imageSize"]=Value::Null;
    common::write_json(&dir.join("bad.json"),&bad);
    assert!(cli(&dir.join("bad.json"),&png,"side",None,&dir.join("bad.png")).is_err());
    // Out-of-frame points remain report coordinates, never fake edge markers.
    bad=report;bad["observations"][0]["pixel"]=json!([-20.,50.]);
    common::write_json(&dir.join("outside.json"),&bad);
    let v=cli(&dir.join("outside.json"),&png,"0",None,&dir.join("outside.png")).unwrap();
    assert_eq!(v["points"][0]["target"]["status"],"outside");
    assert_eq!(v["points"][0]["target"]["positionPx"],json!([-20.,50.]));
}

#[test]
fn calibrated_motion_report_overlays_exact_observations_only(){
    let dir=common::scratch("overlay-motion");let png=image(&dir,"source.png",360,220);
    let r=seed();let mut target=r.clone();
    target["motion"]["clips"]["act"]["tracks"]["bone:a.rotation"]=json!([[0,0,0,0],[0.5,0,0,12]]);
    let built=gb_tools::build_asset(&Recipe::from_value(target).unwrap(),&gb_tools::BuildOptions{
        texture:64,ao_rays:2,triangles:vec![6000,3000],..Default::default()}).unwrap();
    assert_eq!(built.report["validation"]["errors"],0);
    let gl=gb_render::scene::GlbAsset::load(&built.glb).unwrap();
    let floor=built.report["groundShift"].as_f64().unwrap()*0.8;
    let cam=json!({"projection":"orthographic","imageSize":[360,220],"originM":[0,0,3],"right":[1,0,0],"down":[0,-1,0],
        "forward":[0,0,-1],"cx":110.,"cy":180.,"pxPerM":[120.,100.]});
    let samples:Vec<_>=[0.,0.5].into_iter().map(|t|{
        let p=gl.joint_transforms(Some("act"),t).unwrap().into_iter().find(|n|n.name=="a_tip").unwrap().position;
        // Normalized input is converted to actual saved pixels by the fitter.
        let xy=[(110.+120.*p[0])/360.,(180.-100.*(p[1]-floor))/220.];
        json!({"time":t,"views":{"front":{"tip":{"position":xy,"sigmaPx":1.},"hidden":null}}})
    }).collect();
    let obs=json!({"units":"normalized","frame":"recipeWorld","clip":"act","interval":[0.,0.5],"rotations":["a"],
        "landmarks":{"tip":{"bone":"a_tip"},"hidden":{"bone":"a"}},"cameras":{"front":cam},"samples":samples});
    let obs_path=dir.join("obs.json");common::write_json(&obs_path,&obs);
    let result=gb_tools::landmark_fit::command(&Recipe::from_value(r).unwrap(),&obs_path,&dir.join("fit")).unwrap();
    let report=dir.join("fit/landmark_fit.json");let out=dir.join("overlay.png");
    let start=std::time::Instant::now();let v=cli(&report,&png,"front",Some("0.5"),&out).unwrap();
    println!("saved calibrated motion overlay: {:.3}ms",start.elapsed().as_secs_f64()*1000.);
    let actual=result["observations"][1]["landmarks"].as_array().unwrap().iter().find(|r|r["landmark"]=="tip").unwrap();
    let row=v["points"].as_array().unwrap().iter().find(|r|r["landmark"]=="tip").unwrap();
    assert_eq!(row["target"]["positionPx"],actual["targetPx"]);assert_eq!(row["prior"]["positionPx"],actual["beforePx"]);
    assert_eq!(row["candidate"]["positionPx"],actual["afterPx"]);assert_eq!(row["bone"],"a_tip");
    let missing=v["points"].as_array().unwrap().iter().find(|r|r["landmark"]=="hidden").unwrap();
    assert_eq!(missing["candidate"]["status"],"missing");assert!(missing["candidate"]["positionPx"].is_null());
    assert_eq!(v["candidateWritten"],result["candidateWritten"]);
    let e=cli(&report,&png,"front",Some("0.25"),&dir.join("bad.png")).unwrap_err();
    let diag=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((diag.code,diag.path.as_str()),("overlay.observedTime","--time"));assert_eq!(diag.received,Some(json!(0.25)));
    assert!(diag.allowed["enum"].as_array().unwrap().contains(&json!(0.5)));
    assert!(cli(&report,&png,"front",None,&dir.join("bad.png")).is_err());
    assert!(!dir.join("bad.png").exists());
    let mut not_written=result;not_written["candidateWritten"]=json!(false);
    common::write_json(&dir.join("not-written.json"),&not_written);
    let v=cli(&dir.join("not-written.json"),&png,"front",Some("0.5"),&dir.join("evaluated.png")).unwrap();
    assert_eq!(v["candidateWritten"],false);
}


// This is the independently assembled construction fixture from rig_fit's
// unit test, with actual picture dimensions. Its automatic root pivot moves
// substantially: the assembled report/blue point must not copy the draft.
#[test]
fn assembled_overlay_exposes_real_shifted_construction_pivot(){
    let dir=common::scratch("overlay-constructed");let png=image(&dir,"source.png",1040,520);
    let measurement=gb_tools::silhouette::measure(&json!({"image":png,"view":"side","flipX":true,"mask":{"mode":"dark"},
        "baseline":["hip","rib"],"landmarks":{"hip":[0,0],"rib":[750,0],"shoulder":[800,80],"elbow":[690,300]}})).unwrap();
    common::write_json(&dir.join("measure.json"),&measurement);
    common::write_json(&dir.join("spec.json"),&json!({"mode":"construct","mirror":true,"assembled":true,
        "views":[{"measurement":"measure.json","baseline":["pelvis","chest"],"targets":{"fore_upper_R":"shoulder","fore_lower_R":"elbow"}}]}));
    let recipe=Recipe::from_value(bodies::walker("overlay_construct")).unwrap();
    let report=gb_tools::rig_fit::fit(&recipe,&dir.join("spec.json"),&dir.join("fit")).unwrap();
    let joint=report["observations"].as_array().unwrap().iter().find(|p|p["bone"]=="fore_upper_R").unwrap();
    let delta:V3=serde_json::from_value(joint["assemblyDelta"].clone()).unwrap();
    assert!(len(delta)>0.01,"actual automatic pivot moved, not merely copied: {delta:?}");
    let out=dir.join("annotated.png");let start=std::time::Instant::now();
    let v=cli(&dir.join("fit/fit.json"),&png,"side",None,&out).unwrap();
    let q=v["points"].as_array().unwrap().iter().find(|r|r["bone"]=="fore_upper_R").unwrap();
    let a:[f64;2]=serde_json::from_value(q["candidate"]["positionPx"].clone()).unwrap();
    let b:[f64;2]=serde_json::from_value(q["assembled"]["positionPx"].clone()).unwrap();
    assert!((a[0]-b[0]).hypot(a[1]-b[1])>10.);
    assert_eq!(q["assembled"]["status"],"visible");
    println!("assembled root shift {:.3} recipe units, projected draft/actual separation {:.3}px, saved overlay {:.3}ms",len(delta),
        (a[0]-b[0]).hypot(a[1]-b[1]),start.elapsed().as_secs_f64()*1000.);
}
