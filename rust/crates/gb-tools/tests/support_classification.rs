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
        {"id":"probe","parent":"central_knee","at":[0,-0.345,-0.06],"radius":0.025,
         "contacts":{"heel":[0,-0.02,-0.02],"toe":[0,-0.02,0.02],"inner":[-0.03,-0.02,0],"outer":[0.03,-0.02,0]}}]});
    // This synthetic authored chain must genuinely reach the floor. Read
    // the actual central clay at rest before placing its contact markers,
    // rather than declaring a planted interval on an airborne marker.
    let asset=gb_rig::assemble(&Recipe::from_value(r.clone()).unwrap(),&Default::default()).unwrap();
    let j=asset.layout.skeleton.get("probe").unwrap();
    let points:Vec<gb_core::math::V3>=asset.positions.chunks_exact(3).enumerate()
        .filter(|(i,_)|asset.regions[asset.region[*i] as usize]=="central")
        .map(|(_,p)|[p[0] as f64,p[1] as f64,p[2] as f64]).collect();
    let sole=*points.iter().min_by(|a,b|a[1].total_cmp(&b[1])).expect("actual central support surface");
    assert!(sole[1].abs()<1e-3,"actual central skin must reach the floor: {sole:?}");
    // Use the actual near-floor material band, not fictitious markers
    // outside the mesh; the single sole marker is the lowest point.
    let low:Vec<_>=points.iter().copied().filter(|p|p[1]<sole[1]+0.004).collect();
    let edge=|axis:usize,sign:f64|*low.iter().max_by(|a,b|(sign*a[axis]).total_cmp(&(sign*b[axis]))).unwrap();
    let (heel,toe,inner,outer)=(edge(2,-1.),edge(2,1.),edge(0,-1.),edge(0,1.));
    assert!(toe[2]-heel[2]>1e-4&&outer[0]-inner[0]>1e-4,"actual patch must have width and length");
    let local=|p:gb_core::math::V3| {
        let d=[p[0]-j.position[0],p[1]-asset.ground-j.position[1],p[2]-j.position[2]];
        j.axes.map(|axis|gb_core::math::dot(axis,d))
    };
    r["skeleton"]["joints"][2]["contacts"]=json!({"sole":local(sole),"heel":local(heel),"toe":local(toe),"inner":local(inner),"outer":local(outer)});
    // A freely moving socket on the head, and a coordinate override of the
    // actual central sole. Neither name alone establishes the support role.
    r["sockets"] = json!([{"name":"hand_L","bone":"head","at":[0.1,1.1,0.55]},
        {"name":"socket_probe","bone":"probe","at":[0.01,sole[1]-asset.ground,sole[2]]}]);
    // The named hand can move independently, and the distinct central
    // support deliberately slips. Both are valid declared local X motions;
    // support identity, rather than generic joint limits, must tell them apart.
    r["rig"]["constraints"]["head"]["translation"] = json!([[0,0.14],[0,0],[0,0]]);
    r["rig"]["constraints"]["probe"] = json!({"translation":[[0,0.13],[0,0],[0,0]]});
    // This support-classification control tests a fixed planted patch, not
    // the stock body's idle oscillation. The inherited idle moves the
    // pelvis while the separate central chain isn't part of its leg IK.
    let track = |bone:&str, dx:f64| json!({"from":"rest","length":1,"loop":true,"ground":true,
        "tracks":{(format!("bone:{bone}.translation")):[[0,0,0,0],[0.5,dx,0,0],[1,0,0,0]]}});
    let plant=json!([{"id":"down","op":"plant","limb":"probe","at":0.0},{"id":"up","op":"release","limb":"probe","at":0.9}]);
    let mut control=track("probe",0.0);control["ops"]=plant.clone();
    let mut gesture=track("head",0.14);gesture["ops"]=plant.clone();
    let mut slip=track("probe",0.0);slip["ops"]=plant;
    // Author a valid stationary plant and a tiny released movement so the
    // actual exported file has a local channel. The negative modifies that
    // channel AFTER baking, never asking the engine to create a false plant.
    slip["tracks"]["bone:probe.translation"]=json!([[0,0,0,0],[0.9,0,0,0],[0.95,0.001,0,0],[1,0,0,0]]);
    r["motion"] = json!({"include":["control","gesture","slip"],"clips":{
        "control":control, "gesture":gesture, "slip":slip}});
    r
}

