mod common;
use gb_core::{math::*,Recipe};
use serde_json::{json,Value};
use std::path::Path;

// Independent byte-authored GLB, not an exported model or second evaluator.
struct Fixture{j:Value,bin:Vec<u8>}
impl Fixture{
    fn new()->Self{Self{j:json!({"asset":{"version":"2.0"},"accessors":[],"bufferViews":[],"buffers":[{"byteLength":0}]}),bin:vec![]}}
    fn acc(&mut self,ty:&str,values:&[f32],bounds:bool)->usize{
        let n=match ty{"SCALAR"=>1,"VEC3"=>3,"VEC4"=>4,_=>panic!("type")};
        assert_eq!(values.len()%n,0);
        let view=self.j["bufferViews"].as_array().unwrap().len();
        let at=self.bin.len();for v in values{self.bin.extend(v.to_le_bytes())}
        self.j["bufferViews"].as_array_mut().unwrap().push(json!({"buffer":0,"byteOffset":at,"byteLength":values.len()*4}));
        let id=self.j["accessors"].as_array().unwrap().len();
        let mut a=json!({"bufferView":view,"componentType":5126,"count":values.len()/n,"type":ty});
        if bounds{
            let mut lo=vec![f32::INFINITY;n];let mut hi=vec![f32::NEG_INFINITY;n];
            for row in values.chunks_exact(n){for i in 0..n{lo[i]=lo[i].min(row[i]);hi[i]=hi[i].max(row[i]);}}
            a["min"]=json!(lo);a["max"]=json!(hi);
        }
        self.j["accessors"].as_array_mut().unwrap().push(a);self.j["buffers"][0]["byteLength"]=json!(self.bin.len());id
    }
    fn glb(&self)->Vec<u8>{
        let mut j=serde_json::to_vec(&self.j).unwrap();while j.len()%4!=0{j.push(b' ');}
        let mut bin=self.bin.clone();while bin.len()%4!=0{bin.push(0);}
        let mut b=b"glTF".to_vec();
        for x in [2,28+j.len()+bin.len(),j.len()]{b.extend((x as u32).to_le_bytes());}
        b.extend(b"JSON");b.extend(j);b.extend((bin.len() as u32).to_le_bytes());b.extend(b"BIN\0");b.extend(bin);b
    }
}
fn sampler(input:usize,output:usize,interpolation:&str)->Value{json!({"input":input,"output":output,"interpolation":interpolation})}
fn channel(sampler:usize,node:usize,path:&str)->Value{json!({"sampler":sampler,"target":{"node":node,"path":path}})}
fn ordered_fixture()->Fixture{
    let mut f=Fixture::new();
    f.j["nodes"]=json!([
        {"name":"same","children":[1,2,4],"scale":[2,3,4]},
        {"name":"same"},
        {"matrix":[2,0,0,0,0,1,0,0,0,0,1,0,0,0,1,1],"children":[3]},
        {"name":"cubic"},
        {"name":"turn","children":[5]},
        {"name":"pointer","translation":[1,0,0]},
        {"name":"morphOnly","mesh":0,"extras":{"globberator":{"object":"arbitrary metadata that must not be gathered"}}}
    ]);
    f.j["scenes"]=json!([{"nodes":[0,6],"extras":{"globberator":{"metersPerUnit":0.25}}}]);f.j["scene"]=json!(0);
    f.j["skins"]=json!([{"joints":[1,3,5],"skeleton":0}]);
    let p=f.acc("VEC3",&[0.,0.,0.,1.,0.,0.,0.,1.,0.],true);
    let delta=f.acc("VEC3",&[0.,0.,0.,0.,0.1,0.,0.,0.,0.],true);
    f.j["meshes"]=json!([{"primitives":[{"attributes":{"POSITION":p},"targets":[{"POSITION":delta}]}],"weights":[0.]}]);
    let t=f.acc("SCALAR",&[2.,4.],true);
    let step_t=f.acc("SCALAR",&[2.,3.,4.],true);
    let weight_t=f.acc("SCALAR",&[2.,5.],true);
    let root=f.acc("VEC3",&[1.,0.,0.,3.,0.,0.],false);
    let step=f.acc("VEC3",&[0.,1.,0.,0.,2.,0.,0.,3.,0.],false);
    // Cubic: start value 0, outgoing slope 2, end value 1, incoming slope 0.
    // dt=2, at f=.25 -> .71875, at f=.5 -> 1.0, unequal to LINEAR and STEP.
    let cubic=f.acc("VEC3",&[0.,0.,0., 0.,0.,0., 2.,0.,0., 0.,0.,0., 1.,0.,0., 0.,0.,0.],false);
    let half=std::f32::consts::FRAC_1_SQRT_2;
    let rotation=f.acc("VEC4",&[0.,0.,0.,1.,0.,0.,half,half],false);
    let weights=f.acc("SCALAR",&[0.,1.],false);
    let other=f.acc("VEC3",&[9.,0.,0.,10.,0.,0.],false);
    f.j["animations"]=json!([
        {"name":"duplicate","samplers":[sampler(t,other,"LINEAR")],"channels":[channel(0,0,"translation")]},
        {"name":"duplicate","samplers":[sampler(t,root,"LINEAR"),sampler(step_t,step,"STEP"),sampler(t,cubic,"CUBICSPLINE"),sampler(t,rotation,"LINEAR"),sampler(weight_t,weights,"LINEAR")],
            "channels":[channel(0,0,"translation"),channel(1,1,"translation"),channel(2,3,"translation"),channel(3,4,"rotation"),channel(4,6,"weights")]},
        {"samplers":[sampler(t,other,"LINEAR")],"channels":[channel(0,0,"translation")]}
    ]);
    f
}
fn mapping()->Value{
    json!({"source":{"metersPerUnit":1.,"up":"+Y","forward":"+Z","handedness":"right","frame":"world"},
        "animation":1,"clip":"act","length":3.,"rotations":["joint"],"rootTranslation":true,
        "landmarks":{"root":{"node":0,"bone":"pelvis"},"step":{"node":1,"bone":"joint"},"matrix":{"node":2,"bone":"joint"},
            "cubic":{"node":3,"bone":"tip"},"pointer":{"node":5,"bone":"tip","offsetM":[0.02,0,0]}},
        "sourceTimes":[2.,2.5,3.,4.,5.]})
}
fn call(dir:&Path,bytes:&[u8],m:&Value,label:&str)->anyhow::Result<(Value,Value)>{
    let src=dir.join("source.glb");let mp=dir.join("map.json");let out=dir.join(format!("{label}.json"));
    std::fs::write(&src,bytes)?;common::write_json(&mp,m);
    let a=common::digest(&src);let b=common::digest(&mp);let before=out.exists().then(||common::digest(&out));
    let r=common::cli(&["motion","glb-observations",src.to_str().unwrap(),"--map",mp.to_str().unwrap(),"--out",out.to_str().unwrap()]);
    assert_eq!(a,common::digest(&src));assert_eq!(b,common::digest(&mp));
    match r{
        Ok(r)=>Ok((r,common::read_json(&out))),
        Err(e)=>{assert_eq!(before,out.exists().then(||common::digest(&out)));Err(e)}
    }
}
fn inspect(dir:&Path,bytes:&[u8])->anyhow::Result<Value>{
    let src=dir.join("inspect.glb");std::fs::write(&src,bytes)?;
    common::cli(&["motion","glb-capture-inspect",src.to_str().unwrap()])
}
fn v(a:&Value)->V3{serde_json::from_value(a.clone()).unwrap()}
fn near(a:&Value,b:V3){assert!(len(sub(v(a),b))<1e-6,"{a} != {b:?}");}

