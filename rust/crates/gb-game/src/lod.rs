//! Dense clay → LOD0 → chart and pack → simplify while preserving UV seams.
//! Retained vertices keep their source identity and skin weights; lower levels
//! may fit positions to the dense surface without changing their connectivity.
use gb_rig::rings::Rings;
use anyhow::{bail, Result};
use rayon::prelude::*;
use crate::{simplify::simplify_locked, unwrap::unwrap};
use serde_json::{json, Value};
use std::time::Instant;

#[derive(Clone, Debug)]
pub struct Lod {
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub uvs: Vec<f32>,
    pub indices: Vec<u32>,
    pub skin_index: Vec<u16>,
    pub skin_weight: Vec<f32>,
    pub source: Vec<u32>,
    pub group: Vec<u32>,
    pub tangents: Vec<f32>,
    /// Which of the skin's rings it keeps. Empty without any.
    pub rings: Vec<bool>,
}

pub struct Atlas { pub info: Value, pub unwrap_ms: u64 }

pub struct Dense<'a> { pub positions: &'a [f32], pub normals: &'a [f32], pub indices: &'a [u32], pub skin_index: &'a [u16], pub skin_weight: &'a [f32],
    /// Dense vertices every LOD keeps (a feature's attachment points).
    pub locked: Option<&'a [bool]>,
    /// How far each shape moves each dense vertex, and each mix of them that plays.
    pub shapes: Vec<&'a [[f32; 3]]>,
    /// Number of initial entries in shapes that are authored geometry, not clip mixes.
    pub authored_shapes: usize,
    /// Dense points of the tips that legs stand on, which keep their height. Empty for none.
    pub soles: &'a [bool],
    /// Edges that run round joints, which triangles are only taken away along.
    pub rings: &'a Rings }

fn compact(indices: &[u32]) -> (Vec<u32>, Vec<u32>) {
    let max = indices.iter().copied().max().unwrap_or(0) as usize;
    let mut map = vec![u32::MAX; max + 1];
    let mut remap = vec![];
    let out = indices.iter().map(|&v| {
        if map[v as usize] == u32::MAX { map[v as usize] = remap.len() as u32; remap.push(v); }
        map[v as usize]
    }).collect();
    (out, remap)
}

fn gather<T: Copy>(src: &[T], remap: &[u32], size: usize) -> Vec<T> {
    let mut out = Vec::with_capacity(remap.len() * size);
    for &i in remap { out.extend_from_slice(&src[i as usize * size..i as usize * size + size]); }
    out
}

/// Smooth normals accumulated per weld group so both sides of a UV seam match.
/// Area-weighted normals shared across UV seams (by `group`). A vertex whose
/// faces cancel (or that has none) keeps its `fallback` normal: a zero normal
/// is invalid glTF.
pub fn welded_normals(positions: &[f32], indices: &[u32], group: &[u32], fallback: &[f32]) -> Vec<f32> {
    let groups = group.iter().copied().max().unwrap_or(0) as usize + 1;
    let mut acc = vec![0f64; groups * 3];
    for t in indices.chunks_exact(3) {
        let p = |i: u32| { let i = 3 * i as usize; [positions[i] as f64, positions[i + 1] as f64, positions[i + 2] as f64] };
        let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
        let u = gb_core::sub(b, a);
        let v = gb_core::sub(c, a);
        let n = gb_core::cross(u, v);
        for &vi in t { let g = group[vi as usize] as usize; for k in 0..3 { acc[3 * g + k] += n[k]; } }
    }
    group.iter().enumerate().flat_map(|(v, &g)| {
        let g = g as usize;
        let a = [acc[3 * g], acc[3 * g + 1], acc[3 * g + 2]];
        let n = if gb_core::len(a) > 1e-30 { gb_core::norm(a) } else { gb_core::norm([fallback[3 * v] as f64, fallback[3 * v + 1] as f64, fallback[3 * v + 2] as f64]) };
        [n[0] as f32, n[1] as f32, n[2] as f32]
    }).collect()
}

