mod common;
use gb_core::{math::*, Recipe};
use serde_json::{json,Value};
use std::path::Path;

const BVH:&str="HIERARCHY
ROOT ns:joint{
 OFFSET 1 2 3
 CHANNELS 4 Zrotation Xposition Xrotation Yposition
 JOINT ns:joint {
  OFFSET 0 1 0
  CHANNELS 2 Yrotation Zposition
  End Site labelled { OFFSET 0 0 1 }
 }
 End Site { OFFSET 0 0 2 }
}
MOTION
Frames : 3
Frame Time: 0.125
0 0 0 0 0 0
45 1 45 1 45 1
90 2 90 3 90 2
";
fn mapping()->Value {
    json!({"source":{"metersPerUnit":0.1,"up":"+Z","forward":"-Y","handedness":"right","frame":"world","targetOriginM":[1,2,3]},
        "clip":"act","length":0.25,"rotations":["joint"],"rootTranslation":true,
        "landmarks":{"root":{"joint":0,"bone":"pelvis"},"child":{"joint":1,"bone":"joint"},"tip":{"joint":2,"bone":"joint","offsetM":[0.1,0,0]}}})
}
fn call(dir:&Path, bvh:&str, map:&Value, label:&str)->anyhow::Result<(Value,Value)> {
    let src=dir.join("source.bvh");let mp=dir.join("map.json");let out=dir.join(format!("{label}.json"));
    std::fs::write(&src,bvh)?;common::write_json(&mp,map);
    let a=common::digest(&src);let b=common::digest(&mp);
    let r=common::cli(&["motion","bvh-observations",src.to_str().unwrap(),"--map",mp.to_str().unwrap(),"--out",out.to_str().unwrap()]);
    assert_eq!(a,common::digest(&src));assert_eq!(b,common::digest(&mp));
    match r {Ok(r)=>Ok((r,common::read_json(&out))),Err(e)=>{assert!(!out.exists()||label=="world");Err(e)}}
}
fn v(a:&Value)->V3{serde_json::from_value(a.clone()).unwrap()}
fn near(a:&Value,b:V3){assert!(len(sub(v(a),b))<1e-9,"{a} != {b:?}");}

