//! Optional fluid loads on procedural controls. No reference assets or GLB
//! fixtures: analytic controls are in gb-physics::fluid.
mod common;
#[path="common/bodies.rs"] mod bodies;
use common::{cli,scratch,write_json};
use gb_core::math::*;
use serde_json::{json,Value};
use std::path::{Path,PathBuf};

fn number(v:&Value)->f64 {v.as_f64().unwrap_or_else(||panic!("{v} is not a number"))}
fn vec(v:&Value)->V3 {std::array::from_fn(|i|number(&v[i]))}
fn near(a:f64,b:f64,t:f64){assert!((a-b).abs()<t,"{a} != {b}");}
fn run(dir:&Path,r:&Value,clip:&str,more:&[&str])->anyhow::Result<Value>{
    run_medium(dir,r,clip,"water",more)
}
fn run_medium(dir:&Path,r:&Value,clip:&str,medium:&str,more:&[&str])->anyhow::Result<Value>{
    let p=dir.join("r.json");
    write_json(&p,r);
    let before=std::fs::read(&p)?;
    let mut args=vec!["motion","fluid",p.to_str().unwrap(),"--clip",clip,"--medium",medium,"--columns","48","--voxel","0.028"];
    args.extend(more);
    let result=cli(&args);
    assert_eq!(std::fs::read(&p)?,before,"analysis changed the recipe");
    result
}
fn rest()->Value{
    let mut r=gb_tools::ops::new_recipe("fluid-control","blank").unwrap();
    r["scale"]=json!({"metersPerUnit":1.0});
    r["motion"]=json!({"fps":8,"include":["act"],"clips":{"act":{"length":1,"loop":false,"ground":false,"tracks":{"bone:pelvis.translation":[[0,0,0,0],[1,0,0,0]]}}}});
    r
}

#[test]
fn neutral_light_and_heavy_volumes_get_the_same_buoyancy_and_scale_cubically() {
    let base=rest();
    let calc=|density:f64,scale:f64| {
        let mut r=base.clone();
        r["physics"]=json!({"density":density});
        r["scale"]=json!({"metersPerUnit":scale});
        run(&scratch("fluid-volume"),&r,"act",&["--normal","0","--tangent","0"]).unwrap()
    };
    let (neutral,light,heavy,large)=(calc(1000.0,1.0),calc(500.0,1.0),calc(2000.0,1.0),calc(1000.0,2.0));
    for (r,share) in [(&neutral,1.0),(&light,2.0),(&heavy,0.5),(&large,1.0)] {
        assert_eq!(r["mass"]["buoyancyAvailable"],true,"{}",r["mass"]);
        near(number(&r["meanUpwardWeightShare"]),share,1e-9);
        near(number(&r["pressure"]["mostN"]["magnitude"]),0.0,1e-12);
        assert!(r["unaccounted"]["samples"].as_u64().unwrap()>0,"{}",r["unaccounted"]);
    }
    let force=|r:&Value|number(&r["buoyancy"]["meanN"][1]);
    near(force(&neutral),force(&light),1e-9);
    near(force(&neutral),force(&heavy),1e-9);
    near(force(&large)/force(&neutral),8.0,1e-9);
}

#[test]
fn explicit_travel_and_opposite_current_have_the_same_relative_panel_load() {
    let r=rest();
    let moving=run(&scratch("fluid-velocity"),&r,"act",&["--in-place","--velocity","0,0,2","--from","0.17","--to","0.63"]).unwrap();
    let current=run(&scratch("fluid-current"),&r,"act",&["--in-place","--flow","0,0,-2","--from","0.17","--to","0.63"]).unwrap();
    let a=vec(&moving["pressure"]["meanN"]);let b=vec(&current["pressure"]["meanN"]);
    assert!(a[2] < -1.0&&len(sub(a,b))<1e-6*len(a),"moving {a:?}, current {b:?}");
    assert!(number(&moving["pressure"]["meanBodyPowerW"])<number(&current["pressure"]["meanBodyPowerW"]));
    near(number(&moving["interval"]["fromS"]),0.17,1e-12);
    near(number(&moving["interval"]["toS"]),0.63,1e-12);
    assert_eq!(moving["travel"]["mode"],"supplied in-place travel");
    // Per-bone and per-region pressure attribution each sums to the one whole load.
    for key in ["bones","regions"] {
        let rows=moving[key].as_array().unwrap();
        let v=rows.iter().fold([0.0;3],|p,r|add(p,vec(if key=="bones"{&r["pressure"]["meanN"]}else{&r["meanN"]})));
        assert!(len(sub(v,a))<1e-6*len(a),"{key} {v:?} vs {a:?}");
    }
}

