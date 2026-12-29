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
        "ramp":{"shape":{"type":"box","size":[2,0.2,2]},"keys":[{"time":0,"position":[0,-0.1,0],"rotation":[0.0871557427,0,0,0.9961946981]}]},
        "step":{"shape":{"type":"box","size":[1,0.2,0.5]},"keys":[{"time":0,"position":[0,-0.15,1.2],"rotation":[0,0,0,1]}]},
        "perch":{"shape":{"type":"cylinder","radius":0.08,"height":1.},"keys":[{"time":0,"position":[0,0.2,0],"rotation":[0,0,0,1]},{"time":1,"position":[0.4,0.2,0],"rotation":[0,0,0.7071067812,0.7071067812]}]}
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
    let report=cli(&["motion","scene-audit",b.to_str().unwrap(),"--recipe",src.to_str().unwrap(),"--clip","move"]).unwrap();
    assert_eq!(report["advisory"],true);assert_eq!(report["ground"],false);assert!(!report["probes"].as_array().unwrap().is_empty());
    assert!(report["rows"].as_array().unwrap().iter().any(|x|x["lod"]==1&&x["object"]=="perch"));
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
        let mut bad_r=r.clone();bad_r["motion"]["clips"]["move"]["scene"]["objects"]["ramp"]["keys"][0][field]=bad;
        let err=gb_motion::environment::Environment::all(&Recipe::from_value(bad_r).unwrap()).unwrap_err().to_string();
        assert!(err.contains("motion.clips.move.scene"),"{err}");
    }
    let parsed=Recipe::from_value(r.clone()).unwrap();
    assert!(gb_tools::environment::query(&parsed,"move","ramp","+y",[99.,0.],0.).is_err());
    r["motion"]["clips"]["copy"]=json!({"copy":"move"});
    let parsed=Recipe::from_value(r).unwrap();
    let err=gb_motion::environment::Environment::all(&parsed).unwrap_err().to_string();
    assert!(err.contains("motion.clips.copy")&&err.contains("directly"));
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
