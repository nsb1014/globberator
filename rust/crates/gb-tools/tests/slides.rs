//! `slide`: parts that move along a line between two limits.
mod common;
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

/// A bent trunk with a pair of blades that slide out of its flanks, each with
/// a second blade that slides out of the first.
fn recipe(most: f64, keys: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("slider", "blank").unwrap();
    r["spine"] = json!([(0.0, 0.42, -0.6, 0.05), (0.06, 0.38, -0.2, 0.13), (0.08, 0.36, 0.2, 0.13), (0.0, 0.3, 0.6, 0.05)].iter().enumerate()
        .map(|(i, (x, y, z, w))| json!({"id": format!("s{i}"), "x": x, "y": y, "z": z, "w": w, "h": w})).collect::<Vec<_>>());
    r["rig"] = json!({"spine": [{"name": "pelvis", "station": "s0"}, {"name": "chest", "station": "s3"}]});
    r["clay"]["voxel"] = json!(0.015);
    let blade = |roll: f64, slide: Value| json!({"slide": slide, "shapes": [{"type": "plate", "length": 0.2, "width": 0.05, "thickness": 0.012, "roll": roll}]});
    r["parts"] = json!([
        {"uid": "outer", "part": "prims", "mirror": true, "orient": "surface", "inset": 0.125, "mount": {"bind": ["s1", "s2", 0.5], "theta": 0},
         "connect": [{"mode": "overlap", "to": "body"}], "params": blade(0.0, json!({"axis": [0, 1, 0], "range": [0, most]}))},
        {"uid": "inner", "part": "prims", "on": "outer", "orient": "native", "connect": [{"mode": "overlap", "to": "outer"}],
         "params": blade(-90.0, json!({"axis": [1, 0, 0], "range": [-0.02, 0.1]}))}]);
    r["motion"] = json!({"include": ["out"], "clips": {"out": {"length": 1, "loop": true, "tracks": {
        "bone:outer_L.slide": keys, "bone:outer_R.slide": keys, "bone:inner_L.slide": [[0, -0.02], [0.5, 0.1], [1, -0.02]]}}}});
    r
}

fn build(r: Value) -> anyhow::Result<gb_tools::BuildResult> {
    gb_tools::build_asset(&Recipe::from_value(r)?, &gb_tools::BuildOptions { texture: 64, ao_rays: 4, ..Default::default() })
}

#[test]
fn a_part_slides_between_its_limits_and_stays_seated_at_every_detail_level() {
    let b = build(recipe(0.12, json!([[0, 0], [0.5, 0.12], [1, 0]]))).unwrap();
    let glb = GlbAsset::load(&b.glb).unwrap();
    let scale_m = glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    // How far a bone has gone from its rest place, in the axes of its host.
    let went = |bone: &str, host: &str, t: f64| {
        let find = |clip: Option<&str>, n: &str| glb.joint_transforms(clip, t).unwrap().into_iter().find(|j| j.name == n).unwrap();
        let place = |clip: Option<&str>| { let (a, h) = (find(clip, bone), find(clip, host)); h.basis.map(|x| dot(sub(a.position, h.position), x) / scale_m) };
        sub(place(Some("out")), place(None))
    };
    let host = |bone: &str| b.asset.bones[b.asset.bones.iter().find(|x| x.name == bone).unwrap().parent.unwrap()].name.clone();
    // The whole way out, and square to the trunk on both sides of the bend.
    let (l, r) = (went("outer_L", &host("outer_L"), 0.5), went("outer_R", &host("outer_R"), 0.5));
    assert!((len(l) - 0.12).abs() < 1e-5 && (len(r) - 0.12).abs() < 1e-5, "{l:?} {r:?}");
    assert!(l[0] > 0.05 && r[0] < -0.05, "{l:?} {r:?}");
    // The second rides on the first and slides on top of that.
    assert_eq!((host("inner_L"), host("inner_R")), ("outer_L".to_string(), "outer_R".to_string()));
    assert!((len(went("inner_L", "outer_L", 0.5)) - 0.1).abs() < 1e-5 && len(went("inner_R", "outer_R", 0.5)) < 1e-5);
    let clip = b.report["clips"].as_array().unwrap().iter().find(|c| c["name"] == "out").unwrap();
    assert_eq!(clip["slides"]["outer_L"], json!({"from": 0.0, "to": 0.12, "range": [0.0, 0.12]}));
    assert_eq!((&clip["slides"]["inner_L"]["from"], &clip["slides"]["inner_R"]["to"]), (&json!(-0.02), &json!(0.0)));
    // An engine that reads the file gets the limits too.
    let told = &glb.glb.json["scenes"][0]["extras"]["globberator"]["slides"];
    assert!((told["outer_L"]["rangeM"][1].as_f64().unwrap() - 0.12 * scale_m).abs() < 1e-6, "{told}");
    // Seated at every level of detail, everywhere along the way.
    assert_eq!(b.report["connections"]["gated"], json!([]), "{}", b.report["connections"]);
    assert_eq!(b.report["connections"]["connections"][0]["lods"].as_array().unwrap().len(), 3);
}

