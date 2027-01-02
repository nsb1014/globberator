mod common;
use common::*;
use serde_json::{json,Value};
use gb_core::Recipe;
use gb_tools::render::Source;
fn recipe()->Value {
    let mut r=gb_tools::ops::new_recipe("scene_probe","blank").unwrap();
    r["scale"]=json!({"metersPerUnit":0.5});
    r["motion"]["clips"]["move"]=json!({"from":"rest","length":1,"loop":false,"ground":false,"tracks":{}});
    r
}
fn scene()->Value{
    json!({"objects":{
        "ramp":{"shape":{"type":"box","size":[2,0.2,2]},"keys":[{"time":0,"position":[0,-0.1,0],"rotation":[10,0,0]}]},
        "step":{"shape":{"type":"box","size":[1,0.2,0.5]},"keys":[{"time":0,"position":[0,-0.15,1.2]}]},
        "perch":{"shape":{"type":"cylinder","radius":0.08,"height":1.},"keys":[{"time":0,"position":[0,0.2,0]},{"time":1,"position":[0.4,0.2,0],"rotation":[0,0,90]}]}
    },"probes":[{"joint":"pelvis","object":"ramp","face":"+y","point":[0,0],"start":0,"end":1}]})
}
#[test]
fn scene_unused_export_and_query(){
    let tmp=scratch("scene-probe");let mut r=recipe();
    let old=tmp.join("old.json");write_json(&old,&r);
    let src=tmp.join("scene.json");r["motion"]["clips"]["move"]["scene"]=scene();write_json(&src,&r);
    for (p,folder) in [(&old,"a"),(&src,"b")]{
        cli(&["build",p.to_str().unwrap(),"--out",tmp.join(folder).to_str().unwrap(),"--lods","3000,1000","--texture","128"]).unwrap();
    }
    let a=tmp.join("a/scene_probe.glb");let b=tmp.join("b/scene_probe.glb");
    assert_eq!(std::fs::read(a).unwrap(),std::fs::read(&b).unwrap());
    let q=cli(&["motion","scene-query",src.to_str().unwrap(),"--clip","move","--object","perch","--face","+y","--point","0,0","--time","1"]).unwrap();
    let p=q["worldMetres"].as_array().unwrap();assert!((p[0].as_f64().unwrap()+0.1).abs()<1e-6);assert!((q["groundedRecipePoint"][0].as_f64().unwrap()+0.2).abs()<1e-6);
    let full=tmp.join("full.json");
    let report=cli(&["motion","scene-audit",b.to_str().unwrap(),"--recipe",src.to_str().unwrap(),"--clip","move","--out",full.to_str().unwrap()]).unwrap();
    let full:Value=serde_json::from_slice(&std::fs::read(full).unwrap()).unwrap();
    assert_eq!(report["rows"].as_array().unwrap().len(),6);
    assert!(full["rows"].as_array().unwrap().len()>6);
    assert_eq!(report["probes"].as_array().unwrap().len(),1);
    assert!(full["probes"].as_array().unwrap().len()>1);
    for summary in report["rows"].as_array().unwrap(){
        let rows=full["rows"].as_array().unwrap().iter().filter(|r|r["object"]==summary["object"]&&r["lod"]==summary["lod"]).collect::<Vec<_>>();
        let max=rows.iter().map(|r|r["interiorTriangles"].as_u64().unwrap()).max().unwrap();
        assert_eq!(summary["maxInteriorTriangles"],max);
        let positive=rows.iter().filter(|r|r["interiorTriangles"].as_u64().unwrap()>0).collect::<Vec<_>>();
        assert_eq!(summary["firstPositiveSeconds"],positive.first().map_or(Value::Null,|r|r["time"].clone()));
        assert_eq!(summary["lastPositiveSeconds"],positive.last().map_or(Value::Null,|r|r["time"].clone()));
    }

    assert_eq!(report["advisory"],true);assert_eq!(report["ground"],false);assert!(!report["probes"].as_array().unwrap().is_empty());
    assert!(report["rows"].as_array().unwrap().iter().any(|x|x["lod"]==1&&x["object"]=="perch"));
    let mut invalid=r.clone();
    invalid["motion"]["clips"]["move"]["scene"]["probes"][0]["joint"]=json!("missing-joint");
    let err=gb_tools::environment::audit(&gb_tools::render::read_glb_asset(&b).unwrap(),&Recipe::from_value(invalid).unwrap(),"move").unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str(),d.received.clone()),("scene.unknownProbeJoint","/motion/clips/move/scene/probes/0/joint",Some(json!("missing-joint"))));
    assert!(!d.allowed["enum"].as_array().unwrap().contains(&json!("missing-joint")));
    let g=Source::from_glb(&b,0).unwrap().with_scene_recipe(&Recipe::from_value(r.clone()).unwrap()).unwrap();
    let a=Source::from_recipe(&Recipe::from_value(r).unwrap(),None,true).unwrap();
    let gm=g.scene(Some("move"),0.5,None).unwrap();
    let am=a.scene(Some("move"),0.5,None).unwrap();
    assert_eq!(gm.meshes.len(),4);
    assert_eq!(am.meshes.len(),4);
    for (g,a) in gm.meshes[1..].iter().zip(&am.meshes[1..]){
        assert!(g.positions.iter().zip(&a.positions).all(|(g,a)|(*g-*a*0.5).abs()<1e-6));
    }
    let try_out=tmp.join("try");cli(&["try",src.to_str().unwrap(),"--clip","move","--frames","3","--views","side,front,top,bottom","--size","320x240","--out",try_out.to_str().unwrap()]).unwrap();
    for (mode,path) in [("recipe",&src),("glb",&b)]{
        let out=tmp.join(mode);
        let mut args=vec!["render"];
        if mode=="glb" {args.extend(["--glb",path.to_str().unwrap(),"--scene-recipe",src.to_str().unwrap()]);}else{args.push(path.to_str().unwrap());}
        args.extend(["--clip","move","--frames","3","--views","side,bottom","--size","320x240","--out",out.to_str().unwrap()]);
        assert!(cli(&args).is_ok(),"{mode}");
    }
    std::fs::remove_dir_all(tmp).unwrap();
}
#[test]
fn scene_invalid_refuses_copy_and_outside(){
    let mut r=recipe();r["motion"]["clips"]["move"]["scene"]=scene();
    for (field,bad) in [("position",json!([1,2])),("rotation",json!([1,1,1,1])),("time",json!(-1.0))] {
        let mut bad_r=r.clone();bad_r["motion"]["clips"]["move"]["scene"]["objects"]["ramp"]["keys"][0][field]=bad.clone();
        let err=gb_motion::environment::Environment::all(&Recipe::from_value(bad_r).unwrap()).unwrap_err();
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        if field=="time" {
            assert_eq!((d.code,d.path.as_str()),("motion.sceneKeyClock","/motion/clips/move/scene/objects/ramp/keys"));
            assert_eq!(d.received,Some(json!({"count":1,"firstTime":-1.0})));assert_eq!(d.allowed["properties"]["firstTime"]["const"],0);
        }else{
            assert_eq!(d.code,"motion.sceneKeyVector");assert_eq!(d.path,format!("/motion/clips/move/scene/objects/ramp/keys/0/{field}"));assert_eq!(d.received,Some(bad));assert_eq!(d.allowed["minItems"],3);assert_eq!(d.allowed["maxItems"],3);
        }
    }
    let parsed=Recipe::from_value(r.clone()).unwrap();
    assert!(gb_tools::environment::query(&parsed,"move","ramp","+y",[99.,0.],0.).is_err());
    r["motion"]["clips"]["copy"]=json!({"copy":"move"});
    let parsed=Recipe::from_value(r).unwrap();
    let err=gb_motion::environment::Environment::all(&parsed).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().expect("typed scene source reuse refusal");
    assert_eq!((d.code,d.path.as_str(),d.id.as_str()),("motion.sceneSourceReuse","/motion/clips/copy/copy","copy"));
    assert_eq!(d.received,Some(json!("move")));assert!(!d.allowed["enum"].as_array().unwrap().contains(&json!("move")));
}

