use gb_core::{math::*, Recipe};
use gb_render::scene::GlbAsset;
use serde_json::json;

#[test]
fn catalog_children_keep_their_physical_mounts_during_a_reimported_pulse() {
    let recipe = Recipe::from_value(json!({
        "format":"globberator3js.recipe",
        "body":{"part":"bell_radial"},
        "clay":{"voxel":0.012},
        "scale":{"metersPerUnit":0.5},
        "motion":{"include":["pulse"]},
        "limbs":[{"uid":"arm","role":"arm","mount":{"socket":"rim_1"},
            "segments":[[0.13,-0.06,0.04]],"radii":[0.04,0.036]}],
        "parts":[
            {"uid":"shield","part":"plate","onLimb":"arm","at":0.75,"theta":0.0,
                "surface":"independent","params":{"size":0.5}},
            {"uid":"detail","part":"blob","on":"shield","surface":"independent","params":{"bone":true,"radii":[0.025,0.025,0.025],"blend":0.004}}
        ]
    })).unwrap();
    let options = gb_tools::BuildOptions {
        dense: true,
        ..Default::default()
    };
    let built = gb_tools::build_asset(&recipe, &options).unwrap();
    let asset = &built.asset;
    let metadata: serde_json::Value =
        serde_json::from_str(built.sidecar["rigJson"].as_str().unwrap()).unwrap();
    let glb = GlbAsset::load(&built.glb).unwrap();
    let duration = glb.animation_duration("pulse").unwrap();
    let rest = glb.scene(0, None, 0., false).unwrap();
    let rest_worlds = glb.joint_transforms(None, 0.).unwrap();
    let position =
        |positions: &[f32], index| [0, 1, 2].map(|k| f64::from(positions[index * 3 + k]));
    for side in ["L", "R"] {
        let suffix = format!("_{side}");
        let shield_name = format!("shield{suffix}");
        let detail_name = format!("detail{suffix}");
        let swing = format!("arm_0{suffix}");
        let shield = asset
            .layout
            .anatomy
            .instances
            .iter()
            .find(|i| i.id.uid == "shield" && i.id.side.suffix() == suffix)
            .unwrap();
        assert_eq!(shield.transform_parent.as_deref(), Some(swing.as_str()));
        let detail = asset
            .layout
            .anatomy
            .instances
            .iter()
            .find(|i| i.id.uid == "detail" && i.id.side.suffix() == suffix)
            .unwrap();
        assert_eq!(
            detail.transform_parent.as_deref(),
            Some(shield_name.as_str())
        );
        let arm = asset
            .layout
            .limbs
            .iter()
            .find(|(_, l)| l.suffix == suffix)
            .unwrap();
        let site = lerp3(arm.1.joints[0], arm.1.joints[1], 0.75);
        let mount = shield.attachment.as_ref().unwrap();
        assert!(len(sub(mount.point, site)) < 0.055);
        let exported_mount = metadata["anatomy"]["instances"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["id"] == json!(shield.id))
            .unwrap();
        let exported_point = gb_core::json::v3(&exported_mount["attachment"]["point"]).unwrap();
        assert!(
            len(sub(
                exported_point,
                add(scale(mount.point, 0.5), [0., asset.ground, 0.])
            )) < 1e-9
        );
        let detail_vertex = asset
            .skin_index
            .chunks_exact(4)
            .zip(asset.skin_weight.chunks_exact(4))
            .enumerate()
            .find(|(_, (joints, weights))| {
                joints.iter().zip(*weights).any(|(&joint, &weight)| {
                    usize::from(joint) == asset.bone_index[&detail_name] && weight > 0.99999
                })
            })
            .map(|(v, _)| v)
            .expect("a rigidly bound detail vertex");
        let parent_rest = rest_worlds.iter().find(|j| j.name == swing).unwrap();
        let child_rest = rest_worlds.iter().find(|j| j.name == detail_name).unwrap();
        let vertex_rest = position(&rest.meshes[0].positions, detail_vertex);
        let offset = sub(vertex_rest, child_rest.position);
        let offset = child_rest
            .basis
            .map(|axis| dot(axis, offset) / dot(axis, axis));
        let parent_offset = sub(child_rest.position, parent_rest.position);
        let parent_offset = parent_rest
            .basis
            .map(|axis| dot(axis, parent_offset) / dot(axis, axis));
        let transform = |j: &gb_render::scene::JointTransform, local: V3| {
            j.basis
                .iter()
                .zip(local)
                .fold(j.position, |p, (&axis, v)| add(p, scale(axis, v)))
        };
        let mut movement: f64 = 0.;
        for sample in 0..=8 {
            let time = duration * f64::from(sample) / 8.;
            let worlds = glb.joint_transforms(Some("pulse"), time).unwrap();
            let parent = worlds.iter().find(|j| j.name == swing).unwrap();
            let child = worlds.iter().find(|j| j.name == detail_name).unwrap();
            assert!(len(sub(transform(parent, parent_offset), child.position)) < 1e-6);
            let scene = glb.scene(0, Some("pulse"), time, false).unwrap();
            let vertex = position(&scene.meshes[0].positions, detail_vertex);
            assert!(len(sub(transform(child, offset), vertex)) < 3e-5);
            movement = movement.max(len(sub(vertex, vertex_rest)));
        }
        assert!(movement > 0.001, "{side}: {movement}");
    }
}

