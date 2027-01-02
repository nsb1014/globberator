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
        "clip":"act","length":0.25,"rotations":["joint"],"rootTranslation":true,"positionChannels":"relative",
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
    let help=gb_tools::actions::help(&["motion","bvh-observations"]).unwrap();
    assert!(help.contains("rootRelative") && help.contains("targetOriginM"));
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
        "clip":"act","length":1,"rotations":["hinge"],"rootTranslation":true,"positionChannels":"relative",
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
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(||panic!("{label}: {err:#}"));
        assert_eq!((d.code,d.path.as_str()),("bvh.nameBytes","/hierarchy/name"));
        assert_eq!(d.received,Some(json!(if label=="long-utf8"{1026}else{1025})));
        assert_eq!(d.allowed["maximum"],1024);
    }
    let err=common::cli(&["motion","bvh-inspect",d.join("source.bvh").to_str().unwrap()]).unwrap_err();
    let diagnostic=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((diagnostic.code,diagnostic.path.as_str()),("bvh.nameBytes","/hierarchy/name"));
    assert_eq!(diagnostic.received,Some(json!(1026)));
    let near_limit=wide.replace(&giant,&"n".repeat(1024));
    assert!(call(&d,&near_limit,&mapping(),"bounded-parent").is_ok());
    let inspection=common::cli(&["motion","bvh-inspect",d.join("source.bvh").to_str().unwrap()]).unwrap();
    assert_eq!(inspection["nodes"].as_array().unwrap().len(),43);
    assert_eq!(inspection["nodes"][0]["name"].as_str().unwrap().len(),1024);
    assert_ne!(inspection["nodes"][3]["id"],inspection["nodes"][4]["id"]);

    let mut m=mapping();m["landmarks"]["tip"]["offsetM"]=json!([10000.01,0.,0.]);
    let err=call(&d,BVH,&m,"offset-bound").unwrap_err();
    let e=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((e.code,e.path.as_str()),("bvh.landmarkOffset","/landmarks/tip/offsetM"));
    assert_eq!(e.received,Some(json!([10000.01,0.,0.])));
    assert_eq!(e.allowed["items"]["maximum"],10000);
    let mut m=mapping();m["source"]["metersPerUnit"]=json!(100000.);
    let err=call(&d,BVH,&m,"units-bound").unwrap_err();
    let e=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((e.code,e.path.as_str()),("bvh.landmarkPosition","/landmarks/child/joint"));
    assert_eq!(e.received.as_ref().unwrap()["frame"],0);
    assert!(e.received.as_ref().unwrap()["position"].as_array().unwrap().iter().any(|n|n.as_f64().unwrap().abs()>10000.));
    assert_eq!(e.allowed["position"]["items"]["maximum"],10000);
    let mut m=mapping();m["source"]["targetOriginM"]=json!([20000.,0.,0.]);
    let err=call(&d,BVH,&m,"aligned-bound").unwrap_err();
    let e=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((e.code,e.path.as_str()),("bvh.landmarkPosition","/landmarks/child/joint"));
    assert_eq!(e.received.as_ref().unwrap()["frame"],0);
    assert!(e.received.as_ref().unwrap()["position"].as_array().unwrap().iter().any(|n|n.as_f64().unwrap().abs()>10000.));
    assert_eq!(e.allowed["position"]["items"]["maximum"],10000);
    let large_translation=BVH.replace("90 2 90 3 90 2","90 200000 90 3 90 2");
    let err=call(&d,&large_translation,&mapping(),"translation-bound").unwrap_err();
    let e=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((e.code,e.path.as_str()),("bvh.landmarkPosition","/landmarks/child/joint"));
    assert_eq!(e.received.as_ref().unwrap()["frame"],2);
    assert!(e.received.as_ref().unwrap()["position"].as_array().unwrap().iter().any(|n|n.as_f64().unwrap().abs()>10000.));
    assert_eq!(e.allowed["position"]["items"]["maximum"],10000);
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