#[test]
fn a_range_longer_than_the_part_comes_off_and_a_key_past_the_limit_is_refused() {
    let b = build(recipe(0.4, json!([[0, 0], [0.5, 0.4], [1, 0]]))).unwrap();
    assert!(b.report["connections"]["gated"].as_array().unwrap().iter().any(|n| n.as_str().unwrap().starts_with("outer")), "{}", b.report["connections"]["gated"]);
    // With nothing declared, the same actual detached poses are measurable without a quality verdict.
    let mut quiet = recipe(0.4, json!([[0, 0], [0.5, 0.4], [1, 0]]));
    for p in quiet["parts"].as_array_mut().unwrap() { p.as_object_mut().unwrap().remove("connect"); }
    let b = build(quiet.clone()).unwrap();
    assert_eq!(b.report["connections"]["gated"], json!([]));
    let parsed=Recipe::from_value(quiet).unwrap();
    let views=gb_tools::pipeline::connection_views(&b.asset,&b.lods,false);
    let scale=gb_gltf::Glb::parse(&b.glb).unwrap().json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    let tolerance=parsed.get("clay")["voxel"].as_f64().unwrap_or(0.008)*scale;
    let measured=gb_tools::connections::report(&b.asset,&parsed,&views,&b.clips,&b.report["membranes"],tolerance);
    let detached=measured["connections"].as_array().unwrap().iter().filter(|c|c["declared"]==false)
        .filter_map(|c|c["faults"].as_array()?.iter().find(|f|f["code"]=="attachment.detached"&&f["clip"].is_string()).map(|f|(&c["name"],&f["clip"]))).collect::<Vec<_>>();
    assert_eq!(detached,[(&json!("outer_L"),&json!("out")),(&json!("outer_R"),&json!("out"))]);
    let e=build(recipe(0.12,json!([[0,0],[0.5,0.2],[1,0]]))).err().unwrap();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"motion.slideRange");
    assert_eq!(d.received,Some(json!(0.2)));assert!((d.allowed["maximum"].as_f64().unwrap()-0.12).abs()<1e-8);assert_eq!(d.path,"/motion/clips/out/tracks/bone:outer_L.slide/1/1");
    let mut r = recipe(0.12, json!([[0, 0]]));
    r["parts"][0]["params"]["slide"]["range"] = json!([0.05, 0.1]);
    let e=build(r).err().unwrap();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("prims.slideRange","/params/slide/range"));
    assert_eq!(d.received,Some(json!([0.05,0.1])));assert_eq!(d.allowed["prefixItems"][0]["maximum"],0);assert_eq!(d.allowed["prefixItems"][1]["minimum"],0);
}

