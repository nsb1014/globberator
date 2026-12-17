//! Export evidence with measured local channels, positive skin influences,
//! and deformed positions from the serialized GLB.
use super::{core_fixture, limb_fixture};
use anyhow::{ensure, Context, Result};
use gb_core::{math::*, Recipe};
use gb_motion::Channel;
use gb_render::scene::{from_asset, GlbAsset};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub fn probe(id: &str, kind: &str, controls: &Value) -> Result<Value> {
    let core = kind == "core";
    let clip = match id {
        "bell_radial" => "pulse",
        "sea_star_rayed_core" => "crawl",
        "urchin_test" => "idle",
        "ray_continuous_pectoral_disc" | "avian_swim_flipper" => "swim",
        "pincer_limb" => "grasp",
        "arm_grasping" => "reach",
        "bat_flight_wing" | "wing_feathered" => "fly",
        "arm_hydrostatic" | "seahorse_grasping_tail" | "tail_flexible" | "tail_segmented" => "curl",
        _ if id.starts_with("leg_") => "walk",
        _ => anyhow::bail!("catalog.motion: missing a reference action for {id}"),
    };
    let mut input = if core {
        let voxel = if id == "ray_continuous_pectoral_disc" {
            0.022
        } else {
            0.012
        };
        core_fixture(id, controls, voxel)
    } else {
        limb_fixture(id, controls, 0.016)?
    };
    input["motion"] = json!({"include":[clip]});
    let recipe = Recipe::from_value(input)?;
    let built = crate::build_asset(
        &recipe,
        &crate::BuildOptions {
            dense: true,
            ..Default::default()
        },
    )?;
    ensure!(
        built.report["validation"]["errors"] == 0,
        "{id}: {}",
        built.report["validation"]
    );
    ensure!(
        built.sidecar["rigJson"].is_string(),
        "{id}: missing dense rig metadata"
    );
    ensure!(
        built.asset.layout.spine.is_none() == core,
        "{id}: wrong rig body plan"
    );

    let asset = &built.asset;
    let glb = GlbAsset::load(&built.glb)?;
    ensure!(
        glb.animation_names() == [clip],
        "{id}: unexpected exported clips"
    );
    let duration = glb
        .animation_duration(clip)
        .context("missing clip duration")?;
    ensure!(duration > 0., "{id}: no motion duration");
    let source = built
        .clips
        .iter()
        .find(|c| c.name == clip)
        .context("missing clip source")?;

    let groups: BTreeMap<_, BTreeSet<_>> = if core {
        asset
            .layout
            .sockets
            .iter()
            .map(|s| (&s.owner, BTreeSet::from([asset.bone_index[&s.owner]])))
            .collect()
    } else {
        asset
            .layout
            .limbs
            .iter()
            .map(|(key, limb)| {
                let mut indices = limb
                    .bones
                    .iter()
                    .map(|bone| asset.bone_index[bone])
                    .collect::<BTreeSet<_>>();
                if id == "pincer_limb" {
                    let jaw = format!("{}_jaw{}", limb.uid, limb.suffix);
                    indices.clear();
                    indices.insert(asset.bone_index[&jaw]);
                }
                (key, indices)
            })
            .collect()
    };
    ensure!(
        !groups.is_empty() && (core || groups.len() == 2),
        "{id}: missing support groups"
    );
    let active: BTreeSet<_> = source
        .tracks
        .iter()
        .filter(|track| match &track.channel {
            Channel::Rotation(keys) => keys.windows(2).any(|pair| {
                pair[0]
                    .iter()
                    .zip(pair[1])
                    .any(|(a, b)| (a - b).abs() > 1e-5)
            }),
            Channel::Translation(keys) | Channel::Scale(keys) => keys.windows(2).any(|pair| {
                pair[0]
                    .iter()
                    .zip(pair[1])
                    .any(|(a, b)| (a - b).abs() > 1e-5)
            }),
        })
        .map(|track| track.bone)
        .collect();

    let mut probes = BTreeMap::new();
    for (key, bones) in &groups {
        let mut weighted = BTreeSet::new();
        let mut moving_vertices = vec![];
        for (vertex, (joints, weights)) in asset
            .skin_index
            .chunks_exact(4)
            .zip(asset.skin_weight.chunks_exact(4))
            .enumerate()
        {
            for (&joint, &weight) in joints.iter().zip(weights) {
                let joint = usize::from(joint);
                if weight > 0.01 && bones.contains(&joint) {
                    weighted.insert(joint);
                    if active.contains(&joint) {
                        moving_vertices.push(vertex);
                    }
                }
            }
        }
        let animated: Vec<_> = weighted
            .intersection(&active)
            .map(|&index| &asset.bones[index].name)
            .collect();
        ensure!(
            !animated.is_empty(),
            "{id}/{key}: no weighted animated channel"
        );
        probes.insert(*key, (weighted.len(), animated, moving_vertices, 0_f64));
    }
    if matches!(id, "wing_feathered" | "bat_flight_wing" | "leg_arthropod") {
        ensure!(asset.layout.meshes.len() >= 2, "{id}: missing thin detail");
        for mesh in &asset.layout.meshes {
            ensure!(
                mesh.positions.len() == 3 * mesh.weights.len()
                    && mesh
                        .weights
                        .iter()
                        .all(|ws| (ws.iter().map(|w| w.1).sum::<f64>() - 1.).abs() < 1e-6),
                "{id}: incomplete direct mesh binding"
            );
        }
    }

    let mut seams = crate::seams::Seams::new(&glb, &glb.scene(0, None, 0., false)?)?;
    let start = glb.scene(0, Some(clip), 0., false)?;
    let initial = &start.meshes[0].positions;
    let mut reimport_error = 0_f64;
    let mut closure_error = 0_f64;
    for i in 0..=8 {
        let t = duration * i as f64 / 8.;
        let exported = glb.scene(0, Some(clip), t, false)?;
        seams.observe(&exported, t)?;
        let expected = from_asset(asset, Some(source), t, None)?;
        ensure!(
            exported.meshes.len() == 1,
            "{id}: wrong dense export layout"
        );
        let positions = &exported.meshes[0].positions;
        ensure!(
            positions.len() == initial.len()
                && positions.len() == expected.meshes[0].positions.len(),
            "{id}: missing reimported vertices"
        );
        for (actual, expected) in positions.iter().zip(&expected.meshes[0].positions) {
            ensure!(
                actual.is_finite() && expected.is_finite(),
                "{id}: nonfinite pose at {t}"
            );
            reimport_error = reimport_error.max(f64::from((actual - expected).abs()));
        }
        for (_, _, vertices, displacement) in probes.values_mut() {
            for &v in vertices.iter() {
                let d = [0, 1, 2]
                    .map(|axis| f64::from(positions[3 * v + axis] - initial[3 * v + axis]));
                *displacement = displacement.max(len(d));
            }
        }
        if i == 8 {
            closure_error = positions
                .chunks_exact(3)
                .zip(initial.chunks_exact(3))
                .map(|(a, b)| len([0, 1, 2].map(|axis| f64::from(a[axis] - b[axis]))))
                .fold(0_f64, f64::max);
        }
    }
    ensure!(
        reimport_error < 3e-5,
        "{id}: exported deformation diverges by {reimport_error} m"
    );
    let mut supports = vec![];
    for (key, (weighted, animated, vertices, displacement)) in probes {
        ensure!(
            displacement > 1e-5,
            "{id}/{key}: weighted surface did not move"
        );
        supports.push(
            json!({"support":key,"weightedBones":weighted,"animatedBones":animated,
            "movingInfluenceSamples":vertices.len(),"peakWorldDisplacementM":displacement}),
        );
    }
    Ok(
        json!({"controls":controls,"fixture":recipe.0,"clip":clip,"duration":duration,"samples":9,
        "skinBoundaries":seams.report(),"supports":supports,"vertices":asset.vertex_count(),"validator":built.report["validation"]["validator"],
        "maxReimportComponentErrorM":reimport_error,"loopEndpointDisplacementM":closure_error}),
    )
}