#[test]
fn hierarchy_order_signed_axes_and_relative_frame() {
    let d=common::scratch("bvh-ordered");
    let (r,o)=call(&d,BVH,&mapping(),"world").unwrap();
    let i=common::cli(&["motion","bvh-inspect",d.join("source.bvh").to_str().unwrap()]).unwrap();
    assert_eq!(i["nodes"].as_array().unwrap().len(),4);
    assert_eq!(i["nodes"][0]["name"],i["nodes"][1]["name"]);
    assert_eq!(i["nodes"][1]["parent"],0);assert_eq!(i["nodes"][2]["name"],"labelled");
    assert_eq!(i["nodes"][3]["endSite"],true);
    assert_eq!(i["nodes"][0]["channels"],json!(["Zrotation","Xposition","Xrotation","Yposition"]));
    assert_eq!(i["source"]["metersPerUnit"],Value::Null);assert_eq!(i["source"]["handedness"],Value::Null);
    assert_eq!(i["sampleSpanSeconds"],0.25);assert_eq!(i["nominalFrameDurationSeconds"],0.375);assert_eq!(i["sampleRateHz"].as_f64(),Some(8.));
    assert_eq!(o["frame"],"recipeWorld");assert_eq!(o["units"],"meters");
    near(&r["sourceRootTravelM"],[0.,0.3,-0.2]);
    near(&o["samples"][2]["points"]["root"]["position"],[1.1,2.6,2.6]);
    near(&o["samples"][2]["points"]["child"]["position"],[1.1,2.7,2.4]);
    near(&o["samples"][2]["points"]["tip"]["position"],[1.1,2.7,2.3]);
    assert_eq!(o["samples"][1]["time"],0.125);
    // Same source, explicitly remove translation but retain rotated End Site.
    let mut m=mapping();m["source"]["frame"]=json!("rootRelative");m["rootTranslation"]=json!(false);
    let (r,o)=call(&d,BVH,&m,"relative").unwrap();
    assert_eq!(r["observationsRetainRootTranslation"],false);
    near(&o["samples"][2]["points"]["root"]["position"],[1.,2.,3.]);
    near(&o["samples"][2]["points"]["tip"]["position"],[1.,2.1,2.7]);
    near(&r["sourceRootTravelM"],[0.,0.3,-0.2]);
    // Reflect the source coordinate convention and its rotation rule.
    let mut m=mapping();m["source"]["up"]=json!("+Y");m["source"]["forward"]=json!("+Z");m["source"]["handedness"]=json!("left");
    let (_,o)=call(&d,BVH,&m,"left").unwrap();
    near(&o["samples"][2]["points"]["root"]["position"],[0.9,2.,3.]);
    near(&o["samples"][2]["points"]["tip"]["position"],[0.9,2.3,2.9]);
}
#[test]
fn time_selection_and_malformed_inputs() {
    let d=common::scratch("bvh-malformed");
    let mut m=mapping();m["every"]=json!(9);
    let(r,o)=call(&d,BVH,&m,"stride").unwrap();assert_eq!(r["selectedFrames"],json!([0,2]));assert_eq!(o["samples"][1]["time"],0.25);
    m["frames"]=json!([1,2]);m["length"]=json!(1);assert!(call(&d,BVH,&m,"wrong-length").is_err());
    m["retime"]=json!(true);let(r,o)=call(&d,BVH,&m,"retime").unwrap();
    assert_eq!(r["sourceSampleSpanSeconds"],0.125);assert_eq!(o["samples"][1]["time"].as_f64(),Some(1.));
    for (label,bad) in [("too-few",BVH.replace("Frames : 3","Frames : 4")),("extra",format!("{BVH} 1")),
        ("channel",BVH.replace("Zrotation","Qrotation")),("duplicate",BVH.replace("Xrotation","Zrotation")),
        ("nan",BVH.replace("0.125","NaN")),("zero",BVH.replace("0.125","0")),("bad-offset",BVH.replace("OFFSET 1 2 3","OFFSET 1 NaN 3")),
        ("unclosed",BVH.replace("End Site { OFFSET 0 0 2 }","End Site { OFFSET 0 0 2"))] {
        assert!(call(&d,&bad,&mapping(),label).is_err(),"{label}");
    }
    for (label,key,val) in [("range","frames",json!([0,3])),("reversed","frames",json!([2,1])),("every","every",json!(0)),("offset","landmarks",json!({"bad":{"joint":99,"bone":"x"}})),("unknown","random",json!(true))]{
        let mut m=mapping();m[key]=val;assert!(call(&d,BVH,&m,label).is_err(),"{label}");
    }
    for (label,key,val) in [("units","metersPerUnit",json!(0)),("axis","up",json!("-Y")),("no-hand","handedness",json!(null)),("relative-root","frame",json!("rootRelative"))] {
        let mut m=mapping();m["source"][key]=val;assert!(call(&d,BVH,&m,label).is_err(),"{label}");
    }
    let mut m=mapping();m["source"].as_object_mut().unwrap().remove("metersPerUnit");assert!(call(&d,BVH,&m,"missing-unit").is_err());
    let large=BVH.split("MOTION").next().unwrap().to_string()+"MOTION\nFrames: 129\nFrame Time: 0.125\n"+&"0 0 0 0 0 0\n".repeat(129);
    let mut m=mapping();m["length"]=json!(16.);
    assert!(call(&d,&large,&m,"too-many-samples").is_err());
    m["every"]=json!(2);let(r,_)=call(&d,&large,&m,"sampled").unwrap();assert_eq!(r["sampleCount"],65);
    let compact=BVH.replace("Frames : 3","Frames:3").replace("Time: 0.125","Time:0.125");
    assert!(call(&d,&compact,&mapping(),"compact-colon").is_ok());
    // Shared MCP metadata and dispatch use the same native route.
    let args=json!({"action":"bvh-inspect","bvh":d.join("source.bvh")});
    gb_tools::actions::complete("motion",&args).unwrap();
    let argv=gb_tools::actions::to_argv("motion",&args).unwrap();
    assert_eq!(gb_tools::cmd::dispatch(&argv).unwrap()["frames"],3);
    let guide=gb_tools::guide::guide(Some("motion-fit#import-bvh-observations")).unwrap();
    assert!(guide.contains("rootRelative") && guide.contains("targetOriginM"));
    // A prior output is protected even if path is otherwise valid.
    let _=call(&d,BVH,&mapping(),"world").unwrap();assert!(call(&d,BVH,&mapping(),"world").is_err());
}