/// A flat tongue: a kept mesh along a chain that bends, on a root that slides.
#[test]
fn a_chain_can_slide_and_bend_at_once() {
    let mut r = recipe(0.12, json!([[0, 0]]));
    let mesh = gb_parts::plate::plate(&json!({"length": 0.2, "width": 0.04, "segments": [12, 4]})).unwrap().to_json();
    r["parts"] = json!([{"uid": "tongue", "part": "prims", "orient": "surface", "inset": 0.05, "mount": {"bind": ["s2", "s3", 0.5], "theta": 90},
        "params": {"slide": {"axis": [0, 1, 0], "range": [0, 0.04]}, "chain": [[0, 0, 0], [0, 0.1, 0], [0, 0.2, 0]], "shapes": [{"type": "mesh", "keep": true, "mesh": mesh}]}}]);
    // The native slide provides the root's one linear DOF. Only its
    // separate child needs authored angular permission.
    r["rig"]["constraints"]["tongue_1"]=json!({"type":"hinge","axis":[1,0,0],"min":0,"max":60});
    let far = |bend: f64| {
        let mut r = r.clone();
        r["motion"]["clips"]["out"]["tracks"] = json!({"bone:tongue.slide": [[0, 0], [0.5, 0.04], [1, 0]], "bone:tongue_1.rotation": [[0, 0, 0, 0], [0.5, bend, 0, 0], [1, 0, 0, 0]]});
        let b = build(r).unwrap();
        assert_eq!(b.report["clips"].as_array().unwrap().iter().find(|c| c["name"] == "out").unwrap()["slides"]["tongue"]["to"], json!(0.04));
        // The skin's farthest point, read back from the file.
        let scene = GlbAsset::load(&b.glb).unwrap().scene(0, Some("out"), 0.5, false).unwrap();
        scene.bounds()
    };
    let (straight, bent) = (far(0.0), far(60.0));
    assert!(straight.1[1] - bent.1[1] > 0.01, "the tongue's tip did not move: {straight:?} {bent:?}");
}

/// A round piece beside the body, and what is said about a small one that `slides` by it.
fn beside(connect: Value, slide: Value, tracks: Value) -> anyhow::Result<(Value, Value)> {
    let mut r = recipe(0.12, json!([[0, 0]]));
    let ball = |radius: f64, thick: f64| gb_parts::plate::plate(&json!({"length": 2.0 * radius, "width": 2.0 * radius, "thickness": thick})).unwrap().to_json();
    let piece = |uid: &str, up: f64, params: Value| json!({"uid": uid, "part": "prims", "orient": "surface", "inset": -up, "mount": {"bind": ["s1", "s2", 0.5], "theta": 90}, "params": params});
    let kept = |radius: f64, thick: f64| json!([{"type": "mesh", "keep": true, "mesh": ball(radius, thick)}]);
    r["parts"] = json!([piece("big", 0.1, json!({"shapes": kept(0.1, 0.2)})), piece("dart", -0.01, json!({"slide": slide, "shapes": kept(0.015, 0.02)}))]);
    r["parts"][1]["connect"] = connect;
    r["motion"]["clips"]["out"]["tracks"] = tracks;
    let b = build(r)?;
    let find = |list: &Value, name: &str| list.as_array().unwrap().iter().find(|c| c["name"] == name).unwrap().clone();
    Ok((find(&b.report["connections"]["connections"], "dart"), find(&b.report["clips"], "out")))
}