#[test]
fn scene_does_not_remove_flat_ground_or_double_bake(){
    let tmp=scratch("scene-root");
    let mut r=recipe();
    r["motion"]["clips"]["move"]["ground"]=json!([[0.,0.4]]);
    r["motion"]["clips"]["move"]["rootMotion"]=json!([[0,0,0,0,0],[0.5,0,-0.05,0.2,15],[1,0,-0.1,0.4,30]]);
    let p=tmp.join("r.json");write_json(&p,&r);
    let old=tmp.join("old");
    cli(&["build",p.to_str().unwrap(),"--out",old.to_str().unwrap(),"--dense"]).unwrap();
    r["motion"]["clips"]["move"]["scene"]=scene();write_json(&p,&r);
    let out=tmp.join("new");
    cli(&["build",p.to_str().unwrap(),"--out",out.to_str().unwrap(),"--dense"]).unwrap();
    let g=out.join("scene_probe.glb");
    assert_eq!(std::fs::read(old.join("scene_probe.glb")).unwrap(),std::fs::read(&g).unwrap());
    let glb=Source::from_glb(&g,0).unwrap().with_scene_recipe(&Recipe::from_value(r).unwrap()).unwrap();
    let a=glb.scene(Some("move"),0.,None).unwrap();
    let b=glb.scene(Some("move"),1.,None).unwrap();
    assert!(b.meshes[0].positions.chunks_exact(3).any(|p|p[1]< -1e-3),"downhill creature should cross y=0");
    assert_eq!(a.meshes[2].positions,b.meshes[2].positions,"fixed ramp must never travel with baked creature");
    let result=cli(&["motion","scene-audit",g.to_str().unwrap(),"--recipe",p.to_str().unwrap(),"--clip","move"]).unwrap();
    assert_eq!(result["ground"],json!([[0.,0.4]]));
    std::fs::remove_dir_all(tmp).unwrap();
}