#[test]
fn indexed_source_pivots_exact_interpolations_and_time(){
    let d=common::scratch("glb-capture-ordered");
    let b=ordered_fixture().glb();let i=inspect(&d,&b).unwrap();
    assert_eq!(i["nodes"][0]["name"],i["nodes"][1]["name"]);
    assert_eq!(i["nodes"][2]["name"],Value::Null);assert_eq!(i["nodes"][3]["parent"],2);
    assert_eq!(i["nodes"][3]["skinMembership"],json!([0]));
    assert_eq!(i["clips"][0]["name"],i["clips"][1]["name"]);assert_eq!(i["clips"][2]["name"],Value::Null);
    assert_eq!(i["clips"][1]["sourceInterval"],json!([2.,5.]));assert_eq!(i["clips"][1]["ignoredWeightChannels"],1);
    assert_eq!(i["clips"][1]["keyUnionCount"],4);assert_eq!(i["source"]["metersPerUnit"].as_f64(),Some(1.));
    let(r,o)=call(&d,&b,&mapping(),"ordered").unwrap();
    assert_eq!(r["sourceAnimation"],1);assert_eq!(r["sourceClip"]["ignoredWeightChannels"],1);
    assert_eq!(r["sourceTimesSeconds"],json!([2.,2.5,3.,4.,5.]));
    assert_eq!(o["samples"][0]["time"].as_f64(),Some(0.));assert_eq!(o["samples"][4]["time"].as_f64(),Some(3.));
    near(&o["samples"][1]["points"]["root"]["position"],[1.5,0.,0.]);
    near(&o["samples"][1]["points"]["step"]["position"],[1.5,3.,0.]); // holds previous key
    near(&o["samples"][2]["points"]["step"]["position"],[2.,6.,0.]);
    near(&o["samples"][2]["points"]["matrix"]["position"],[2.,0.,4.]);
    near(&o["samples"][1]["points"]["cubic"]["position"],[4.375,0.,4.]);
    near(&o["samples"][2]["points"]["cubic"]["position"],[6.,0.,4.]);
    let h=std::f64::consts::FRAC_1_SQRT_2;
    near(&o["samples"][2]["points"]["pointer"]["position"],[2.+2.*h,3.*h,0.]);
    near(&o["samples"][4]["points"]["cubic"]["position"],[7.,0.,4.]); // held after node keys, clip end driven by weights
    // Standard GLB metres: scene's Globberator scale extra must not be applied.
    near(&o["samples"][0]["points"]["root"]["position"],[1.,0.,0.]);
    let mut m=mapping();m["source"]["up"]=json!("+Z");m["source"]["forward"]=json!("-Y");m["source"]["targetOriginM"]=json!([0.2,0.3,0.4]);
    let(_,o)=call(&d,&b,&m,"axes").unwrap();near(&o["samples"][2]["points"]["step"]["position"],[2.2,0.3,-5.6]);
    // Source keys trimmed with exact off-key endpoints and explicit retime.
    let mut m=mapping();m.as_object_mut().unwrap().remove("sourceTimes");
    m["sourceInterval"]=json!([2.5,4.5]);m["every"]=json!(2);m["length"]=json!(1.);
    assert!(call(&d,&b,&m,"bad-retime").is_err());
    m["retime"]=json!(true);let(r,o)=call(&d,&b,&m,"retime").unwrap();
    assert_eq!(r["sourceTimesSeconds"],json!([2.5,4.,4.5]));assert_eq!(o["samples"][1]["time"].as_f64(),Some(0.75));
    // Select duplicate-name index 0 and unnamed index 2, not by name.
    for (index,label) in [(0,"first-duplicate"),(2,"unnamed")]{
        let mut m=mapping();m["animation"]=json!(index);m["length"]=json!(2.);m["sourceTimes"]=json!([2.,3.,4.]);
        let(_,o)=call(&d,&b,&m,label).unwrap();near(&o["samples"][0]["points"]["root"]["position"],[9.,0.,0.]);
    }
}
#[test]
fn rejects_malformed_source_before_existing_evaluator(){
    let d=common::scratch("glb-capture-invalid");
    let base=ordered_fixture();
    for (label,path,value) in [
        ("child-oob","/nodes/0/children",json!([999])),
        ("multiple-parent","/nodes/2/children",json!([1,3])),
        ("cycle","/nodes/2/children",json!([0,3])),
        ("mixed-trs","/nodes/2/translation",json!([0,0,0])),
    ]{
        let mut f=ordered_fixture();
        if label=="mixed-trs"{f.j["nodes"][2]["translation"]=value;}else{*f.j.pointer_mut(path).unwrap()=value;}
        assert!(inspect(&d,&f.glb()).is_err(),"{label}");
        assert!(call(&d,&f.glb(),&mapping(),label).is_err());
    }
    let mut f=ordered_fixture();f.j["nodes"][0]["scale"]=json!([1,2]);assert!(inspect(&d,&f.glb()).is_err());
    let mut f=ordered_fixture();f.j["nodes"][2]["matrix"][3]=json!(0.1);assert!(inspect(&d,&f.glb()).is_err());
    let mut f=ordered_fixture();f.j["nodes"][4]["rotation"]=json!([0,0,0,0]);assert!(inspect(&d,&f.glb()).is_err());
    let mut f=ordered_fixture();f.j["extensionsRequired"]=json!(["KHR_animation_pointer"]);assert!(inspect(&d,&f.glb()).is_err());
    let mut f=ordered_fixture();f.j["buffers"][0]["uri"]=json!("external.bin");assert!(inspect(&d,&f.glb()).is_err());
    let mut f=ordered_fixture();f.j["extensionsUsed"]=json!(["EXT_meshopt_compression"]);assert!(inspect(&d,&f.glb()).is_err());
    let mut b=base.glb();b.pop();assert!(inspect(&d,&b).is_err());
    // Inspect should explain a bad clip while another clip is still usable.
    for (label,path,value) in [
        ("interpolation","/animations/1/samplers/0/interpolation",json!("UNKNOWN")),
        ("sampler-oob","/animations/1/channels/0/sampler",json!(888)),
        ("animated-matrix","/animations/1/channels/0/target/node",json!(2)),
        ("target-oob","/animations/1/channels/0/target/node",json!(888)),
        ("missing-input","/animations/1/samplers/0/input",json!(888)),
        ("bad-output","/animations/1/samplers/0/output",json!(0)),
        ("weights-bad-shape","/animations/1/samplers/4/output",json!(0)),
    ]{
        let mut f=ordered_fixture();*f.j.pointer_mut(path).unwrap()=value;let b=f.glb();
        let i=inspect(&d,&b).unwrap();assert_eq!(i["clips"][1]["supported"],false,"{label}: {i}");
        assert!(call(&d,&b,&mapping(),label).is_err());
    }
    let mut f=ordered_fixture();let ch=f.j["animations"][1]["channels"][0].clone();f.j["animations"][1]["channels"].as_array_mut().unwrap().push(ch);
    assert!(call(&d,&f.glb(),&mapping(),"duplicate-channel").is_err());
    let f=ordered_fixture();let input=f.j["animations"][1]["samplers"][0]["input"].as_u64().unwrap() as usize;
    let view=f.j["accessors"][input]["bufferView"].as_u64().unwrap() as usize;
    let off=f.j["bufferViews"][view]["byteOffset"].as_u64().unwrap() as usize;
    for (label,mode) in [("sparse",0),("stride",1),("bad-count",2),("view-too-short",3),("duplicate-time",4),("nan-time",5),("offset-overflow",6)]{
        let mut f=ordered_fixture();
        match mode{
            0=>f.j["accessors"][input]["sparse"]=json!({}),
            1=>f.j["bufferViews"][view]["byteStride"]=json!(8),
            2=>f.j["accessors"][input]["count"]=json!(100000000),
            3=>f.j["bufferViews"][view]["byteLength"]=json!(4),
            4=>f.bin[off+4..off+8].copy_from_slice(&2f32.to_le_bytes()),
            5=>f.bin[off..off+4].copy_from_slice(&f32::NAN.to_le_bytes()),
            _=>f.j["accessors"][input]["byteOffset"]=json!(u64::MAX),
        }
        assert!(call(&d,&f.glb(),&mapping(),label).is_err(),"{label}");
    }
    let b=base.glb();
    for (key,val) in [("animation",json!(9)),("sourceInterval",json!([0.,3.])),("sourceTimes",json!([2.,3.,3.,5.])),("every",json!(2)),("length",json!(2.))]{
        let mut m=mapping();m[key]=val;assert!(call(&d,&b,&m,"bad-map").is_err(),"{key}");
    }
    let mut m=mapping();m["landmarks"]["root"]["node"]=json!(999);assert!(call(&d,&b,&m,"node").is_err());
    let mut m=mapping();m["source"]["metersPerUnit"]=json!(0.25);assert!(call(&d,&b,&m,"double-scale").is_err());
    let mut m=mapping();m["source"]["frame"]=json!("rootRelative");assert!(call(&d,&b,&m,"relative").is_err());
    let mut m=mapping();m["landmarks"]["root"]["offsetM"]=json!([10000.1,0,0]);assert!(call(&d,&b,&m,"offset").is_err());
    call(&d,&b,&mapping(),"kept").unwrap();let digest=common::digest(&d.join("kept.json"));
    assert!(call(&d,&b,&mapping(),"kept").is_err());assert_eq!(common::digest(&d.join("kept.json")),digest);
    let args=json!({"action":"glb-capture-inspect","glb":d.join("source.glb")});
    gb_tools::actions::complete("motion",&args).unwrap();
    assert_eq!(gb_tools::cmd::dispatch(&gb_tools::actions::to_argv("motion",&args).unwrap()).unwrap()["clips"][1]["supported"],true);
    assert!(gb_tools::actions::help(&["motion","glb-observations"]).unwrap().contains("sourceTimes"));
}
#[test]
fn large_actual_key_union_needs_explicit_selection(){
    let d=common::scratch("glb-capture-key-union");
    let mut f=Fixture::new();f.j["nodes"]=json!([{"name":"root"}]);
    f.j["scenes"]=json!([{"nodes":[0]}]);f.j["scene"]=json!(0);
    let keys:Vec<f32>=(0..129).map(|i|2.+i as f32/128.).collect();
    let positions:Vec<f32>=keys.iter().flat_map(|&t|[t,0.,0.]).collect();
    let t=f.acc("SCALAR",&keys,true);let p=f.acc("VEC3",&positions,false);
    f.j["animations"]=json!([{"samplers":[sampler(t,p,"LINEAR")],"channels":[channel(0,0,"translation")]}]);
    let b=f.glb();let mut m=json!({"source":{"metersPerUnit":1,"up":"+Y","forward":"+Z","handedness":"right","frame":"world"},
        "animation":0,"clip":"act","length":1,"rotations":[],"rootTranslation":true,"landmarks":{"root":{"node":0,"bone":"pelvis"}}});
    let e=call(&d,&b,&m,"too-many").unwrap_err();
    let diagnostic=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((diagnostic.code,diagnostic.path.as_str()),("glb.observationSamples","/every"));
    assert_eq!(diagnostic.received,Some(json!(129)));
    assert_eq!(diagnostic.allowed["maximum"],128);
    m["every"]=json!(3);let(r,o)=call(&d,&b,&m,"selected").unwrap();assert_eq!(r["sampleCount"],44);
    assert_eq!(r["sourceTimesSeconds"].as_array().unwrap().last().unwrap().as_f64(),Some(3.));
    assert_eq!(o["samples"].as_array().unwrap().last().unwrap()["time"].as_f64(),Some(1.));
}

