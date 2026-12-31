//! Check the exact guide example against actual layout and export.
use gb_core::{math::*, Recipe};
use gb_render::scene::GlbAsset;
use serde_json::json;

fn build(r: &Recipe) -> gb_tools::pipeline::BuildResult {
    gb_tools::build_asset(r, &gb_tools::BuildOptions {
        anim: false, texture: 128, ao_rays: 1, triangles: vec![3000], checks: gb_tools::checks::Plan::none(), ..Default::default()
    }).unwrap()
}

#[test]
fn upright_guide_recipe_places_world_limbs_and_front_face() {
    // Execute the exact recipe printed by the guide, not a second copy.
    let doc = include_str!("../../../docs/trunk-frames.md");
    let example = doc.split_once("## An upright body").unwrap().1
        .split_once("```json\n").unwrap().1.split_once("```").unwrap().0;
    let recipe = Recipe::from_value(serde_json::from_str(example).unwrap()).unwrap();
    let layout = gb_rig::layout(&recipe).unwrap();
    let sp = layout.spine.as_ref().unwrap();
    let bind = json!(["chest", "neck", 0.1]);
    let f = sp.frame_at(&bind).unwrap();
    assert!(dot(f.lateral, [1.,0.,0.]) > 0.999 && dot(f.up, [0.,0.,-1.]) > 0.999
        && dot(f.tangent, [0.,1.,0.]) > 0.999);
    let point = |theta, side| sp.mount_point(&json!({"bind":bind,"theta":theta,"depth":1.}),side).unwrap().point;
    assert!(point(0.,1.)[0] > 0. && point(0.,-1.)[0] < 0.);
    assert!(point(90.,1.)[2] < 0. && point(-90.,1.)[2] > 0.);
    for side in ["L","R"] {
        let sign = if side=="L" {1.} else {-1.};
        for limb in ["arm","leg"] {
            let name = format!("{limb}_{side}");
            let joints = &layout.limbs.iter().find(|(n, _)| n == &name).expect("limb exists").1.joints;
            let delta = sub(*joints.last().unwrap(), joints[0]);
            assert!(delta[0] * sign > 0. && delta[1] < -0.2, "{limb}_{side}: {delta:?}");
            assert!(delta[2].abs() < 0.04, "{limb}_{side}: {delta:?}");
        }
    }
    let face = layout.parts.iter().find(|p| p.uid=="face").unwrap();
    assert!(face.origin[2] > 0.06, "face points forward: {:?}", face.origin);
    let built = build(&recipe);
    assert_eq!(built.report["validation"]["errors"], 0);
    let glb = GlbAsset::load(&built.glb).unwrap();
    for name in ["contact_leg_L_heel","contact_leg_L_toe","contact_leg_R_heel","contact_leg_R_toe"] {
        assert!(glb.glb.json["nodes"].as_array().unwrap().iter().any(|n|n["name"]==name), "missing {name}");
    }
    let description = gb_tools::ops::describe_part("prims").unwrap();
    let frame = description["frame"].as_str().unwrap();
    assert!(frame.contains("turn with the trunk") && frame.contains("mount.frame") && frame.contains("world"));
}
