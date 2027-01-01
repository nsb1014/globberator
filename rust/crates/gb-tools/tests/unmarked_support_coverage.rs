//! A grounded body can have no feet, or have feet without any declared markers.
//! Neither is evidence that foot slip was measured.
mod common;
use serde_json::{json, Value};
use std::path::Path;

const NOTE: &str = "No feet are marked, so foot slide wasn't measured.";

fn body() -> Value {
    let mut r = common::blank(&[[0.2,-0.3,0.12,0.1],[0.25,0.,0.14,0.12],[0.3,0.3,0.09,0.08]], &["base","chest","head"]);
    r["name"] = json!("unmarked");
    r["motion"] = json!({"fps":12,"clips":{
        "stand":{"from":"rest","length":1,"loop":false,"ground":true,"tracks":{}},
        "short":{"from":"rest","length":1,"loop":false,"ground":[[0.421,0.422]],"tracks":{}},
        "air":{"from":"rest","length":1,"loop":false,"ground":false,"tracks":{}},
        "unsaid":{"from":"rest","length":1,"loop":false,"tracks":{}},
        "travel":{"from":"rest","length":1,"loop":false,"ground":true,
            "rootMotion":[[0,0,0,0,0],[1,0,0,0.12,0]],"tracks":{}}
    }});
    r
}

fn build(r:&Value,label:&str)->Value {
    let dir=common::scratch(label);
    let path=dir.join("recipe.json"); common::write_json(&path,r);
    let out=dir.join("out");
    common::cli(&["build",path.to_str().unwrap(),"--out",out.to_str().unwrap(),"--lods","3000","--texture","64"]).unwrap()
}
fn audit(glb:&str, clips:&str)->Value {
    common::cli(&["motion","audit",glb,"--clips",clips]).unwrap()
}
fn bytes_with(js:&Value, bin:&[u8])->Vec<u8> {
    let mut js=serde_json::to_vec(js).unwrap();
    while js.len()%4!=0 {js.push(b' ');}
    let mut bytes=b"glTF".to_vec();
    for n in [2u32,(28+js.len()+bin.len()) as u32,js.len() as u32] {bytes.extend(n.to_le_bytes());}
    bytes.extend(b"JSON");bytes.extend(js);bytes.extend((bin.len() as u32).to_le_bytes());
    bytes.extend(b"BIN\0");bytes.extend(bin);bytes
}

#[test]
fn legless_ground_is_not_a_measured_foot_or_a_floor_failure() {
    let value=body();
    let v=build(&value,"unmarked-legless");
    let glb=v["glb"].as_str().unwrap();
    let g=gb_render::scene::GlbAsset::load(&std::fs::read(glb).unwrap()).unwrap();
    let floor=gb_tools::floor_measurements::measure(&g,None).unwrap();
    assert!(floor["clips"].as_array().unwrap().iter().all(|r|r["grounded"]==false||r["thirdDepthM"].as_f64().unwrap()<=0.003),"{floor}");
    let behavior=gb_tools::behavior::report(&g,&gb_core::Recipe::from_value(value).unwrap()).unwrap();
    assert_eq!(behavior["clips"]["stand"]["ground"]["status"],"unmeasured");
    assert_eq!(behavior["clips"]["air"]["ground"]["status"],"inapplicable");
    let a=audit(glb,"stand,short,travel,air,unsaid");
    assert!(a.get("clean").is_none(),"{a}");
    let absent=a["unmeasuredSupportClips"].as_array().unwrap();
    assert_eq!(absent.len(),3,"{a}");
    for name in ["stand","short","travel"] { assert!(absent.contains(&json!(name)),"{a}"); }
    assert_eq!(a["coverage"].as_str().unwrap().matches(NOTE).count(),1);
    let clip=|name:&str| a["clips"].as_array().unwrap().iter().find(|c|c["clip"]==name).unwrap();
    assert!(clip("stand")["speed"]["measured"].is_null());
    assert!(clip("short")["stride"]["measured"].is_null());
    assert!(clip("travel")["rootTravel"].as_f64().unwrap()>0.);
    assert!(clip("travel")["speed"]["measured"].as_f64().unwrap()>0.);
    for name in ["air","unsaid"] {
        let a=audit(glb,name);
        assert!(a.get("findings").is_none()&&a.get("unmeasuredSupportClips").is_none(),"{a}");
        let c=&a["clips"][0];
        assert_eq!(c["groundContact"],"not declared");
        assert!(c.get("supports").is_none()&&a.get("supportMeasurements").is_none(),"{a}");
    }
    let file=gb_tools::validate::validate_file(Path::new(glb),&[]).unwrap();
    assert_eq!(file["valid"],true,"{file}");
    // Outside files do not inherit native ground intent from an absent field.
    let mut external=gb_gltf::Glb::parse(&std::fs::read(glb).unwrap()).unwrap();
    let scene=external.json["scene"].as_u64().unwrap_or(0) as usize;
    external.json["scenes"][scene]["extras"]["globberator"].as_object_mut().unwrap().remove("groundSupports");
    for anim in external.json["animations"].as_array_mut().unwrap() {
        if anim["name"]=="stand" { anim["extras"]["globberator"].as_object_mut().unwrap().remove("type"); }
    }
    let unknown=gb_render::scene::GlbAsset::load(&bytes_with(&external.json,&external.bin)).unwrap();
    let a=gb_tools::motion_audit::audit(&unknown,None,Some(vec!["stand".into()]),&Default::default()).unwrap();
    assert!(a.get("unmeasuredSupportClips").is_none(),"{a}");
    external.json["animations"].as_array_mut().unwrap().iter_mut().find(|a|a["name"]=="stand").unwrap()["extras"]["globberator"]["grounded"]=json!(true);
    let known=gb_render::scene::GlbAsset::load(&bytes_with(&external.json,&external.bin)).unwrap();
    let a=gb_tools::motion_audit::audit(&known,None,Some(vec!["stand".into()]),&Default::default()).unwrap();
    assert!(a.get("clean").is_none(),"{a}");
    assert_eq!(a["unmeasuredSupportClips"],json!(["stand"]));
}

