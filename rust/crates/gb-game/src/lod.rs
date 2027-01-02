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

pub fn build_lods(dense: &Dense, targets: &[usize], resolution: u32) -> Result<(Vec<Lod>, Atlas)> {
    build_lods_with_padding(dense, targets, resolution, None)
}

/// Resource limit per side of an allocated texture atlas.
pub const MAX_TEXTURE_SIZE: usize = 8192;

pub fn validate_texture_size(resolution: usize) -> Result<()> {
    if !(1..=MAX_TEXTURE_SIZE).contains(&resolution) {
        return Err(gb_core::diagnostic::Diagnostic::error("build.textureRange","build","--texture","Texture size outside supported range",
            Some(serde_json::json!(resolution)),serde_json::json!({"type":"integer","minimum":1,"maximum":MAX_TEXTURE_SIZE,"unit":"px"})).into());
    }
    Ok(())
}

/// Validate an explicit per-chart gutter (pixels in the final atlas).
pub fn validate_padding(resolution: usize, padding: u32) -> Result<()> {
    if !(1..=128).contains(&padding) || 2 * padding as usize >= resolution {
        return Err(gb_core::diagnostic::Diagnostic::error("build.texturePaddingFit","build","--texture-padding","Texture padding outside atlas bounds",
            Some(serde_json::json!({"padding":padding,"resolution":resolution})),serde_json::json!({"padding":{"type":"integer","minimum":1,"maximum":128,"doubleExclusiveMaximum":resolution},"unit":"px"})).into());
    }
    Ok(())
}

pub fn build_lods_with_padding(dense: &Dense, targets: &[usize], resolution: u32, padding: Option<u32>) -> Result<(Vec<Lod>, Atlas)> {
    build_cover_lods(dense, targets, resolution, padding, &[])
}

const BODY_SHARE: usize = 75;

// Sort by region then spatial order; take recursive midpoints first so all
// prefixes sample the distribution, not the earliest generated region.
fn piece_order(cover: &[gb_rig::CoverPiece]) -> Vec<usize> {
    let mut lo = [f64::INFINITY;3];
    let mut hi = [f64::NEG_INFINITY;3];
    for p in cover { for k in 0..3 { lo[k] = lo[k].min(p.root[k]); hi[k] = hi[k].max(p.root[k]); } }
    let morton = |p: &gb_rig::CoverPiece| {
        let q = [0,1,2].map(|k| (((p.root[k]-lo[k])/(hi[k]-lo[k]).max(1e-30))*1023.0).clamp(0.0,1023.0) as u32);
        (0..10).fold(0u32, |a, bit| (0..3).fold(a, |a,k| a | (((q[k]>>bit)&1)<<(3*bit+k))))
    };
    let mut sorted: Vec<usize> = (0..cover.len()).collect();
    sorted.sort_by_key(|&i| (cover[i].region, morton(&cover[i]), i));
    let mut out = Vec::with_capacity(sorted.len());
    let mut todo = std::collections::VecDeque::from([(0,sorted.len())]);
    while let Some((a,b)) = todo.pop_front() {
        if a==b { continue; }
        let m = a+(b-a)/2; out.push(sorted[m]);
        todo.push_back((a,m)); todo.push_back((m+1,b));
    }
    out
}
fn select_pieces(cover: &[gb_rig::CoverPiece], order: &[usize], allowance: usize) -> (Vec<usize>,usize) {
    let mut used=0;
    let mut out=vec![];
    for &i in order {
        let n=cover[i].indices.len()/3;
        if n>allowance-used {continue;}
        used+=n; out.push(i);
    }
    (out,used)
}
// Omit a piece only when its entire bounding sphere is disjoint from actual
// host triangles. No requirement that the original anchor vertices survive.
fn attached(cover: &[gb_rig::CoverPiece], selected: &mut Vec<usize>, dense: &Dense, host_pos: &[f32], host_idx: &[u32]) {
    if selected.is_empty() {return;}
    let tree=crate::bvh::Bvh::new(host_pos,host_idx);
    let pos=|v:usize| [0,1,2].map(|k| dense.positions[3*v+k] as f64);
    selected.retain(|&i| {
        let piece=&cover[i];
        let root=[0,1,2].map(|k| (0..3).map(|j| pos(piece.host[j])[k]*piece.barycentric[j]).sum::<f64>());
        let reach=piece.vertices.clone().map(|v|gb_core::len(gb_core::sub(pos(v),root))).fold(0.0,f64::max);
        // Account for the f32 representation at this scale.
        let radius=reach+1e-6*(gb_core::len(root)+reach).max(1e-9);
        tree.closest(root,radius,|_,_|true).is_some()
    });
}
pub fn cover_stats(cover: &[gb_rig::CoverPiece], indices: &[u32], source: Option<&[u32]>) -> Value {
    let host = cover.first().map_or(usize::MAX, |p| p.vertices.start);
    let mut counts=vec![0;cover.len()];
    let mut body=0;
    for t in indices.chunks_exact(3) {
        let v=source.map_or(t[0],|s|s[t[0] as usize]) as usize;
        if v<host {body+=1;} else {
            let i=cover.partition_point(|p| p.vertices.end<=v);
            if i<counts.len() {counts[i]+=1;}
        }
    }
    json!({"bodyTriangles":body,"pieceTriangles":counts.iter().sum::<usize>(),
        "retainedPieces":counts.iter().filter(|&&n|n>0).count(),"omittedPieces":counts.iter().filter(|&&n|n==0).count()})
}