#[test]
fn actual_canonical_fitter_and_export() {
    let d=common::scratch("bvh-fit");
    let mut r=gb_tools::ops::new_recipe("bvh_fit","blank").unwrap();
    r["scale"]=json!({"metersPerUnit":0.8});r["clay"]["voxel"]=json!(0.018);
    r["skeleton"]=json!({"joints":[{"id":"hinge","parent":"chest","at":[0.2,0.02,0.03],"constraint":{"type":"hinge","axis":[0,0,1],"min":-35,"max":35}},
        {"id":"tip","parent":"hinge","at":[0.17,0.03,0.04]}]});
    r["motion"]=json!({"fps":60,"include":["act"],"clips":{"act":{"from":"rest","length":1.,"loop":false,"ground":false,"tracks":{}}}});
    let draft=gb_rig::asset::draft(&Recipe::from_value(r.clone()).unwrap()).unwrap();
    // Synthetic capture is constructed from bind geometry only. Its source
    // independent Euler motion is known, not generated by the solver.
    let pelvis=scale(sub(draft.bone("pelvis").unwrap().rest,[0.,draft.ground,0.]),0.8);
    let hinge=scale(sub(draft.bone("hinge").unwrap().rest,draft.bone("pelvis").unwrap().rest),0.8);
    let tip=scale(sub(draft.bone("tip").unwrap().rest,draft.bone("hinge").unwrap().rest),0.8);
    let p=|a:V3|format!("{} {} {}",a[0]*100.,a[1]*100.,a[2]*100.);
    let capture=format!("HIERARCHY ROOT capture {{ OFFSET {} CHANNELS 3 Xposition Yposition Zposition JOINT branch {{ OFFSET {} CHANNELS 1 Zrotation End Site {{ OFFSET {} }} }} }} MOTION Frames: 3 Frame Time: 0.5\n0 0 0 0\n3 -1 5 20\n6 -2 10 -15\n",p(pelvis),p(hinge),p(tip));
    let m=json!({"source":{"metersPerUnit":0.01,"up":"+Y","forward":"+Z","handedness":"right","frame":"world"},
        "clip":"act","length":1,"rotations":["hinge"],"rootTranslation":true,
        "landmarks":{"pelvis":{"joint":0,"bone":"pelvis"},"hinge":{"joint":1,"bone":"hinge"},"tip":{"joint":2,"bone":"tip"}}});
    let (rc,obs)=call(&d,&capture,&m,"observations").unwrap();near(&rc["sourceRootTravelM"],[0.06,-0.02,0.10]);
    // Independently verify the point at 20 degrees using a planar rotation.
    let (si,co)=20f64.to_radians().sin_cos();
    let expected=add(add(add(pelvis,hinge),[0.03,-0.01,0.05]),[co*tip[0]-si*tip[1],si*tip[0]+co*tip[1],tip[2]]);
    near(&obs["samples"][1]["points"]["tip"]["position"],expected);
    let rp=d.join("recipe.json");common::write_json(&rp,&r);let digest=common::digest(&rp);
    let fitted=d.join("fitted");let report=common::cli(&["motion","fit",rp.to_str().unwrap(),"--observations",d.join("observations.json").to_str().unwrap(),"--out",fitted.to_str().unwrap()]).unwrap();
    println!("BVH fit {}",report["summary"]);assert_eq!(report["candidateWritten"],true);
    assert!(report["summary"]["afterRmsM"].as_f64().unwrap()<0.001,"{report}");
    assert_eq!(common::digest(&rp),digest);
    let candidate=Recipe::load(&fitted.join("recipe.json")).unwrap();
    let built=gb_tools::build_asset(&candidate,&gb_tools::BuildOptions {texture:64,ao_rays:2,triangles:vec![3000,1500,700],..Default::default()}).unwrap();
    assert_eq!(built.report["validation"]["errors"],0);
    let glb=gb_render::scene::GlbAsset::load(&built.glb).unwrap();
    let floor=built.report["groundShift"].as_f64().unwrap()*0.8;
    let mut worst:f64=0.;
    for s in obs["samples"].as_array().unwrap(){
        let joints=glb.joint_transforms(Some("act"),s["time"].as_f64().unwrap()).unwrap();
        for (name,point) in s["points"].as_object().unwrap(){
            let pos=joints.iter().find(|j|j.name==*name).unwrap().position;
            worst=worst.max(len(sub(sub(pos,[0.,floor,0.]),v(&point["position"]))));
        }
    }
    let root=glb.joint_transforms(Some("act"),1.).unwrap().into_iter().find(|j|j.name=="root").unwrap();
    println!("actual GLB worst residual {worst} m, root end {:?}",root.position);
    assert!(worst<0.002);assert!(len(sub(root.position,[0.06,-0.02,0.10]))<0.002);
    std::fs::write(d.join("actual.glb"),built.glb).unwrap();
}

