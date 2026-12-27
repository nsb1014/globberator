//! Optional fast map: temporary labels must resolve to real assembled names.
mod common;
use serde_json::{json,Value};

#[test]
fn paged_map_uses_resolved_names_and_exact_revision() {
    let mut r=common::blank(&[[0.1,-0.4,0.12,0.1],[0.3,0.,0.18,0.14],[0.55,0.3,0.1,0.08]],&["base","chest","head"]);
    let mut joints=vec![json!({"id":"custom_probe","parent":"chest","at":[0.08,0.09,0.02],"mirror":true,
        "constraint":{"type":"hinge","axis":[0,1,0],"min":-20,"max":40}})];
    for i in 0..26 {
        joints.push(json!({"id":format!("detail_{i}"),"parent":"chest","at":[0.04+i as f64*0.001,0.05,0.03]}));
    }
    r["skeleton"]=json!({"joints":joints});
    r["rig"]["constraints"]=json!({"detail_0":{"type":"fixed"},"detail_1":{"type":"hinge","axis":[1,0,0],"min":0,"max":0},
        "detail_2":{"translation":[[-0.03,0.04],[0,0],[0,0]]}});
    r["motion"]=json!({"include":[]});
    let dir=common::scratch("joint-map");
    let recipe=dir.join("recipe.json");
    common::write_json(&recipe,&r);
    let p=recipe.to_str().unwrap();
    let digest=common::digest(&recipe);
    let graph=common::cli(&["rig","resolve",p]).unwrap();
    let out=dir.join("map");
    let map=common::cli(&["rig","inspect",p,"--out",out.to_str().unwrap(),"--map-only"]).unwrap();
    assert_eq!(map["revision"],graph["revision"]);
    assert_eq!(std::fs::read_to_string(out.join("joint-map.json")).unwrap(), gb_tools::jsfmt::pretty(&map)+"\n");
    assert_eq!(common::digest(&recipe),digest);
    let rows=map["joints"].as_array().unwrap();
    let resolved=graph["joints"].as_array().unwrap();
    assert!(rows.len()>24);
    assert_eq!(rows.len(),resolved.len());
    for (i,(a,b)) in rows.iter().zip(resolved).enumerate() {
        assert_eq!(a["id"],i+1);
        for k in ["name","parent","owner","rest"] { assert_eq!(a[k],b[k]); }
    }
    let row=|name:&str| rows.iter().find(|x|x["name"]==name).unwrap();
    for n in ["custom_probe_L","custom_probe_R"] { assert_eq!(row(n)["rotationStatus"],"declaredRange"); }
    assert_eq!(row("detail_0")["rotationStatus"],"fixed");
    assert_eq!(row("detail_1")["rotationStatus"],"declaredZero");
    assert_eq!(row("detail_2")["rotationStatus"],"undeclared");
    assert!(row("detail_2")["limit"]["translation"]["source"].is_string());
    assert_eq!(row("detail_3")["rotationStatus"],"undeclared");
    assert!(row("detail_3")["limit"].get("translation").is_none());
    let mut ids=vec![];
    for page in map["pages"].as_array().unwrap() {
        let list=page["ids"].as_array().unwrap();
        assert!(list.len()<=24);
        ids.extend(list.iter().map(|i|i.as_u64().unwrap()));
        let data=std::fs::read(page["sheet"].as_str().unwrap()).unwrap();
        let (_,_,pixels)=gb_render::Image::load_png(&data).unwrap();
        assert!(pixels.chunks_exact(4).any(|c|c[..3]==[164,62,19]));
    }
    assert_eq!(ids,(1..=rows.len() as u64).collect::<Vec<_>>());
    let f=dir.join("filter");
    let filtered=common::cli(&["rig","inspect",p,"--out",f.to_str().unwrap(),"--map-only","--joints","detail_0,detail_2"]).unwrap();
    assert_eq!(filtered["pages"][0]["ids"],json!([row("detail_0")["id"],row("detail_2")["id"]]));
    assert_eq!(filtered["joints"], Value::Array(rows.clone()));
    let argv=gb_tools::actions::to_argv("rig",&json!({"action":"inspect","recipe":p,"out":f,"map_only":true,"joints":"detail_0,detail_2"})).unwrap();
    assert_eq!(gb_tools::cmd::dispatch(&argv).unwrap(),filtered);
    assert!(common::cli(&["rig","inspect",p,"--out",f.to_str().unwrap(),"--map-only","--joints","1"]).is_err());
    assert!(!out.join("articulation.png").exists());
    r["rig"]["constraintGroups"]=json!([{"joints":[row("detail_3")["name"].clone()],"constraint":{"type":"hinge","axis":[1,0,0],"min":-20,"max":30}}]);
    common::write_json(&recipe,&r);
    let next=common::cli(&["rig","inspect",p,"--out",f.to_str().unwrap(),"--map-only","--joints","detail_3"]).unwrap();
    assert_ne!(next["revision"],map["revision"]);
    let declared=next["joints"].as_array().unwrap().iter().find(|x|x["name"]=="detail_3").unwrap();
    assert_eq!(declared["rotationStatus"],"declaredRange");
    assert_eq!(declared["limit"]["sourcePath"],"/rig/constraintGroups/0/constraint");
}
