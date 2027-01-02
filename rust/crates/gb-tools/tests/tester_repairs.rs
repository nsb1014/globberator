//! Regressions for reported command/description mismatches.
mod common;
use gb_core::diagnostic::Diagnostic;
use serde_json::{json,Value};

fn recipe()->Value {
    let mut r=common::blank(&[[0.2,-0.3,0.12,0.1],[0.25,0.,0.14,0.12],[0.3,0.3,0.09,0.08]],&["base","chest","head"]);
    r["parts"]=json!([{"uid":"tab","part":"prims","mirror":true,"mount":{"bind":["r0","r1",0.5],"theta":0,"depth":1},"params":{"shapes":[{"type":"ellipsoid","center":[0,0,0],"radii":[0.05,0.06,0.07]}]}}]);
    r["limbs"]=json!([common::limb("arm","arm",json!(["r0","r1",0.5]),0.,1.,json!([[0.12,-0.2,0.05],[0.05,0.,0.12]]),json!([0.04,0.035,0.02]))]);
    r
}

#[test]
fn mirrored_origins_and_accepted_limb_ids_are_reported() {
    let mut r=recipe();
    let dir=common::scratch("describe-mirror");let path=dir.join("r.json");common::write_json(&path,&r);
    let p=path.to_str().unwrap();
    let desc=common::cli(&["describe",p]).unwrap();
    let tab=desc["items"].as_array().unwrap().iter().find(|v|v["uid"]=="tab").unwrap();
    let left: [f64;3]=serde_json::from_value(tab["origins"]["tab_L"].clone()).unwrap();
    let right: [f64;3]=serde_json::from_value(tab["origins"]["tab_R"].clone()).unwrap();
    assert!(left[0]>0.02 && right[0]< -0.02);
    assert!((left[0]+right[0]).abs()<0.0002);
    assert!((left[1]-right[1]).abs()<0.0002 && (left[2]-right[2]).abs()<0.0002);
    let graph=common::cli(&["describe","--motion",p]).unwrap();
    let ids=graph["limbs"].as_array().unwrap().iter().map(|e|e["id"].as_str().unwrap()).collect::<Vec<_>>();
    assert!(ids.contains(&"arm_L") && ids.contains(&"arm_R"));
    r["motion"]=json!({"clips":{"bad":{"length":1,"ops":[{"op":"reach","limb":"arm/L","target":[0.2,0.,0.]}]}}});
    common::write_json(&path,&r);
    let e=common::cli(&["motion","plan",p]).unwrap_err();let d=e.downcast_ref::<Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("motion.unknownLimb","/motion/clips/bad/ops/0/limb"));
    assert_eq!(d.received,Some(json!("arm/L")));
    let allowed=d.allowed["enum"].as_array().unwrap();
    assert!(allowed.contains(&json!("arm_L"))&&allowed.contains(&json!("arm_R")));
}

#[test]
fn invalid_lod_view_identifies_the_bad_value() {
    let dir=common::scratch("lod-invalid-view");let out=dir.join("out");let source=dir.join("missing.glb");
    let e=common::cli(&["lod","review",source.to_str().unwrap(),"--out",out.to_str().unwrap(),"--views","front,rear"]).unwrap_err();
    let d=e.downcast_ref::<Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("lod.reviewView","--views"));assert_eq!(d.received,Some(json!("rear")));
    assert_eq!(d.allowed["enum"],json!(["side","front","top"]));assert!(!out.exists());
}

#[test]
fn dense_build_identifies_unexported_layers_and_video_accepts_positional_glb() {
    let dir=common::scratch("dense-material-video");let p=dir.join("r.json");let out=dir.join("out");
    let mut r=common::blank(&[[0.2,-0.3,0.12,0.1],[0.25,0.,0.14,0.12],[0.3,0.3,0.09,0.08]],&["base","chest","head"]);
    r["material"]=json!({"blue":{"color":[0,0,1]}});
    r["motion"]=json!({"clips":{"a":{"length":1,"tracks":{}},"b":{"length":1,"tracks":{}}}});
    common::write_json(&p,&r);
    let field=common::cli(&["describe","--field","material"]).unwrap();
    assert!(field["fact"].as_str().unwrap().contains("Object keyed by layer name"));
    let b=common::cli(&["build",p.to_str().unwrap(),"--out",out.to_str().unwrap(),"--dense"]).unwrap();
    assert_eq!(b["materialLayersOmitted"],json!(["blue"]));
    let glb=b["glb"].as_str().unwrap();
    let doc=common::glb_json(std::path::Path::new(glb));
    assert_eq!(doc["materials"].as_array().unwrap().len(),1);
    assert_eq!(doc["materials"][0]["name"],"Globberator Clay");
    let movie=dir.join("movie.mp4");let movie=movie.to_str().unwrap();
    // Two actual exported clips exceed the combined frame budget before ffmpeg.
    // Both forms must load the GLB and return identical structured evidence.
    let pos=common::cli(&["video",glb,"--out",movie,"--seconds","400","--clips","a,b"]).unwrap_err();
    let flag=common::cli(&["video","--glb",glb,"--out",movie,"--seconds","400","--clips","a,b"]).unwrap_err();
    for e in [&pos,&flag] {
        let d=e.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("video.frameBudget","--seconds"));
    }
    assert_eq!(pos.downcast_ref::<Diagnostic>().unwrap().received,flag.downcast_ref::<Diagnostic>().unwrap().received);
    assert!(!std::path::Path::new(movie).exists());
}