#[test]
fn bounded_names_and_canonical_coordinate_range() {
    let d=common::scratch("bvh-bounds");
    // Reject a long parent before copying it into unnamed End Site labels.
    let giant="n".repeat(1025);
    let many_sites="End Site { OFFSET 0 0 1 }\n".repeat(40);
    let wide=BVH.replace("ROOT ns:joint",&format!("ROOT {giant}"))
        .replace("End Site { OFFSET 0 0 2 }",&many_sites);
    for (label,bad) in [
        ("long-parent",wide.clone()),
        ("long-child",BVH.replace("JOINT ns:joint",&format!("JOINT {giant}"))),
        ("long-site",BVH.replace("End Site labelled",&format!("End Site {giant}"))),
        ("long-utf8",BVH.replace("ROOT ns:joint",&format!("ROOT {}","é".repeat(513)))),
    ] {
        let err=call(&d,&bad,&mapping(),label).unwrap_err();
        assert!(format!("{err:#}").contains("name exceeds 1024 bytes"),"{label}: {err:#}");
    }
    let err=common::cli(&["motion","bvh-inspect",d.join("source.bvh").to_str().unwrap()]).unwrap_err();
    assert!(format!("{err:#}").contains("name exceeds 1024 bytes"));
    let near_limit=wide.replace(&giant,&"n".repeat(1024));
    assert!(call(&d,&near_limit,&mapping(),"bounded-parent").is_ok());
    let inspection=common::cli(&["motion","bvh-inspect",d.join("source.bvh").to_str().unwrap()]).unwrap();
    assert_eq!(inspection["nodes"].as_array().unwrap().len(),43);
    assert_eq!(inspection["nodes"][0]["name"].as_str().unwrap().len(),1024);
    assert_ne!(inspection["nodes"][3]["id"],inspection["nodes"][4]["id"]);

    let mut m=mapping();m["landmarks"]["tip"]["offsetM"]=json!([10000.01,0.,0.]);
    let err=call(&d,BVH,&m,"offset-bound").unwrap_err();
    assert!(format!("{err:#}").contains("landmarks.tip.offsetM"),"{err:#}");
    let mut m=mapping();m["source"]["metersPerUnit"]=json!(100000.);
    let err=call(&d,BVH,&m,"units-bound").unwrap_err();
    let msg=format!("{err:#}");assert!(msg.contains("landmark child position at source frame 0") && msg.contains("10000 metres"),"{msg}");
    let mut m=mapping();m["source"]["targetOriginM"]=json!([20000.,0.,0.]);
    let err=call(&d,BVH,&m,"aligned-bound").unwrap_err();
    let msg=format!("{err:#}");assert!(msg.contains("landmark child position at source frame 0") && msg.contains("origin conversion"),"{msg}");
    let large_translation=BVH.replace("90 2 90 3 90 2","90 200000 90 3 90 2");
    let err=call(&d,&large_translation,&mapping(),"translation-bound").unwrap_err();
    let msg=format!("{err:#}");assert!(msg.contains("landmark child position at source frame 2"),"{msg}");
    // The limit is on actual output positions, not raw capture coordinates.
    // Explicit root-relative conversion may safely remove large source travel.
    let mut m=mapping();m["source"]["frame"]=json!("rootRelative");m["rootTranslation"]=json!(false);
    let (_,o)=call(&d,&large_translation,&m,"relative-bounded").unwrap();
    near(&o["samples"][2]["points"]["root"]["position"],[1.,2.,3.]);
    // Exactly the common inclusive bound is valid.
    let mut m=mapping();m["landmarks"]["tip"]["offsetM"]=json!([-10000.,0.,10000.]);
    assert!(call(&d,BVH,&m,"offset-edge").is_ok());

    let (_,o)=call(&d,BVH,&mapping(),"world").unwrap();
    let prior=common::digest(&d.join("world.json"));
    assert!(call(&d,&large_translation,&mapping(),"world").is_err());
    assert_eq!(common::digest(&d.join("world.json")),prior);
    assert_eq!(common::read_json(&d.join("world.json")),o);
}
