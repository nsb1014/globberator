//! Support selection from the actual exported rig, not arbitrary socket names.
#[path = "common/bodies.rs"]
mod bodies;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use gb_tools::{gates, motion_audit::{self, Tolerance}};
use serde_json::{json, Value};

fn probe() -> Value {
    let mut r = bodies::walker("support_probe");
    r["clay"]["voxel"] = json!(0.023);
    r["scale"] = json!({"metersPerUnit":1});
    r.as_object_mut().unwrap().remove("expectations");
    // A central authored chain with two joints under the pelvis and a foot
    // patch. Its name deliberately contains neither fore/hind nor a side.
    r["skeleton"] = json!({"joints":[
        {"id":"central","parent":"pelvis","station":"r1","at":[0,-0.1,-0.05],"radius":0.03},
        {"id":"central_knee","parent":"central","at":[0,-0.31,0.06],"radius":0.028},
        {"id":"probe","parent":"central_knee","at":[0,-0.31,-0.06],"radius":0.025,
         "contacts":{"heel":[0,-0.02,-0.02],"toe":[0,-0.02,0.02],"inner":[-0.03,-0.02,0],"outer":[0.03,-0.02,0]}}]});
    // A freely moving socket on the head, and a coordinate override of the
    // actual central sole. Neither name alone establishes the support role.
    r["sockets"] = json!([{"name":"hand_L","bone":"head","at":[0.1,1.1,0.55]},
        {"name":"socket_probe","bone":"probe","at":[0.01,0.01,-0.75]}]);
    let track = |bone:&str, dx:f64| json!({"base":"idle","ground":true,
        "overlay":{(format!("bone:{bone}.translation")):[[0,0,0,0],[0.5,dx,0,0],[1,0,0,0]]}});
    r["motion"] = json!({"include":["control","gesture","slip"],"clips":{
        "control":track("probe",0.0), "gesture":track("head",0.14), "slip":track("probe",0.13)}});
    r
}

fn checks(glb: &GlbAsset, names:&[&str]) -> Value {
    gates::export_clip_gates(glb, &names.iter().map(|n|n.to_string()).collect::<Vec<_>>()).unwrap()
}