pub fn build_cover_lods(dense: &Dense, targets: &[usize], resolution: u32, padding: Option<u32>, cover: &[gb_rig::CoverPiece]) -> Result<(Vec<Lod>, Atlas)> {
    build_cover_lods_with_budget(dense, targets, resolution, padding, cover, true)
}

/// With an explicit target, body and complete pieces compete for a single
/// triangle budget. Otherwise targets describe the body alone and a spatial
/// prefix of the authored cover is added on top.
pub fn build_cover_lods_with_budget(dense: &Dense, targets: &[usize], resolution: u32, padding: Option<u32>,
    cover: &[gb_rig::CoverPiece], hard_limit: bool) -> Result<(Vec<Lod>, Atlas)> {
    validate_texture_size(resolution as usize)?;
    if let Some(p) = padding { validate_padding(resolution as usize, p)?; }
    let explicit = padding.is_some();
    let padding = padding.unwrap_or_else(|| (resolution as f64 / 256.0).round().max(2.0) as u32);
    let Some((&base_target, lower_targets)) = targets.split_first() else {
        bail!("at least one LOD target is required");
    };
    if base_target == 0 || lower_targets.contains(&0) {
        bail!("LOD triangle targets must be positive");
    }
    let covered = !cover.is_empty();
    // Assembly already bounds all generated triangles; preserve that bound
    // even when the default cover allowance sits on top of the body target.
    if covered && dense.indices.len()/3 > gb_core::row::MAX_AUTHORED_MESH_TRIANGLES {
        bail!("covered mesh exceeds the {} triangle resource limit",gb_core::row::MAX_AUTHORED_MESH_TRIANGLES);
    }
    if covered && cover.len() > gb_core::row::MAX_EXPANDED_INSTANCES {
        bail!("cover exceeds the {} instance resource limit",gb_core::row::MAX_EXPANDED_INSTANCES);
    }
    let host_end = cover.first().map_or(dense.indices.len(), |p| p.indices.start);
    let host_vertices = cover.first().map_or(usize::MAX, |p| p.vertices.start);
    let host_indices = &dense.indices[..host_end];
    let mut order = piece_order(cover);
    let body_budget = |total: usize, host: usize, available: &[usize]| {
        if !covered || !hard_limit { return total; }
        let initial = host.min(total.saturating_mul(BODY_SHARE)/100).max(1).min(total);
        let (_, pieces) = select_pieces(cover, available, total-initial);
        total-pieces
    };
    let fraction_count = |target:usize| {
        // Round to nearest whole piece; widen first so the multiplication
        // cannot overflow, even for direct callers' usize targets.
        let n=(cover.len() as u128)*(target.min(base_target) as u128);
        ((n+(base_target as u128)/2)/(base_target as u128)) as usize
    };
    let ringed = !dense.rings.on.is_empty();
    let area: f64 = if !ringed { 0.0 } else { host_indices.chunks_exact(3).map(|t| {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| { let i = 3 * i as usize; [0, 1, 2].map(|k| dense.positions[i + k] as f64) });
        0.5 * gb_core::len(gb_core::cross(gb_core::sub(b, a), gb_core::sub(c, a)))
    }).sum() };
    let kept = |triangles: usize| if ringed { kept(dense.rings, area, triangles) } else { vec![] };
    let base_body = body_budget(base_target, host_end/3, &order);
    let mut rings = kept(base_body);
    let mut lod0 = simplify_locked(host_indices, dense.positions, dense.normals, base_body,
        None, Some((dense.skin_index, dense.skin_weight)), dense.locked, &dense.shapes, ringed.then(|| Kept::new(dense.rings, &rings, None)).as_ref());
    if covered && hard_limit {
        if lod0.len()/3>base_target { bail!("body cannot fit the requested LOD triangle budget {base_target}"); }
        let (mut selected, _) = select_pieces(cover, &order, base_target-lod0.len()/3);
        let before=selected.len();
        attached(cover,&mut selected,dense,dense.positions,&lod0);
        if before>selected.len() {
            let expanded=base_target-selected.iter().map(|&i|cover[i].indices.len()/3).sum::<usize>();
            if expanded>base_body {
                let more_rings=kept(expanded);
                let retry=simplify_locked(host_indices,dense.positions,dense.normals,expanded,
                    None,Some((dense.skin_index,dense.skin_weight)),dense.locked,&dense.shapes,
                    ringed.then(||Kept::new(dense.rings,&more_rings,None)).as_ref());
                if retry.len()/3<=expanded {lod0=retry;rings=more_rings;}
                attached(cover,&mut selected,dense,dense.positions,&lod0);
            }
        }
        order=selected;
    }
    // Default LOD0 always includes the complete authored coat. Explicit
    // budgets retain only the selected whole pieces.
    if covered {
        for &i in &order { lod0.extend_from_slice(&dense.indices[cover[i].indices.clone()]); }
    }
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
    let is_host = |v: u32| (full.source[v as usize] as usize)<host_vertices;
    let host_full: std::borrow::Cow<'_,[u32]> = if covered { std::borrow::Cow::Owned(full.indices.chunks_exact(3).filter(|t|is_host(t[0])).flatten().copied().collect()) } else { std::borrow::Cow::Borrowed(&full.indices) };
    let mut piece_full=vec![vec![];cover.len()];
    for tri in full.indices.chunks_exact(3).filter(|t|!is_host(t[0])) {
        let v=full.source[tri[0] as usize] as usize;
        let i=cover.partition_point(|p|p.vertices.end<=v);
        piece_full[i].extend_from_slice(tri);
    }
    for &t in lower_targets {
        let body=body_budget(t, host_full.len()/3, &order);
        let locked: Option<Vec<bool>> = dense.locked.map(|l| full.source.iter().map(|&v| l[v as usize]).collect());
        // It is made from the largest level, so it can only have rings that level still has.
        let mut rings: Vec<bool> = kept(body).iter().zip(&full.rings).map(|(a, b)| *a && *b).collect();
        let on = ringed.then(|| Kept::new(dense.rings, &rings, Some(&full.source)));
        let mut idx = simplify_locked(&host_full, &full.positions, &full.normals, body,
            Some((&full.uvs, &full.group)), Some((&full.skin_index, &full.skin_weight)), locked.as_deref(), &shapes, on.as_ref());
        if covered && hard_limit {
            if idx.len()/3>t {bail!("body cannot fit the requested LOD triangle budget {t}");}
            let (mut selected, _) = select_pieces(cover,&order,t-idx.len()/3);
            let before=selected.len();
            attached(cover,&mut selected,dense,&full.positions,&idx);
            if before>selected.len() {
                let expanded=t-selected.iter().map(|&i|cover[i].indices.len()/3).sum::<usize>();
                if expanded>body {
                    let more_rings: Vec<bool> = kept(expanded).iter().zip(&full.rings).map(|(a,b)|*a&&*b).collect();
                    let on=ringed.then(||Kept::new(dense.rings,&more_rings,Some(&full.source)));
                    let retry=simplify_locked(&host_full,&full.positions,&full.normals,expanded,
                        Some((&full.uvs,&full.group)),Some((&full.skin_index,&full.skin_weight)),locked.as_deref(),&shapes,on.as_ref());
                    if retry.len()/3<=expanded {idx=retry;rings=more_rings;}
                    attached(cover,&mut selected,dense,&full.positions,&idx);
                }
            }
            order=selected;
        } else if covered {
            // Lower default levels retain the body share of the original
            // piece count, never reintroducing a piece omitted earlier.
            let count=fraction_count(t);
            order.truncate(count);
            // Only certainly disconnected pieces get omitted, with omission
            // counted in the cover report; original anchor survival is irrelevant.
            attached(cover,&mut order,dense,&full.positions,&idx);
        }
        if covered {
            for &i in &order {idx.extend_from_slice(&piece_full[i]);}
        }
        let (ci, remap) = compact(&idx);
        let positions = gather(&full.positions, &remap, 3);
        let group = gather(&full.group, &remap, 1);
        let normals = lower_normals(&positions, &ci, &group, &gather(&full.normals, &remap, 3), &source_agreement);
        lods.push(Lod {
            uvs: gather(&full.uvs, &remap, 2), skin_index: gather(&full.skin_index, &remap, 4),
            skin_weight: gather(&full.skin_weight, &remap, 4), source: gather(&full.source, &remap, 1),
            positions, normals, indices: ci, group, tangents: vec![], rings,
        });
    }
    Ok((lods, Atlas { info, unwrap_ms }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_cover_budget_and_spatial_prefix() {
        let pieces: Vec<_>=(0..8).map(|i| gb_rig::CoverPiece {
            vertices: 3*i+3..3*i+6, indices:3*i+3..3*i+6, host:[0,1,2],
            barycentric:[1.,0.,0.], root:[i as f64,0.,0.], region:0
        }).collect();
        let order=piece_order(&pieces);
        let (a,n)=select_pieces(&pieces,&order,4);
        let (b,m)=select_pieces(&pieces,&a,2);
        assert_eq!((n,m),(4,2));
        assert!(b.iter().all(|i|a.contains(i)));
        assert!(b.iter().any(|&i|i<4) && b.iter().any(|&i|i>=4));
        let indices:Vec<u32>=(0..27).collect();
        assert_eq!(cover_stats(&pieces,&indices,None),
            json!({"bodyTriangles":1,"pieceTriangles":8,"retainedPieces":8,"omittedPieces":0}));
    }

    #[test]
    fn cover_levels_keep_complete_triangles_and_original_weights() {
        let p=vec![0.,0.,0., 1.,0.,0., 0.,1.,0., 0.,0.,1.,
                   0.15,0.15,0., 0.20,0.15,0., 0.15,0.15,-0.05,
                   0.50,0.20,0., 0.55,0.20,0., 0.50,0.20,-0.05];
        let ix=vec![0,2,1, 0,1,3, 0,3,2, 1,2,3, 4,6,5, 7,9,8];
        let cover=vec![
            gb_rig::CoverPiece {vertices:4..7,indices:12..15,host:[0,1,2],barycentric:[0.7,0.15,0.15],root:[0.15,0.15,0.],region:0},
            gb_rig::CoverPiece {vertices:7..10,indices:15..18,host:[0,1,2],barycentric:[0.3,0.5,0.2],root:[0.5,0.2,0.],region:0}
        ];
        let n=welded_normals(&p,&ix,&(0..10).collect::<Vec<u32>>(),&[0.,0.,1.].repeat(10));
        let w=[0.6,0.4,0.,0.].repeat(10);
        let j=[0,1,0,0].repeat(10);
        let rings=Rings::default();
        let dense=Dense{positions:&p,normals:&n,indices:&ix,skin_index:&j,skin_weight:&w,locked:None,shapes:vec![],rings:&rings};
        let (levels,_)=build_cover_lods(&dense,&[6,5,4],128,None,&cover).unwrap();
        let mut prior=vec![true;2];
        for (l,budget) in levels.iter().zip([6,5,4]) {
            assert!(l.indices.len()/3<=budget);
            let stats=cover_stats(&cover,&l.indices,Some(&l.source));
            let mut now=vec![0;2];
            for t in l.indices.chunks_exact(3) {
                let src=[t[0],t[1],t[2]].map(|v| l.source[v as usize] as usize);
                for (i,c) in cover.iter().enumerate() {
                    if src.iter().any(|v|c.vertices.contains(v)) {
                        assert!(src.iter().all(|v|c.vertices.contains(v)));
                        assert!(prior[i]); now[i]+=1;
                    }
                }
            }
            assert_eq!(stats["retainedPieces"].as_u64().unwrap() as usize,now.iter().filter(|&&v|v!=0).count());
            assert!(now.iter().all(|&v|v<=1));
            prior=now.iter().map(|&v|v!=0).collect();
            for (i,&s) in l.source.iter().enumerate() {
                assert_eq!(l.skin_weight[4*i..4*i+4], w[4*s as usize..4*s as usize+4]);
                assert_eq!(l.skin_index[4*i..4*i+4], j[4*s as usize..4*s as usize+4]);
            }
        }
    }

    #[test]
    fn host_gap_not_anchor_vertex_survival() {
        let cover=vec![gb_rig::CoverPiece {vertices:6..9,indices:6..9,host:[0,1,2],
            barycentric:[1.,0.,0.],root:[0.,0.,0.],region:0}];
        let p=vec![0.,0.,0., 1.,0.,0., 0.,1.,0.,
                   -1.,-1.,0., 1.,-1.,0., 0.,1.,0.,
                    0.,0.,0., 0.,0.,0.1, 0.1,0.,0.];
        let rings=Rings::default();
        let dense=Dense {positions:&p,normals:&[],indices:&[],skin_index:&[],skin_weight:&[],
            locked:None,shapes:vec![],rings:&rings};
        let mut selected=vec![0];
        attached(&cover,&mut selected,&dense,&p,&[3,4,5]);
        assert_eq!(selected,vec![0]);
        let moved:Vec<f32>=p.chunks_exact(3).flat_map(|x|[x[0],x[1],x[2]+1.]).collect();
        attached(&cover,&mut selected,&dense,&moved,&[3,4,5]);
        assert!(selected.is_empty());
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
