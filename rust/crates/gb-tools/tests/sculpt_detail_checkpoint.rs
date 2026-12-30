//! Phase 5 item 4, the fine-detail research checkpoint, run as a spike.
//!
//! A mesh-stage edit is applied after meshing, keyed by rest position and
//! region so it can be replayed on any tessellation: a crease along a curve
//! on the swimmer's flank, pushed in along the vertex normals with a
//! Gaussian profile. It runs at three voxel sizes and is then reduced to the
//! game LODs.
//!
//! What it has to show is that edits keep their anatomical region
//! through a tessellation change. The spike also measures what the
//! criterion leaves out: how much of the crease the vertices can carry at
//! each tessellation, and how much survives reduction. The result decides
//! the fallback. Detail the vertices cannot carry bakes to a normal map, or
//! is sculpted in Blender after the handoff. It is not a mesh-stage
//! operation of the engine.
use gb_core::math::*;
use gb_game::lod::{build_lods, Dense};
use gb_rig::{assemble, AssembleOptions};

mod common;

/// The crease runs along the flank at the mid station (the ridge's curve
/// in `sculpt_v5`), in rest space.
const A: V3 = [0.4650, 0.7507, -0.08];
const B: V3 = [0.4650, 0.7507, 0.08];

fn segment(p: V3) -> (f64, f64) {
    let ab = sub(B, A);
    let t = (dot(sub(p, A), ab) / dot(ab, ab)).clamp(0.0, 1.0);
    (len(sub(p, add(A, scale(ab, t)))), t)
}

struct Row { voxel: f64, width: f64, region_kept: bool, mean: f64, spread: f64, lods: Vec<f64> }

/// Apply the crease (depth `depth`, Gaussian half-width `width`) to the
/// body's vertices of a build at `voxel`. Measure it along the curve and
/// on each LOD.
fn crease(voxel: f64, width: f64, depth: f64) -> Row {
    let mut recipe = gb_core::Recipe(common::slice_swimmer());
    recipe.0["clay"]["voxel"] = serde_json::json!(voxel);
    let mut asset = assemble(&recipe, &AssembleOptions::default()).unwrap();
    let body = asset.regions.iter().position(|r| r == "body").unwrap() as u32;
    let n = asset.vertex_count();
    let ground = asset.ground;
    let mut disp = vec![0.0f64; n];
    let mut region_kept = true;
    for v in 0..n {
        let p = [asset.positions[3 * v] as f64, asset.positions[3 * v + 1] as f64 - ground, asset.positions[3 * v + 2] as f64];
        let (d, _) = segment(p);
        let w = depth * (-(d / width).powi(2)).exp();
        if w < 1e-7 { continue; }
        if asset.region[v] != body { region_kept &= w < 1e-4 * depth; continue; }
        disp[v] = w;
        for k in 0..3 { asset.positions[3 * v + k] -= (w * asset.normals[3 * v + k] as f64) as f32; }
    }
    // Depth carried along the curve: at 21 stations, the deepest vertex
    // within half a voxel along it.
    let stations: Vec<f64> = (0..=20).map(|i| {
        let t0 = 0.1 + 0.8 * i as f64 / 20.0;
        (0..n).filter(|&v| disp[v] > 0.0).filter(|&v| {
            let p = [asset.positions[3 * v] as f64, asset.positions[3 * v + 1] as f64 - ground, asset.positions[3 * v + 2] as f64];
            (segment(p).1 - t0).abs() * len(sub(B, A)) <= 0.5 * voxel
        }).map(|v| disp[v]).fold(0.0, f64::max) / depth
    }).collect();
    let mean = stations.iter().sum::<f64>() / stations.len() as f64;
    let spread = stations.iter().cloned().fold(f64::INFINITY, f64::min);
    // Normals from the edited surface, then the game LODs.
    asset.normals = gb_rig::asset::vertex_normals(&asset.positions, &asset.indices);
    let dense = Dense { positions: &asset.positions, normals: &asset.normals, indices: &asset.indices, skin_index: &asset.skin_index, skin_weight: &asset.skin_weight, locked: None, authored_shapes: 0, soles: &[], shapes: vec![], rings: &Default::default() };
    let (lods, _) = build_lods(&dense, &[4000, 1600, 700], 256).unwrap();
    let lods = lods.iter().map(|l| l.source.iter().map(|&s| disp[s as usize]).fold(0.0, f64::max) / depth).collect();
    Row { voxel, width, region_kept, mean, spread, lods }
}

#[test]
fn fine_detail_checkpoint_on_the_swimmer() {
    let mut rows = vec![];
    for voxel in [0.016, 0.012, 0.008] {
        // Fine: a crease a fifth of the coarse voxel wide and deep. Broad:
        // two coarse voxels wide.
        rows.push(crease(voxel, 0.2 * 0.016, 0.2 * 0.016));
        rows.push(crease(voxel, 2.0 * 0.016, 0.2 * 0.016));
    }
    for r in &rows {
        eprintln!("evidence: checkpoint voxel {:.3} width {:.4}: region kept {}, depth carried along the crease mean {:.2} min {:.2}, deepest kept on LOD0/1/2 {:.2}/{:.2}/{:.2}",
            r.voxel, r.width, r.region_kept, r.mean, r.spread, r.lods[0], r.lods[1], r.lods[2]);
    }
    // The kill criterion holds: every tessellation keeps the crease on the body.
    assert!(rows.iter().all(|r| r.region_kept));
    // What it leaves out. At every tessellation tried, the dense mesh carries
    // a sub-voxel crease unevenly: somewhere along it, less than a fifth of
    // its depth. A two-voxel crease is carried evenly, and the first
    // reduction keeps most of it. The field stage already makes edits of
    // that size.
    let fine: Vec<&Row> = rows.iter().filter(|r| r.width < 0.01).collect();
    let broad: Vec<&Row> = rows.iter().filter(|r| r.width > 0.01).collect();
    assert!(fine.iter().all(|r| r.spread < 0.2), "a sub-voxel crease was carried evenly");
    assert!(broad.iter().all(|r| r.spread > 0.9 && r.lods[1] > 0.6), "a two-voxel crease was lost");
}
