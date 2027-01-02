//! Authored tips on the exported model: shapes, hinges and planted points.
#[path = "common/bodies.rs"]
mod bodies;
mod common;
use common::{hoof, pincer};
use gb_core::{math::*, Recipe};
use gb_tools::pipeline::{build_asset, BuildOptions};
use serde_json::{json, Value};

fn walker(tip: Value) -> Recipe {
    let mut r = bodies::walker("walker");
    r["limbs"][0]["tip"] = tip;
    Recipe::from_value(r).unwrap()
}

#[test]
fn an_authored_extra_tip_shape_is_added_on_both_sides() {
    let mut tip=bodies::walker("extra_shape")["limbs"][0]["tip"].clone();
    let count=|tip:Value| {
        let lay=gb_rig::layout(&walker(tip)).unwrap();
        lay.primitives.iter().filter(|p|p.tag=="fore_tip").count()
    };
    let without=count(tip.clone());
    assert_eq!(without,28); // fourteen authored primitives on each side
    let u=1.15*0.75;
    tip["params"]["shapes"].as_array_mut().unwrap().push(json!({
        "type":"cone","a":[-0.04*u,0.03*u,0.],"b":[-0.048*u,0.006*u,0.026*u],
        "r":[0.013*u,0.01*u],"blend":0.01*u
    }));
    assert_eq!(count(tip),without+2);
}

#[test]
fn a_contact_mode_the_tip_cannot_meet_is_refused() {
    let shapes = json!({"part": "prims", "params": {"shapes": [{"type": "ellipsoid", "center": [0, 0, 0], "radii": [0.03, 0.03, 0.03]}]}});
    let paw=bodies::walker("missing_sole")["limbs"][0]["tip"].clone();
    let mut hoof_no_sole=hoof();
    hoof_no_sole["params"]["contacts"].as_object_mut().unwrap().remove("sole");
    for (what, tip, mode) in [("unknown mode", shapes.clone(), "unknown"), ("no authored points", shapes, "anatomical"),
        ("paw without sole",paw,"anatomical"),("hoof without sole",hoof_no_sole,"anatomical")] {
        let mut r = walker(tip);
        r.0["limbs"][0]["tip"]["contactMode"] = json!(mode);
        let e = gb_rig::layout(&r).err().unwrap_or_else(|| panic!("{what} accepted"));
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,if what=="unknown mode"{"rig.tipContactMode"}else{"rig.tipContactsMissing"});assert!(d.path.starts_with("/limbs/0/tip/"));assert!(d.allowed.is_object());
    }
}

/// Authored heel, sole and toe reach the animator and the exported markers.
#[test]
fn authored_contacts_reach_the_animator_and_the_export() {
    let mut r = walker(hoof());
    r.0["scale"] = json!({"metersPerUnit": 1.8});
    let result = build_asset(&r, &BuildOptions { voxel: Some(0.016), dense: true, clips: Some(vec!["walk".into()]), ..Default::default() }).unwrap();
    let asset = gb_rig::assemble(&r, &gb_rig::AssembleOptions { voxel: Some(0.016), ..Default::default() }).unwrap();
    let rig = gb_motion::anim::AnimRig::from_asset(&asset, &r).unwrap();
    let contact = rig.limbs[0].contacts.as_ref().unwrap();
    let (_, limb) = &result.asset.layout.limbs[0];
    let read = gb_render::scene::GlbAsset::load(&result.glb).unwrap();
    let rest = read.joint_positions(None, 0.0).unwrap();
    for (key, marker, local) in [("heel", "contact_fore_L_heel", contact.heel), ("sole", "socket_fore_L", contact.sole), ("toe", "contact_fore_L_toe", contact.toe)] {
        let p = limb.contacts.iter().find(|(n, _)| n == key).unwrap().1;
        let p = [p[0], p[1] + asset.ground, p[2]];
        let got = rest.iter().find(|(n, _)| n == marker).unwrap_or_else(|| panic!("no {marker}")).1;
        assert!(len(sub(got, scale(p, 1.8))) < 1e-6, "{marker}: {got:?} {p:?}");
        assert!(len(sub(add(*rig.limbs[0].joints.last().unwrap(), local), p)) < 1e-9, "{key}");
    }
}

/// The two grasp actions deliberately articulate the placed tip hinge.
/// Derive the authored axis from the test's explicit forward/up reference,
/// not from the engine's reported actuator amplitude, and permit the
/// intentionally chosen 35° turn of this pincer.
fn grip_authority(r:&mut Recipe,forward:V3,up:V3){
    let x=norm(cross(up,norm(forward)));
    for (side,a) in [("L",x),("R",[x[0],-x[1],-x[2]])]{
        r.0["rig"]["constraints"][format!("claw_tip_grip_{side}")]=json!({
            "type":"hinge","axis":a,"min":0,"max":35});
    }
    // Exercise the actual mounted hinge, not a stock arm reach.
    // Both authored positive cycles are within the declared aperture.
    let clips = r.0["motion"]["include"].as_array().unwrap().clone();
    for clip in clips {
        let name = clip.as_str().unwrap();
        let half = if name == "regrip" { 16.0 } else { 17.5 };
        let ops = [("L",x),("R",[x[0],-x[1],-x[2]])].into_iter().map(|(side,axis)| json!({
            "id":format!("close_{side}"),"op":"wave","chain":format!("bone:claw_tip_grip_{side}"),
            "axis":axis,"amp":half,"bias":half,"phase":-0.25,"cycles":1
        })).collect::<Vec<_>>();
        r.0["motion"]["clips"][name] = json!({"from":"rest","length":1,"loop":true,"ground":false,"ops":ops});
    }
}