#[test]
fn an_independent_sibling_cannot_capture_a_catalog_child_mount() {
    let mut recipe = Recipe::from_value(json!({
        "format":"globberator3js.recipe","body":{"part":"urchin_test"},
        "limbs":[{"uid":"arm","mount":{"socket":"plate_1"},"mirror":false,
            "segments":[[0.13,-0.06,0.04]],"radii":[0.04,0.036]}],
        "parts":[{"uid":"shield","part":"plate","onLimb":"arm","at":0.75}]
    }))
    .unwrap();
    let point = |recipe: &Recipe| {
        gb_rig::layout(recipe)
            .unwrap()
            .anatomy
            .instances
            .into_iter()
            .find(|i| i.id.uid == "shield")
            .unwrap()
            .attachment
            .unwrap()
            .point
    };
    let expected = point(&recipe);
    recipe.0["parts"].as_array_mut().unwrap().insert(
        0,
        json!({
            "uid":"obstacle","part":"blob","onLimb":"arm","at":0.75,
            "surface":"independent","params":{"bone":true,"radii":[0.11,0.11,0.11]}
        }),
    );
    assert_eq!(point(&recipe), expected);
}

#[test]
fn direct_membrane_supports_are_reported_separately_from_transform_parent() {
    let recipe = Recipe::from_value(json!({
        "format":"globberator3js.recipe","body":{"part":"bell_radial"},
        "limbs":[{"uid":"wing","generator":"bat_flight_wing","mount":{"socket":"rim_1"}}]
    }))
    .unwrap();
    let layout = gb_rig::layout(&recipe).unwrap();
    let wings: Vec<_> = layout
        .anatomy
        .instances
        .iter()
        .filter(|i| i.id.uid == "wing")
        .collect();
    assert_eq!(wings.len(), 2);
    for wing in wings {
        let parent = wing.transform_parent.as_ref().unwrap();
        assert!(parent.starts_with("rim_"));
        assert!(wing.direct_skin_supports.len() > 1);
        assert!(wing
            .direct_skin_supports
            .iter()
            .all(|bone| { bone.ends_with(wing.id.side.suffix()) && bone != parent }));
    }
}

#[test]
fn a_child_follows_the_placed_center_of_an_unboned_blob() {
    let recipe = Recipe::from_value(json!({
        "format":"globberator3js.recipe","body":{"part":"urchin_test"},
        "parts":[
            {"uid":"child","part":"blob","on":"parent","mirror":false,"params":{"bone":true}},
            {"uid":"parent","part":"blob","mount":{"socket":"plate_1"},"mirror":false,
                "params":{"offset":[0.07,-0.03,0.02]}}
        ]
    }))
    .unwrap();
    let layout = gb_rig::layout(&recipe).unwrap();
    let child = layout.bones.iter().find(|b| b.name == "child").unwrap();
    let socket = layout.sockets.iter().find(|s| s.name == "plate_1").unwrap();
    assert_eq!(child.position, add(socket.point, [0.07, -0.03, 0.02]));
    assert_eq!(child.parent.as_deref(), Some(socket.owner.as_str()));
}

#[test]
fn mirrored_catalog_children_share_an_unpaired_off_axis_parent() {
    let recipe = Recipe::from_value(json!({
        "format":"globberator3js.recipe","body":{"part":"urchin_test"},
        "parts":[
            {"uid":"parent","part":"blob","mount":{"socket":"plate_2"},"mirror":false,
                "params":{"radii":[0.05,0.05,0.05],"bone":true}},
            {"uid":"shield","part":"plate","on":"parent","normal":[1,0,0],"mirror":true}
        ]
    }))
    .unwrap();
    let layout = gb_rig::layout(&recipe).unwrap();
    let parent = layout.bones.iter().find(|b| b.name == "parent").unwrap();
    for (suffix, sign) in [("_L", 1.), ("_R", -1.)] {
        let child = layout
            .anatomy
            .instances
            .iter()
            .find(|i| i.id.uid == "shield" && i.id.side.suffix() == suffix)
            .unwrap();
        let point = child.attachment.as_ref().unwrap().point;
        assert_eq!(child.transform_parent.as_deref(), Some("parent"));
        assert!(
            len(sub(point, add(parent.position, [sign * 0.05, 0., 0.]))) < 1e-6,
            "{suffix}: parent at {:?}, mount at {point:?}",
            parent.position
        );
    }
}

#[test]
fn axial_template_keeps_child_offsets_relative_to_the_head_mount() {
    let recipe =
        Recipe::from_value(gb_tools::ops::new_recipe("template", "quadruped").unwrap()).unwrap();
    let layout = gb_rig::layout(&recipe).unwrap();
    let head = layout.parts.iter().find(|p| p.uid == "head").unwrap();
    for uid in ["snout", "nose", "eye"] {
        let child = layout.parts.iter().find(|p| p.uid == uid).unwrap();
        assert_eq!(child.origin, head.origin, "{uid}");
    }
}
