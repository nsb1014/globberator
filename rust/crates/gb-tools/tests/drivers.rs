//! `motion.drivers`: one 0 to 1 value that moves many bones.
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

/// A trunk with a pair of long limbs held out, each with a row of blades, and
/// a crest of plates down its back. It is no animal in particular.
fn recipe(tracks: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("driven", "blank").unwrap();
    let ids: Vec<Value> = r["spine"].as_array().unwrap().iter().map(|s| s["id"].clone()).collect();
    let bind = |t: f64| json!([ids[0], ids[ids.len() - 1], t]);
    r["clay"]["voxel"] = json!(0.02);
    r["limbs"] = json!([{"uid": "arm", "generator": "chain", "role": "arm", "mirror": true, "mount": {"bind": bind(0.75), "theta": 20},
        "segments": [[0.3, 0.02, 0], [0.3, 0, -0.03], [0.2, 0, -0.03]], "radii": [0.045, 0.035, 0.03, 0.025]}]);
    r["parts"] = json!([
        {"uid": "blade", "part": "prims", "onLimb": "arm", "at": 0.45, "theta": 180, "orient": "native",
         "params": {"joint": true, "pitch": -90, "shapes": [{"type": "plate", "length": 0.25, "width": 0.05}]}, "row": {"count": 5, "to": {"at": 0.9}}},
        {"uid": "crest", "part": "prims", "orient": "surface", "mount": {"bind": bind(0.2), "theta": 90}, "inset": 0.02,
         "params": {"joint": true, "shapes": [{"type": "plate", "length": 0.12, "width": 0.06}]}, "row": {"count": 4, "to": {"mount": {"bind": bind(0.8)}}}}]);
    // This deliberately non-anatomical fold aims each of the three
    // segments in opposing directions while carrying an arbitrary face.
    // Each driven segment needs a free reference; the terminal stays rigid.
    let free=json!({"type":"free","forward":[0,0,1],"up":[0,1,0]});
    r["limbs"][0]["articulation"]=json!({"first":free,"joints":[free,free]});
    // The row drivers actually request signed relative turns: the paired
    // blade mirrors its Y axis, whereas the unpaired crest turns about X.
    for i in 1..=5 {
        let angle=20+10*(i-1);
        r["rig"]["constraints"][format!("blade_{i}_L")]=json!({"type":"hinge","axis":[0,1,0],"min":0,"max":angle});
        r["rig"]["constraints"][format!("blade_{i}_R")]=json!({"type":"hinge","axis":[0,1,0],"min":-angle,"max":0});
    }
    for i in 1..=4 {
        r["rig"]["constraints"][format!("crest_{i}")]=json!({"type":"hinge","axis":[1,0,0],"min":0,"max":80});
    }
    r["motion"] = json!({"include": ["act"], "drivers": {
        "fold": {"pair": true, "moves": {
            "pose:arm": [{"aim": [0.1, 0, -1], "face": [1, 0, 0], "to": 0.6}, {"aim": [0.05, 0, 1], "face": [1, 0, 0], "from": 0.2, "to": 0.8}, {"aim": [0.05, 0, -1], "face": [1, 0, 0], "from": 0.4}],
            "row:blade.rotation": {"first": [[0, 0, 0, 0], [1, 0, 20, 0]], "last": [[0, 0, 0, 0], [1, 0, 60, 0]]}}},
        "raise": {"moves": {"row:crest.rotation": {"first": [[0, 0, 0, 0], [0.5, 40, 0, 0]], "last": [[0, 0, 0, 0], [0.5, 0, 0, 0], [1, 80, 0, 0]]}}}},
        "clips": {"act": {"length": 2, "loop": true, "tracks": tracks}}});
    r
}

/// The authored trunk motion and spring control explicitly grant the
/// channels their required ranges.
fn base_authority(r:&mut Value,walking:bool) {
    let (hip_cone, chest_cone, x, y, z) = if walking {(40,65,0.25,0.10,0.08)} else {(20,50,0.15,0.05,0.04)};
    r["rig"]["constraints"]["pelvis"]=json!({"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":hip_cone,"twist":[-15,15],
        "translation":[[-x,x],[-y,y],[-z,z]]});
    r["rig"]["constraints"]["chest"]=json!({"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":chest_cone,"twist":[-20,20],
        "translation":[[-x,x],[-0.03,0.03],[-z,z]]});
}

struct Built { glb: GlbAsset, report: Value }

