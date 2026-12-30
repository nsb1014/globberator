//! Recheck surfaces after LOD simplification and animation. A socket can
//! remain planted even when the weighted sole has been simplified away.
use crate::Lod;
use gb_core::{json as j, math::*};
use gb_motion::{pose_at, Clip};
use gb_rig::{asset::tip_bones, Asset, TipContacts};
use serde_json::{json, Value};

fn posed_height(asset: &Asset, lod: &Lod, v: usize, basis: &[[f64; 9]], position: &[V3], on: &[f64]) -> f64 {
    let mut p = [0, 1, 2].map(|axis| lod.positions[3 * v + axis] as f64);
    for (s, w) in asset.shapes.iter().zip(on) { p = add(p, scale(s.moves[lod.source[v] as usize].map(|x| x as f64), *w)); }
    (4 * v..4 * v + 4)
        .map(|k| {
            let bone = lod.skin_index[k] as usize;
            let d = sub(p, asset.bones[bone].rest);
            let m = &basis[bone];
            let y = position[bone][1] + m[1] * d[0] + m[4] * d[1] + m[7] * d[2];
            y * lod.skin_weight[k] as f64
        })
        .sum()
}

/// The bones at the end of a leg that stand on the ground.
fn standing(asset: &Asset, limb: &gb_rig::LimbEntry) -> Vec<usize> {
    match limb.tip_contacts {
        TipContacts::TerminalMesh => vec![asset.bone_index[limb.bones.last().unwrap()]],
        _ => tip_bones(limb, &asset.bones, &asset.bone_index),
    }
}

/// The same dominant tip-weight rule selects measured and height-preserved soles.
fn on_sole(index: &[u16], weight: &[f32], v: usize, bones: &[usize]) -> bool {
    (4 * v..4 * v + 4).any(|k| weight[k] > 0.5 && bones.contains(&(index[k] as usize)))
}

/// Dense vertices mostly moved by the bones that a leg stands on.
pub fn soles(asset: &Asset) -> Vec<bool> {
    let bones: Vec<usize> = asset.layout.limbs.iter().map(|(_, l)| l).filter(|l| l.role.to_ascii_lowercase().contains("leg"))
        .flat_map(|l| standing(asset, l)).collect();
    if bones.is_empty() { return vec![]; }
    (0..asset.vertex_count()).map(|v| on_sole(&asset.skin_index, &asset.skin_weight, v, &bones)).collect()
}

pub fn measure(asset: &Asset, lods: &[Lod], clips: &[Clip]) -> Vec<Value> {
    let mut reports = vec![];
    for (key, limb) in &asset.layout.limbs {
        if !limb.role.to_ascii_lowercase().contains("leg") {
            continue;
        }
        let Some(&socket) = asset.bone_index.get(&format!("socket_{key}")) else {
            continue;
        };
        let dominant = standing(asset, limb);
        let markers: Vec<_> = ["heel", "toe"]
            .iter()
            .filter_map(|m| asset.bone_index.get(&format!("contact_{key}_{m}")).copied())
            .collect();
        let length: f64 = limb
            .bones
            .windows(2)
            .map(|w| {
                len(sub(
                    asset.bones[asset.bone_index[&w[0]]].rest,
                    asset.bones[asset.bone_index[&w[1]]].rest,
                ))
            })
            .sum();
        for (level, lod) in lods.iter().enumerate() {
            let vertices: Vec<_> = (0..lod.positions.len() / 3)
                .filter(|&v| on_sole(&lod.skin_index, &lod.skin_weight, v, &dominant))
                .collect();
            if vertices.len() < 3 {
                reports.push(json!({"limb":key,"lod":level,"state":"unavailable","vertices":vertices.len(),
                    "code":"game.missingSupport","severity":"warning","class":"physical","blocking":false,
                    "fix":"Raise the triangle budget or inspect tip weights."}));
                continue;
            }
            for clip in clips {
                if clip.report["grounded"] == false {
                    continue;
                }
                let mut times: Vec<_> = (0..=32).map(|i| i as f64 * clip.duration / 32.).collect();
                times.extend(
                    j::arr(&clip.report, "events")
                        .iter()
                        .filter(|e| e["foot"] == *key)
                        .filter_map(|e| e["time"].as_f64()),
                );
                times.extend(j::ground_moments(&clip.report).into_iter().filter(|t| (0. ..=clip.duration).contains(t)));
                times.sort_by(f64::total_cmp);
                times.dedup();
                times.retain(|&t| j::on_ground(&clip.report, t));
                if times.is_empty() { continue; }
                let mut gap = (0.0, 0.0);
                let mut low = (f64::INFINITY, 0.0);
                for &t in &times {
                    let (basis, positions) = pose_at(asset, Some(clip), t);
                    let on = clip.shape_weights(t, if clip.shapes.is_empty() { 0 } else { asset.shapes.len() });
                    let height = vertices
                        .iter()
                        .map(|&v| posed_height(asset, lod, v, &basis, &positions, &on))
                        .fold(f64::INFINITY, f64::min);
                    let anchor = markers
                        .iter()
                        .map(|&k| positions[k][1])
                        .fold(positions[socket][1], f64::min);
                    if height < low.0 {
                        low = (height, t);
                    }
                    let delta = (anchor - height).abs();
                    if delta > gap.0 {
                        gap = (delta, t);
                    }
                }
                reports.push(json!({"limb":key,"lod":level,"clip":clip.name,"state":"measured","vertices":vertices.len(),
                    "samples":times.len(),"minimumSurfaceYM":low.0,"minimumTime":low.1,"maximumMarkerGapM":gap.0,
                    "gapTime":gap.1,"markerGapOfLength":(length>0.).then(||gap.0/length),
                    "class":"physical","reference":null,"blocking":false}));
            }
        }
    }
    reports
}