/// A grip turns about its own hinge on each side, as mirror images, and never
/// leaves its pivot.
#[test]
fn an_exported_grip_turns_about_its_placed_hinge_on_both_sides() {
    let mut r = walker(Value::Null);
    r.0["scale"] = json!({"metersPerUnit": 1});
    r.0["motion"] = json!({"include": ["grasp", "regrip"]});
    let mut tip = pincer(0.16);
    tip["forward"] = json!([0.4, 0.2, 0.9]);
    r.0["limbs"] = json!([{"uid": "claw", "role": "arm", "mount": r.0["limbs"][0]["mount"],
        "segments": [[0.16, -0.05, 0.04], [0.14, -0.03, 0.08]], "radii": [0.06, 0.05, 0.04], "tip": tip}]);
    grip_authority(&mut r,[0.4,0.2,0.9],[0.,1.,0.]);
    let clips = vec!["grasp".to_string(), "regrip".into()];
    let result = build_asset(&r, &BuildOptions { voxel: Some(0.016), dense: true, clips: Some(clips), ..Default::default() }).unwrap();
    let glb = gb_gltf::Glb::parse(&result.glb).unwrap();
    let j = &glb.json;
    let node = |name: &str| j["nodes"].as_array().unwrap().iter().position(|v| v["name"] == name).unwrap_or_else(|| panic!("no {name}"));
    let read = |v: &Value| glb.read(v.as_u64().unwrap() as usize).unwrap().0;
    let attrs = &j["meshes"][0]["primitives"][0]["attributes"];
    let (joints, weights) = (read(&attrs["JOINTS_0"]), read(&attrs["WEIGHTS_0"]));
    let skin = j["skins"][0]["joints"].as_array().unwrap();
    let turns = |clip: &str, idx: usize| {
        let clip = j["animations"].as_array().unwrap().iter().find(|v| v["name"] == clip).unwrap();
        let channels: Vec<_> = clip["channels"].as_array().unwrap().iter().filter(|c| c["target"]["node"] == idx).collect();
        if let Some(c) = channels.iter().find(|c| c["target"]["path"] == "translation") {
            let p = read(&clip["samplers"][c["sampler"].as_u64().unwrap() as usize]["output"]);
            assert!(p.chunks_exact(3).all(|x| len(sub([x[0], x[1], x[2]], [p[0], p[1], p[2]])) < 1e-6), "the pivot wandered");
        }
        let c = channels.iter().find(|c| c["target"]["path"] == "rotation").expect("no hinge rotation");
        let q = read(&clip["samplers"][c["sampler"].as_u64().unwrap() as usize]["output"]);
        q.chunks_exact(4).map(|q| [q[0], q[1], q[2]]).max_by(|a, b| len(*a).total_cmp(&len(*b))).unwrap()
    };
    let mut axes = vec![];
    for side in ["L", "R"] {
        let hinge = node(&format!("claw_tip_grip_{side}"));
        assert!(j["nodes"][node(&format!("claw_tip_{side}"))]["children"].as_array().unwrap().contains(&json!(hinge)));
        assert!(joints.iter().zip(&weights).any(|(&k, &w)| skin[k as usize] == hinge && w > 0.5), "nothing follows {side}");
        let v = turns("grasp", hinge);
        assert!(len(v) > 0.2, "{side} barely turns: {v:?}");
        axes.push(norm(v));
    }
    // A rotation axis mirrors across X by flipping Y and Z.
    assert!(len(sub(axes[1], [axes[0][0], -axes[0][1], -axes[0][2]])) < 1e-4, "{axes:?}");
    assert!(len(turns("regrip", node("claw_tip_grip_L"))) > 0.19);
}

