use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::json;

fn walker() -> Recipe {
    let mut r = gb_tools::ops::new_recipe("walker", "quadruped").unwrap();
    r["clay"]["voxel"] = json!(0.016);
    r["motion"]["include"] = json!(["walk"]);
    for limb in r["limbs"].as_array_mut().unwrap() {
        if limb["role"].as_str().unwrap().contains("leg") {
            *limb = json!({"uid":limb["uid"],"role":limb["role"],"mount":limb["mount"],"generator":"leg_digitigrade","terminal":"paw"});
        }
    }
    Recipe::from_value(r).unwrap()
}

#[test]
fn digitigrade_sculpt_follows_hock_and_rejects_incompatible_tips() {
    let mut r = walker();
    let mut ends = vec![];
    for lift in [0., 0.6, 1.] {
        r.0["limbs"][0]["params"] = json!({"hock_lift":lift});
        let layout = gb_rig::layout(&r).unwrap();
        let left = &layout.limbs[0].1;
        let right = &layout.limbs[1].1;
        assert_eq!(left.joints.len(), 4);
        assert_eq!(left.joints[3][0], -right.joints[3][0]);
        assert!(!left.contacts.is_empty());
        ends.push(left.joints[3][2]);
    }
    assert!(ends.windows(2).all(|w| w[1] < w[0]));
    r.0["limbs"][0]["tip"] = json!({"part":"hand_pincer"});
    assert!(gb_rig::layout(&r)
        .err()
        .unwrap()
        .to_string()
        .contains("socket.incompatible"));
}

#[test]
fn digitigrade_paw_and_hoof_walk_round_trip() {
    let mut r = walker();
    for hoof in [false, true] {
        if hoof {
            r.0["limbs"][0]["tip"] = json!({"part":"foot_hoof"});
        }
        let result = gb_tools::build_asset(
            &r,
            &gb_tools::BuildOptions {
                dense: true,
                ..Default::default()
            },
        )
        .unwrap();
        let glb = GlbAsset::load(&result.glb).unwrap();
        assert!(glb.animation_names().iter().any(|s| s == "walk"));
        for side in ["L", "R"] {
            for joint in ["0", "1", "2", "paw"] {
                let b = result.asset.bone_index[&format!("fore_{joint}_{side}")];
                assert!(
                    result
                        .asset
                        .skin_index
                        .iter()
                        .zip(&result.asset.skin_weight)
                        .any(|(&k, &w)| k as usize == b && w > 0.01),
                    "unweighted fore_{joint}_{side}"
                );
            }
        }
        for t in [0., 0.25, 0.5, 0.75, 1.] {
            let scene = glb
                .scene(
                    0,
                    Some("walk"),
                    t * glb.animation_duration("walk").unwrap(),
                    false,
                )
                .unwrap();
            let (lo, hi) = scene.bounds();
            assert!(lo.iter().chain(&hi).all(|x| x.is_finite()));
        }
    }
}

#[test]
fn every_native_limb_control_boundary_yields_a_finite_chain() {
    for &id in gb_parts::LIMB_IDS.iter().filter(|&&id| id != "chain") {
        let data = gb_parts::library::load(id).unwrap();
        for (k, range) in data["params"].as_object().unwrap() {
            for i in [0, 1, 2] {
                let l = gb_parts::native::resolve(
                    &json!({"uid":"test","generator":id,"params":{(k):range[i]}}),
                )
                .unwrap_or_else(|e| panic!("{id} {k} {i}: {e}"));
                let spans = l["segments"].as_array().unwrap();
                assert_eq!(spans.len() + 1, l["radii"].as_array().unwrap().len());
                for span in spans {
                    let d = gb_core::math::len(gb_core::json::v3(span).unwrap());
                    assert!(d.is_finite() && d > 0., "{id} {k}");
                }
            }
        }
        let invalid_size = data["params"]["size"][1].as_f64().unwrap() + 1.;
        let error =
            gb_parts::native::resolve(&json!({"generator":id,"params":{"size":invalid_size}}))
                .unwrap_err();
        assert!(error
            .to_string()
            .contains(&format!("{id}.size outside catalog range")));
        for control in data["discrete"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|key| key.as_str())
        {
            let value = data["params"][control][0].as_f64().unwrap() + 0.5;
            let error =
                gb_parts::native::resolve(&json!({"generator":id,"params":{control:value}}))
                    .unwrap_err();
            assert!(error
                .to_string()
                .contains(&format!("{id}.{control} needs an integer")));
        }
    }
}

#[test]
fn integrated_claw_uses_a_mirrored_grip_hinge() {
    let mut r = walker();
    r.0["limbs"] = json!([{"generator":"pincer_limb","uid":"claw","mount":r.0["limbs"][0]["mount"],"params":{"asymmetry":0.8}}]);
    r.0["motion"]["include"] = json!(["grasp"]);
    let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    let clips = gb_motion::build_clips(&asset, &r, None).unwrap();
    for side in ["L", "R"] {
        let index = asset.bone_index[&format!("claw_jaw_{side}")];
        assert!(clips[0].tracks.iter().any(|tr| tr.bone == index));
        assert!(asset
            .skin_index
            .iter()
            .zip(&asset.skin_weight)
            .any(|(&b, &w)| b as usize == index && w > 0.5));
    }
}

#[test]
fn exchanging_a_grasping_arm_tip_changes_available_actions() {
    use gb_motion::anim::{available_clips, AnimRig};
    let mut r = walker();
    r.0["limbs"] = json!([{"generator":"arm_grasping","uid":"arm","mount":r.0["limbs"][0]["mount"],
        "tip":{"part":"hand_pincer"}}]);
    r.0["motion"]["include"] = json!(["grasp"]);
    let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    let rig = AnimRig::from_asset(&asset, &r).unwrap();
    assert!(available_clips(&rig).iter().any(|clip| clip == "grasp"));
    let clips = gb_motion::build_clips(&asset, &r, None).unwrap();
    for side in ["L", "R"] {
        let bone = asset.bone_index[&format!("arm_tip_jaw_{side}")];
        assert!(clips[0].tracks.iter().any(|track| track.bone == bone));
    }
    r.0["limbs"][0]["tip"]["part"] = json!("hand_basic");
    let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    let rig = AnimRig::from_asset(&asset, &r).unwrap();
    let actions = available_clips(&rig);
    assert!(actions.iter().any(|clip| clip == "reach"));
    assert!(!actions.iter().any(|clip| clip == "grasp"));
}

#[test]
fn a_missing_fitted_contact_names_the_side_and_marker() {
    let mut r = walker();
    r.0["limbs"][0]["tip"] = json!({"part":"foot_hoof"});
    let mut asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    gb_rig::invariants::validate(&asset).unwrap();
    asset.contacts.retain(|(k, _)| k != "fore_R.toe");
    assert!(gb_rig::invariants::validate(&asset)
        .unwrap_err()
        .to_string()
        .contains("fore_R.toe"));
}
