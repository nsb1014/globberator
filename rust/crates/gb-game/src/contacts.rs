//! Recheck surfaces after LOD simplification and animation. A socket can
//! remain planted even when the weighted sole has been simplified away.
use crate::Lod;
use gb_core::{json as j, math::*};
use gb_motion::{pose_at, Clip};
use gb_rig::{asset::{contact_diagnostic_bones, contact_diagnostic_vertices}, Asset};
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

pub fn measure(asset: &Asset, lods: &[Lod], clips: &[Clip]) -> Vec<Value> {
    let mut reports = vec![];
    for (key, limb) in &asset.layout.limbs {
        if !limb.role.to_ascii_lowercase().contains("leg") {
            continue;
        }
        let Some(&socket) = asset.bone_index.get(&format!("socket_{key}")) else {
            continue;
        };
        let (dominant, source) = contact_diagnostic_bones(limb, &asset.bones, &asset.bone_index);
        let dense_count = contact_diagnostic_vertices(&asset.skin_index, &asset.skin_weight, &dominant).len();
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
            let vertices = contact_diagnostic_vertices(&lod.skin_index, &lod.skin_weight, &dominant);
            let mut applicable = false;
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
                applicable = true;
                if vertices.len() < 3 { continue; }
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
                reports.push(json!({"limb":key,"lod":level,"clip":clip.name,"state":"measured","vertices":vertices.len(),"denseVertices":dense_count,"source":source,
                    "samples":times.len(),"minimumSurfaceYM":low.0,"minimumTime":low.1,"maximumMarkerGapM":gap.0,
                    "gapTime":gap.1,"markerGapOfLength":(length>0.).then(||gap.0/length),
                    "class":"physical","reference":null,"blocking":false}));
            }
            // One coverage row per foot/LOD, not a warning for every clip.
            // Flight, swimming and static builds have no applicable sample.
            if !applicable {
                reports.push(json!({"limb":key,"lod":level,"state":"notApplicable",
                    "vertices":vertices.len(),"denseVertices":dense_count,"source":source,
                    "reason":"noGroundedSamples","class":"physical","blocking":false}));
            } else if vertices.len() < 3 {
                reports.push(missing_support(key, level, source, dense_count, vertices.len()));
            }
        }
    }
    reports
}

fn missing_support(key: &str, level: usize, source: &str, dense_count: usize, lod_count: usize) -> Value {
    let (reason, fix) = if dense_count < 3 {
        ("insufficientDenseSupport", "Inspect the support weights or tip exposure; use a finer clay voxel if appropriate.")
    } else {
        ("insufficientLodSupport", "Raise the triangle budget or inspect support weights retained after LOD simplification.")
    };
    json!({"limb":key,"lod":level,"state":"unavailable","vertices":lod_count,"denseVertices":dense_count,
        "source":source,"reason":reason,"code":"game.missingSupport","class":"physical","blocking":false,"fix":fix})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_support_names_the_stage_that_lost_coverage() {
        let dense = missing_support("foot", 0, "terminalHostProxy", 2, 1);
        assert_eq!(dense["reason"], "insufficientDenseSupport");
        assert_eq!(dense["denseVertices"], 2);
        assert_eq!(dense["fix"], "Inspect the support weights or tip exposure; use a finer clay voxel if appropriate.");
        assert!(!dense["fix"].as_str().unwrap().contains("triangle budget"));
        let lod = missing_support("foot", 2, "terminalHostProxy", 10, 2);
        assert_eq!(lod["reason"], "insufficientLodSupport");
        assert_eq!(lod["denseVertices"], 10);
        assert_eq!(lod["vertices"], 2);
        assert!(lod["fix"].as_str().unwrap().contains("triangle budget"));
        assert_eq!(lod["blocking"], false);
    }
}
