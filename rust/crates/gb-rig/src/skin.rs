//! Skin clay vertices by the primitives that lie closest: influence falls off
//! exponentially with distance beyond the nearest primitive.
use crate::{CLAY_TONE, MAX_INFLUENCES};
use gb_clay::{prim::Role, Join, Owner, Prim};
use anyhow::{anyhow, Result};
use rayon::prelude::*;
use std::collections::HashMap;

pub struct Skin { pub index: Vec<u16>, pub weight: Vec<f32>, pub tones: Vec<f64>,
    /// Per vertex, the primitive whose surface is nearest (its source region).
    pub nearest: Vec<u32>,
    /// Influence from unconnected regions: (vertex, owning region, source
    /// region, share of the vertex's total weight). Pruned when
    /// `Transfer::prune`, otherwise only reported.
    pub lost: Vec<(u32, u32, u32, f32)> }

/// Which export regions may share weights (see `connect::region_graph`).
pub struct Transfer<'a> {
    /// Region of each primitive, parallel to `prims`.
    pub regions: &'a [u32],
    pub allowed: &'a [Vec<bool>],
    /// Drop unconnected influence (`skin.transfer: "connected"`).
    pub prune: bool,
}

impl Transfer<'_> {
    pub fn ok(&self, a: u32, b: u32) -> bool {
        self.allowed.get(a as usize).and_then(|r| r.get(b as usize)).copied().unwrap_or(true)
    }
}

/// Keep the 4 largest weights (stable by first appearance on ties), normalised.
pub fn write_influences(acc: &[(String, f64)], bone_index: &HashMap<String, usize>, idx: &mut [u16], wt: &mut [f32]) -> Result<()> {
    let mut top: Vec<&(String, f64)> = acc.iter().filter(|(_, w)| *w > 0.0).collect();
    top.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
    top.truncate(MAX_INFLUENCES);
    let total: f64 = top.iter().map(|(_, w)| w).sum();
    let total = if total == 0.0 { 1.0 } else { total };
    for (k, (name, w)) in top.iter().enumerate() {
        let i = *bone_index.get(name).ok_or_else(|| anyhow!("weight on unknown bone {name}"))?;
        idx[k] = i as u16;
        wt[k] = (w / total) as f32;
    }
    Ok(())
}

fn accumulate(acc: &mut Vec<(String, f64)>, name: &str, w: f64) {
    if let Some(e) = acc.iter_mut().find(|(n, _)| n == name) { e.1 += w } else { acc.push((name.to_string(), w)) }
}

/// Move clay that has been cut away out of reach. Inside a cut, the shapes it
/// cut lie as far off as its wall, whatever was solid there before, so that
/// something built later in the hole keeps its own skin. On the wall itself
/// nothing moves.
fn clear_cuts(prims: &[Prim], d: &mut [f64]) {
    for (j, cut) in prims.iter().enumerate().filter(|(_, q)| q.subtract) {
        let c = d[j];
        if c == f64::INFINITY { continue; }
        let earlier = |i: usize| i < j && prims[i].group == cut.group;
        let solid = (0..j).filter(|&i| earlier(i) && !prims[i].subtract).map(|i| d[i]).fold(f64::INFINITY, f64::min);
        let off = (-c - solid).max(0.0);
        for (i, x) in d.iter_mut().enumerate().take(j) { if earlier(i) { *x += off; } }
        if c < 0.0 { d[j] = (c + off).max(-c); }
    }
}