#[test]
fn actual_supports_exclude_moving_hand_socket_and_check_central_patch() {
    let r = Recipe::from_value(probe()).unwrap();
    let built = gb_tools::build_asset(&r, &gb_tools::BuildOptions { triangles:vec![3000],texture:64,ao_rays:1,..Default::default() }).unwrap();
    assert_eq!(built.report["validation"]["errors"],0);
    let mut glb = GlbAsset::load(&built.glb).unwrap();
    let metadata = &glb.glb.json["scenes"][0]["extras"]["globberator"];
    let supports = metadata["groundSupports"].as_array().unwrap();
    assert_eq!(supports.len(), 5, "{supports:?}");
    assert!(!supports.iter().any(|v|v["key"]=="hand_L"));
    let center = supports.iter().find(|v|v["key"]=="probe").unwrap();
    assert_eq!(center["sole"],"socket_probe");
    assert_eq!(center["heel"],"contact_probe_heel");
    assert_eq!(center["toe"],"contact_probe_toe");
    assert_eq!(center["extra"],json!(["contact_probe_inner","contact_probe_outer"]));
    let rest = glb.joint_positions(None,0.).unwrap();
    let sole = rest.iter().find(|(n,_)|n=="socket_probe").unwrap().1;
    assert!((sole[0]-0.01).abs()<1e-6,"coordinate override changed: {sole:?}");
    let check = checks(&glb,&["control","gesture","slip"]);
    assert_eq!(check["clips"]["control"]["pass"], true, "{check}");
    assert_eq!(check["clips"]["gesture"]["pass"], true, "{check}");
    let failures = check["clips"]["slip"]["failures"].as_array().unwrap();
    assert_eq!(failures.len(),1,"{check}");
    assert_eq!(failures[0]["foot"],"probe");
    assert_eq!(failures[0]["gate"],"planted feet neither slide nor sink");
    assert!(failures[0]["detail"]["slide"].as_f64().unwrap()>0.10,"{failures:?}");
    // The actual exported geometry was deliberately not moved into the floor.
    let full = gates::check(&built.glb,&r,&built.report["validation"],None).unwrap();
    let ground = &full["gates"][2]["detail"];
    assert_eq!(ground["wholeMeshGround"]["pass"],true,"{ground}");
    assert!(ground["clips"]["gesture"].get("hand_L").is_none());

    let audit = motion_audit::audit(&glb,None,None,&Tolerance::default()).unwrap();
    for clip in audit["clips"].as_array().unwrap() {
        let supports = clip["supports"].as_object().unwrap();
        assert_eq!(supports.len(),5,"{clip}");
        assert!(!supports.contains_key("hand_L") && !supports.contains_key("head"));
        assert_eq!(supports["probe"]["markers"],json!(["contact_probe_heel","contact_probe_toe","contact_probe_inner","contact_probe_outer"]));
    }
    // External files may not carry our metadata. A heel/toe pair still
    // identifies the central support, but the unrelated hand remains unknown.
    glb.glb.json["scenes"][0]["extras"]["globberator"].as_object_mut().unwrap().remove("groundSupports");
    let check = checks(&glb,&["gesture","slip"]);
    assert_eq!(check["clips"]["gesture"]["pass"],true,"{check}");
    assert_eq!(check["clips"]["slip"]["pass"],false,"{check}");
    // Model an external clip that explicitly declares a central footfall,
    // and an event-only foot (no heel/toe markers). Non-footfall and invalid
    // phase events must not turn hand sockets into feet.
    for node in glb.glb.json["nodes"].as_array_mut().unwrap() {
        if matches!(node["name"].as_str(),Some("contact_fore_L_heel"|"contact_fore_L_toe")) {
            node["name"]=json!(format!("unclassified_{}",node["name"].as_str().unwrap()));
        }
    }
    let m = &mut glb.glb.json["animations"].as_array_mut().unwrap().iter_mut().find(|c|c["name"]=="slip").unwrap()["extras"]["globberator"];
    m["events"]=json!([
        {"foot":"probe","phase":0.0,"time":0.0,"type":"footdown"},
        {"foot":"fore_L","phase":0.0,"time":0.0,"type":"footdown"},
        {"foot":"hand_L","phase":0.0,"time":0.0,"type":"grip"},
        {"foot":"hand_L","phase":2.0,"type":"footdown"}]);
    // Reload serialized bytes so the playback reader refreshes its node-name table.
    let mut js=serde_json::to_vec(&glb.glb.json).unwrap();
    while js.len()%4!=0 {js.push(b' ');}
    let bin=&glb.glb.bin;
    let mut bytes=b"glTF".to_vec();
    for n in [2u32,(28+js.len()+bin.len()) as u32,js.len() as u32] {bytes.extend(n.to_le_bytes());}
    bytes.extend(b"JSON"); bytes.extend(js); bytes.extend((bin.len() as u32).to_le_bytes());
    bytes.extend(b"BIN\0"); bytes.extend(bin);
    let external=GlbAsset::load(&bytes).unwrap();
    let audit=motion_audit::audit(&external,None,Some(vec!["slip".into()]),&Tolerance::default()).unwrap();
    let s=&audit["clips"][0]["supports"];
    assert!(s.get("hand_L").is_none(),"{s}");
    assert_eq!(s["fore_L"]["markers"],json!(["socket_fore_L"]));
    assert_eq!(s["probe"]["markers"].as_array().unwrap().len(),4);
    assert!(audit["findings"].as_array().unwrap().iter().any(|f|f["kind"]=="slip" && f["chain"]=="probe"),"{audit}");
}
