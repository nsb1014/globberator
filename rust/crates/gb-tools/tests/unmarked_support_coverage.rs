//! A grounded body can have no feet, or have feet without any declared markers.
//! Neither is evidence that foot slip was measured.
mod common;
use serde_json::{json, Value};
use std::path::Path;

const NOTE: &str = "No feet are marked, so foot slide wasn't measured. For authored custom supports, declare the heel/toe points; see globberator describe --field skeleton.joints.contacts.";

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

fn check(r:&Value, label:&str)->Value {
    let dir=common::scratch(label);
    let path=dir.join("recipe.json"); common::write_json(&path,r);
    let out=dir.join("out");
    common::check_saved(&["check",path.to_str().unwrap(),"--only","ground","--fresh","--out",out.to_str().unwrap(),"--lods","3000","--texture","64"]).unwrap()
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
fn ground_gate(report:&Value)->&Value {
    report["gates"]["gates"].as_array().unwrap().iter().find(|g|g["gate"]=="planted feet neither slide nor sink").unwrap()
}

#[test]
fn legless_ground_is_not_a_measured_foot_or_a_floor_failure() {
    let v=check(&body(),"unmarked-legless");
    assert_eq!(v["checks"]["ground"]["result"],"passed","{v}");
    let coverage=v["coverage"].as_str().unwrap();
    assert_eq!(coverage.matches(NOTE).count(),1,"{v}");
    assert!(coverage.contains("stand")&&coverage.contains("short")&&coverage.contains("travel"),"{v}");
    let affected=coverage.rsplit_once("(Clips: ").unwrap().1.trim_end_matches(".)");
    assert_eq!(affected.split(", ").collect::<std::collections::BTreeSet<_>>(),["short","stand","travel"].into_iter().collect(),"{v}");
    let full=common::read_json(Path::new(v["report"].as_str().unwrap()));
    let gate=ground_gate(&full);
    assert_eq!(gate["pass"],true);
    assert_eq!(gate["detail"]["wholeMeshGround"]["pass"],true);
    assert_eq!(v["behavior"]["clips"]["stand"]["ground"]["status"],"unmeasured");
    assert_eq!(v["behavior"]["clips"]["air"]["ground"]["status"],"inapplicable");
    let glb=v["glb"].as_str().unwrap();
    let a=audit(glb,"stand,short,travel,air,unsaid");
    assert!(a["clean"].is_null(),"{a}");
    let absent=a["unmeasuredSupportClips"].as_array().unwrap();
    assert_eq!(absent.len(),3,"{a}");
    for name in ["stand","short","travel"] { assert!(absent.contains(&json!(name)),"{a}"); }
    assert_eq!(a["coverage"].as_str().unwrap().matches(NOTE).count(),1);
    let clip=|name:&str| a["clips"].as_array().unwrap().iter().find(|c|c["clip"]==name).unwrap();
    assert!(clip("stand")["speed"]["measured"].is_null());
    assert!(clip("short")["stride"]["measured"].is_null());
    assert!(clip("travel")["rootTravel"].as_f64().unwrap()>0.);
    assert!(clip("travel")["speed"]["measured"].as_f64().unwrap()>0.);
    assert_eq!(audit(glb,"air")["clean"],true);
    assert_eq!(audit(glb,"unsaid")["clean"],true);
    let file=common::check_saved(&["check","--glb",glb,"--only","all"]).unwrap();
    assert_eq!(file["coverage"].as_str().unwrap().matches(NOTE).count(),1);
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
    assert!(a["clean"].is_null(),"{a}");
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
    let v=check(&r,"unmarked-custom-chain");
    assert_eq!(v["checks"]["ground"]["result"],"failed","{v}");
    assert_eq!(v["coverage"].as_str().unwrap().matches(NOTE).count(),1);
    let glb=v["glb"].as_str().unwrap();
    let doc=common::glb_json(Path::new(glb));
    let scene=doc["scene"].as_u64().unwrap_or(0) as usize;
    assert_eq!(doc["scenes"][scene]["extras"]["globberator"]["groundSupports"],json!([]));
    let full=common::read_json(Path::new(v["report"].as_str().unwrap()));
    let gate=ground_gate(&full);
    assert_eq!(gate["pass"],false);
    let floor=&gate["detail"]["wholeMeshGround"]["clips"];
    assert!(floor.as_array().unwrap().iter().any(|c|c["clip"]=="sink"&&c["pass"]==false),"{floor}");
    assert!(floor.as_array().unwrap().iter().any(|c|c["clip"]=="slide"&&c["pass"]==true),"{floor}");
    let a=audit(glb,"slide,sink,air");
    assert!(a["clean"].is_null(),"{a}");
    assert_eq!(a["unmeasuredSupportClips"],json!(["slide","sink"]));
    assert!(a["findings"].as_array().unwrap().iter().any(|f|f["clip"]=="sink"),"{a}");
}
