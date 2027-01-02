//! Blends must play in the actual GLB, not only agree in the planning report.
#[path = "common/bodies.rs"]
mod bodies;
#[path = "common/authored_bodies.rs"]
mod authored_bodies;
mod common;
use common::*;
use gb_core::{Recipe,math::*};
use gb_render::scene::GlbAsset;
use serde_json::{json,Value};

fn controls() -> Value {
    let mut v=json!({"format":"globberator.recipe","body":star(3,false),"scale":{"metersPerUnit":1.},"clay":{"voxel":0.025}});
    intent(&mut v,"core",json!({"type":"hinge","axis":[0,1,0],"min":-90,"max":90}));
    v["shapes"]=json!({"rise":{"ops":[{"op":"inflate","mask":{"sphere":[0,0.09,0]},"radius":0.06,"falloff":0.08,"strength":0.035}]}});
    v["motion"]=json!({"include":["middle","quick","pulse","once"],"clips":{
        "a":{"length":1,"loop":true,"ground":false,"rootMotion":[[0,0,0,0,0],[1,0,0,0.8,0]],"tracks":{"bone:core.rotation":[[0,0,0,0],[0.5,0,20,0],[1,0,0,0]]}},
        "b":{"length":0.8,"loop":true,"ground":false,"rootMotion":[[0,0,0,0,0],[0.8,0,0,1.2,0]],"tracks":{"bone:core.rotation":[[0,0,0,0],[0.4,0,40,0],[0.8,0,0,0]]}},
        "middle":{"blend":["a","b"],"weight":0.5},
        "quick":{"blend":["a","b"],"weight":0.5,"speed":2},
        "light":{"length":1,"loop":true,"ground":false,"tracks":{"bone:core.rotation":[[0,0,0,0],[0.3,0,20,0],[1,0,0,0]],"shape:rise":[[0,0],[0.3,0.2],[1,0]]}},
        "heavy":{"length":2,"loop":true,"ground":false,"tracks":{"bone:core.rotation":[[0,0,0,0],[1.4,0,40,0],[2,0,0,0]],"shape:rise":[[0,0],[1.4,0.8],[2,0]]}},
        "pulse":{"blend":["light","heavy"],"weight":0.5,"phasePairs":[[0.3,0.7]]},
        "slow_once":{"length":1,"ground":false,"tracks":{"bone:core.rotation":[[0,0,0,0],[1,0,20,0]]}},
        "fast_once":{"length":0.8,"ground":false,"tracks":{"bone:core.rotation":[[0,0,0,0],[0.8,0,40,0]]}},
        "once":{"blend":["slow_once","fast_once"],"weight":0.5}
    }});
    v
}

#[test]
fn actual_travel_and_action_variants_use_blended_clock() {
    let tmp=scratch("graded-motion");
    let r=tmp.join("r.json");write_json(&r,&controls());
    let plan=cli(&["motion","plan",r.to_str().unwrap()]).unwrap();
    assert!(plan.to_string().contains("graded"));
    let result=cli(&["build",r.to_str().unwrap(),"--out",tmp.join("out").to_str().unwrap(),"--lods","3000,1500,750","--texture","64"]).unwrap();
    let path=std::path::PathBuf::from(result["glb"].as_str().unwrap());
    let glb=GlbAsset::load(&std::fs::read(&path).unwrap()).unwrap();
    for (name,period,speed) in [("middle",1./1.15,1.15),("quick",0.5/1.15,2.3)] {
        let d=glb.animation_duration(name).unwrap();
        assert!((d-period).abs()<1e-6,"{d}");
        let end=glb_world_at(&path,Some(name),d);
        assert!((end["root"].0[2]-1.).abs()<2e-6,"{end:?}");
        assert!((end["root"].0[2]/d-speed).abs()<2e-6);
        let start=glb_world_at(&path,Some(name),0.);
        let mid=glb_world_at(&path,Some(name),d/2.);
        assert!((mid["core"].1[0][0]-30f64.to_radians().cos()).abs()<0.002);
        assert!((start["core"].1[0][0]-end["core"].1[0][0]).abs()<1e-6);
    }
    let d=glb.animation_duration("pulse").unwrap();assert!((d-1.5).abs()<1e-6);
    let mid=glb_world_at(&path,Some("pulse"),d/2.);
    assert!((mid["core"].1[0][0]-30f64.to_radians().cos()).abs()<0.004);
    let once=glb.animation_duration("once").unwrap();
    let end=glb_world_at(&path,Some("once"),once);
    assert!((end["core"].1[0][0]-30f64.to_radians().cos()).abs()<0.002);
    assert_eq!(glb.mesh_nodes().len(),3);
    let doc=&glb.glb.json;
    let a=doc["animations"].as_array().unwrap().iter().find(|x|x["name"]=="pulse").unwrap();
    let c=a["channels"].as_array().unwrap().iter().find(|x|x["target"]["path"]=="weights").expect("actual morph weights");
    let sampler=&a["samplers"][c["sampler"].as_u64().unwrap() as usize];
    let (times,_)=glb.glb.read(sampler["input"].as_u64().unwrap() as usize).unwrap();
    let (weights,_)=glb.glb.read(sampler["output"].as_u64().unwrap() as usize).unwrap();
    let i=times.iter().position(|t|(*t-d/2.).abs()<1e-6).unwrap();
    assert!((weights[i]-0.5).abs()<0.002,"{}",weights[i]);
    let list=gb_tools::playable::list(&Recipe::from_value(controls()).unwrap()).unwrap();
    assert!(list["available"].as_array().unwrap().contains(&json!("middle")),"{list}");
}