#[test]
fn actual_animated_source_fit_and_export(){
    let d=common::scratch("glb-capture-fit");
    let mut r=gb_tools::ops::new_recipe("glb_fit","blank").unwrap();
    r["scale"]=json!({"metersPerUnit":0.8});r["clay"]["voxel"]=json!(0.018);
    r["skeleton"]=json!({"joints":[{"id":"hinge","parent":"chest","at":[0.2,0.02,0.03],"constraint":{"type":"hinge","axis":[0,0,1],"min":-35,"max":35}},
        {"id":"tip","parent":"hinge","at":[0.17,0.03,0.04]}]});
    r["motion"]=json!({"fps":60,"include":["act"],"clips":{"act":{"from":"rest","length":1.,"loop":false,"ground":false,"tracks":{}}}});
    let draft=gb_rig::asset::draft(&Recipe::from_value(r.clone()).unwrap()).unwrap();
    let pelvis=scale(sub(draft.bone("pelvis").unwrap().rest,[0.,draft.ground,0.]),0.8);
    let hinge=scale(sub(draft.bone("hinge").unwrap().rest,draft.bone("pelvis").unwrap().rest),0.8);
    let tip=scale(sub(draft.bone("tip").unwrap().rest,draft.bone("hinge").unwrap().rest),0.8);
    let mut f=Fixture::new();f.j["nodes"]=json!([{"name":"pelvis","children":[1]},{"name":"hinge","translation":hinge,"children":[2]},{"name":"tip","translation":tip}]);
    f.j["scenes"]=json!([{"nodes":[0],"extras":{"globberator":{"metersPerUnit":0.8}}}]);f.j["scene"]=json!(0);
    let t=f.acc("SCALAR",&[2.,2.5,3.],true);
    let travel:Vec<f32>=[[0.,0.,0.],[0.03,-0.01,0.05],[0.06,-0.02,0.1]].into_iter().flat_map(|v|add(pelvis,v).map(|x|x as f32)).collect();
    let p=f.acc("VEC3",&travel,false);
    let rotations:Vec<f32>=[0f64,20.,-15.].into_iter().flat_map(|a|{let h=a.to_radians()/2.;[0.,0.,h.sin() as f32,h.cos() as f32]}).collect();
    let q=f.acc("VEC4",&rotations,false);
    f.j["animations"]=json!([{"samplers":[sampler(t,p,"LINEAR"),sampler(t,q,"LINEAR")],"channels":[channel(0,0,"translation"),channel(1,1,"rotation")]}]);
    let m=json!({"source":{"metersPerUnit":1,"up":"+Y","forward":"+Z","handedness":"right","frame":"world"},"animation":0,
        "clip":"act","length":1,"rotations":["hinge"],"rootTranslation":true,
        "landmarks":{"pelvis":{"node":0,"bone":"pelvis"},"hinge":{"node":1,"bone":"hinge"},"tip":{"node":2,"bone":"tip"}}});
    let(_,obs)=call(&d,&f.glb(),&m,"observations").unwrap();
    let(si,co)=20f64.to_radians().sin_cos();
    let expected=add(add(add(pelvis,hinge),[0.03,-0.01,0.05]),[co*tip[0]-si*tip[1],si*tip[0]+co*tip[1],tip[2]]);
    near(&obs["samples"][1]["points"]["tip"]["position"],expected);
    let rp=d.join("recipe.json");common::write_json(&rp,&r);let digest=common::digest(&rp);
    let fitted=d.join("fitted");let report=common::cli(&["motion","fit",rp.to_str().unwrap(),"--observations",d.join("observations.json").to_str().unwrap(),"--out",fitted.to_str().unwrap()]).unwrap();
    println!("animated GLB fit {}",report["summary"]);assert_eq!(report["candidateWritten"],true);
    assert!(report["summary"]["afterRmsM"].as_f64().unwrap()<0.001,"{report}");
    assert_eq!(common::digest(&rp),digest);
    let candidate=Recipe::load(&fitted.join("recipe.json")).unwrap();
    let built=gb_tools::build_asset(&candidate,&gb_tools::BuildOptions{texture:64,ao_rays:2,triangles:vec![3000,1500,700],..Default::default()}).unwrap();
    assert_eq!(built.report["validation"]["errors"],0);
    let glb=gb_render::scene::GlbAsset::load(&built.glb).unwrap();let floor=built.report["groundShift"].as_f64().unwrap()*0.8;
    let mut worst:f64=0.;
    for s in obs["samples"].as_array().unwrap(){
        let joints=glb.joint_transforms(Some("act"),s["time"].as_f64().unwrap()).unwrap();
        for (name,point) in s["points"].as_object().unwrap(){
            let pos=joints.iter().find(|j|j.name==*name).unwrap().position;
            worst=worst.max(len(sub(sub(pos,[0.,floor,0.]),v(&point["position"]))));
        }
    }
    let root=glb.joint_transforms(Some("act"),1.).unwrap().into_iter().find(|j|j.name=="root").unwrap();
    println!("animated GLB actual target max {worst}m, fitted root {:?}",root.position);
    assert!(worst<0.002);assert!(len(sub(root.position,[0.06,-0.02,0.10]))<0.002);
    std::fs::write(d.join("actual.glb"),built.glb).unwrap();
}