// Read the actual exported *local* rotation channel and compare samples on
// its encoded key clock. This test-only independent SLERP checks the result
// of export, rather than solver draft angles or world-angle cancellation.
fn local_rotation_track(bytes:&[u8],bone:&str)->(Vec<f64>,Vec<Quat>){
    let g=gb_gltf::Glb::parse(bytes).unwrap();
    let n=g.json["nodes"].as_array().unwrap().iter().position(|n|n["name"]==bone).unwrap();
    let a=g.json["animations"].as_array().unwrap().iter().find(|a|a["name"]=="act").unwrap();
    let ch=a["channels"].as_array().unwrap().iter().find(|c|c["target"]["node"]==n && c["target"]["path"]=="rotation").unwrap();
    let s=&a["samplers"][ch["sampler"].as_u64().unwrap() as usize];
    assert!(s.get("interpolation").is_none_or(|v|v=="LINEAR"),"{s}");
    let(t,_)=g.read(s["input"].as_u64().unwrap() as usize).unwrap();
    let(q,c)=g.read(s["output"].as_u64().unwrap() as usize).unwrap();assert_eq!(c,4);assert_eq!(q.len(),t.len()*4);
    (t,q.chunks_exact(4).map(|q|quat_normalize([q[0],q[1],q[2],q[3]])).collect())
}
fn local_at(track:&(Vec<f64>,Vec<Quat>),t:f64)->Quat{
    let (keys,values)=track;let t=t.clamp(keys[0],*keys.last().unwrap());
    let k=keys.partition_point(|v|*v<=t).saturating_sub(1);
    if k+1==keys.len(){values[k]}else{quat_slerp(values[k],values[k+1],(t-keys[k])/(keys[k+1]-keys[k]))}
}
fn geo(a:Quat,b:Quat)->f64{
    2.*a.iter().zip(b).map(|(x,y)|x*y).sum::<f64>().abs().clamp(0.,1.).acos().to_degrees()
}
#[test]
fn noisy_bvh_chain_with_midmovement_marker_gap_and_default_priors(){
    let d=common::scratch("bvh-noisy-gap");
    let mut r=gb_tools::ops::new_recipe("bvh_noisy_gap","blank").unwrap();
    r["scale"]=json!({"metersPerUnit":0.8});r["clay"]["voxel"]=json!(0.018);
    let hinge=json!({"type":"hinge","axis":[0,0,1],"min":-55,"max":55});
    r["skeleton"]=json!({"joints":[
        {"id":"upper","parent":"chest","at":[0.18,0.02,0.03],"constraint":hinge},
        {"id":"lower","parent":"upper","at":[0.23,-0.02,0.03],"constraint":hinge},
        {"id":"end","parent":"lower","at":[0.19,0.035,0.02]}
    ]});
    r["motion"]=json!({"fps":60,"include":["act"],"clips":{"act":{"from":"rest","length":1.2,"loop":false,"ground":false,"tracks":{}}}});
    let draft=gb_rig::asset::draft(&Recipe::from_value(r.clone()).unwrap()).unwrap();
    let source_origin=scale(sub(draft.bone("pelvis").unwrap().rest,[0.,draft.ground,0.]),0.8);
    let relative=|a:&str,b:&str|scale(sub(draft.bone(a).unwrap().rest,draft.bone(b).unwrap().rest),0.8);
    let upper=relative("upper","pelvis");let lower=relative("lower","upper");let tip=relative("end","lower");
    let p=|a:V3|format!("{} {} {}",a[0]*100.,a[1]*100.,a[2]*100.);
    let mut bvh=format!("HIERARCHY ROOT capture {{ OFFSET {} CHANNELS 0 JOINT upper {{ OFFSET {} CHANNELS 1 Zrotation JOINT lower {{ OFFSET {} CHANNELS 1 Zrotation End Site {{ OFFSET {} }} }} }} }} MOTION Frames: 13 Frame Time: 0.1\n",p(source_origin),p(upper),p(lower),p(tip));
    // Independently authored moving two-link chain. Lower keeps moving
    // during the internal missing-observation interval, rather than pausing.
    let angles:Vec<_>=(0..=12).map(|i|{
        let x=i as f64/12.;
        [25.*(2.*std::f64::consts::PI*x).sin(),-30.*x+10.*(std::f64::consts::PI*x).sin()]
    }).collect();
    for a in &angles {bvh.push_str(&format!("{} {}\n",a[0],a[1]));}
    let m=json!({"source":{"metersPerUnit":0.01,"up":"+Y","forward":"+Z","handedness":"right","frame":"world"},
        "clip":"act","length":1.2,"rotations":["upper","lower"],"rootTranslation":false,
        "landmarks":{"lower":{"joint":2,"bone":"lower"},"end":{"joint":3,"bone":"end"}}});
    let (_,clean)=call(&d,&bvh,&m,"raw-observations").unwrap();
    let raw=d.join("raw-observations.json");let raw_digest=common::digest(&raw);
    let src_digest=common::digest(&d.join("source.bvh"));let map_digest=common::digest(&d.join("map.json"));
    assert!(clean.get("poseWeight").is_none() && clean.get("warmWeight").is_none());
    // Actual known comparison export with the authored local rotations.
    let mut known=r.clone();
    for (k,bone) in ["upper","lower"].into_iter().enumerate(){
        let keys:Vec<_>=angles.iter().enumerate().map(|(i,a)|json!([i as f64/10.,0.,0.,a[k]])).collect();
        known["motion"]["clips"]["act"]["tracks"][format!("bone:{bone}.rotation")]=json!({"keys":keys,"interpolation":"continuous"});
    }
    let options=gb_tools::BuildOptions{texture:64,ao_rays:2,triangles:vec![3000,1500,700],..Default::default()};
    let known_built=gb_tools::build_asset(&Recipe::from_value(known.clone()).unwrap(),&options).unwrap();
    assert_eq!(known_built.report["validation"]["errors"],0);
    let actual_known=gb_render::scene::GlbAsset::load(&known_built.glb).unwrap();
    let floor=known_built.report["groundShift"].as_f64().unwrap()*0.8;
    let mut clean_import_error=0f64;
    for row in clean["samples"].as_array().unwrap(){
        let t=row["time"].as_f64().unwrap();let all=actual_known.joint_transforms(Some("act"),t).unwrap();
        for (name,point) in row["points"].as_object().unwrap(){
            let p=all.iter().find(|j|j.name==*name).unwrap().position;
            clean_import_error=clean_import_error.max(len(sub(sub(p,[0.,floor,0.]),v(&point["position"]))));
        }
    }
    assert!(clean_import_error<0.0001,"raw import versus known GLB {clean_import_error}m");
    // BVH itself has no missing-marker semantics. Apply deterministic ±4mm
    // coordinate noise and explicit canonical null/zero-confidence masks
    // *after* conversion; keep raw imported observations untouched.
    let mut noisy=clean.clone();let mut state=47u64;
    for row in noisy["samples"].as_array_mut().unwrap(){
        for point in row["points"].as_object_mut().unwrap().values_mut(){
            let p=v(&point["position"]).map(|x|{state=state.wrapping_mul(6364136223846793005).wrapping_add(1);x+0.004*(2.*((state>>32) as f64/u32::MAX as f64)-1.)});
            point["position"]=json!(p);
        }
    }
    let gap_times:Vec<_>=[5,6,7].into_iter().map(|i|noisy["samples"][i]["time"].clone()).collect();
    noisy["samples"][5]["points"]["end"]=Value::Null;noisy["samples"][6]["points"]["end"]=Value::Null;
    noisy["samples"][7]["points"]["end"]["confidence"]=json!(0.);
    let np=d.join("noisy-observations.json");common::write_json(&np,&noisy);
    let np_digest=common::digest(&np);
    let rp=d.join("recipe.json");common::write_json(&rp,&r);let rp_digest=common::digest(&rp);
    let fitted=d.join("fitted");
    let report=common::cli(&["motion","fit",rp.to_str().unwrap(),"--observations",np.to_str().unwrap(),"--out",fitted.to_str().unwrap()]).unwrap();
    assert_eq!(report["candidateWritten"],true);assert_eq!(report["regularization"]["poseWeight"].as_f64(),Some(1e-4));assert_eq!(report["regularization"]["warmWeight"].as_f64(),Some(1e-4));
    assert_eq!(report["coverage"]["missing"],2);assert_eq!(report["coverage"]["zeroConfidence"],1);
    let c=report["unobservedControlAdvisory"]["byControl"].as_array().unwrap();
    assert_eq!(c.iter().find(|x|x["control"]=="lower").unwrap()["unobservedTimes"],json!(gap_times));
    assert_eq!(c.iter().find(|x|x["control"]=="upper").unwrap()["unobservedTimes"],json!([]));
    assert_eq!(common::digest(&raw),raw_digest);assert_eq!(common::digest(&np),np_digest);
    assert_eq!(common::digest(&rp),rp_digest);assert_eq!(common::digest(&d.join("source.bvh")),src_digest);assert_eq!(common::digest(&d.join("map.json")),map_digest);
    let candidate=Recipe::load(&fitted.join("recipe.json")).unwrap();
    let built=gb_tools::build_asset(&candidate,&options).unwrap();
    assert_eq!(built.report["validation"]["errors"],0);
    // Check actual GLB local quaternion geodesic error and successive sampled
    // angular speed vs the known GLB, including across the unobserved gap.
    let mut motion=serde_json::Map::new();
    for bone in ["upper","lower"]{
        let truth=local_rotation_track(&known_built.glb,bone);let fit=local_rotation_track(&built.glb,bone);
        let mut maxerr=0f64;let mut sq=0.;let mut peak=[0f64;2];let mut previous=None;
        for i in 0..=144{
            let t=i as f64/120.;
            let q=[local_at(&truth,t),local_at(&fit,t)];
            let e=geo(q[0],q[1]);maxerr=maxerr.max(e);sq+=e*e;
            if let Some(p)=previous{let p:[Quat;2]=p;for k in 0..2 {peak[k]=peak[k].max(geo(q[k],p[k])*120.);}}
            previous=Some(q);
        }
        println!("BVH noisy default {bone}: max geodesic {maxerr:.3} deg, peak known/fitted {:.1}/{:.1} deg/s",peak[0],peak[1]);
        assert!(maxerr<15. && peak[1]<peak[0]*2.5+10.,"{bone}: {maxerr} deg, {peak:?}");
        motion.insert(bone.into(),json!({"maxLocalGeodesicDegrees":maxerr,"rmsLocalGeodesicDegrees":(sq/145.).sqrt(),"knownPeakDegPerSec":peak[0],"fittedPeakDegPerSec":peak[1]}));
    }
    println!("BVH noisy default point RMS {:?}, clean import vs known {:?}",report["summary"]["afterRmsM"],clean_import_error);
    assert!(report["summary"]["afterRmsM"].as_f64().unwrap()<0.01);
    common::write_json(&d.join("comparison.json"),&json!({"noiseCoordinateBoundM":0.004,"gapTimes":gap_times,"cleanImportMaxVsKnownM":clean_import_error,
        "localQuaternionSamples":145,"sampleRateHz":120,"defaultFitSummary":report["summary"],"regularization":report["regularization"],"localMotion":motion,
        "uncertainty":report["uncertainty"],"scope":"known synthetic two-hinge chain; no naturalness or surface-motion claim"}));
    std::fs::write(d.join("known.glb"),known_built.glb).unwrap();
    std::fs::write(d.join("actual.glb"),built.glb).unwrap();
}