#[test]
fn compatible_support_landmarks_preserve_world_contact() {
    let mut v=authored_bodies::six_legs("Graded support control");
    v["clay"]["voxel"]=json!(0.025);
    v["scale"]=json!({"metersPerUnit":1.});
    let initial=Recipe::from_value(v.clone()).unwrap();
    let asset=gb_rig::assemble(&initial,&Default::default()).unwrap();
    let rig=gb_motion::anim::AnimRig::from_asset(&asset,&initial).unwrap();
    let limb=rig.limbs.iter().find(|l|l.key=="fore_L").unwrap();
    let bone=&rig.names[limb.bones[0]];
    let height=rig.rest[*limb.bones.last().unwrap()][1]+limb.sole_local[1];
    v["rig"]["constraints"][bone]["translation"]=json!([[0,0],[(-height).min(0.),(-height).max(0.)],[-0.2,0]]);
    let source=|duration:f64,phase:f64,travel:f64| {
        let mark=duration*phase;
        json!({"loop":true,"length":duration,"ground":true,
            "rootMotion":[[0,0,0,0,0],[mark,0,0,travel,0],[duration,0,0,travel,0]],
            "tracks":{(format!("bone:{bone}.translation")):{"interpolation":"continuous","keys":[[0,0,-height,0],[mark,0,-height,-travel],[duration,0,-height,0]]}},
            "ops":[{"id":"plant","op":"plant","limb":"fore_L","at":0.1*duration},{"id":"up","op":"release","limb":"fore_L","at":mark}]})
    };
    v["motion"]=json!({"fps":100,"include":["middle"],"clips":{"a":source(1.,0.62,0.08),"b":source(0.8,0.74,0.12),"middle":{"blend":["a","b"],"weight":0.5}}});
    let tmp=scratch("graded-support");
    let path=tmp.join("r.json");write_json(&path,&v);
    let b=gb_tools::build_asset(&Recipe::from_value(v.clone()).unwrap(),&gb_tools::BuildOptions{texture:64,ao_rays:4,..Default::default()}).unwrap();
    std::fs::write(tmp.join("support.glb"),&b.glb).unwrap();
    assert!((b.sidecar["clips"]["middle"]["duration"].as_f64().unwrap()-1./1.15).abs()<2e-6);
    let events=b.sidecar["clips"]["middle"]["events"].as_array().unwrap();
    assert!(events.iter().any(|e|e["type"]=="footup"&&(e["phase"].as_f64().unwrap()-0.68).abs()<1e-6),"{events:?}");
    let glb=GlbAsset::load(&b.glb).unwrap();
    let d=glb.animation_duration("middle").unwrap();
    let sample=|phase:f64|glb.joint_positions(Some("middle"),phase*d).unwrap().into_iter().collect::<std::collections::HashMap<_,_>>();
    let a=sample(0.15);
    let points=["socket_fore_L","contact_fore_L_heel","contact_fore_L_toe"];
    let peak=(0..=50).map(|i| {
        let b=sample(0.15+0.48*i as f64/50.);
        points.iter().map(|p|len(sub(a[*p],b[*p]))).fold(0.,f64::max)
    }).fold(0.,f64::max);
    eprintln!("phase-aligned blended export anchor drift {peak:.6} m");
    assert!(peak<0.002,"{peak}m");
    let contact=gb_tools::support_measurements::measure(&glb,Some(&Recipe::from_value(v.clone()).unwrap()),Some("middle")).unwrap();
    let planted=&contact["clips"]["middle"]["fore_L"];
    let (lo,hi)=glb.scene(0,None,0.,false).unwrap().bounds();
    let limit=0.01*(hi[1]-lo[1]).max(0.5*(hi[0]-lo[0]).max(hi[2]-lo[2])).max(1e-6);
    assert!(planted["slide"].as_f64().unwrap()<=limit && planted["sink"].as_f64().unwrap()<=limit,"{planted}");
    assert!(planted["slide"].as_f64().unwrap()<0.002,"{planted}");
    let invalid=|mut value:Value| {
        value["motion"]["clips"]["b"]["ops"]=json!([]);
        let recipe=Recipe::from_value(value).unwrap();
        gb_motion::build_clips(&asset,&recipe,Some(&["middle".into()])).unwrap_err()
    };
    let e=invalid(v);
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().expect("typed support event refusal");
    assert_eq!((d.code,d.path.as_str(),d.id.as_str()),("motion.blendSupportEvents","/motion/clips/middle/blend","middle"));
    let received=d.received.as_ref().unwrap();
    assert_eq!(received["counts"],json!([2,0]));assert_eq!(received["sources"],json!(["a","b"]));
}