/// Worst agreement between the reference normal and an incident face for each
/// original vertex (shared across chart duplicates, but not disconnected or
/// explicitly split normal fans). A small dot identifies corners on sharply
/// curved, folded, or poorly reproduced surfaces; don't copy the high-detail
/// shading field indiscriminately onto those coarse triangles.
fn fan_agreement(positions: &[f32], indices: &[u32], group: &[u32], reference: &[f32], groups: usize) -> Vec<f64> {
    use gb_core::{cross, dot, len, norm, sub};
    let mut agreement = vec![1.0_f64; groups];
    let p = |i: usize| [positions[3*i] as f64, positions[3*i+1] as f64, positions[3*i+2] as f64];
    for t in indices.chunks_exact(3) {
        let [a,b,c] = [t[0],t[1],t[2]].map(|i| p(i as usize));
        let face = cross(sub(b,a),sub(c,a));
        if len(face) <= 1e-30 { continue; }
        let face = norm(face);
        for &v in t {
            let i = v as usize;
            let n = norm([reference[3*i] as f64, reference[3*i+1] as f64, reference[3*i+2] as f64]);
            let g = group[i] as usize;
            agreement[g] = agreement[g].min(dot(face,n));
        }
    }
    agreement
}

/// Transfer LOD0 shading only inside locally coherent smoothing fans. The
/// same retained vertex and normal basis is used on each atlas wedge, so the
/// shared normal map remains closer to the basis in which it was baked.
/// Between 25 and 50 degrees of disagreement fade smoothly back to the
/// actual coarse geometric fan. A rounded rim on a thin, wide part can
/// shade a whole coarse triangle incorrectly even at moderate disagreement.
/// This deliberately prefers geometry at folds
/// and thin edges over preserving a high-resolution shading illusion.
fn lower_normals(positions: &[f32], indices: &[u32], group: &[u32], reference: &[f32], source_agreement: &[f64]) -> Vec<f32> {
    let actual = welded_normals(positions, indices, group, reference);
    let target_agreement = fan_agreement(positions, indices, group, reference, source_agreement.len());
    actual.chunks_exact(3).zip(reference.chunks_exact(3)).zip(group).flat_map(|((a,r), &g)| {
        let x = source_agreement[g as usize].min(target_agreement[g as usize]);
        let u = ((x - 50.0_f64.to_radians().cos()) / (25.0_f64.to_radians().cos() - 50.0_f64.to_radians().cos())).clamp(0.0,1.0);
        let w = u*u*(3.0-2.0*u);
        let n = gb_core::norm([0,1,2].map(|k| a[k] as f64*(1.0-w)+r[k] as f64*w));
        n.map(|v| v as f32)
    }).collect()
}

/// The most of a level's corners that rings get. With half of this a bend gained less, and with rings
/// round every joint of four legs the form at rest lost more than any bend gained.
const SHARE: f64 = 0.2;
/// How close rings may be, against an even edge. At 0.8 a knee lost more at rest, for a little more in its bend.
const NEAR: f64 = 1.2;

/// The rings to keep with this many triangles for all of this skin. Rings closer together than
/// about the other edges would take triangles from the form, so every other one goes until they
/// aren't, and the last too where a joint is itself so thin.
fn kept(rings: &Rings, area: f64, triangles: usize) -> Vec<bool> {
    // An even triangle of its share of the area has sides of this length.
    let edge = (4.0 / 3f64.sqrt() * area / triangles as f64).sqrt();
    let mut near = NEAR;
    loop {
        let keep: Vec<bool> = rings.rows.iter().map(|r| {
            let middle = r.of / 2;
            let step = (0..).map(|k| 1usize << k).find(|s| *s as f64 * r.apart >= near * edge || *s > middle).unwrap();
            r.around > 5.0 * near * edge && r.nth.abs_diff(middle) % step == 0
        }).collect();
        let long: f64 = rings.rows.iter().zip(&keep).filter(|x| *x.1).map(|x| x.0.around).sum();
        if long / edge <= SHARE * triangles as f64 / 2.0 { return keep; }
        near *= 1.2;
    }
}

/// For each vertex of a mesh, the set it is on, and what a level has kept of each set.
pub(crate) struct Kept { pub on: Vec<u32>, pub sets: Vec<Vec<u16>> }
impl Kept {
    fn new(rings: &Rings, keep: &[bool], source: Option<&[u32]>) -> Kept {
        Kept { on: source.map_or_else(|| rings.on.clone(), |s| s.iter().map(|v| rings.on[*v as usize]).collect()),
            sets: rings.sets.iter().map(|s| s.iter().filter(|r| keep[**r as usize]).copied().collect()).collect() }
    }
    /// Whether one vertex may be merged into another. It has to stay on every ring that it is on, so where two
    /// cross it stays put.
    pub fn along(&self, from: usize, to: usize) -> bool {
        let (x, y) = (self.on[from], self.on[to]);
        x == y || self.sets[x as usize].iter().all(|r| self.sets[y as usize].contains(r))
    }
}

/// Fitting must preserve all attachment locks and original ring coordinates.
fn fit_pins(dense: &Dense, source: &[u32]) -> Vec<bool> {
    source.iter().map(|&v| {
        let v = v as usize;
        dense.locked.is_some_and(|l| l[v])
            || (!dense.rings.on.is_empty() && !dense.rings.sets[dense.rings.on[v] as usize].is_empty())
    }).collect()
}