fn build(r: Value) -> anyhow::Result<Built> {
    let opts = gb_tools::BuildOptions { texture: 64, ao_rays: 4, ..Default::default() };
    let b = gb_tools::build_asset(&Recipe::from_value(r)?, &opts)?;
    let report = b.report["clips"].as_array().unwrap().iter().find(|c| c["name"] == "act").unwrap().clone();
    Ok(Built { glb: GlbAsset::load(&b.glb)?, report })
}

impl Built {
    fn at(&self, bone: &str, t: f64) -> (V3, [V3; 3]) {
        let j = self.glb.joint_transforms(Some("act"), t).unwrap().into_iter().find(|j| j.name == bone).unwrap_or_else(|| panic!("no {bone}"));
        (j.position, j.basis)
    }
    /// Which way a segment points, in the axes of the trunk that carries the limb.
    fn way(&self, a: &str, b: &str, t: f64) -> V3 {
        let side = &a[a.len() - 2..];
        let host = self.at(&self.host(&format!("arm_0{side}")), t).1;
        host.map(|x| dot(norm(sub(self.at(b, t).0, self.at(a, t).0)), x))
    }
    fn length(&self, a: &str, b: &str, t: f64) -> f64 { len(sub(self.at(b, t).0, self.at(a, t).0)) }
    /// How far a bone has turned from its axes at the start, in degrees.
    fn turned(&self, bone: &str, on: &str, t: f64) -> f64 {
        let rel = |t: f64| { let (a, b) = (self.at(bone, t).1, self.at(on, t).1); a.map(|x| b.map(|y| dot(x, y))) };
        let (p, q) = (rel(0.0), rel(t));
        let trace: f64 = (0..3).map(|i| dot(p[i], q[i])).sum();
        ((trace - 1.0) / 2.0).clamp(-1.0, 1.0).acos().to_degrees()
    }
}

fn close(a: V3, b: V3, by: f64) -> bool { len(sub(a, norm(b))) < by }

#[test]
fn one_value_folds_a_limb_on_both_sides_without_changing_its_lengths() {
    let b = build(recipe(json!({"driver:fold": [[0, 0], [1, 1], [2, 0]]}))).unwrap();
    for (s, x) in [("_L", 1.0), ("_R", -1.0)] {
        let j: Vec<String> = ["arm_0", "arm_1", "arm_2", "arm_end"].iter().map(|n| format!("{n}{s}")).collect();
        for k in 0..3 {
            let rest = b.length(&j[k], &j[k + 1], 0.0);
            for i in 0..=40 { assert!((b.length(&j[k], &j[k + 1], i as f64 / 20.0) / rest - 1.0).abs() < 1e-4, "{} changes length", j[k]); }
        }
        let aims = [[0.1 * x, 0.0, -1.0], [0.05 * x, 0.0, 1.0], [0.05 * x, 0.0, -1.0]];
        for k in 0..3 { assert!(close(b.way(&j[k], &j[k + 1], 1.0), aims[k], 0.002), "{} {:?}", j[k], b.way(&j[k], &j[k + 1], 1.0)); }
        // What was on top faces out.
        assert!(b.at(&j[0], 1.0).1[1][0] * x > 0.95, "{:?}", b.at(&j[0], 1.0));
        // The shoulder leads: it is home while the last segment has begun late.
        let at = |v: f64| (1..=1000).map(|i| i as f64 / 1000.0).find(|t| { let t = *t; t * t * (3.0 - 2.0 * t) >= v }).unwrap();
        assert!(b.turned(&j[2], &j[1], at(0.38)) < 0.5 && b.turned(&j[0], "chest", at(0.38)) > 30.0);
        // Each blade turns in proportion to its place in the row.
        let turns: Vec<f64> = (1..=5).map(|i| { let n = format!("blade_{i}{s}"); let host = b.host(&n); b.turned(&n, &host, 1.0) }).collect();
        for (t, want) in turns.iter().zip([20.0, 30.0, 40.0, 50.0, 60.0]) { assert!((t - want).abs() < 0.2, "{turns:?}"); }
    }
    assert_eq!(b.report["drivers"], json!({"fold": [0.0, 1.0]}));
}

impl Built {
    fn host(&self, bone: &str) -> String {
        let nodes = self.glb.glb.json["nodes"].as_array().unwrap();
        let i = nodes.iter().position(|n| n["name"] == bone).unwrap();
        nodes.iter().find(|n| n["children"].as_array().is_some_and(|c| c.iter().any(|c| c == i))).unwrap()["name"].as_str().unwrap().to_string()
    }
}