#[test]
fn malformed_blend_fields_name_exact_path_and_discovery_points_to_fields() {
    let tmp=scratch("graded-errors");
    let path=tmp.join("r.json");
    for (field,bad) in [("blend",json!(true)),("weight",json!(-1)),("speed",json!(0)),("phasePairs",json!("bad"))] {
        let mut v=controls();v["motion"]["clips"]["middle"][field]=bad.clone();
        write_json(&path,&v);
        let e=cli(&["motion","plan",path.to_str().unwrap()]).unwrap_err();
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.path,format!("/motion/clips/middle/{field}"));assert_eq!(d.received,Some(bad));
        match field {
            "blend"=>{assert_eq!(d.code,"motion.blendSources");assert_eq!(d.allowed["minItems"],2);},
            "weight"=>{assert_eq!(d.code,"motion.blendWeight");assert_eq!(d.allowed["minimum"],0);},
            "speed"=>{assert_eq!(d.code,"motion.blendSpeed");assert_eq!(d.allowed["minimum"],0.01);},
            "phasePairs"=>{assert_eq!(d.code,"recipe.invalidField");assert_eq!(d.allowed["type"],"array");},
            _=>unreachable!(),
        }
    }
    let found=cli(&["find","blend mix two clips animations in between slow and fast walk speeds halfway variant interpolate weight"]).unwrap();
    assert!(found.to_string().contains("motion.clips.blend"),"{found}");
}

#[test]
fn rejects_same_support_events_in_different_order() {
    let mut v=authored_bodies::six_legs("Reordered support control");
    v["clay"]["voxel"]=json!(0.025);
    v["scale"]=json!({"metersPerUnit":1.});
    let initial=Recipe::from_value(v.clone()).unwrap();
    let asset=gb_rig::assemble(&initial,&Default::default()).unwrap();
    let rig=gb_motion::anim::AnimRig::from_asset(&asset,&initial).unwrap();
    let mut tracks=serde_json::Map::new();
    for key in ["fore_L","fore_R"] {
        let limb=rig.limbs.iter().find(|l|l.key==key).unwrap();
        let bone=&rig.names[limb.bones[0]];
        let h=rig.rest[*limb.bones.last().unwrap()][1]+limb.sole_local[1];
        v["rig"]["constraints"][bone]["translation"]=json!([[0,0],[(-h).min(0.),(-h).max(0.)],[0,0]]);
        tracks.insert(format!("bone:{bone}.translation"),json!([[0,0,-h,0],[1,0,-h,0]]));
    }
    let source=|order:[&str;2]|{
        let mut ops=vec![];
        for (i,key) in order.into_iter().enumerate(){
            ops.push(json!({"id":format!("{key}_down"),"op":"plant","limb":key,"at":0.1+0.4*i as f64}));
            ops.push(json!({"id":format!("{key}_up"),"op":"release","limb":key,"at":0.3+0.4*i as f64}));
        }
        json!({"length":1,"loop":true,"ground":true,"tracks":tracks,"ops":ops})
    };
    v["motion"]=json!({"include":["mixed"],"clips":{"a":source(["fore_L","fore_R"]),"b":source(["fore_R","fore_L"]),"mixed":{"blend":["a","b"],"weight":0.5}}});
    let r=Recipe::from_value(v).unwrap();
    let clips=gb_motion::build_clips(&asset,&r,Some(&["a".into(),"b".into()])).unwrap();
    for c in &clips {assert_eq!(c.report["events"].as_array().unwrap().len(),4);}
    let e=gb_motion::build_clips(&asset,&r,Some(&["mixed".into()])).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().expect("typed support event refusal");
    assert_eq!((d.code,d.path.as_str(),d.id.as_str()),("motion.blendSupportEvents","/motion/clips/mixed/blend","mixed"));
    let received=d.received.as_ref().unwrap();
    assert_eq!(received["counts"],json!([4,4]));assert_eq!(received["firstMismatch"]["index"],0);assert_eq!(received["firstMismatch"]["first"][1],"fore_L");assert_eq!(received["firstMismatch"]["second"][1],"fore_R");
    // Independent source reports show different support identities at this index.
    assert_eq!(clips[0].report["events"][0]["foot"],"fore_L");assert_eq!(clips[1].report["events"][0]["foot"],"fore_R");
}
