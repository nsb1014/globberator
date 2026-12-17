//! Exercise the actual native slots on neutral hosts. The optional ledger
//! records measured coverage, without treating a finite pose as art approval.
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::json;
use std::collections::BTreeMap;

#[test]
fn native_limbs_export_and_reimport() {
    let mut rows = BTreeMap::new();
    for &id in gb_parts::LIMB_IDS.iter().filter(|&&id| id != "chain") {
        let mut v = gb_tools::ops::new_recipe("sample", "quadruped").unwrap();
        v.as_object_mut().unwrap().remove("scale");
        v["parts"] = json!([]);
        v["clay"]["voxel"] = json!(0.016);
        v["limbs"] = json!([{"uid":"sample","generator":id,"mount":v["limbs"][0]["mount"]}]);
        let clip = match id {
            "pincer_limb" => "grasp",
            "arm_grasping" => "reach",
            "bat_flight_wing" | "wing_feathered" => "fly",
            "avian_swim_flipper" => "swim",
            "arm_hydrostatic" | "seahorse_grasping_tail" | "tail_flexible" | "tail_segmented" => {
                "curl"
            }
            leg if leg.starts_with("leg_") => "walk",
            _ => "idle",
        };
        v["motion"] = json!({"include":[clip]});
        v["expectations"] = json!({"clips":[clip]});
        let r = Recipe::from_value(v).unwrap();
        let b = gb_tools::build_asset(
            &r,
            &gb_tools::BuildOptions {
                dense: true,
                ..Default::default()
            },
        )
        .unwrap_or_else(|e| panic!("{id}: {e}"));
        assert_eq!(
            b.report["validation"]["errors"], 0,
            "{id}: {}",
            b.report["validation"]
        );
        assert!(b.sidecar["rigJson"].is_string(), "{id}");
        if id == "avian_swim_flipper" {
            use gb_motion::anim::{
                available_clips,
                m3::I3,
                rig::{Jaw, PartInfo},
                AnimRig,
            };
            let mut rig = AnimRig::from_asset(&b.asset, &r).unwrap();
            assert_eq!(rig.locomotion.as_deref(), Some("paddling"));
            rig.parts.push(PartInfo {
                uid: "mouth".into(),
                part: "test".into(),
                cap: "mouth".into(),
                bone: 0,
                parent: 0,
                frame: I3,
                frame_inv: I3,
                mirrored: false,
                jaws: vec![Jaw {
                    bone: 0,
                    axis: [1., 0., 0.],
                    angle: 0.3,
                    role: "jaw".into(),
                }],
                u: 1.,
                span: None,
                stows: vec![],
            });
            assert!(!available_clips(&rig).iter().any(|c| c == "suction_feed"));
            rig.locomotion = Some("axial_lateral".into());
            assert!(available_clips(&rig).iter().any(|c| c == "suction_feed"));
        }
        let g = GlbAsset::load(&b.glb).unwrap();
        let d = g.animation_duration(clip).unwrap();
        assert!(d > 0.);
        let mut weighted = vec![];
        for (_, l) in &b.asset.layout.limbs {
            let count = l
                .bones
                .iter()
                .filter(|bone| {
                    let k = b.asset.bone_index[*bone];
                    b.asset
                        .skin_index
                        .iter()
                        .zip(&b.asset.skin_weight)
                        .any(|(&j, &w)| j as usize == k && w > 0.01)
                })
                .count();
            assert!(count > 0, "{id} has no weighted support");
            if clip == "curl" {
                assert!(
                    b.clips[0].tracks.iter().any(|track| {
                        l.bones
                            .iter()
                            .skip(1)
                            .any(|bone| b.asset.bone_index[bone] == track.bone)
                            && matches!(&track.channel, gb_motion::Channel::Rotation(keys)
                            if keys.windows(2).any(|pair| pair[0] != pair[1]))
                    }),
                    "{id} did not animate the fitted {} chain",
                    l.suffix
                );
            }
            weighted.push(count);
        }
        assert_eq!(weighted.len(), 2);
        for i in 0..=8 {
            let scene = g.scene(0, Some(clip), d * i as f64 / 8., false).unwrap();
            assert!(
                scene
                    .meshes
                    .iter()
                    .all(|m| m.positions.iter().all(|p| p.is_finite())),
                "{id}, sample {i}"
            );
        }
        if matches!(id, "wing_feathered" | "bat_flight_wing" | "leg_arthropod") {
            assert!(
                b.asset.layout.meshes.len() >= 2,
                "{id}: missing thin detail"
            );
            for mesh in &b.asset.layout.meshes {
                assert_eq!(mesh.positions.len(), 3 * mesh.weights.len());
                assert!(mesh
                    .weights
                    .iter()
                    .all(|ws| (ws.iter().map(|w| w.1).sum::<f64>() - 1.).abs() < 1e-6));
            }
        }
        rows.insert(id,json!({"clip":clip,"duration":d,"samples":9,"weightedChainBonesBySide":weighted,
            "vertices":b.asset.vertex_count(),"validator":b.report["validation"]["validator"],"fixture":r.0["limbs"][0]}));
    }
    assert_eq!(rows.len(), 15);
    if let Some(path) = std::env::var_os("GB_NATIVE_EXPORT_LEDGER") {
        std::fs::write(path, serde_json::to_vec_pretty(&rows).unwrap()).unwrap();
    }
}