#[test]
fn scene_degrees_and_actionable_errors(){
    let mut r=recipe();r["motion"]["clips"]["move"]["scene"]=scene();
    let parsed=Recipe::from_value(r.clone()).unwrap();
    let error=gb_tools::environment::query(&parsed,"missing","no","+y",[0.,0.],0.).unwrap_err();
    let d=error.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str(),d.received.clone()),("scene.unknownClip","--clip",Some(json!("missing"))));assert_eq!(d.allowed["enum"],json!(["move"]));
    let error=gb_tools::environment::query(&parsed,"move","no","+y",[0.,0.],0.).unwrap_err();
    let d=error.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str(),d.received.clone()),("scene.unknownObject","--object",Some(json!("no"))));
    assert!(d.allowed["enum"].as_array().unwrap().contains(&json!("ramp")) && d.allowed["enum"].as_array().unwrap().contains(&json!("perch")));
    r["motion"]["clips"]["move"]["scene"]["probes"][0]["face"]=json!("bad");
    let error=gb_motion::environment::Environment::all(&Recipe::from_value(r.clone()).unwrap()).unwrap_err();
    let d=error.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str(),d.received.clone()),("motion.sceneFace","/motion/clips/move/scene/probes/0/face",Some(json!("bad"))));
    assert_eq!(d.allowed["enum"].as_array().unwrap().len(),6);assert!(!d.allowed["enum"].as_array().unwrap().contains(&json!("bad")));
    r["motion"]["clips"]["move"]["scene"]=scene();
    r["motion"]["clips"]["move"]["loop"]=json!(true);
    r["motion"]["clips"]["move"]["scene"]["objects"]["perch"]["keys"]=json!([
        {"time":0,"position":[0,0,0]},
        {"time":0.5,"position":[0.1,0,0],"rotation":[20,30,40]},
        {"time":1,"position":[0,0,0],"rotation":[0,360,0]}
    ]);
    let e=gb_motion::environment::Environment::all(&Recipe::from_value(r.clone()).unwrap()).unwrap();
    let perch=&e["move"].objects["perch"];
    let q=perch.pose(0.5).0;
    let expected=gb_motion::anim::m3::euler(20f64.to_radians(),30f64.to_radians(),40f64.to_radians()).to_quat();
    assert!(q.iter().zip(expected).all(|(a,b)|(a-b).abs()<1e-12));
    assert!(perch.pose(0.25).1[0]>0.049);
    r["motion"]["clips"]["move"]["scene"]["objects"]["perch"]["keys"][2]["rotation"]=json!([0,20,0]);
    assert!(gb_motion::environment::Environment::all(&Recipe::from_value(r).unwrap()).is_err());
}