/// Inside some other closed piece is not inside the host.
#[test]
fn only_the_named_target_can_stow_a_part() {
    let slide = json!({"axis": [0, 1, 0], "range": [0, 0.4]});
    let far = json!({"bone:dart.slide": [[0, 0], [0.5, 0.18], [1, 0]]});
    let (c, _) = beside(json!([{"mode": "overlap", "to": "body"}]), slide.clone(), far.clone()).unwrap();
    assert_eq!(c["faults"].as_array().unwrap().iter().map(|f| &f["code"]).collect::<Vec<_>>(), [&json!("attachment.detached"); 3], "{c}");
    // And hidden wholly inside what it must keep clear of is no gap, at any level.
    let (c, _) = beside(json!([{"mode": "clear", "to": "big"}]), slide.clone(), far).unwrap();
    assert_eq!(c["faults"].as_array().unwrap().iter().map(|f| (&f["code"], &f["value"])).collect::<Vec<_>>(), [(&json!("attachment.tooClose"), &json!(0.0)); 3], "{c}");
    let (c, _) = beside(json!([{"mode": "clear", "to": "big"}]), slide, json!({"bone:dart.slide": [[0, 0], [0.5, 0.05], [1, 0]]})).unwrap();
    assert_eq!(c["pass"], true, "{c}");
}

#[test]
fn a_part_taken_off_its_native_line_is_refused() {
    let slide = json!({"axis": [0, 1, 0], "range": [0, 0.4]});
    // The native slide is the only permissible displacement. An off-line
    // direct XYZ request must no longer emit an invalid clip with a warning.
    let e = beside(json!([{"mode": "overlap", "to": "body"}]), slide.clone(),
        json!({"bone:dart.translation": [[0, 0, 0, 0], [0.5, 0, 0, 0.03], [1, 0, 0, 0]]}))
        .unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.id.as_str()),("motion.jointIntent","dart"));
    let got=d.received.as_ref().unwrap();assert_eq!(got["channel"],"translation");
    assert!(got["magnitude"].as_f64().unwrap()>0.0);assert!(d.allowed["range"].is_array());
    let (_, clip) = beside(json!([{"mode": "overlap", "to": "body"}]), slide,
        json!({"bone:dart.slide": [[0, 0], [0.5, 0.1], [1, 0]]})).unwrap();
    assert!(clip["slides"]["dart"].get("offLine").is_none(), "{clip}");
}

/// Drawn wholly inside, a part touches no surface. It is stowed, not loose.
#[test]
fn a_part_may_be_drawn_all_the_way_in() {
    let mut r = recipe(0.12, json!([[0, 0]]));
    r["parts"] = json!([{"uid": "sting", "part": "prims", "orient": "surface", "inset": 0.12, "mount": {"bind": ["s1", "s2", 0.5], "theta": 90}, "connect": [{"mode": "overlap", "to": "body"}],
        "params": {"slide": {"axis": [0, 1, 0], "range": [0, 0.08]}, "shapes": [{"type": "plate", "length": 0.08, "width": 0.03, "thickness": 0.012}]}}]);
    let run = |far: f64| {
        let mut r = r.clone();
        r["motion"]["clips"]["out"]["tracks"] = json!({"bone:sting.slide": [[0, 0], [0.5, far], [1, 0]]});
        let b = build(r.clone()).unwrap();
        let views=gb_tools::pipeline::connection_views(&b.asset,&b.lods,false);
        let dir=common::scratch(&format!("slide-pieces-{far}"));
        let src=gb_tools::render::Source::from_bytes(&b.glb,0).unwrap();
        let args=gb_tools::render::RenderArgs {views:vec![],width:240,height:160,..Default::default()};
        let show=gb_tools::show::ShowArgs {mode:"pieces".into(),time:None,between:None};
        let result=gb_tools::show::render_views(&src,&dir,&args,"",&show).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        (result["show"]["measurement"]["components"].clone(), b.report["connections"]["gated"].clone(), json!(gb_tools::connections::buried(&b.asset,&views[0],&b.clips)))
    };
    let open=run(0.08); let closed=run(0.0);
    assert!(open.0.as_u64().unwrap()>0);
    assert_eq!((&open.0,&open.1,&open.2),(&closed.0,&json!([]),&json!([])));
    assert_eq!((&closed.1,&closed.2),(&json!([]),&json!(["sting"])));
}