/// `forward` and `up` turn a tip's clay, contact points, pivots and hinge axes
/// as one, exactly as asked, and its partner is the mirror image.
#[test]
fn a_tilted_or_rolled_tip_exports_every_piece_in_the_frame_asked_for() {
    type Turn = fn(V3) -> V3;
    // Where a point of the tip's own frame must land, worked out by hand.
    let cases: [(&str, V3, V3, Turn); 3] = [
        ("pointing down", [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], |p| [p[0], -p[2], p[1]]),
        ("rolled onto its side", [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], |p| [p[1], -p[0], p[2]]),
        // Up is only a hint: it is squared to a forward raised 45 degrees.
        ("raised, up left alone", [0.0, 1.0, 1.0], [0.0, 1.0, 0.0], |p| { let h = 0.5f64.sqrt(); [p[0], h * (p[1] + p[2]), h * (p[2] - p[1])] }),
    ];
    for (what, forward, up, turn) in cases {
        let mut r = walker(Value::Null);
        r.0["scale"] = json!({"metersPerUnit": 1});
        r.0["motion"] = json!({"include": ["grasp"]});
        let size = 0.16;
        let mut tip = pincer(size);
        (tip["forward"], tip["up"]) = (json!(forward), json!(up));
        r.0["limbs"] = json!([{"uid": "claw", "role": "arm", "mount": r.0["limbs"][0]["mount"],
            "segments": [[0.16, -0.05, 0.04], [0.14, -0.03, 0.08]], "radii": [0.06, 0.05, 0.04], "tip": tip}]);
        grip_authority(&mut r,forward,up);
        let result = build_asset(&r, &BuildOptions { voxel: Some(0.016), dense: true, clips: Some(vec!["grasp".into()]), ..Default::default() }).unwrap();
        let read = gb_render::scene::GlbAsset::load(&result.glb).unwrap();
        let rest = read.joint_positions(None, 0.0).unwrap();
        let at = |name: &str| rest.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {name}")).1;
        let j = &read.glb.json;
        let get = |v: &Value| read.glb.read(v.as_u64().unwrap() as usize).unwrap().0;
        let node = |name: &str| j["nodes"].as_array().unwrap().iter().position(|v| v["name"] == name).unwrap();
        let attrs = &j["meshes"][0]["primitives"][0]["attributes"];
        let (points, joints, weights) = (get(&attrs["POSITION"]), get(&attrs["JOINTS_0"]), get(&attrs["WEIGHTS_0"]));
        for (suffix, side) in [("L", 1.0), ("R", -1.0)] {
            let hinge = format!("claw_tip_grip_{suffix}");
            let base = at(&format!("claw_tip_{suffix}"));
            let near = |got: V3, local: V3, within: f64, piece: &str| {
                let t = turn(local.map(|x| x * size));
                let want = add(base, [side * t[0], t[1], t[2]]);
                assert!(len(sub(got, want)) < within, "{what} {suffix}: {piece} at {got:?}, not {want:?}");
            };
            near(at(&hinge), [0.0, 0.3, 0.2], 1e-5, "the pivot");
            // The moving finger's own clay.
            let slot = j["skins"][0]["joints"].as_array().unwrap().iter().position(|n| n == &json!(node(&hinge))).unwrap() as f64;
            let finger: Vec<V3> = (0..points.len() / 3).filter(|v| (0..4).any(|k| joints[4 * v + k] == slot && weights[4 * v + k] > 0.95))
                .map(|v| [points[3 * v], points[3 * v + 1], points[3 * v + 2]]).collect();
            assert!(finger.len() > 20, "{what} {suffix}: the finger has {} points", finger.len());
            // Read back in the tip's frame: beside the hinge line, reaching out along y.
            // The finger is 0.14 thick about 0.24. Its inner side shares its skin with
            // the other finger and isn't counted, so the middle lies outward of that.
            let middle = sub(scale(finger.iter().fold([0.0; 3], |a, p| add(a, *p)), 1.0 / finger.len() as f64), base);
            let own = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|e| { let t = turn(e); dot(middle, [side * t[0], t[1], t[2]]) / size });
            assert!(own[0].abs() < 0.05 && (0.6..1.05).contains(&own[1]) && (own[2] - 0.29).abs() < 0.05, "{what} {suffix}: the finger lies at {own:?}");
            // What the clip turns it about. A rotation axis mirrors by flipping Y and Z.
            let clip = &j["animations"][0];
            let c = clip["channels"].as_array().unwrap().iter().find(|c| c["target"]["node"] == json!(node(&hinge)) && c["target"]["path"] == "rotation").unwrap();
            let q = get(&clip["samplers"][c["sampler"].as_u64().unwrap() as usize]["output"]);
            let q = q.chunks_exact(4).map(|q| scale([q[0], q[1], q[2]], q[3].signum())).max_by(|a, b| len(*a).total_cmp(&len(*b))).unwrap();
            let x = turn([1.0, 0.0, 0.0]);
            let want = [x[0], side * x[1], side * x[2]];
            assert!(len(cross(norm(q), want)) < 1e-3, "{what} {suffix}: turns about {q:?}, not {want:?}");
        }

        // A foot's planted points turn with it.
        let mut foot = hoof();
        (foot["forward"], foot["up"]) = (json!(forward), json!(up));
        let lay = gb_rig::layout(&walker(foot)).unwrap();
        for (_, limb) in lay.limbs.iter().filter(|(_, l)| l.uid == "fore") {
            let toe = limb.contacts.iter().find(|(n, _)| n == "toe").unwrap().1;
            let t = turn([0.0, -0.07, 0.07]);
            let want = add(*limb.joints.last().unwrap(), [limb.side * t[0], t[1], t[2]]);
            assert!(len(sub(toe, want)) < 1e-9, "{what}: toe at {toe:?}, not {want:?}");
        }
    }
}