#[test]
fn scene_strip_keeps_fixed_post_at_same_pixels(){
    let tmp=scratch("scene-fixed-camera");
    let mut r=recipe();
    let rest=Source::from_recipe(&Recipe::from_value(r.clone()).unwrap(),None,false).unwrap().scene(None,0.,None).unwrap();
    let (lo,hi)=rest.bounds();
    let span=0.5*(0..3).map(|k|hi[k]-lo[k]).fold(0.,f64::max);
    // Above the creature, so the stationary post is never occluded.
    let post=json!({"objects":{"post":{"shape":{"type":"box","size":[0.12*span,0.18*span,0.12*span]},
        "keys":[{"time":0,"position":[0.,hi[1]*0.5+0.23*span,(lo[2]+hi[2])*0.25]}]}}});
    let motion=json!([[0,0,0,0,0],[0.5,0,0,0.6*span,0],[1,0,0,1.2*span,0]]);
    r["motion"]["clips"]["move"]["scene"]=post.clone();
    r["motion"]["clips"]["move"]["rootMotion"]=motion;
    r["motion"]["clips"]["cycle"]=json!({"from":"rest","length":1,"loop":true,"ground":false,"tracks":{},
        "rootMotion":[[0,0,0,0,0],[0.5,0,0,0.6*span,0],[1,0,0,0,0]],"scene":post});
    let p=tmp.join("scene.json");write_json(&p,&r);
    let built=cli(&["build",p.to_str().unwrap(),"--out",tmp.join("build").to_str().unwrap(),"--dense"]).unwrap();
    let g=built["glb"].as_str().unwrap();
    let bounds=|file:&std::path::Path|{
        let (w,h,rgba)=gb_render::Image::load_png(&std::fs::read(file).unwrap()).unwrap();
        let mut b=[w,h,0,0];let mut count=0;
        for (i,p) in rgba.chunks_exact(4).enumerate(){
            if p[2] as i32-p[0] as i32>20 && p[1] as i32-p[0] as i32>10 {
                let (x,y)=(i%w,i/w);b[0]=b[0].min(x);b[1]=b[1].min(y);b[2]=b[2].max(x);b[3]=b[3].max(y);count+=1;
            }
        }
        assert!(count>20,"post missing from {}",file.display());b
    };
    for (mode,clip) in [("recipe","move"),("glb","move"),("recipe","cycle")] {
        let out=tmp.join(format!("{mode}-{clip}"));
        let mut args=vec!["render"];
        if mode=="glb"{args.extend(["--glb",g,"--scene-recipe",p.to_str().unwrap()]);}else{args.push(p.to_str().unwrap());}
        args.extend(["--clip",clip,"--frames","3","--views","side","--size","600x400","--out",out.to_str().unwrap()]);
        cli(&args).unwrap();
        let boxes=(0..3).map(|i|bounds(&out.join(format!("side_{clip}_{i:02}.png")))).collect::<Vec<_>>();
        assert_eq!(boxes[0],boxes[1],"{mode}/{clip}: {boxes:?}");
        assert_eq!(boxes[0],boxes[2],"{mode}/{clip}: {boxes:?}");
        // The single-frame path must still draw a post for both clip clocks.
        let single=tmp.join(format!("{mode}-{clip}-one"));
        let n=args.iter().position(|a|*a=="--frames").unwrap()+1;args[n]="1";
        let o=args.iter().position(|a|*a=="--out").unwrap()+1;args[o]=single.to_str().unwrap();
        cli(&args).unwrap();bounds(&single.join(format!("side_{clip}_00.png")));
    }
    std::fs::remove_dir_all(tmp).unwrap();
}