/// Weights cross between clay groups (the body and each appendage, see
/// `gb_clay::Join`) at the normal falloff only near the appendage's root.
/// Past it, a primitive of another group than the nearest one falls off over
/// `seam` instead (about a voxel): where two surfaces meet in a crease the
/// weights still blend across the crease, but a leg lying a few voxels from
/// the chest no longer pulls the chest with it, nor one leg the other.
pub fn skin_clay(positions: &[f32], prims: &[Prim], joins: &[Join], bone_index: &HashMap<String, usize>, falloff: f64, seam: f64, tone_falloff: f64, transfer: Option<&Transfer>) -> Result<Skin> {
    let n = positions.len() / 3;
    let reach = 8.0 * falloff;
    let per: Vec<Result<([u16; 4], [f32; 4], f64, u32, Vec<(u32, u32, f32)>)>> = (0..n).into_par_iter().map(|v| {
        let p = [positions[3 * v] as f64, positions[3 * v + 1] as f64, positions[3 * v + 2] as f64];
        let mut d = vec![f64::INFINITY; prims.len()];
        let mut dmin = f64::INFINITY;
        let mut group = 0;
        let (mut nearest, mut dnear) = (0u32, f64::INFINITY);
        for (i, q) in prims.iter().enumerate() {
            if q.role == Role::Form || !q.bounds.contains(p, reach) { continue; }
            d[i] = q.sdf(p);
            if !q.subtract && d[i].abs() < dnear { dnear = d[i].abs(); nearest = i as u32; }
        }
        clear_cuts(prims, &mut d);
        for (i, q) in prims.iter().enumerate() {
            if d[i] < dmin { dmin = d[i]; if !q.subtract { group = q.group; } }
        }
        let share = |g: u32| -> f64 {
            if g == 0 { return 1.0; }
            joins.iter().find(|j| j.group == g).map_or(1.0, |j| j.share(p, j.k.max(4.0 * falloff)))
        };
        let mut acc: Vec<(String, f64)> = Vec::with_capacity(8);
        let mut kept: Vec<(String, f64)> = Vec::with_capacity(8);
        let own = transfer.and_then(|t| t.regions.get(nearest as usize).copied());
        let (mut dropped, mut total): (Vec<(u32, f64)>, f64) = (vec![], 0.0);
        let (mut ts, mut tw) = (0.0, 0.0);
        for (i, q) in prims.iter().enumerate() {
            if d[i] == f64::INFINITY { continue; }
            let excess = d[i] - dmin;
            let t = (-excess / tone_falloff).exp();
            ts += t * q.tone.unwrap_or(CLAY_TONE);
            tw += t;
            let w = if q.group == group { (-excess / falloff).exp() } else {
                // Blend the falloff from the normal one (at the root) to the seam's.
                let s = share(group) * share(q.group);
                let inv = s / falloff + (1.0 - s) / seam.min(falloff).max(1e-9);
                (-excess * inv).exp()
            };
            if w < 1e-4 || matches!(q.owner, Owner::None) { continue; }
            total += w;
            let from = transfer.and_then(|t| t.regions.get(i).copied());
            let connected = match (transfer, own, from) {
                (Some(t), Some(a), Some(b)) => t.ok(a, b),
                _ => true,
            };
            if !connected {
                let b = from.unwrap();
                if let Some(e) = dropped.iter_mut().find(|e| e.0 == b) { e.1 += w } else { dropped.push((b, w)) }
            }
            let into: &mut Vec<(String, f64)> = &mut acc;
            match &q.owner {
                Owner::Bone(b) => { accumulate(into, b, w); if connected { accumulate(&mut kept, b, w) } }
                Owner::Weights(f) => for (name, pw) in f(p) { accumulate(into, &name, w * pw); if connected { accumulate(&mut kept, &name, w * pw) } },
                Owner::None => {}
            }
        }
        // A sculpt may place skin beyond every primitive's bounded search.
        // In that case carry it with the nearest owned solid rather than
        // emitting four zero weights. The ordinary bounded path is unchanged.
        if !acc.iter().any(|e| e.1 > 0.0) {
            let mut candidates: Vec<_> = prims.iter().enumerate()
                .filter(|(_, q)| q.role != Role::Form && !q.subtract && !matches!(q.owner, Owner::None))
                .map(|(i, q)| (i, q.sdf(p).abs()))
                .filter(|(_, d)| d.is_finite()).collect();
            candidates.sort_by(|a, b| a.1.total_cmp(&b.1));
            for (i, _) in candidates {
                let q = &prims[i];
                match &q.owner {
                    Owner::Bone(b) => accumulate(&mut acc, b, 1.0),
                    Owner::Weights(f) => for (name, w) in f(p) { accumulate(&mut acc, &name, w); },
                    Owner::None => {}
                }
                if acc.iter().any(|e| e.1 > 0.0) {
                    nearest = i as u32;
                    if tw == 0.0 { ts = q.tone.unwrap_or(CLAY_TONE); tw = 1.0; }
                    break;
                }
                acc.clear();
            }
        }
        // Prune only when something connected remains to carry the vertex.
        let prune = transfer.is_some_and(|t| t.prune) && !dropped.is_empty() && kept.iter().any(|e| e.1 > 0.0);
        let mut idx = [0u16; 4];
        let mut wt = [0f32; 4];
        write_influences(if prune { &kept } else { &acc }, bone_index, &mut idx, &mut wt)?;
        let lost = dropped.into_iter().map(|(b, w)| (own.unwrap_or(0), b, (w / total.max(1e-12)) as f32)).collect();
        Ok((idx, wt, if tw > 0.0 { ts / tw } else { CLAY_TONE }, nearest, lost))
    }).collect();
    let mut skin = Skin { index: Vec::with_capacity(n * 4), weight: Vec::with_capacity(n * 4), tones: Vec::with_capacity(n), nearest: Vec::with_capacity(n), lost: vec![] };
    for (v, r) in per.into_iter().enumerate() {
        let (i, w, t, k, lost) = r?;
        skin.lost.extend(lost.into_iter().map(|(a, b, s)| (v as u32, a, b, s)));
        skin.index.extend_from_slice(&i);
        skin.weight.extend_from_slice(&w);
        skin.tones.push(t);
        skin.nearest.push(k);
    }
    Ok(skin)
}

/// One-ring adjacency in stable triangle order, without welding close vertices.
pub(crate) fn neighbours(n: usize, indices: &[u32]) -> Vec<Vec<usize>> {
    let mut nbr: Vec<Vec<usize>> = vec![vec![]; n];
    for t in indices.chunks_exact(3) {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (a, b) = (a as usize, b as usize);
            if !nbr[a].contains(&b) { nbr[a].push(b); }
            if !nbr[b].contains(&a) { nbr[b].push(a); }
        }
    }
    nbr
}

#[cfg(test)]
mod fallback_tests {
    use super::*;

    #[test]
    fn distant_sculpted_points_take_weights_from_nearest_owned_surface() {
        let axes = [[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]];
        let prims = [
            Prim::ellipsoid([0.,0.,0.], axes, [0.1;3]).bone("left"),
            Prim::ellipsoid([3.,0.,0.], axes, [0.1;3]).bone("right"),
            Prim::ellipsoid([4.1,0.,0.], axes, [0.1;3]), // unowned shape
        ];
        let index = HashMap::from([("left".into(), 1), ("right".into(), 2)]);
        let skin = skin_clay(&[-1.,0.,0.,4.,0.,0.], &prims, &[], &index, 0.01,0.01,0.01,None).unwrap();
        assert_eq!(skin.nearest, vec![0,1]);
        assert_eq!(skin.index, vec![1,0,0,0,2,0,0,0]);
        assert_eq!(skin.weight, vec![1.,0.,0.,0.,1.,0.,0.,0.]);
    }
}
