//! Check the upright frame fixture against actual layout and export.
use gb_core::{math::*, Recipe};
use gb_render::scene::GlbAsset;
use serde_json::json;

fn build(r: &Recipe) -> gb_tools::pipeline::BuildResult {
    gb_tools::build_asset(r, &gb_tools::BuildOptions {
        anim: false, texture: 128, ao_rays: 1, triangles: vec![3000], checks: gb_tools::checks::Plan::none(), ..Default::default()
    }).unwrap()
}

#[test]
fn upright_recipe_places_world_limbs_and_front_face() {
    // Preserve the exact historical geometry as a regression fixture, not documentation.
    let example = r#"{
  "format": "globberator.recipe", "version": 1, "name": "upright",
  "clay": {"voxel": 0.02},
  "spine": [
    {"id":"hips", "y":0.65, "z":0, "w":0.13, "h":0.10},
    {"id":"chest", "y":1.05, "z":0, "w":0.18, "h":0.12},
    {"id":"neck", "y":1.23, "z":0, "w":0.075, "h":0.075},
    {"id":"head", "y":1.37, "z":0, "w":0.10, "h":0.10}
  ],
  "rig": {"spine":[
    {"name":"pelvis","station":"hips"}, {"name":"chest","station":"chest"},
    {"name":"neck","station":"neck"}, {"name":"head","station":"head"}
  ]},
  "body": {"part":"spine_body","params":{"caps":"round"}},
  "limbs": [
    {"uid":"arm","role":"arm","generator":"chain","mirror":true,
     "mount":{"bind":["chest","neck",0.1],"theta":0,"depth":0.8,"frame":"world"},
     "segments":[[0.20,-0.10,0],[0.12,-0.15,0]],"radii":[0.055,0.04,0.03]},
    {"uid":"leg","role":"leg","generator":"chain","mirror":true,
     "mount":{"bind":["hips","chest",0.03],"theta":0,"depth":0.7,"frame":"world"},
     "segments":[[0.025,-0.28,0.03],[0,-0.28,-0.03]],"radii":[0.07,0.045,0.035],
     "tip":{"part":"prims","params":{"shapes":[{"type":"ellipsoid","center":[0,-0.021,-0.0105],"radii":[0.03150000000000001,0.021,0.03150000000000001]},{"type":"ellipsoid","center":[0,-0.021,0.042],"radii":[0.035,0.021,0.07700000000000001]}],"contacts":{"heel":[0,-0.042,-0.0105],"toe":[0,-0.042,0.098]}},"forward":[0,0,1],"up":[0,1,0]}}
  ],
  "parts": [
    {"uid":"face","part":"prims","orient":"native",
     "mount":{"bind":["head","head",0],"theta":-90,"depth":0.8,"frame":"world"},
     "params":{"shapes":[{"type":"ellipsoid","center":[0,0,0.02],"radii":[0.085,0.065,0.045]}]}}
  ]
}
"#;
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