#[test]
fn a_crest_uses_the_same_tool_and_one_side_can_move_alone() {
    let b = build(recipe(json!({"driver:raise": [[0, 0], [1, 0.5], [2, 0]], "driver:fold_L": [[0, 0], [1, 1], [2, 0]]}))).unwrap();
    // Halfway, the first plate is all the way up and the last has not begun.
    let turns: Vec<f64> = (1..=4).map(|i| { let n = format!("crest_{i}"); let host = b.host(&n); b.turned(&n, &host, 1.0) }).collect();
    for (t, want) in turns.iter().zip([40.0, 80.0 / 3.0, 40.0 / 3.0, 0.0]) { assert!((t - want).abs() < 0.2, "{turns:?}"); }
    assert!(b.turned("arm_0_L", "chest", 1.0) > 45.0 && b.turned("arm_0_R", "chest", 1.0) < 5.0);
}

#[test]
fn a_driver_blends_from_an_independently_authored_track() {
    let with = |tracks: Value| {
        let mut r = recipe(json!({}));
        base_authority(&mut r,false);
        let mut tracks=tracks;
        tracks["bone:chest.rotation"]=json!([[0,0,0,0],[0.5,8,0,0],[1,0,0,0]]);
        r["motion"]["clips"]["act"] = json!({"from":"rest","ground":false,"length":1,"tracks": tracks});
        build(r).unwrap()
    };
    // At 0 it changes nothing. At 1 the pose wins.
    let (plain, open, shut) = (with(json!({"driver:raise": [[0, 0]]})), with(json!({"driver:fold": [[0, 0]]})), with(json!({"driver:fold": [[0, 1]]})));
    for t in [0.0, 0.3, 0.7] {
        assert!(len(sub(plain.at("arm_end_L", t).0, open.at("arm_end_L", t).0)) < 1e-6);
        assert!(close(shut.way("arm_0_L", "arm_1_L", t), [0.1, 0.0, -1.0], 0.002));
    }
}

#[test]
fn a_segment_left_alone_may_move_and_the_next_still_finds_its_aim() {
    // Over a clip that swings the first segment, under a driver that leaves it alone.
    let swing = json!([[0, 0, 0, 0], [0.5, 50, 20, -30], [1, 0, 0, 0]]);
    let mut r = recipe(json!({}));
    base_authority(&mut r,false);
    r["motion"]["drivers"]["fold"]["moves"]["pose:arm"] = json!([null, {"aim": [0.05, 0, 1], "face": [1, 0, 0]}, {"aim": [0.05, 0, -1], "face": [1, 0, 0]}]);
    let mut own = r.clone();
    r["motion"]["clips"]["act"] = json!({"from":"rest","ground":false,"length":1,"tracks": {"bone:arm_0_L.rotation": swing, "bone:arm_0_R.rotation": swing, "driver:fold": [[0, 1]]}});
    // And when the same driver is what moves it.
    own["motion"]["drivers"]["fold"]["moves"]["bone:arm_0.rotation"] = json!([[0, 0, 0, 0], [1, 50, 20, -30]]);
    own["motion"]["clips"]["act"] = json!({"from":"rest","ground":false,"length":1,"tracks": {"driver:fold": [[0, 1]]}});
    for r in [r, own] {
        let b = build(r).unwrap();
        for (s, x) in [("_L", 1.0), ("_R", -1.0)] {
            let j = |n: &str| format!("{n}{s}");
            for t in [0.2, 0.5, 0.8].map(|p| p * b.report["duration"].as_f64().unwrap()) {
                for (p, q, z) in [("arm_1", "arm_2", 1.0), ("arm_2", "arm_end", -1.0)] {
                    let way = b.way(&j(p), &j(q), t);
                    assert!(close(way, [0.05 * x, 0.0, z], 0.002), "{} at {t}: {way:?}", j(p));
                }
                // The middle segment's top faces out from the body.
                let host = b.at(&b.host(&j("arm_0")), t).1;
                assert!(dot(b.at(&j("arm_1"), t).1[1], host[0]) * x > 0.95);
            }
        }
    }
}