fn cubic_rotation_fixture(antipodal:bool)->Fixture{
    let mut f=Fixture::new();
    f.j["nodes"]=json!([{"name":"turn","children":[1]},{"name":"child","translation":[1,0,0]}]);
    f.j["scenes"]=json!([{"nodes":[0]}]);f.j["scene"]=json!(0);
    let t=f.acc("SCALAR",&[2.,4.],true);
    // Actual key values are unit quaternions. With opposite signs and zero
    // tangents, the cubic midpoint is exactly zero, not an identity pose.
    let q0=if antipodal{[0.,0.,1.,0.]}else{[0.,0.,0.,1.]};
    let q1=if antipodal{[0.,0.,-1.,0.]}else{[0.,0.,1.,0.]};
    let values:Vec<f32>=[[0.;4],q0,[0.;4],[0.;4],q1,[0.;4]].into_iter().flatten().collect();
    let q=f.acc("VEC4",&values,false);
    f.j["animations"]=json!([{"name":"cubic-turn","samplers":[sampler(t,q,"CUBICSPLINE")],"channels":[channel(0,0,"rotation")]}]);
    f
}
#[test]
fn cubic_rotation_zero_interpolant_refused_only_for_capture(){
    let d=common::scratch("glb-capture-zero-quaternion");
    let b=cubic_rotation_fixture(true).glb();
    let i=inspect(&d,&b).unwrap();
    assert_eq!(i["clips"][0]["supported"],true); // valid keys, degeneracy only at an evaluated time
    let mut m=json!({"source":{"metersPerUnit":1,"up":"+Y","forward":"+Z","handedness":"right","frame":"world"},
        "animation":0,"clip":"act","length":2,"rotations":["joint"],"rootTranslation":false,
        "landmarks":{"child":{"node":1,"bone":"tip"}},"sourceTimes":[2.,4.]});
    let(_,o)=call(&d,&b,&m,"endpoints").unwrap();
    near(&o["samples"][0]["points"]["child"]["position"],[-1.,0.,0.]);
    near(&o["samples"][1]["points"]["child"]["position"],[-1.,0.,0.]);
    let saved=common::digest(&d.join("endpoints.json"));
    m["sourceTimes"]=json!([2.,3.,4.]);
    let err=call(&d,&b,&m,"midpoint").unwrap_err();
    let diagnostic=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((diagnostic.code,diagnostic.path.as_str()),("glb.cubicQuaternion","/nodes/0/rotation"));
    assert_eq!(diagnostic.received.as_ref().unwrap()["time"],3.);
    assert_eq!(diagnostic.received.as_ref().unwrap()["node"],0);
    assert_eq!(diagnostic.received.as_ref().unwrap()["value"],json!([0.,0.,0.,0.]));
    assert_eq!(diagnostic.allowed["normSquared"]["exclusiveMinimum"],0);
    assert!(call(&d,&b,&m,"endpoints").is_err());
    assert_eq!(saved,common::digest(&d.join("endpoints.json")));
    // The non-node-only loader keeps its prior behavior (no change to normal
    // render/build path). It normalized the singular interpolant to QID.
    let regular=gb_render::scene::GlbAsset::load(&b).unwrap();
    let old=regular.joint_transforms(Some("cubic-turn"),3.).unwrap();
    assert!(len(sub(old[1].position,[1.,0.,0.]))<1e-8);
    // A genuine nonzero cubic rotation still uses the same shared sampler.
    let good=cubic_rotation_fixture(false).glb();
    let(_,o)=call(&d,&good,&m,"good-cubic").unwrap();
    near(&o["samples"][0]["points"]["child"]["position"],[1.,0.,0.]);
    near(&o["samples"][1]["points"]["child"]["position"],[0.,1.,0.]);
    near(&o["samples"][2]["points"]["child"]["position"],[-1.,0.,0.]);
}