fn bytes_with(js:&Value,bin:&[u8])->Vec<u8>{
    let mut js=serde_json::to_vec(js).unwrap();
    while js.len()%4!=0 {js.push(b' ');}
    let mut bytes=b"glTF".to_vec();
    for n in [2u32,(28+js.len()+bin.len()) as u32,js.len() as u32] {bytes.extend(n.to_le_bytes());}
    bytes.extend(b"JSON");bytes.extend(js);bytes.extend((bin.len() as u32).to_le_bytes());
    bytes.extend(b"BIN\0");bytes.extend(bin);bytes
}
/// Seed a real 130mm local horizontal translation in the serialized planted
/// support's own existing channel. Preserve its authored allowed box, the
/// keys, intent/events, other supports and actual floor.
fn seeded_slip(glb:&mut GlbAsset){
    let j=&glb.glb.json;
    let n=j["nodes"].as_array().unwrap().iter().position(|v|v["name"]=="probe").unwrap();
    let a=j["animations"].as_array().unwrap().iter().find(|v|v["name"]=="slip").unwrap();
    let events=&a["extras"]["globberator"]["events"];
    assert!(events.as_array().unwrap().iter().any(|e|e["foot"]=="probe"&&e["type"]=="footdown"),"{events}");
    let ch=a["channels"].as_array().unwrap().iter().find(|v|v["target"]["node"]==n&&v["target"]["path"]=="translation").unwrap();
    let sampler=&a["samplers"][ch["sampler"].as_u64().unwrap() as usize];
    let (times,nc)=glb.glb.read(sampler["input"].as_u64().unwrap() as usize).unwrap();
    assert_eq!(nc,1);
    let acc=&j["accessors"][sampler["output"].as_u64().unwrap() as usize];
    assert_eq!(acc["componentType"],5126);assert_eq!(acc["type"],"VEC3");
    let view=&j["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
    let off=(acc["byteOffset"].as_u64().unwrap_or(0)+view["byteOffset"].as_u64().unwrap_or(0)) as usize;
    let stride=view["byteStride"].as_u64().unwrap_or(12) as usize;
    let bind=j["nodes"][n]["translation"][0].as_f64().unwrap();
    for (k,&t) in times.iter().enumerate(){
        let dx=0.13*(1.-(t-0.45).abs()/0.4).clamp(0.,1.);
        glb.glb.bin[off+k*stride..off+k*stride+4].copy_from_slice(&((bind+dx) as f32).to_le_bytes());
    }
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
    let clean=checks(&glb,&["control","gesture","slip"]);
    assert_eq!(clean["clips"]["slip"]["pass"],true,"{clean}");
    seeded_slip(&mut glb);
    let check = checks(&glb,&["control","gesture","slip"]);
    assert_eq!(check["clips"]["control"]["pass"], true, "{check}");
    assert_eq!(check["clips"]["gesture"]["pass"], true, "{check}");
    let failures = check["clips"]["slip"]["failures"].as_array().unwrap();
    assert_eq!(failures.len(),1,"{check}");
    assert_eq!(failures[0]["foot"],"probe");
    assert_eq!(failures[0]["gate"],"planted feet neither slide nor sink");
    assert!(failures[0]["detail"]["slide"].as_f64().unwrap()>0.10,"{failures:?}");
    // The actual exported geometry was deliberately not moved into the floor.
    let full = gates::check(&bytes_with(&glb.glb.json,&glb.glb.bin),&r,&built.report["validation"],None).unwrap();
    let ground = &full["gates"][2]["detail"];
    assert_eq!(ground["wholeMeshGround"]["pass"],true,"{ground}");
    assert!(ground["clips"]["gesture"].get("hand_L").is_none());

    let audit = motion_audit::audit(&glb,None,None,&Tolerance::default()).unwrap();
    assert!(audit.get("unmeasuredSupportClips").is_none(),"{audit}");
    assert_eq!(audit["clean"],false,"{audit}");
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

/// Preserve structural findings and complete support measurements even when
/// a valid authoritative descriptor has lost a node in the serialized GLB.
#[test]
fn missing_authoritative_marker_is_unmeasured_but_other_results_survive() {
    let r = Recipe::from_value(probe()).unwrap();
    let built = gb_tools::build_asset(&r, &gb_tools::BuildOptions { triangles:vec![3000],texture:64,ao_rays:1,..Default::default() }).unwrap();
    let mut original = GlbAsset::load(&built.glb).unwrap();
    seeded_slip(&mut original);
    let baseline = gates::check(&built.glb,&r,&built.report["validation"],None).unwrap();
    let names = baseline["gates"].as_array().unwrap().iter().map(|g|g["gate"].clone()).collect::<Vec<_>>();
    let bytes_with = |json: &Value| {
        let mut js=serde_json::to_vec(json).unwrap();
        while js.len()%4!=0 {js.push(b' ');}
        let bin=&original.glb.bin;
        let mut bytes=b"glTF".to_vec();
        for n in [2u32,(28+js.len()+bin.len()) as u32,js.len() as u32] {bytes.extend(n.to_le_bytes());}
        bytes.extend(b"JSON"); bytes.extend(js); bytes.extend((bin.len() as u32).to_le_bytes());
        bytes.extend(b"BIN\0"); bytes.extend(bin);
        bytes
    };
    // Retain the real moving central support so a different physical
    // finding must remain after losing a rolling heel or sole.
    for marker in ["contact_fore_L_heel","socket_fore_L"] {
        let mut js=original.glb.json.clone();
        js["nodes"].as_array_mut().unwrap().iter_mut().find(|n|n["name"]==marker).unwrap()["name"]=json!(format!("damaged_{marker}"));
        // The audit deliberately does not assume stance on an idle overlay.
        // Declare the independent central support's stance, as in the
        // external event-only control above, before expecting timed drift.
        let slip=js["animations"].as_array_mut().unwrap().iter_mut().find(|a|a["name"]=="slip").unwrap();
        slip["extras"]["globberator"]["events"]=json!([{"foot":"probe","phase":0.0,"time":0.0,"type":"footdown"}]);
        let bytes=bytes_with(&js);
        let glb=GlbAsset::load(&bytes).unwrap();
        let checked=gates::check(&bytes,&r,&built.report["validation"],None).unwrap();
        assert_eq!(checked["pass"],false);
        assert_eq!(checked["gates"].as_array().unwrap().iter().map(|g|g["gate"].clone()).collect::<Vec<_>>(), names);
        let findings=checked["gates"][0]["detail"]["findings"].as_array().unwrap();
        assert!(findings.iter().any(|f|f["code"]=="export.missingSocket" && f["bone"]==marker),"{findings:?}");
        let ground=&checked["gates"][2]["detail"];
        let row=&ground["clips"]["slip"]["fore_L"];
        assert_eq!(row["measured"],false,"{row}");
        assert_eq!(row["missingMarkers"],json!([marker]));
        for k in ["slide","sink","slideOfLeg","sinkOfLeg"] {assert!(row[k].is_null(),"{k}: {row}");}
        assert_eq!(row["pass"],false);
        assert_eq!(row["blocking"],true);
        assert!(ground["clips"]["slip"]["probe"]["slide"].as_f64().unwrap()>0.10,"{ground}");
        assert_eq!(ground["clips"]["control"]["hind_L"]["pass"],true);
        assert_eq!(ground["wholeMeshGround"]["pass"],true);
        assert!(ground["supportClassification"]["control"]["supports"].as_array().unwrap().iter().any(|v|v=="fore_L"));
        assert_eq!(ground["supportClassification"]["control"]["unmeasuredSupports"],json!([{"key":"fore_L","missingMarkers":[marker]}]));
        let behavior=&checked["behavior"]["clips"]["control"]["ground"];
        let br=behavior["feet"].as_array().unwrap().iter().find(|f|f["foot"]=="fore_L").unwrap();
        assert_eq!(br["measured"],false,"{br}");
        assert!(br["peakHorizontalSlip"].is_null() && br["peakGroundPenetration"].is_null() && br["peakSwingClearance"].is_null());
        assert!(behavior["support"].is_null());
        assert_eq!(behavior["status"], "partial");
        assert!(behavior["supportNote"].as_str().unwrap().contains("unmeasured"));
        assert!(behavior["feet"].as_array().unwrap().iter().any(|f|f["foot"]=="hind_L"&&f["peakGroundPenetration"].is_object()));
        let file = gates::check_file(&bytes, GlbAsset::load(&bytes).unwrap(), &[], &built.report["validation"]).unwrap();
        assert_eq!(file["pass"],false);
        assert_eq!(file["gates"][2]["detail"]["clips"]["control"]["fore_L"]["measured"],false);
        let clips=checks(&glb,&["control","slip"]);
        assert_eq!(clips["clips"]["control"]["pass"],false);
        assert!(clips["clips"]["slip"]["failures"].as_array().unwrap().iter().any(|f|f["foot"]=="probe"));
        let audit=motion_audit::audit(&glb,None,Some(vec!["slip".into()]),&Tolerance::default()).unwrap();
        let supports=&audit["clips"][0]["supports"];
        assert_eq!(supports["fore_L"]["measured"],false,"{supports}");
        assert_eq!(supports["fore_L"]["missingMarkers"],json!([marker]));
        assert!(supports["fore_L"]["measuredDuty"].is_null() && supports["fore_L"]["maxDrift"].is_null());
        assert!(supports["probe"]["maxDrift"].as_f64().unwrap()>0.10,"{supports}");
        assert!(audit["findings"].as_array().unwrap().iter().any(|f|f["kind"]=="slip" && f["chain"]=="probe"));
        // Free motion keeps its existing inapplicable ground gate. Structural
        // socket evidence and the classification still identify the loss.
        let anim=js["animations"].as_array_mut().unwrap().iter_mut().find(|a|a["name"]=="control").unwrap();
        anim["extras"]["globberator"]["grounded"]=json!(false);
        let air=GlbAsset::load(&bytes_with(&js)).unwrap();
        let clips=checks(&air,&["control"]);
        assert_eq!(clips["clips"]["control"]["pass"],false,"{clips}");
        assert!(clips["clips"]["control"]["failures"].as_array().unwrap().iter().all(|f|f["class"]=="structural"),"{clips}");
        assert!(clips["clips"]["control"]["failures"].as_array().unwrap().iter().any(|f|f["gate"]=="declared joint motion"),"{clips}");
        assert_eq!(clips["clips"]["control"]["supportClassification"]["unmeasuredSupports"],json!([{"key":"fore_L","missingMarkers":[marker]}]));
        assert!(clips["structure"].as_array().unwrap().iter().any(|f|f["code"]=="export.missingSocket" && f["bone"]==marker));
    }
    // An extra (non-anchor) contact is still part of the named patch. Its
    // absence cannot silently turn the complete patch into two anchors.
    let mut extra=original.glb.json.clone();
    extra["nodes"].as_array_mut().unwrap().iter_mut().find(|n|n["name"]=="contact_probe_outer").unwrap()["name"]=json!("damaged_outer");
    let bytes=bytes_with(&extra);let glb=GlbAsset::load(&bytes).unwrap();
    let checked=gates::check(&bytes,&r,&built.report["validation"],None).unwrap();
    let row=&checked["gates"][2]["detail"]["clips"]["control"]["probe"];
    assert_eq!(row["measured"],false);
    assert_eq!(row["missingMarkers"],json!(["contact_probe_outer"]));
    assert!(row["slide"].is_null() && row["sink"].is_null());
    let audit=motion_audit::audit(&glb,None,Some(vec!["control".into()]),&Tolerance::default()).unwrap();
    assert_eq!(audit["clips"][0]["supports"]["probe"]["measured"],false);
    assert_eq!(audit["clips"][0]["supports"]["probe"]["missingMarkers"],json!(["contact_probe_outer"]));
    // No surviving support can supply an in-place measured speed.
    let mut none=original.glb.json.clone();
    let soles:Vec<String>=none["scenes"][0]["extras"]["globberator"]["groundSupports"].as_array().unwrap()
        .iter().map(|f|f["sole"].as_str().unwrap().to_owned()).collect();
    for node in none["nodes"].as_array_mut().unwrap() {
        if node["name"].as_str().is_some_and(|n|soles.iter().any(|s|s==n)) {
            node["name"]=json!(format!("damaged_{}",node["name"].as_str().unwrap()));
        }
    }
    let bytes=bytes_with(&none);let g=GlbAsset::load(&bytes).unwrap();
    let checked=gates::check(&bytes,&r,&built.report["validation"],None).unwrap();
    assert_eq!(checked["pass"],false);
    assert_eq!(checked["behavior"]["clips"]["control"]["ground"]["status"],"unmeasured");
    let audit=motion_audit::audit(&g,None,Some(vec!["control".into()]),&Tolerance::default()).unwrap();
    assert!(audit["clips"][0]["speed"]["measured"].is_null() && audit["clips"][0]["stride"]["measured"].is_null());
    assert_eq!(audit["clips"][0]["supportClassification"]["unmeasuredSupports"].as_array().unwrap().len(),5);
    // Structurally malformed descriptors remain errors, not missing evidence.
    for malformed in [json!({}),json!([{"key":"fore_L","sole":""}]),json!([{"key":"fore_L","sole":"socket_fore_L","heel":"contact_fore_L_heel"}]),
        json!([{"key":"fore_L","sole":"socket_fore_L"},{"key":"fore_L","sole":"other"}])] {
        let mut js=original.glb.json.clone();
        js["scenes"][0]["extras"]["globberator"]["groundSupports"]=malformed;
        let bytes=bytes_with(&js);
        let g=GlbAsset::load(&bytes).unwrap();
        assert!(gates::check(&bytes,&r,&built.report["validation"],None).unwrap_err().to_string().contains("groundSupports"));
        assert!(motion_audit::audit(&g,None,None,&Tolerance::default()).unwrap_err().to_string().contains("groundSupports"));
    }
}