#[test]
fn unmarked_custom_chain_slide_and_measured_floor_fault_are_distinct() {
    let mut r=body();
    r["parts"]=json!([{"uid":"post","part":"prims","mirror":false,
        "mount":{"bind":["r0","r1",1],"theta":0,"depth":0.25,"frame":"world"},
        "params":{"chain":[[0,0,0],[0,-0.16,0],[0,-0.32,0]],"shapes":[
            {"type":"cone","a":[0,0,0],"b":[0,-0.32,0],"r":[0.065,0.045]},
            {"type":"ellipsoid","center":[0,-0.32,0.025],"radii":[0.07,0.045,0.09]}]}}]);
    r["rig"]["constraints"]=json!({"post":{"translation":[[-0.08,0.08],[-0.12,0],[0,0]]}});
    r["motion"]=json!({"fps":12,"clips":{
        "slide":{"from":"rest","length":1,"loop":false,"ground":true,
            "tracks":{"bone:post.translation":[[0,0,0,0],[1,0.08,0,0]]}},
        "sink":{"from":"rest","length":1,"loop":false,"ground":true,
            "tracks":{"bone:post.translation":[[0,0,0,0],[1,0,-0.12,0]]}},
        "air":{"from":"rest","length":1,"loop":false,"ground":false,"tracks":{}}
    }});
    let v=build(&r,"unmarked-custom-chain");
    let glb=v["glb"].as_str().unwrap();
    let doc=common::glb_json(Path::new(glb));
    let scene=doc["scene"].as_u64().unwrap_or(0) as usize;
    assert_eq!(doc["scenes"][scene]["extras"]["globberator"]["groundSupports"],json!([]));
    let g=gb_render::scene::GlbAsset::load(&std::fs::read(glb).unwrap()).unwrap();
    let floor=gb_tools::floor_measurements::measure(&g,None).unwrap();
    assert!(floor["clips"].as_array().unwrap().iter().any(|c|c["clip"]=="sink"&&c["thirdDepthM"].as_f64().unwrap()>0.003),"{floor}");
    assert!(floor["clips"].as_array().unwrap().iter().any(|c|c["clip"]=="slide"&&c["thirdDepthM"].as_f64().unwrap()<=0.003),"{floor}");
    let a=audit(glb,"slide,sink,air");
    assert!(a.get("clean").is_none(),"{a}");
    assert_eq!(a["unmeasuredSupportClips"],json!(["slide","sink"]));
    assert!(a["findings"].as_array().unwrap().iter().any(|f|f["clip"]=="sink"),"{a}");
}