#[test]
fn float_clock_endpoint_snap_and_short_irregular_mismatch(){
    let d=common::scratch("glb-capture-clock-precision");
    let make=|keys:&[f32]|{
        let mut f=Fixture::new();f.j["nodes"]=json!([{"name":"root"}]);
        f.j["scenes"]=json!([{"nodes":[0]}]);f.j["scene"]=json!(0);
        let positions:Vec<f32>=keys.iter().flat_map(|&t|[t,0.,0.]).collect();
        let t=f.acc("SCALAR",keys,true);let p=f.acc("VEC3",&positions,false);
        f.j["animations"]=json!([{"samplers":[sampler(t,p,"LINEAR")],"channels":[channel(0,0,"translation")]}]);f.glb()
    };
    let b=make(&[0.,0.3,0.6,0.9,1.2]);
    let mut m=json!({"source":{"metersPerUnit":1,"up":"+Y","forward":"+Z","handedness":"right","frame":"world"},
        "animation":0,"clip":"act","length":1.2,"rotations":[],"rootTranslation":true,"landmarks":{"root":{"node":0,"bone":"pelvis"}}});
    let(r,o)=call(&d,&b,&m,"float-endpoint").unwrap();
    assert_eq!(r["retimed"],false);
    assert_eq!(r["sourceTimesSeconds"][4].as_f64(),Some(1.2f32 as f64));
    assert_eq!(o["samples"][4]["time"].as_f64(),Some(1.2));
    assert_eq!(o["samples"][3]["time"].as_f64(),Some(0.9f32 as f64));
    assert!(r["endpointSnapSeconds"].as_f64().unwrap()<0.);
    let start=0.3f32 as f64;let end=1.2f32 as f64;
    m["sourceInterval"]=json!([start,end]);m["every"]=json!(2);m["length"]=json!(0.9);
    let(r,o)=call(&d,&b,&m,"trim-float-stride").unwrap();
    assert_eq!(r["sourceTimesSeconds"],json!([start,0.9f32 as f64,end]));
    assert_eq!(r["retimed"],false);assert_eq!(o["samples"][2]["time"].as_f64(),Some(0.9));
    assert!(o["samples"].as_array().unwrap().windows(2).all(|w|w[0]["time"].as_f64()<w[1]["time"].as_f64()));
    // A close pair of true keys prevents a large arbitrary tolerance even
    // with a long span. Snap cannot consume or reorder the prior sample.
    let short=make(&[0.,0.9999,1.]);m.as_object_mut().unwrap().remove("sourceInterval");m["every"]=json!(1);m["length"]=json!(0.9999);
    assert!(call(&d,&short,&m,"irregular-mismatch").is_err());
    m["retime"]=json!(true);let(r,o)=call(&d,&short,&m,"irregular-explicit-retime").unwrap();
    assert_eq!(r["endpointSnapSeconds"],Value::Null);
    assert!(o["samples"].as_array().unwrap().windows(2).all(|w|w[0]["time"].as_f64()<w[1]["time"].as_f64()));
}