#[test]
fn explicit_position_channel_conventions_match_nonzero_offset_world_positions(){
    let d=common::scratch("bvh-position-conventions");
    // Standard six-channel layout written by Blender for translated parent
    // and child, but authored here independently with known world positions.
    let hierarchy="HIERARCHY ROOT pelvis { OFFSET 0 70 78 CHANNELS 6 Xposition Yposition Zposition Zrotation Xrotation Yrotation JOINT branch { OFFSET 20 10 0 CHANNELS 6 Xposition Yposition Zposition Zrotation Xrotation Yrotation End Site { OFFSET 0 30 0 } } } MOTION Frames: 2 Frame Time: 0.5\n";
    let relative=format!("{hierarchy}0 0 0 0 0 0 0 0 0 0 0 0\n2 3 4 90 0 0 1 -2 3 0 0 0\n");
    let absolute=format!("{hierarchy}0 70 78 0 0 0 20 10 0 0 0 0\n2 73 82 90 0 0 21 8 3 0 0 0\n");
    let mut m=json!({"source":{"metersPerUnit":0.01,"up":"+Y","forward":"+Z","handedness":"right","frame":"world"},
        "clip":"act","length":0.5,"rotations":["branch"],"rootTranslation":true,
        "landmarks":{"root":{"joint":0,"bone":"pelvis"},"child":{"joint":1,"bone":"branch"},"tip":{"joint":2,"bone":"tip"}}});
    let err=call(&d,&relative,&m,"missing-convention").unwrap_err();
    let e=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((e.code,e.path.as_str()),("bvh.positionConvention","/positionChannels"));
    assert!(e.received.is_none());
    assert_eq!(e.allowed["enum"],json!(["absolute","relative"]));
    m["positionChannels"]=json!("relative");let(r,a)=call(&d,&relative,&m,"relative-six").unwrap();
    assert_eq!(r["positionChannels"],"relative");
    let i=common::cli(&["motion","bvh-inspect",d.join("source.bvh").to_str().unwrap()]).unwrap();
    let e=i["firstFramePositionEvidence"].as_array().unwrap();
    assert_eq!(e.len(),2);near(&e[0]["firstPositionChannelsSourceUnits"],[0.,0.,0.]);near(&e[0]["firstChannelMinusOffsetSourceUnits"],[0.,-70.,-78.]);
    m["positionChannels"]=json!("absolute");let(r,b)=call(&d,&absolute,&m,"absolute-six").unwrap();
    assert_eq!(r["positionChannels"],"absolute");assert_eq!(a,b);
    let i=common::cli(&["motion","bvh-inspect",d.join("source.bvh").to_str().unwrap()]).unwrap();
    let e=i["firstFramePositionEvidence"].as_array().unwrap();
    assert_eq!(i["positionChannelsRequired"],true);assert_eq!(i["source"]["positionChannels"],Value::Null);
    near(&e[0]["firstPositionChannelsSourceUnits"],[0.,70.,78.]);near(&e[0]["firstChannelMinusOffsetSourceUnits"],[0.,0.,0.]);
    near(&e[1]["firstChannelMinusOffsetSourceUnits"],[0.,0.,0.]);
    near(&b["samples"][0]["points"]["root"]["position"],[0.,0.7,0.78]);
    near(&b["samples"][0]["points"]["child"]["position"],[0.2,0.8,0.78]);
    near(&b["samples"][0]["points"]["tip"]["position"],[0.2,1.1,0.78]);
    near(&b["samples"][1]["points"]["root"]["position"],[0.02,0.73,0.82]);
    near(&b["samples"][1]["points"]["child"]["position"],[-0.06,0.94,0.85]);
    near(&b["samples"][1]["points"]["tip"]["position"],[-0.36,0.94,0.85]);

    // Both conventions must remain equivalent for partial/interleaved
    // channels too: subtract corresponding OFFSET *inside* the channel
    // transform, without erasing unchanneled axes or reordering rotations.
    let relative=BVH.replace("OFFSET 0 1 0","OFFSET 0 1 2");
    let absolute=relative.replace("0 0 0 0 0 0\n","0 1 0 2 0 2\n")
        .replace("45 1 45 1 45 1","45 2 45 3 45 3")
        .replace("90 2 90 3 90 2","90 3 90 5 90 4");
    let mut m=mapping();let (_,rel)=call(&d,&relative,&m,"interleaved-relative").unwrap();
    m["positionChannels"]=json!("absolute");let (_,abs)=call(&d,&absolute,&m,"interleaved-absolute").unwrap();
    assert_eq!(rel,abs);
    let i=common::cli(&["motion","bvh-inspect",d.join("source.bvh").to_str().unwrap()]).unwrap();
    assert_eq!(i["firstFramePositionEvidence"][1]["firstPositionChannelsSourceUnits"],json!([null,null,2.]));
    assert_eq!(i["firstFramePositionEvidence"][1]["firstChannelMinusOffsetSourceUnits"],json!([null,null,0.]));
    // No choice is necessary when both conventions are mathematically equal.
    let zero=BVH.replace("OFFSET 1 2 3","OFFSET 0 0 0").replace("OFFSET 0 1 0","OFFSET 0 0 0");
    m.as_object_mut().unwrap().remove("positionChannels");let(r,_)=call(&d,&zero,&m,"unambiguous").unwrap();
    assert_eq!(r["positionChannelsExplicit"],false);
}
#[test]
fn printed_clock_rounding_snaps_only_final_time_and_refuses_actual_mismatch(){
    let d=common::scratch("bvh-printed-clock");
    let h=BVH.split("MOTION").next().unwrap();
    let build=|frames:usize,dt:&str|format!("{h}MOTION Frames: {frames} Frame Time: {dt}\n{}","0 0 0 0 0 0\n".repeat(frames));
    let bvh=build(37,"0.033333");let mut m=mapping();m["length"]=json!(1.2);
    let(r,o)=call(&d,&bvh,&m,"rounded-clock").unwrap();
    assert_eq!(r["retimed"],false);
    assert!((r["sourceSampleSpanSeconds"].as_f64().unwrap()-1.199988).abs()<1e-12);
    assert!((r["endpointSnapSeconds"].as_f64().unwrap()-0.000012).abs()<1e-12);
    assert_eq!(o["samples"][1]["time"].as_f64(),Some(0.033333));
    assert_eq!(o["samples"][36]["time"].as_f64(),Some(1.2));
    let mut m=mapping();m["frames"]=json!([6,36]);m["every"]=json!(7);m["length"]=json!(1.0);
    let(r,o)=call(&d,&bvh,&m,"trim-stride-rounded").unwrap();
    assert_eq!(r["selectedFrames"],json!([6,13,20,27,34,36]));
    assert_eq!(r["retimed"],false);assert_eq!(o["samples"][5]["time"].as_f64(),Some(1.));
    assert!((o["samples"][4]["time"].as_f64().unwrap()-28.*0.033333).abs()<1e-12);
    assert!(o["samples"].as_array().unwrap().windows(2).all(|w|w[0]["time"].as_f64()<w[1]["time"].as_f64()));
    m["length"]=json!(0.99);assert!(call(&d,&bvh,&m,"real-mismatch").is_err());
    m["retime"]=json!(true);let(r,o)=call(&d,&bvh,&m,"explicit-retime").unwrap();assert_eq!(r["endpointSnapSeconds"],Value::Null);
    assert_eq!(o["samples"][5]["time"].as_f64(),Some(0.99));
    // Printed rounding accumulates across source frames, beyond 1% of one
    // raw step but still well below the 0.1-step cap. Stride isn't used to
    // expand the permitted mismatch.
    let long=build(1801,"3.3333e-2");let mut m=mapping();m["length"]=json!(60.);m["every"]=json!(20);
    let (r,o)=call(&d,&long,&m,"long-printed-clock").unwrap();
    let snap=r["endpointSnapSeconds"].as_f64().unwrap();
    assert!(snap>0.01*0.033333 && snap<0.1*0.033333);
    assert_eq!(o["samples"].as_array().unwrap().last().unwrap()["time"].as_f64(),Some(60.));
    m["length"]=json!(59.99);assert!(call(&d,&long,&m,"long-real-mismatch").is_err());
}