#[test]
fn a_driver_at_zero_leaves_a_clip_as_it_was_springs_and_all() {
    let bytes = |overlay: Value| {
        let mut r = recipe(json!({}));
        base_authority(&mut r,true);
        let bind = r["parts"][1]["mount"]["bind"].clone();
        r["limbs"].as_array_mut().unwrap().push(json!({"uid": "tail", "generator": "chain", "role": "tail", "mirror": false,"dynamics":{"freq":2.5,"damping":0.3}, "mount": {"bind": bind, "theta": -90},
            "segments": [[0, 0, -0.2], [0, 0, -0.2], [0, 0, -0.2]], "radii": [0.04, 0.03, 0.02, 0.01],
            "articulation":{"each":{"type":"swing","axis":[0,0,-1],"up":[0,1,0],"cone":90,"twist":[-60,60]}}}));
        r["motion"]["drivers"]["curl"] = json!({"moves": {"bone:tail_1.rotation": [[0, 0, 0, 0], [1, 40, 0, 0]]}});
        let mut tracks=overlay;
        tracks["bone:chest.rotation"]=json!([[0,0,0,0],[0.5,8,0,0],[1,0,0,0]]);
        r["motion"]["clips"]["act"] = json!({"from":"rest","ground":false,"length":1,"loop":true,"tracks":tracks});
        let b = build(r).unwrap();
        (0..=8).flat_map(|i| b.glb.joint_transforms(Some("act"), b.report["duration"].as_f64().unwrap() * i as f64 / 8.0).unwrap()).map(|j| (j.position, j.basis)).collect::<Vec<_>>()
    };
    let plain = bytes(json!({}));
    assert!(plain == bytes(json!({"driver:curl": [[0, 0]], "driver:fold": [[0, 0]], "driver:raise": [[0, 0]]})));
    assert!(plain != bytes(json!({"driver:curl": [[0, 0.5]]})));
}

#[test]
fn mistakes_are_named() {
    let fails = |r: Value| build(r).err().expect("built").downcast::<gb_core::diagnostic::Diagnostic>().unwrap();
    let d=fails(recipe(json!({"driver:fold": [[0,0],[1,1.2]]})));assert_eq!(d.code,"motion.driverRange");assert_eq!(d.received.as_ref(),Some(&json!(1.2)));assert_eq!(d.allowed["maximum"],1);
    let e = fails(recipe(json!({"driver:flod": [[0, 0]]})));
    assert_eq!(e.code,"motion.unknownDriver");assert_eq!(e.received.as_ref(),Some(&json!("flod")));assert_eq!(e.allowed["enum"],json!(["fold","raise"]));
    let mut r = recipe(json!({"driver:fold": [[0, 0]]}));
    r["motion"]["drivers"]["fold"]["moves"]["pose:arm"][0] = json!({"aim": [0, 0, 0]});
    let d=fails(r);assert_eq!(d.code,"motion.driverDirection");assert!(d.path.ends_with("/pose:arm/0/aim"));assert_eq!(d.received.as_ref(),Some(&json!([0.0,0.0,0.0])));
    let mut r = recipe(json!({"driver:raise": [[0, 0]]}));
    r["motion"]["drivers"]["raise"]["moves"] = json!({"row:blade.rotation": {"first": [[0, 0, 0, 0]], "last": [[0, 0, 0, 0]]}});
    let d=fails(r);assert_eq!(d.code,"motion.driverUnknownRow");assert!(d.path.ends_with("/row:blade.rotation"));
    for late in [json!([[0, 40, 0, 0], [1, 0, 0, 0]]), json!([[0.5, 40, 0, 0]])] {
        let mut r = recipe(json!({"driver:raise": [[0, 0]]}));
        r["motion"]["drivers"]["raise"]["moves"] = json!({"bone:crest_1.rotation": late});
        let d=fails(r);assert_eq!(d.code,"motion.driverRestMove");assert_eq!(d.received.as_ref(),Some(&late));
    }
}

#[test]
fn renaming_a_limb_or_a_row_keeps_its_driver() {
    let mut r = recipe(json!({"driver:fold": [[0, 0], [1, 1], [2, 0]]}));
    r = gb_tools::ops::apply_ops(&r, &[json!({"op": "rename", "uid": "arm", "to": "wing"}), json!({"op": "rename", "uid": "blade", "to": "quill"})]).unwrap().0;
    let moves = r["motion"]["drivers"]["fold"]["moves"].as_object().unwrap();
    assert!(moves.contains_key("pose:wing") && moves.contains_key("row:quill.rotation") && moves.len() == 2, "{moves:?}");
    assert!(r["rig"]["constraints"].get("blade_1_L").is_none());
    assert!(r["rig"]["constraints"]["quill_1_L"].is_object());
    build(r).unwrap();
}

