//! Tips on the exported model: hinges, planted points and the paw's controls.
mod common;
use common::{hoof, pincer};
use gb_core::{math::*, Recipe};
use gb_tools::pipeline::{build_asset, BuildOptions};
use serde_json::{json, Value};

fn walker(tip: Value) -> Recipe {
    let mut r = gb_tools::ops::legacy_quadruped_fixture("walker");
    r["limbs"][0]["tip"] = tip;
    Recipe::from_value(r).unwrap()
}

#[test]
fn the_paw_takes_its_dewclaw_as_a_number_or_a_boolean() {
    let count = |dewclaw: Value| {
        let lay = gb_rig::layout(&walker(json!({"part": "paw_digitigrade", "params": {"dewclaw": dewclaw}}))).unwrap();
        lay.primitives.iter().filter(|p| p.tag.contains("paw_L")).count()
    };
    let without = count(json!(0));
    assert_eq!(without, count(json!(false)));
    assert_eq!(without + 1, count(json!(1)));
    assert_eq!(without + 1, count(json!(true)));
}

#[test]
fn a_contact_mode_the_tip_cannot_meet_is_refused() {
    let shapes = json!({"part": "prims", "params": {"shapes": [{"type": "ellipsoid", "center": [0, 0, 0], "radii": [0.03, 0.03, 0.03]}]}});
    for (what, tip, mode) in [("unknown mode", shapes.clone(), "unknown"), ("no authored points", shapes, "anatomical"),
        ("paw", json!({"part": "paw_digitigrade"}), "anatomical"), ("stock tip", json!({"part": "hoof"}), "anatomical")] {
        let mut r = walker(tip);
        r.0["limbs"][0]["tip"]["contactMode"] = json!(mode);
        let e = gb_rig::layout(&r).err().unwrap_or_else(|| panic!("{what} accepted"));
        assert!(e.to_string().contains("contact"), "{what}: {e}");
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