pub fn build_lods(dense: &Dense, targets: &[usize], resolution: u32) -> Result<(Vec<Lod>, Atlas)> {
    build_lods_with_padding(dense, targets, resolution, None)
}

/// Validate an explicit per-chart gutter (pixels in the final atlas).
pub fn validate_padding(resolution: usize, padding: u32) -> Result<()> {
    if !(1..=128).contains(&padding) || 2 * padding as usize >= resolution {
        bail!("--texture-padding needs 1–128 whole pixels and room for two margins inside the {} px atlas; choose a smaller padding or omit it for the default", resolution);
    }
    Ok(())
}

pub fn build_lods_with_padding(dense: &Dense, targets: &[usize], resolution: u32, padding: Option<u32>) -> Result<(Vec<Lod>, Atlas)> {
    if dense.authored_shapes > dense.shapes.len() { bail!("authored shape count exceeds dense shape geometry"); }
    if let Some(p) = padding { validate_padding(resolution as usize, p)?; }
    let explicit = padding.is_some();
    let padding = padding.unwrap_or_else(|| (resolution as f64 / 256.0).round().max(2.0) as u32);
    let Some((&base_target, lower_targets)) = targets.split_first() else {
        bail!("at least one LOD target is required");
    };
    if base_target == 0 || lower_targets.contains(&0) {
        bail!("LOD triangle targets must be positive");
    }
    let ringed = !dense.rings.on.is_empty();
    let area: f64 = if !ringed { 0.0 } else { dense.indices.chunks_exact(3).map(|t| {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| { let i = 3 * i as usize; [0, 1, 2].map(|k| dense.positions[i + k] as f64) });
        0.5 * gb_core::len(gb_core::cross(gb_core::sub(b, a), gb_core::sub(c, a)))
    }).sum() };
    let kept = |triangles: usize| if ringed { kept(dense.rings, area, triangles) } else { vec![] };
    let rings = kept(base_target);
    let (lod0, fitter) = rayon::join(|| simplify_locked(dense.indices, dense.positions, dense.normals, base_target,
        None, Some((dense.skin_index, dense.skin_weight)), dense.locked, &dense.shapes, ringed.then(|| Kept::new(dense.rings, &rings, None)).as_ref()),
        || (!lower_targets.is_empty()).then(|| crate::fit::Fit::new(dense.positions, dense.indices)));
    let (base_idx, base_remap) = compact(&lod0);
    let base_pos = gather(dense.positions, &base_remap, 3);
    let base_nrm = gather(dense.normals, &base_remap, 3);

    let regions = base_remap.iter().map(|&v| {
        let first = 4 * v as usize;
        let mut dominant = first;
        for i in first + 1..first + 4 {
            if dense.skin_weight[i] > dense.skin_weight[dominant] {
                dominant = i;
            }
        }
        dense.skin_index[dominant]
    }).collect::<Vec<_>>();
    let unwrap_start = Instant::now();
    let atlas = unwrap(&base_pos, &base_nrm, &base_idx, resolution, padding, Some(&regions))?;
    let unwrap_ms = unwrap_start.elapsed().as_millis() as u64;
    let mut info = json!({"width": atlas.width, "height": atlas.height, "charts": atlas.charts,
        "atlases": 1, "resolution": resolution, "padding": padding});
    if explicit {
        let (grid, margin) = crate::unwrap::packing_margin(resolution, padding);
        info["packingGrid"] = json!(grid);
        info["packingPadding"] = json!(margin);
    }
    let (xref, uvs, uv_idx) = (atlas.xref, atlas.uvs, atlas.indices);

    let source: Vec<u32> = xref.iter().map(|&b| base_remap[b as usize]).collect();
    let positions = gather(dense.positions, &source, 3);
    let normals = welded_normals(&positions, &uv_idx, &xref, &gather(dense.normals, &source, 3));
    let full = Lod {
        skin_index: gather(dense.skin_index, &source, 4), skin_weight: gather(dense.skin_weight, &source, 4),
        positions, normals, uvs, indices: uv_idx, source, group: xref, tangents: vec![], rings,
    };
    let shapes: Vec<Vec<[f32; 3]>> = dense.shapes.iter().map(|s| full.source.iter().map(|&v| s[v as usize]).collect()).collect();
    let shapes: Vec<&[[f32; 3]]> = shapes.iter().map(|s| s.as_slice()).collect();
    let mut lods = vec![full.clone()];
    let source_agreement = if lower_targets.is_empty() { vec![] } else { fan_agreement(&full.positions, &full.indices, &full.group, &full.normals, base_remap.len()) };
    // Atlas and normal-map bake remain on the unfitted first level.
    // Each is made from the largest, so they can be made side by side.
    let lower: Vec<_> = lower_targets.par_iter().map(|&t| {
        let locked: Option<Vec<bool>> = dense.locked.map(|l| full.source.iter().map(|&v| l[v as usize]).collect());
        // It is made from the largest level, so it can only have rings that level still has.
        let rings: Vec<bool> = kept(t).iter().zip(&full.rings).map(|(a, b)| *a && *b).collect();
        let on = ringed.then(|| Kept::new(dense.rings, &rings, Some(&full.source)));
        let idx = simplify_locked(&full.indices, &full.positions, &full.normals, t,
            Some((&full.uvs, &full.group)), Some((&full.skin_index, &full.skin_weight)), locked.as_deref(), &shapes, on.as_ref());
        let (ci, remap) = compact(&idx);
        let mut positions = gather(&full.positions, &remap, 3);
        let group = gather(&full.group, &remap, 1);
        let source = gather(&full.source, &remap, 1);
        // A ring's retained corners stay on the original cut; freezing them
        // avoids inventing a projection along a potentially crossing ring.
        let pinned = fit_pins(dense, &source);
        if let Some(fitter) = &fitter {
            fitter.lower(&mut positions, &ci, &group, &source, &pinned, dense.soles,
                &dense.shapes[..dense.authored_shapes]);
        }
        let normals = lower_normals(&positions, &ci, &group, &gather(&full.normals, &remap, 3), &source_agreement);
        Lod {
            uvs: gather(&full.uvs, &remap, 2), skin_index: gather(&full.skin_index, &remap, 4),
            skin_weight: gather(&full.skin_weight, &remap, 4), source,
            positions, normals, indices: ci, group, tangents: vec![], rings,
        }
    }).collect();
    lods.extend(lower);
    Ok((lods, Atlas { info, unwrap_ms }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_pins_keep_locked_and_ring_sources_in_every_wedge() {
        let rings = Rings { on: vec![0, 0, 1], sets: vec![vec![], vec![0]], rows: vec![] };
        let dense = Dense {
            positions: &[], normals: &[], indices: &[], skin_index: &[], skin_weight: &[],
            locked: Some(&[false, true, false]), shapes: vec![], authored_shapes: 0, soles: &[], rings: &rings,
        };
        assert_eq!(fit_pins(&dense, &[2, 1, 0, 2]), vec![true, true, false, true]);
    }

    #[test]
    fn smooth_source_normal_survives_chart_splits() {
        // Two atlas wedges for one corner of a smooth fan. Different face
        // areas would otherwise bias the lower-tier normal.
        let p = vec![0.,0.,0., 2.,0.,0., 0.,1.,0.,
                     0.,0.,0., 0.,0.1,0., -0.2,0.,0.1];
        let ix = vec![0,1,2, 3,4,5];
        let group = vec![0,1,2,0,3,4];
        let n = [0.1_f32, 0., 0.9949874].repeat(6);
        let out = lower_normals(&p,&ix,&group,&n,&[1.;5]);
        assert_eq!(&out[0..3], &out[9..12]);
        assert!((out[0]-0.1).abs()<1e-6, "{out:?}");
        for v in out.chunks_exact(3) {
            assert!((v.iter().map(|x| x*x).sum::<f32>()-1.).abs()<1e-6);
        }
    }

    #[test]
    fn hard_or_folded_fans_keep_geometric_shading() {
        let p = vec![0.,0.,0., 1.,0.,0., 0.,1.,0.];
        let ix = vec![0,1,2];
        let g = vec![0,1,2];
        let sideways = [1.,0.,0.].repeat(3);
        let z = [0.,0.,1.].repeat(3);
        // A fold in the coarse geometry.
        assert_eq!(lower_normals(&p,&ix,&g,&sideways,&[1.;3]),z);
        // A thin, sharply curved source fan cannot be reliably reproduced.
        let tilted = [0.2,0.,0.9797959].repeat(3);
        assert_eq!(lower_normals(&p,&ix,&g,&tilted,&[0.;3]),z);
        // Coincident but explicitly split fans remain distinct.
        let p = [p.clone(),p].concat();
        let n = [z.clone(),[0.,0.,-1.].repeat(3)].concat();
        let ix = vec![0,1,2,3,5,4];
        let g = vec![0,1,2,3,4,5];
        assert_eq!(lower_normals(&p,&ix,&g,&n,&[1.;6]),n);
    }
}