#[test]
fn a_moving_fin_pushes_in_place_and_a_second_free_clip_uses_its_recorded_journey() {
    let mut moving=common::seal();
    moving["motion"]["fps"]=12.into();
    // Compare the authored paddle against truly still water/body geometry,
    // not an unrelated stock idle curve that moves the trunk in both.
    moving["motion"]["clips"]["press"]["from"]=json!("rest");
    let mut still=moving.clone();
    still["motion"]["clips"]["press"]["tracks"]=json!({});
    let get=|r:&Value|run(&scratch("fluid-paddle"),r,"press",&["--in-place","--from","0.4","--to","0.8"]).unwrap();
    let (m,s)=(get(&moving),get(&still));
    let peak=|r:&Value|number(&r["pressure"]["mostN"]["magnitude"]);
    assert!(peak(&m)>2.0*peak(&s).max(0.01),"moving {}, still {}",peak(&m),peak(&s));
    // An authored in-place swimming loop has no recorded journey.
    // External travel is supplied explicitly, not inferred from its name.
    let other=bodies::swimmer("fluid-free-loop");
    let local=run(&scratch("fluid-local-swim"),&other,"cruise",&["--from","0","--to","0.25"]).unwrap();
    assert_eq!(local["travel"]["mode"],"no recorded journey; local pose only");
    let e=run(&scratch("fluid-without-inplace"),&other,"cruise",&["--velocity","0,0,2","--from","0","--to","0.25"]).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str(),d.received.clone()),("fluid.velocityNeedsInPlace","--velocity",Some(json!([0.0,0.0,2.0]))));
    let swimming=run(&scratch("fluid-swim"),&other,"cruise",&["--in-place","--velocity","0,0,2","--from","0","--to","0.25"]).unwrap();
    assert!(peak(&swimming)>0.0);
    // Use an authored one-shot turn solely as a path-math control, explicitly
    // marking its interval free. This is not realistic flight; it exercises
    // recorded world translation/yaw independently of local articulation.
    let mut flyer=bodies::walker("fluid-air-path");
    flyer["motion"]["include"]=json!(["transition"]);
    flyer["motion"]["clips"]["transition"]=json!({"from":"rest","length":1,"loop":false,"ground":false,"rootMotion":[[0,0,0,0,0],[0.5,0.15,0,0.25,45],[1,0.45,0,0.35,90]]});
    let record=run_medium(&scratch("fluid-journey"),&flyer,"transition","air",&["--from","0","--to","0.25"]).unwrap();
    let local=run_medium(&scratch("fluid-local"),&flyer,"transition","air",&["--in-place","--from","0","--to","0.25"]).unwrap();
    assert_eq!(record["travel"]["mode"],"recorded clip journey");
    assert_eq!(local["travel"]["mode"],"supplied in-place travel");
    assert!(len(sub(vec(&record["pressure"]["meanN"]),vec(&local["pressure"]["meanN"])))>1e-5,"journey made no change");
}

#[test]
fn explicit_ground_even_between_keys_and_open_displacement_are_not_silently_treated_as_free() {
    let mut r=rest();
    r["motion"]["clips"]["act"]["ground"]=json!([[0.503,0.507]]);
    let e=run(&scratch("fluid-ground"),&r,"act",&["--from","0.49","--to","0.62"]).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("fluid.grounded","/motion/clips/act/ground"));
    assert_eq!(d.received.as_ref().unwrap()["interval"],json!([0.49,0.62]));assert_eq!(d.allowed["groundOverlap"],false);
    let clear=run(&scratch("fluid-free-interval"),&r,"act",&["--from","0.6","--to","0.9"]).unwrap();
    near(number(&clear["interval"]["fromS"]),0.6,1e-12);
    r["motion"]["clips"]["act"]["ground"]=json!(false);
    r["parts"]=json!([{"uid":"flag","part":"prims","orient":"native","mirror":false,
        "mount":{"bind":["r0","r1",0.5],"theta":90},
        "params":{"chain":[[0,0.1,0],[0,0.4,0]],"shapes":[{"type":"mesh","keep":true,"bone":0,
            "mesh":gb_parts::mesh_shape::MeshShape{verts:vec![[0.0,0.1,0.0],[0.1,0.4,0.0],[-0.1,0.4,0.0]],tris:vec![[0,1,2]]}.to_json()}]}}]);
    let open=run(&scratch("fluid-open"),&r,"act",&["--in-place","--velocity","0,0,1"]).unwrap();
    assert_eq!(open["mass"]["buoyancyAvailable"],false);
    assert!(open["mass"]["whyUnavailable"].to_string().contains("open skin"),"{}",open["mass"]);
    assert!(open["buoyancy"].is_null()&&open["unaccounted"].is_null()&&open["meanFluidN"].is_null());
    assert!(number(&open["pressure"]["mostN"]["magnitude"])>0.0);
}

#[test]
fn output_contains_interval_samples_and_options_fail_usefully() {
    let r=rest();let dir=scratch("fluid-report");
    let out:PathBuf=dir.join("report.json");
    let v=run(&dir,&r,"act",&["--out",out.to_str().unwrap()]).unwrap();
    let full=common::read_json(&out);
    let rows=full["samples"].as_array().unwrap();
    assert_eq!(rows.len(),v["interval"]["samples"].as_u64().unwrap() as usize);
    assert!(v.get("samples").is_none());
    assert!(rows.first().unwrap()["unaccountedN"].is_null()&&rows.last().unwrap()["unaccountedN"].is_null());
    assert!(rows[1]["unaccountedN"].is_array());
    for (args,code,path,received) in [
        (vec!["--velocity","1,0,0"],"fluid.velocityNeedsInPlace","--velocity",json!([1.0,0.0,0.0])),
        (vec!["--flow","0,1"],"fluid.vector","--flow",json!("0,1")),
        (vec!["--density","-2"],"fluid.density","--density",json!(-2.0)),
        (vec!["--normal","-1"],"fluid.coefficient","--normal",json!(-1.0)),
        (vec!["--from","0.8","--to","0.4"],"fluid.interval","--from/--to",json!([0.8,0.4])),
    ] {
        let e=run(&dir,&r,"act",&args).unwrap_err();
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str(),d.received.clone()),(code,path,Some(received)));
    }
    let e=run(&dir,&r,"act",&["--out",dir.join("r.json").to_str().unwrap()]).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("fluid.outputAlias","--out"));
}