/// A web spans the limb's bones, so the limb and the web are renamed as one,
/// and a limb whose name only starts the same is left alone.
#[test]
fn a_rename_carries_the_web_on_a_limb() {
    let mut r = recipe(json!({}));
    let mut other = r["limbs"][0].clone();
    other["uid"] = json!("arm_low");
    other["mount"]["bind"][2] = json!(0.3);
    r["limbs"].as_array_mut().unwrap().push(other);
    r["parts"].as_array_mut().unwrap().push(json!({"uid": "web", "part": "membrane", "mirror": true, "params": {
        "rails": [[{"joint": "arm_0"}, {"joint": "arm_1"}, {"joint": "arm_2"}], [{"joint": "arm_low_0"}, {"joint": "arm_low_1"}, {"joint": "arm_low_2"}]]}}));
    gb_rig::layout(&Recipe::from_value(r.clone()).unwrap()).unwrap();
    let (next, _) = gb_tools::ops::apply_ops(&r, &[json!({"op": "rename", "uid": "arm", "to": "wing"})]).unwrap();
    let rails = &next["parts"][2]["params"]["rails"];
    assert_eq!((&rails[0][2]["joint"], &rails[1][2]["joint"], &next["limbs"][1]["uid"]), (&json!("wing_2"), &json!("arm_low_2"), &json!("arm_low")));
}

#[test]
fn renames_reach_one_sided_poses_and_the_bones_down_a_chain() {
    let mut r = recipe(json!({"driver:tuck": [[0, 0], [1, 1], [2, 0]], "driver:wave": [[0, 0], [1, 1], [2, 0]]}));
    r["motion"]["drivers"]["tuck"] = json!({"moves": {"pose:arm_L": [{"aim": [0, -1, 0]}]}});
    let chain = json!({"keys": [[0, 0, 0, 0], [1, 0, 20, 0]], "chain": ["arm_1", "arm_2"], "delay": 0.1});
    r["motion"]["drivers"]["wave"] = json!({"pair": true, "moves": {"bone:arm_0.rotation": {"keys": chain["keys"], "chain": ["arm_1_L", "arm_2_L"], "delay": 0.1}}});
    build(r.clone()).unwrap();
    r["motion"]["clips"]["held"] = json!({"length": 1, "ops": [{"id": "a", "op": "hold", "limb": "arm_L", "to": "scene"}, {"id": "b", "op": "hold", "limb": "arm_R", "to": "bone:arm_2_L"}, {"id": "c", "op": "lock", "chain": ["arm_0_L", "arm_1_L"]}]});
    r["motion"]["clips"]["act"]["tracks"]["bone:arm_1_L.rotation"] = json!([[0, 0, 0, 0], [1, 5, 0, 0], [2, 0, 0, 0]]);
    let old = r.clone();
    let (next, changes) = gb_tools::ops::apply_ops(&r, &[json!({"op": "rename", "uid": "arm", "to": "wing"})]).unwrap();
    assert_eq!(changes[0]["bones"]["arm_1_L"], "wing_1_L");
    // Nothing is left that names the old limb or its bones.
    assert!(!next.to_string().contains("arm_"), "{next}");
    r = next;
    assert_eq!(r["motion"]["clips"]["held"]["ops"][1], json!({"id": "b", "op": "hold", "limb": "wing_R", "to": "bone:wing_2_L"}));
    assert_eq!(r["motion"]["drivers"]["tuck"]["moves"].as_object().unwrap().keys().collect::<Vec<_>>(), ["pose:wing_L"]);
    assert_eq!(r["motion"]["clips"]["act"]["tracks"]["bone:wing_1_L.rotation"], json!([[0, 0, 0, 0], [1, 5, 0, 0], [2, 0, 0, 0]]));
    let mut crossed = old;
    r["motion"]["clips"].as_object_mut().unwrap().remove("held");
    assert_eq!(r["motion"]["drivers"]["wave"]["moves"]["bone:wing_0.rotation"]["chain"], json!(["wing_1_L", "wing_2_L"]));
    let b = build(r).unwrap();
    assert!(b.turned("wing_2_R", "wing_1_R", 1.0) > 5.0 && b.turned("wing_0_L", "wing_0_R", 1.0) > 5.0);
    // Two bones may not land on one name.
    crossed["motion"]["drivers"]["wave"]["moves"]["bone:arm_1.rotation"] = json!([[0, 0, 0, 0]]);
    let both = [("arm_0_L", "wing_0_L"), ("arm_1_L", "wing_0_L")].map(|(a, b)| (a.to_string(), b.to_string())).into();
    let err=gb_tools::topology::remap_references(&mut crossed,&both,false).unwrap_err();let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"rig.remapCollision");assert_eq!(d.received.as_ref(),Some(&json!("bone:wing_0.rotation")));
}
