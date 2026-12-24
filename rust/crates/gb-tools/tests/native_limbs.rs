//! Legs and arms built from ordinary chains, with tips made of plain shapes.
#[path = "common/bodies.rs"]
mod bodies;
mod common;
use common::{hoof, mitten, pincer};
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::json;

fn walker() -> Recipe {
    let mut r = bodies::walker("walker");
    r["clay"]["voxel"] = json!(0.016);
    r["motion"]["include"] = json!(["walk"]);
    Recipe::from_value(r).unwrap()
}

#[test]
fn paw_and_hoof_walk_round_trip() {
    let mut r = walker();
    for split in [false, true] {
        if split {
            r.0["limbs"][0]["tip"] = hoof();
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
            for joint in ["upper", "lower", "pastern", "paw"] {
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
fn a_claw_uses_a_mirrored_grip_hinge() {
    let mut r = walker();
    r.0["limbs"] = json!([{"uid":"claw","role":"arm","mount":r.0["limbs"][0]["mount"],
        "segments":[[0.16,-0.05,0.04],[0.14,-0.03,0.08]],"radii":[0.06,0.05,0.04],"tip":pincer(0.16)}]);
    r.0["motion"]["include"] = json!(["grasp"]);
    let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    let clips = gb_motion::build_clips(&asset, &r, None).unwrap();
    for side in ["L", "R"] {
        let index = asset.bone_index[&format!("claw_tip_grip_{side}")];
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
    r.0["limbs"] = json!([{"uid":"arm","role":"arm","mount":r.0["limbs"][0]["mount"],
        "segments":[[0.16,-0.05,0.04],[0.14,-0.03,0.08]],"radii":[0.05,0.04,0.03],"tip":pincer(0.14)}]);
    r.0["motion"]["include"] = json!(["grasp"]);
    let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    let rig = AnimRig::from_asset(&asset, &r).unwrap();
    assert!(available_clips(&rig).iter().any(|clip| clip == "grasp"));
    let clips = gb_motion::build_clips(&asset, &r, None).unwrap();
    for side in ["L", "R"] {
        let bone = asset.bone_index[&format!("arm_tip_grip_{side}")];
        assert!(clips[0].tracks.iter().any(|track| track.bone == bone));
    }
    r.0["limbs"][0]["tip"] = mitten(0.1);
    let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    let rig = AnimRig::from_asset(&asset, &r).unwrap();
    let actions = available_clips(&rig);
    assert!(actions.iter().any(|clip| clip == "reach"));
    assert!(!actions.iter().any(|clip| clip == "grasp"));
}

#[test]
fn a_missing_fitted_contact_names_the_side_and_marker() {
    let mut r = walker();
    r.0["limbs"][0]["tip"] = hoof();
    let mut asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    gb_rig::invariants::validate(&asset).unwrap();
    asset.contacts.retain(|(k, _)| k != "fore_R.toe");
    assert!(gb_rig::invariants::validate(&asset)
        .unwrap_err()
        .to_string()
        .contains("fore_R.toe"));
}

/// `contactMode` picks what plants: authored points, or the tip's lowest clay.
#[test]
fn tip_contacts_follow_their_mode() {
    let mut r = walker();
    r.0["limbs"][0]["tip"] = hoof();
    let contact = |r: &Recipe| {
        let asset = gb_rig::assemble(r, &Default::default()).unwrap();
        let of = |k: &str| asset.contacts.iter().find(|(n, _)| n == k).unwrap_or_else(|| panic!("no contact {k}")).1;
        (of("fore_L.heel"), of("fore_L.toe"), of("fore_R.toe"))
    };
    let (heel, toe, right) = contact(&r);
    assert!(toe[2] - heel[2] > 0.05, "authored points: {heel:?} {toe:?}");
    assert!((toe[0] + right[0]).abs() < 1e-6 && (toe[2] - right[2]).abs() < 1e-6);
    r.0["limbs"][0]["tip"]["contactMode"] = json!("tipMesh");
    r.0["limbs"][0]["tip"]["params"].as_object_mut().unwrap().remove("contacts");
    let (heel, toe, _) = contact(&r);
    assert!(toe[2] > heel[2], "measured points: {heel:?} {toe:?}");
    // Authored points are required where the mode asks for them.
    r.0["limbs"][0]["tip"]["contactMode"] = json!("anatomical");
    let err = gb_rig::layout(&r).err().unwrap().to_string();
    assert!(err.contains("contacts") && err.contains("heel"), "{err}");
}

/// A limb asks for the curl action itself.
#[test]
fn a_limb_curls_when_it_asks_to() {
    let mut r = walker();
    r.0["limbs"] = json!([{"uid":"arm","role":"arm","motionCap":"curl","mount":r.0["limbs"][0]["mount"],
        "segments":[[0.12,-0.05,0.0],[0.11,-0.04,0.0],[0.1,-0.03,0.0],[0.09,-0.02,0.0]],"radii":[0.05,0.042,0.034,0.026,0.018]}]);
    r.0["motion"]["include"] = json!(["curl"]);
    let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    let clips = gb_motion::build_clips(&asset, &r, None).unwrap();
    for (_, limb) in &asset.layout.limbs {
        assert!(clips[0].tracks.iter().any(|t| limb.bones.iter().skip(1).any(|b| asset.bone_index[b] == t.bone)
            && matches!(&t.channel, gb_motion::Channel::Rotation(k) if k.windows(2).any(|w| w[0] != w[1]))), "{} is still", limb.suffix);
    }
    r.0["limbs"][0].as_object_mut().unwrap().remove("motionCap");
    let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    assert!(gb_motion::build_clips(&asset, &r, None).is_err());
}

/// The removed `family` setting and library limb ids fail with what to do.
#[test]
fn removed_library_limbs_say_what_to_use() {
    let mut r = walker().0;
    r["limbs"][0]["family"] = json!("wing_feathered");
    let err = Recipe::from_value(r).and_then(|r| gb_rig::layout(&r).map(|_| ())).unwrap_err().to_string();
    assert!(err.contains("family"), "{err}");
    let mut r = walker().0;
    r["limbs"][0]["generator"] = json!("leg_digitigrade");
    let err = Recipe::from_value(r).and_then(|r| gb_rig::layout(&r).map(|_| ())).unwrap_err().to_string();
    assert!(err.contains("removed") && err.contains("chain"), "{err}");
}
