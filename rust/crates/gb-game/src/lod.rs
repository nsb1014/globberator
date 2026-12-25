//! Dense clay → LOD0 → chart and pack → simplify while preserving UV seams.
//! Retained vertices keep their original positions and skin weights.
use gb_rig::rings::Rings;
use anyhow::{bail, Result};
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

pub fn build_lods(dense: &Dense, targets: &[usize], resolution: u32) -> Result<(Vec<Lod>, Atlas)> {
    let padding = (resolution as f64 / 256.0).round().max(2.0) as u32;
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
    let lod0 = simplify_locked(dense.indices, dense.positions, dense.normals, base_target,
        None, Some((dense.skin_index, dense.skin_weight)), dense.locked, &dense.shapes, ringed.then(|| Kept::new(dense.rings, &rings, None)).as_ref());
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
    let info = json!({"width": atlas.width, "height": atlas.height, "charts": atlas.charts,
        "atlases": 1, "resolution": resolution, "padding": padding});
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
    for &t in lower_targets {
        let locked: Option<Vec<bool>> = dense.locked.map(|l| full.source.iter().map(|&v| l[v as usize]).collect());
        // It is made from the largest level, so it can only have rings that level still has.
        let rings: Vec<bool> = kept(t).iter().zip(&full.rings).map(|(a, b)| *a && *b).collect();
        let on = ringed.then(|| Kept::new(dense.rings, &rings, Some(&full.source)));
        let idx = simplify_locked(&full.indices, &full.positions, &full.normals, t,
            Some((&full.uvs, &full.group)), Some((&full.skin_index, &full.skin_weight)), locked.as_deref(), &shapes, on.as_ref());
        let (ci, remap) = compact(&idx);
        let positions = gather(&full.positions, &remap, 3);
        let group = gather(&full.group, &remap, 1);
        let normals = welded_normals(&positions, &ci, &group, &gather(&full.normals, &remap, 3));
        lods.push(Lod {
            uvs: gather(&full.uvs, &remap, 2), skin_index: gather(&full.skin_index, &remap, 4),
            skin_weight: gather(&full.skin_weight, &remap, 4), source: gather(&full.source, &remap, 1),
            positions, normals, indices: ci, group, tangents: vec![], rings,
        });
    }
    Ok((lods, Atlas { info, unwrap_ms }))
}
