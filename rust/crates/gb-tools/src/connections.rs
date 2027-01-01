//! Each limb's and part's connection rechecked on the exported meshes: every
//! LOD, at rest and (for an authored overlap or clear) at sampled clip poses.
//! Regions come from the `_REGION` tag each exported vertex carries, so the
//! check names the seam that fails rather than counting mesh components.
use gb_core::math::*;
use gb_core::recipe::Recipe;
use gb_motion::Clip;
use gb_rig::{layer::Sheet, Asset};
use serde_json::{json, Value};
use std::collections::HashMap;

fn r(v: f64) -> f64 { round_dp(v, 6) }

/// A welded seam edge may stretch to this many times its rest length, or
/// shrink to its inverse, beyond what the target surface beside it does in
/// the same sampled pose, before the weld counts as torn. The swimmer slice's
/// welds peak at 2.6 (a barbel on the swimming bend); one reweighted to the
/// wrong spine bone reaches 5.3.
pub const SEAM_STRETCH: f64 = 4.0;

/// One exported mesh: a LOD, or the dense mesh in a dense build.
pub struct View<'a> {
    pub name: String,
    pub positions: &'a [f32],
    pub indices: &'a [u32],
    pub skin_index: &'a [u16],
    pub skin_weight: &'a [f32],
    pub region: Vec<u16>,
    /// The vertex of the full skin each vertex is, unless they are the same.
    pub source: Option<&'a [u32]>,
}

type Conn = gb_rig::connect::Planned;

fn plan(asset: &Asset, recipe: &Recipe) -> Vec<Conn> { gb_rig::connect::plan(&asset.layout, recipe) }

/// Dense vertices on each authored weld's seam (every vertex of a triangle
/// shared by the instance and its target), for the LODs to keep, so the
/// declared seam and the instance's region survive simplification.
pub fn seam_vertices(asset: &Asset, recipe: &Recipe) -> Vec<usize> {
    if asset.region.len() != asset.vertex_count() { return vec![]; }
    let welds: Vec<(u32, Vec<u32>)> = plan(asset, recipe).into_iter().filter(|c| c.spec.declared && c.spec.mode == "weld")
        .map(|c| (c.region, c.targets.iter().map(|t| t.1).collect())).collect();
    let mut out = vec![];
    for t in asset.indices.chunks(3) {
        let r = [t[0], t[1], t[2]].map(|k| asset.region[k as usize]);
        if welds.iter().any(|(own, targets)| r.contains(own) && r.iter().any(|x| targets.contains(x))) {
            out.extend(t.iter().map(|&k| k as usize));
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Every bone's transform, and how far on each shape is.
type Pose = (Vec<[f64; 9]>, Vec<V3>, Vec<f64>);

fn pose_at(asset: &Asset, clip: Option<&Clip>, t: f64) -> Pose {
    let (m, p) = gb_motion::pose_at(asset, clip, t);
    (m, p, clip.filter(|c| !c.shapes.is_empty()).map(|c| c.shape_weights(t, asset.shapes.len())).unwrap_or_default())
}

/// Posed positions of the listed vertices of a view.
fn posed(asset: &Asset, v: &View, (wm, wp, on): &Pose, which: &[usize]) -> Vec<V3> {
    which.iter().map(|&k| {
        let mut x = [v.positions[3 * k] as f64, v.positions[3 * k + 1] as f64, v.positions[3 * k + 2] as f64];
        for (s, w) in asset.shapes.iter().zip(on) { x = add(x, scale(s.moves[v.source.map_or(k, |s| s[k] as usize)].map(|x| x as f64), *w)); }
        let mut out = [0.0; 3];
        let mut total = 0.0;
        for s in 0..4 {
            let w = v.skin_weight[4 * k + s] as f64;
            if w == 0.0 { continue; }
            let b = v.skin_index[4 * k + s] as usize;
            let m = &wm[b];
            let d = sub(x, asset.bones[b].rest);
            let p = add(wp[b], [m[0] * d[0] + m[3] * d[1] + m[6] * d[2], m[1] * d[0] + m[4] * d[1] + m[7] * d[2], m[2] * d[0] + m[5] * d[1] + m[8] * d[2]]);
            out = add(out, scale(p, w));
            total += w;
        }
        if total == 0.0 { x } else { out }
    }).collect()
}

pub(crate) fn point_triangle(p: V3, a: V3, b: V3, c: V3) -> f64 {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 { return len(ap); }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 { return len(bp); }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 { return len(sub(p, add(a, scale(ab, d1 / (d1 - d3))))); }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 { return len(cp); }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 { return len(sub(p, add(a, scale(ac, d2 / (d2 - d6))))); }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return len(sub(p, add(b, scale(sub(c, b), w))));
    }
    let denom = 1.0 / (va + vb + vc);
    len(sub(p, add(a, add(scale(ab, vb * denom), scale(ac, vc * denom)))))
}

/// The target's surface, as triangles of vertex indices, and the count of
/// triangles this instance shares with it. The target's own triangles count
/// whole. A triangle it shares with a third region keeps only its target
/// part: the edge between two target corners (as a degenerate triangle), or
/// a lone target corner (as a point). A long triangle that merely touches the
/// target on a reduced LOD is not the target's surface, but an edge that
/// belongs to the target at both ends is.
pub(crate) fn target_faces(indices: &[u32], mine: &dyn Fn(usize) -> bool, target: &dyn Fn(usize) -> bool) -> (Vec<[usize; 3]>, usize) {
    let mut faces = vec![];
    let mut shared = 0;
    for t in indices.chunks(3) {
        let t = [t[0] as usize, t[1] as usize, t[2] as usize];
        let is_mine = t.iter().any(|&k| mine(k));
        let on: Vec<usize> = t.iter().copied().filter(|&k| target(k)).collect();
        if is_mine && !on.is_empty() { shared += 1; }
        if on.is_empty() || is_mine { continue; }
        faces.push(match on[..] { [a, b, c] => [a, b, c], [a, b] => [a, b, b], [a] => [a, a, a], _ => unreachable!() });
    }
    (faces, shared)
}

/// Smallest distance from any of `points` to the surface of `tris`: exact
/// within `h` through a grid of cell `h`; beyond it, from a bounded sample
/// of the points.
fn nearest(points: &[V3], tris: &[[V3; 3]], h: f64) -> f64 {
    if points.is_empty() || tris.is_empty() { return f64::INFINITY; }
    let cell = |p: V3| [(p[0] / h).floor() as i64, (p[1] / h).floor() as i64, (p[2] / h).floor() as i64];
    let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    // Only the surface near the points can lie within `h` of one.
    let (least, most) = points.iter().fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(l, m), p| ([0, 1, 2].map(|i| l[i].min(p[i])), [0, 1, 2].map(|i| m[i].max(p[i]))));
    for (k, t) in tris.iter().enumerate() {
        let (low, high) = ([0, 1, 2].map(|i| t[0][i].min(t[1][i]).min(t[2][i])), [0, 1, 2].map(|i| t[0][i].max(t[1][i]).max(t[2][i])));
        if (0..3).any(|i| low[i] > most[i] + h || high[i] < least[i] - h) { continue; }
        let (lo, hi) = (cell(low), cell(high));
        if (0..3).map(|i| hi[i] - lo[i] + 1).product::<i64>() > 4096 { continue; } // left to the fallback
        for x in lo[0]..=hi[0] { for y in lo[1]..=hi[1] { for z in lo[2]..=hi[2] { grid.entry([x, y, z]).or_default().push(k); } } }
    }
    let mut best = f64::INFINITY;
    for &p in points {
        let c = cell(p);
        for dx in -1..=1 { for dy in -1..=1 { for dz in -1..=1 {
            if let Some(list) = grid.get(&[c[0] + dx, c[1] + dy, c[2] + dz]) {
                for &k in list { let t = &tris[k]; best = best.min(point_triangle(p, t[0], t[1], t[2])); }
            }
        }}}
    }
    if best <= h { return best; }
    let step = (points.len() / 256).max(1);
    points.iter().step_by(step).flat_map(|&p| tris.iter().map(move |t| point_triangle(p, t[0], t[1], t[2]))).fold(best, f64::min)
}

/// Whether two surfaces pass through each other. Corners alone miss a broad
/// flat piece that goes through a surface between them.
pub(crate) fn crosses(a: &[[V3; 3]], b: &[[V3; 3]]) -> bool {
    let bounds = |t: &[V3; 3]| ([0, 1, 2].map(|i| t[0][i].min(t[1][i]).min(t[2][i])), [0, 1, 2].map(|i| t[0][i].max(t[1][i]).max(t[2][i])));
    let meet = |p: &(V3, V3), q: &(V3, V3)| (0..3).all(|i| p.0[i] <= q.1[i] && q.0[i] <= p.1[i]);
    let all = a.iter().map(bounds).reduce(|p, q| ([0, 1, 2].map(|i| p.0[i].min(q.0[i])), [0, 1, 2].map(|i| p.1[i].max(q.1[i]))));
    let Some(all) = all else { return false };
    let near: Vec<(&[V3; 3], (V3, V3))> = b.iter().map(|t| (t, bounds(t))).filter(|(_, q)| meet(&all, q)).collect();
    a.iter().any(|t| { let k = bounds(t); near.iter().any(|(u, q)| meet(&k, q) && gb_core::bvh::cuts(t, u)) })
}

/// How many times closed surfaces wrap around a point: 0 outside, 1 or more inside.
pub(crate) fn wraps(p: V3, tris: &[[V3; 3]]) -> f64 {
    let sum: f64 = tris.iter().map(|t| {
        let [a, b, c] = t.map(|q| sub(q, p));
        let (la, lb, lc) = (len(a), len(b), len(c));
        dot(a, cross(b, c)).atan2(la * lb * lc + dot(a, b) * lc + dot(b, c) * la + dot(c, a) * lb)
    }).sum();
    sum / (2.0 * std::f64::consts::PI)
}

/// The shells of one item and of its target, for telling whether one is
/// inside the other. Only a closed shell has an inside.
#[derive(Default)]
struct Shells {
    /// The target's closed shells with whatever clay is fused to them, and the
    /// item's own: three corners to a triangle.
    theirs: Vec<usize>,
    mine: Vec<usize>,
    /// One corner on each of the target's shells, and on each of the item's.
    their_corners: Vec<usize>,
    my_corners: Vec<usize>,
    /// Whether a shell was left out because it has a hole.
    their_hole: bool,
    my_hole: bool,
}

fn shells(v: &View, own: u32, targets: &[u16]) -> Shells {
    // Exported vertices are split along texture seams: join them by place.
    let mut first: HashMap<[u32; 3], usize> = HashMap::new();
    let mut up: Vec<usize> = (0..v.region.len()).map(|k| *first.entry([0, 1, 2].map(|a| v.positions[3 * k + a].to_bits())).or_insert(k)).collect();
    let place = up.clone();
    fn root(up: &mut [usize], mut k: usize) -> usize { while up[k] != k { up[k] = up[up[k]]; k = up[k]; } k }
    for t in v.indices.chunks_exact(3) {
        let a = root(&mut up, t[0] as usize);
        for &k in &t[1..] { let b = root(&mut up, k as usize); up[b] = a; }
    }
    // Each shell's triangles, the item's apart from the rest it may be fused to.
    let mut found: std::collections::BTreeMap<(bool, usize), Vec<usize>> = Default::default();
    for t in v.indices.chunks_exact(3) {
        let is_own = t.iter().any(|&k| v.region[k as usize] as u32 == own);
        found.entry((is_own, root(&mut up, t[0] as usize))).or_default().extend(t.iter().map(|&k| k as usize));
    }
    // Closed: every edge is walked as often one way as the other.
    let closed = |tris: &[usize]| {
        let mut walked: HashMap<(usize, usize), i32> = HashMap::new();
        for t in tris.chunks_exact(3) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let (a, b) = (place[a], place[b]);
                if a != b { *walked.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 }; }
            }
        }
        walked.values().all(|n| *n == 0)
    };
    let mut out = Shells::default();
    for ((is_own, _), tris) in found {
        let corner = tris.iter().copied().find(|&k| if is_own { v.region[k] as u32 == own } else { targets.contains(&v.region[k]) });
        let Some(corner) = corner else { continue };
        let (all, corners, hole) = if is_own { (&mut out.mine, &mut out.my_corners, &mut out.my_hole) } else { (&mut out.theirs, &mut out.their_corners, &mut out.their_hole) };
        corners.push(corner);
        if closed(&tris) { all.extend(tris); } else { *hole = true; }
    }
    out
}

/// A flat list of corners as posed triangles.
fn triangles(asset: &Asset, v: &View, pose: &Pose, corners: &[usize]) -> Vec<[V3; 3]> {
    posed(asset, v, pose, corners).chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect()
}

/// Separate pieces nobody can see: wholly inside the rest of the model at
/// rest and at 16 even steps of every clip. A piece that comes out in a clip,
/// such as a claw, is not one.
pub fn buried(asset: &Asset, v: &View, clips: &[Clip]) -> Vec<String> {
    let mut regions = asset.layout.mesh_region.clone();
    regions.sort_unstable();
    regions.dedup();
    let all: Vec<usize> = (0..v.region.len()).collect();
    let hidden = |region: u32, at: &[V3]| -> bool {
        let own: Vec<V3> = (0..at.len()).filter(|&k| v.region[k] as u32 == region).map(|k| at[k]).collect();
        if own.is_empty() { return false; }
        let (mut mine, mut rest) = (vec![], vec![]);
        for t in v.indices.chunks_exact(3) {
            let q = [0, 1, 2].map(|i| at[t[i] as usize]);
            if v.region[t[0] as usize] as u32 == region { mine.push(q) } else { rest.push(q) }
        }
        // From the far end back, where a piece that shows most likely shows.
        own.iter().rev().all(|&p| wraps(p, &rest) > 0.5) && !crosses(&mine, &rest)
    };
    let pose = |c: Option<&Clip>, t: f64| { posed(asset, v, &pose_at(asset, c, t), &all) };
    let rest = pose(None, 0.0);
    let mut left: Vec<u32> = regions.into_iter().filter(|&g| hidden(g, &rest)).collect();
    for c in clips {
        for i in 0..=16 {
            if left.is_empty() { return vec![]; }
            let at = pose(Some(c), c.duration * i as f64 / 16.0);
            left.retain(|&g| hidden(g, &at));
        }
    }
    left.iter().map(|&g| asset.regions[g as usize].clone()).collect()
}

/// Seal exactly the input geometry and motions used for attachment review.
/// The kept report and GLB are already protected by their artifact hashes.
/// An explicit later pieces check can reconstruct the original LOD inputs
/// without baking or exporting; refuse a mismatch rather than measure a
/// different version under the saved artifact's name.
pub(crate) fn inputs_key(asset: &Asset, recipe: &Recipe, views: &[View], clips: &[Clip]) -> String {
    use sha2::{Digest, Sha256};
    let shape = crate::checks::shape_key(asset, recipe);
    let mut h = Sha256::new();
    h.update(shape.as_bytes());
    for c in clips { h.update(crate::checks::clip_key(&shape, c).as_bytes()); }
    for v in views {
        h.update((v.name.len() as u64).to_le_bytes());
        h.update(v.name.as_bytes());
        for n in [v.positions.len(), v.indices.len(), v.skin_index.len(), v.skin_weight.len(), v.region.len()] {
            h.update((n as u64).to_le_bytes());
        }
        for x in v.positions { h.update(x.to_le_bytes()); }
        for x in v.indices { h.update(x.to_le_bytes()); }
        for x in v.skin_index { h.update(x.to_le_bytes()); }
        for x in v.skin_weight { h.update(x.to_le_bytes()); }
        for x in &v.region { h.update(x.to_le_bytes()); }
        match v.source {
            None => h.update([0]),
            Some(source) => {
                h.update([1]);
                h.update((source.len() as u64).to_le_bytes());
                for x in source { h.update(x.to_le_bytes()); }
            }
        }
    }
    format!("{:x}", h.finalize())
}

/// How far a gripping limb's skin is from the skin of the bone it holds, when
/// the grip is first firm: 0 where they cross. `None` when the held bone has no
/// skin. A hold keeps the distance it starts with, so a hand that starts short
/// of a bar stays short of it.
pub fn grip_gap(asset: &Asset, v: &View, clip: &Clip, hold: &Value) -> Option<f64> {
    let bone = |k: &str| hold[k].as_str().and_then(|n| asset.bones.iter().position(|b| b.name == n));
    let end = bone("by")?;
    // The bones that move the skin it stands on, or the one bone it holds.
    let held: Vec<usize> = match hold["rides"].as_array() {
        Some(r) => r.iter().filter_map(|n| asset.bone_index.get(n.as_str()?).copied()).collect(),
        None => vec![bone("holds")?],
    };
    let owner = |k: usize| (0..4).max_by(|&a, &b| v.skin_weight[4 * k + a].total_cmp(&v.skin_weight[4 * k + b])).map(|s| v.skin_index[4 * k + s] as usize);
    // The hand and whatever hangs from it, such as fingers.
    let under = |hand: usize, mut b: usize| loop { if b == hand { return true; } match asset.bones[b].parent { Some(p) => b = p, None => return false } };
    let faces = |on: &dyn Fn(usize) -> bool| -> Vec<usize> {
        v.indices.chunks_exact(3).filter(|t| t.iter().all(|&k| owner(k as usize).is_some_and(on))).flatten().map(|&k| k as usize).collect()
    };
    // A limb can end in a marker with no skin: then its last bone that has some.
    let mine = std::iter::successors(Some(end), |&b| asset.bones[b].parent).take(3).map(|h| faces(&|b| under(h, b) && !held.contains(&b))).find(|f| !f.is_empty()).unwrap_or_default();
    let theirs = faces(&|b| held.contains(&b));
    if mine.is_empty() || theirs.is_empty() { return None; }
    let at = pose_at(asset, Some(clip), hold["firmAt"].as_f64()?);
    let tris = |f: &[usize]| -> Vec<[V3; 3]> { posed(asset, v, &at, f).chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect() };
    let (a, b) = (tris(&mine), tris(&theirs));
    if crosses(&a, &b) { return Some(0.0); }
    let near = |from: &[[V3; 3]], to: &[[V3; 3]]| from.iter().flatten().flat_map(|q| to.iter().map(|t| point_triangle(*q, t[0], t[1], t[2]))).fold(f64::INFINITY, f64::min);
    Some(near(&a, &b).min(near(&b, &a)))
}

/// Each layer's largest lift at rest, and how many of its pairs still cut
/// through each other on any detail level, at rest or at 24 even steps of a clip.
pub fn layers(asset: &Asset, views: &[View], clips: &[Clip], voxel: f64) -> Value {
    use rayon::prelude::*;
    let (all, lifts) = (&asset.layout.layers.pieces, &asset.layout.layer_lifts);
    if all.is_empty() { return Value::Null; }
    let mut poses: Vec<(Option<&Clip>, f64)> = vec![(None, 0.0)];
    for c in clips { poses.extend((0..=24).map(|i| (Some(c), c.duration * i as f64 / 24.0))); }
    // Every pair that cuts, by view and pose, and how deep.
    // A depth is None where two cross too steeply for one to lie over the other.
    let cuts: Vec<(usize, usize, usize, usize, Option<f64>)> = views.iter().enumerate().flat_map(|(vi, v)| {
        let corners: Vec<Vec<usize>> = all.iter().map(|p| {
            let region = asset.regions.iter().position(|r| *r == p.name);
            v.indices.chunks_exact(3).filter(|t| Some(v.region[t[0] as usize] as usize) == region).flatten().map(|&k| k as usize).collect()
        }).collect();
        poses.par_iter().enumerate().flat_map_iter(|(pi, (clip, t))| {
            let pose = pose_at(asset, *clip, *t);
            let at: Vec<Vec<[V3; 3]>> = corners.iter().map(|c| triangles(asset, v, &pose, c)).collect();
            let mut out = vec![];
            for (i, p) in all.iter().enumerate() { for &j in &p.over { if crosses(&at[i], &at[j]) {
                // How far apart they would have to be.
                let sheet = |k: usize| {
                    let b = asset.bone_index[&all[k].bone];
                    let up = Sheet::of(&all[k].meshes.iter().map(|&m| &asset.layout.meshes[m]).collect::<Vec<_>>()).map_or([0.0, 0.0, 1.0], |s| s.up);
                    let points: Vec<V3> = at[k].iter().flatten().copied().collect();
                    let tris: Vec<[usize; 3]> = (0..at[k].len()).map(|t| [3 * t, 3 * t + 1, 3 * t + 2]).collect();
                    Sheet::new(points, &tris, norm({ let m = &pose.0[b]; [0, 1, 2].map(|r| m[r] * up[0] + m[3 + r] * up[1] + m[6 + r] * up[2]) }))
                };
                // Simplified pieces graze each other by less than anyone sees.
                let (top, under) = (sheet(i), sheet(j));
                let depth = gb_rig::layer::lift(&top, &under, 0.25 * voxel);
                if depth.is_some() || gb_rig::layer::steep(&top, &under) { out.push((vi, pi, i, j, depth)); }
            } } }
            out
        }).collect::<Vec<_>>()
    }).collect();
    Value::Object(asset.layout.layer_names().into_iter().map(|name| {
        let mine: Vec<_> = cuts.iter().filter(|c| all[c.2].layer == name).collect();
        let mut pairs: Vec<(usize, usize)> = mine.iter().map(|c| (c.2, c.3)).collect();
        pairs.sort_unstable();
        pairs.dedup();
        let most = |f: fn(&gb_rig::layer::Settled) -> f64| all.iter().zip(lifts).filter(|(p, _)| p.layer == name).map(|(_, l)| f(l)).fold(0.0, f64::max);
        let mut row = json!({"pieces": all.iter().filter(|p| p.layer == name).count(), "tilt": r(most(|l| l.tilt)), "restLift": r(most(|l| l.lift)), "cutting": pairs.len()});
        let mut steep: Vec<(usize, usize)> = mine.iter().filter(|c| c.4.is_none()).map(|c| (c.2, c.3)).collect();
        steep.sort_unstable();
        steep.dedup();
        if !steep.is_empty() { row["steep"] = json!(steep.len()); }
        if let Some(c) = mine.iter().max_by(|a, b| a.4.partial_cmp(&b.4).unwrap()) {
            let (clip, t) = poses[c.1];
            row["worst"] = json!({"lod": views[c.0].name, "clip": clip.map(|c| &c.name), "time": r(t), "depth": c.4.map(r), "pieces": [all[c.2].name, all[c.3].name]});
        }
        (name, row)
    }).collect())
}

/// Every times sample of a clip.
fn times(c: &Clip, frames: usize) -> Vec<f64> {
    let mut t: Vec<f64> = c.times.iter().map(|&x| x as f64).collect();
    t.extend((0..=frames).map(|i| c.duration * i as f64 / frames as f64));
    t.sort_by(f64::total_cmp);
    t.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    t
}

/// The connections report: one entry per connection with each LOD's
/// measures and the faults that name it, plus the membranes' rail seams.
/// `tolerance` is the seating allowance in the views' units (the clay
/// voxel): an overlap may stand off its target by at most this much, and a
/// clear connection without `gap` must keep at least this much.
pub fn report(asset: &Asset, recipe: &Recipe, views: &[View], clips: &[Clip], membranes: &Value, tolerance: f64) -> Value {
    report_scope(asset, recipe, views, clips, membranes, tolerance, true)
}

/// On a normal build only authored connections are needed. Implied
/// attachments (including sliding pieces) are observations for the pieces check.
pub(crate) fn report_scope(asset: &Asset, recipe: &Recipe, views: &[View], clips: &[Clip], membranes: &Value, tolerance: f64, include_implied: bool) -> Value {
    let all = plan(asset, recipe);
    let implied_count = all.iter().filter(|c| !c.spec.declared).count();
    let declared_count = all.len() - implied_count + membranes.as_array().map_or(0, Vec::len);
    let conns: Vec<_> = all.into_iter().filter(|c| c.spec.declared || include_implied).collect();
    let mut rows = vec![];
    // Rest and per-clip bone transforms, shared by every connection.
    let rest = pose_at(asset, None, 0.0);
    let mut sampled: Vec<(String, f64, Pose)> = vec![];
    // A sliding part is followed through every clip even when nothing is
    // declared: being seated at rest says nothing about where it goes.
    let slides = |c: &Conn| asset.layout.parts.iter().any(|p| (p.uid == c.name || p.uid == c.uid) && p.anim.as_ref().is_some_and(|a| a["slide"].is_object()));
    if conns.iter().any(|c| c.spec.declared || slides(c)) {
        for c in clips { for t in times(c, 8) { sampled.push((c.name.clone(), t, pose_at(asset, Some(c), t))); } }
    }
    for c in &conns {
        let target_set: Vec<u16> = c.targets.iter().map(|t| t.1 as u16).collect();
        let mut lods = vec![];
        let mut faults = vec![];
        for v in views {
            let own: Vec<usize> = (0..v.region.len()).filter(|&k| v.region[k] as u32 == c.region).collect();
            let mut other: Vec<usize> = vec![];
            let (faces, shared) = target_faces(&v.indices, &|k| v.region[k] as u32 == c.region, &|k| target_set.contains(&v.region[k]));
            for f in &faces { other.extend_from_slice(f); }
            other.sort_unstable();
            other.dedup();
            let slot: HashMap<usize, usize> = other.iter().enumerate().map(|(i, &k)| (k, i)).collect();
            let surface = |pose: &Pose| -> Vec<[V3; 3]> {
                let at = posed(asset, v, pose, &other);
                faces.iter().map(|f| f.map(|k| at[slot[&k]])).collect()
            };
            let distance = |pose: &Pose, h: f64| nearest(&posed(asset, v, pose, &own), &surface(pose), h);
            // Seated by passing through its target, however far its corners are.
            let through = |pose: &Pose| {
                let at = posed(asset, v, pose, &own);
                let slot: HashMap<usize, usize> = own.iter().enumerate().map(|(i, &k)| (k, i)).collect();
                let mine: Vec<[V3; 3]> = v.indices.chunks(3).filter(|t| t.iter().all(|&k| v.region[k as usize] as u32 == c.region)).map(|t| [0, 1, 2].map(|i| at[slot[&(t[i] as usize)]])).collect();
                crosses(&mine, &surface(pose))
            };
            let shells = shells(v, c.region, &target_set);
            let open = std::cell::Cell::new(false);
            let inside = |pose: &Pose, corners: &[usize], shell: &[usize], hole: bool| {
                if hole { open.set(true); }
                let shell = triangles(asset, v, pose, shell);
                posed(asset, v, pose, corners).iter().any(|&p| wraps(p, &shell).round() >= 1.0)
            };
            // Or drawn wholly inside its target, like a tongue in a head.
            let within = |pose: &Pose| inside(pose, &shells.my_corners, &shells.theirs, shells.their_hole);
            // A target wholly inside this item is no further from it.
            let around = |pose: &Pose| inside(pose, &shells.their_corners, &shells.mine, shells.my_hole);
            let seated = |pose: &Pose, d: f64| if d > tolerance && (through(pose) || within(pose)) { 0.0 } else { d };
            // The same, for a pair that must keep apart: neither passing through
            // nor one inside the other is a gap.
            let apart = |pose: &Pose, d: f64, required: f64| if d >= required && (through(pose) || within(pose) || around(pose)) { 0.0 } else { d };
            let required = c.spec.gap.unwrap_or(tolerance);
            let h = tolerance.max(required).max(1e-6);
            let rest_distance = distance(&rest, h);
            let mut row = json!({"lod": v.name, "vertices": own.len(), "sharedTriangles": shared, "tolerance": r(tolerance), "restDistance": r(rest_distance.min(1e6))});
            if own.is_empty() {
                faults.push(json!({"code": "attachment.missingRegion", "lod": v.name, "value": 0}));
                lods.push(row);
                continue;
            }
            // A weld is one piece with its target: every part of this
            // instance's surface reaches the target through its triangles.
            // A cut below a surviving stub leaves the stub welded and the rest
            // loose.
            let loose = if c.spec.mode == "weld" && shared > 0 {
                let mut parent: HashMap<usize, usize> = HashMap::new();
                fn find(p: &mut HashMap<usize, usize>, x: usize) -> usize {
                    let mut r = x;
                    while let Some(&q) = p.get(&r) { if q == r { break; } r = q; }
                    p.insert(x, r);
                    r
                }
                // Exported LODs split vertices along texture seams: weld by position.
                let mut first: HashMap<[u32; 3], usize> = HashMap::new();
                let weld = |k: usize, first: &mut HashMap<[u32; 3], usize>| -> usize {
                    *first.entry([0, 1, 2].map(|a| v.positions[3 * k + a].to_bits())).or_insert(k)
                };
                for t in v.indices.chunks(3) {
                    if !t.iter().any(|&k| v.region[k as usize] as u32 == c.region) { continue; }
                    for &k in t { let w = weld(k as usize, &mut first); parent.entry(k as usize).or_insert(w); parent.entry(w).or_insert(w); }
                    let a = find(&mut parent, t[0] as usize);
                    for &k in &t[1..] { let b = find(&mut parent, k as usize); if a != b { parent.insert(b, a); } }
                }
                let keys: Vec<usize> = parent.keys().copied().collect();
                let welded: std::collections::HashSet<usize> = keys.iter().filter(|&&k| target_set.contains(&v.region[k])).map(|&k| find(&mut parent, k)).collect();
                let mut loose = 0;
                for &k in &own { if parent.contains_key(&k) && !welded.contains(&find(&mut parent, k)) { loose += 1; } }
                loose
            } else { 0 };
            if loose > 0 { row["looseVertices"] = json!(loose); }
            match c.spec.mode {
                "weld" => if shared == 0 {
                    faults.push(json!({"code": "attachment.detached", "lod": v.name, "value": r(rest_distance.min(1e6))}));
                } else if loose > 0 {
                    faults.push(json!({"code": "attachment.detachedPiece", "lod": v.name, "value": loose, "required": 0}));
                } else if c.spec.declared {
                    // Seam edges join this instance's vertex to a target's.
                    // Each is judged against the target surface beside it
                    // (target edges at its target end), so a body that
                    // stretches as it bends does not read as a torn weld.
                    let mine = |k: usize| v.region[k] as u32 == c.region;
                    let theirs = |k: usize| target_set.contains(&v.region[k]);
                    let mut edges: Vec<(usize, usize)> = vec![];
                    let mut beside: Vec<(usize, usize)> = vec![];
                    for t in v.indices.chunks(3) {
                        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                            let (a, b) = ((a as usize).min(b as usize), (a as usize).max(b as usize));
                            if (mine(a) && theirs(b)) || (mine(b) && theirs(a)) { edges.push((a, b)); }
                            else if theirs(a) && theirs(b) { beside.push((a, b)); }
                        }
                    }
                    edges.sort_unstable();
                    edges.dedup();
                    let foot: std::collections::HashSet<usize> = edges.iter().map(|&(a, b)| if theirs(a) { a } else { b }).collect();
                    beside.retain(|&(a, b)| foot.contains(&a) || foot.contains(&b));
                    beside.sort_unstable();
                    beside.dedup();
                    let mut around: HashMap<usize, Vec<usize>> = HashMap::new();
                    for (i, &(a, b)) in beside.iter().enumerate() {
                        for k in [a, b] { if foot.contains(&k) { around.entry(k).or_default().push(i); } }
                    }
                    let ends: Vec<usize> = { let mut e: Vec<usize> = edges.iter().chain(&beside).flat_map(|&(a, b)| [a, b]).collect(); e.sort_unstable(); e.dedup(); e };
                    let at: HashMap<usize, usize> = ends.iter().enumerate().map(|(i, &k)| (k, i)).collect();
                    let lengths = |set: &[(usize, usize)], p: &[V3]| -> Vec<f64> {
                        set.iter().map(|&(a, b)| len(sub(p[at[&a]], p[at[&b]]))).collect()
                    };
                    let rest_p = posed(asset, v, &rest, &ends);
                    let (base, base_beside) = (lengths(&edges, &rest_p), lengths(&beside, &rest_p));
                    let (mut raw, mut most, mut least) = (1f64, (1.0, None::<(String, f64)>), (1.0, None::<(String, f64)>));
                    let mut opening = 0f64;
                    for (clip, t, pose) in &sampled {
                        let p = posed(asset, v, pose, &ends);
                        let (now, now_beside) = (lengths(&edges, &p), lengths(&beside, &p));
                        let local: Vec<f64> = now_beside.iter().zip(&base_beside).map(|(l, l0)| if *l0 > 1e-9 { l / l0 } else { 1.0 }).collect();
                        for (e, (l, l0)) in now.iter().zip(&base).enumerate() {
                            opening = opening.max(l - l0);
                            if *l0 < 0.5 * tolerance { continue; }
                            let ratio = l / l0;
                            raw = raw.max(ratio);
                            let (a, b) = edges[e];
                            let ring = around.get(&if theirs(a) { a } else { b }).map(Vec::as_slice).unwrap_or(&[]);
                            let hi = ring.iter().map(|&i| local[i]).fold(1.0, f64::max);
                            let lo = ring.iter().map(|&i| local[i]).fold(1.0, f64::min);
                            if ratio / hi > most.0 { most = (ratio / hi, Some((clip.clone(), *t))); }
                            if ratio / lo < least.0 { least = (ratio / lo, Some((clip.clone(), *t))); }
                        }
                    }
                    row["seamEdges"] = json!(edges.len());
                    row["maxSeamStretch"] = json!(r(raw));
                    row["maxSeamOpening"] = json!(r(opening));
                    row["seamTear"] = json!([r(least.0), r(most.0)]);
                    for (ratio, at, bad) in [(most.0, &most.1, most.0 > SEAM_STRETCH), (least.0, &least.1, least.0 < 1.0 / SEAM_STRETCH)] {
                        if !bad { continue; }
                        let mut f = json!({"code": "attachment.seamStretch", "lod": v.name, "value": r(ratio), "allowed": [r(1.0 / SEAM_STRETCH), SEAM_STRETCH]});
                        if let Some((clip, t)) = at { f["clip"] = json!(clip); f["time"] = json!(r(*t)); }
                        faults.push(f);
                    }
                },
                "overlap" => {
                    let mut worst = (seated(&rest, rest_distance), None::<(String, f64)>);
                    if c.spec.declared || slides(c) {
                        for (clip, t, pose) in &sampled {
                            let d = seated(pose, distance(pose, h));
                            if d > worst.0 { worst = (d, Some((clip.clone(), *t))); }
                        }
                    }
                    row["maxDistance"] = json!(r(worst.0.min(1e6)));
                    if worst.0 > tolerance {
                        let mut f = json!({"code": "attachment.detached", "lod": v.name, "value": r(worst.0.min(1e6)), "allowed": r(tolerance)});
                        if let Some((clip, t)) = worst.1 { f["clip"] = json!(clip); f["time"] = json!(r(t)); }
                        faults.push(f);
                    }
                }
                _ => {
                    if shared > 0 { faults.push(json!({"code": "attachment.fused", "lod": v.name, "value": shared})); }
                    let mut worst = (if shared == 0 { apart(&rest, rest_distance, required) } else { rest_distance }, None::<(String, f64)>);
                    if c.spec.declared {
                        for (clip, t, pose) in &sampled {
                            let d = if worst.0 > 0.0 { apart(pose, distance(pose, h), required) } else { distance(pose, h) };
                            if d < worst.0 { worst = (d, Some((clip.clone(), *t))); }
                        }
                    }
                    row["minDistance"] = json!(r(worst.0.min(1e6)));
                    if shared == 0 && worst.0 < required {
                        let mut f = json!({"code": "attachment.tooClose", "lod": v.name, "value": r(worst.0), "required": r(required)});
                        if let Some((clip, t)) = worst.1 { f["clip"] = json!(clip); f["time"] = json!(r(t)); }
                        faults.push(f);
                    }
                }
            }
            // An open surface has no inside, so being inside it was not judged.
            if open.get() { row["openShell"] = json!(true); }
            lods.push(row);
        }
        let mut row = json!({
            "name": c.name, "uid": c.uid, "path": c.path, "kind": c.kind, "mode": c.spec.mode, "declared": c.spec.declared,
            "targets": c.targets.iter().map(|t| t.0.clone()).collect::<Vec<_>>(),
            "lods": lods, "faults": faults, "pass": faults.is_empty(),
        });
        if let Some(g) = c.spec.gap { row["gap"] = json!(g); }
        rows.push(row);
    }
    // A membrane's connection is its rails: the membranes report checks them.
    for m in membranes.as_array().into_iter().flatten() {
        let mut faults: Vec<Value> = m["rest"]["faults"].as_array().cloned().unwrap_or_default();
        for (clip, c) in m["clips"].as_object().into_iter().flatten() {
            for f in c["faults"].as_array().into_iter().flatten() { let mut f = f.clone(); f["clip"] = json!(clip); faults.push(f); }
        }
        let mut anchors: Vec<String> = m["anchors"].as_array().into_iter().flatten().filter_map(|a| a["target"].as_str().map(String::from)).collect();
        anchors.sort();
        anchors.dedup();
        rows.push(json!({"name": m["name"], "uid": m["uid"], "path": m["path"], "kind": "seam", "mode": "overlap", "declared": true, "membrane": true,
            "targets": anchors, "maxRootGap": m["maxRootGap"], "faults": faults, "pass": m["pass"]}));
    }
    let failed: Vec<Value> = rows.iter().filter(|c| c["pass"] == false && c["declared"] == true).map(|c| c["name"].clone()).collect();
    // The connections gate covers authored connect; the membranes gate covers rails.
    let gated: Vec<Value> = rows.iter().filter(|c| c["pass"] == false && c["declared"] == true && c["membrane"] != true).map(|c| c["name"].clone()).collect();
    let warnings: Vec<Value> = rows.iter().filter(|c| c["pass"] == false && c["declared"] == false).map(|c| c["name"].clone()).collect();
    let implied_status = if implied_count == 0 { "not applicable" } else if include_implied { "measured" } else { "not run" };
    json!({"connections": rows, "pass": failed.is_empty(), "failed": failed, "gated": gated,
        "implied": if implied_status == "not run" { Value::Null } else { json!(warnings) },
        "coverage": {"declared": {"status": if declared_count == 0 {"not applicable"} else {"measured"}, "count": declared_count},
            "implied": {"status": implied_status, "count": implied_count}}})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_is_wrapped_only_inside_a_closed_surface() {
        let (o, x, y, z) = ([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
        let solid = [[o, y, x], [o, x, z], [o, z, y], [x, y, z]];
        assert!((wraps([0.2; 3], &solid) - 1.0).abs() < 1e-9 && wraps([0.5; 3], &solid).abs() < 1e-9);
    }

    /// Boxes from `(region, lowest corner, size, faces left off)`, as one mesh.
    fn boxes(list: &[(u16, f32, f32, usize)]) -> (Vec<f32>, Vec<u32>, Vec<u16>) {
        let quads = [[0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6]];
        let (mut pos, mut idx, mut region) = (vec![], vec![], vec![]);
        for &(r, at, size, off) in list {
            for q in &quads[off..] {
                // Four corners of its own for each face, as a texture seam leaves them.
                let n = region.len() as u32;
                for c in q { for a in 0..3 { pos.push(at + size * ((c >> a) & 1) as f32); } region.push(r); }
                idx.extend([n, n + 1, n + 2, n, n + 2, n + 3]);
            }
        }
        (pos, idx, region)
    }

    #[test]
    fn only_a_closed_shell_has_an_inside_and_every_shell_of_the_target_counts() {
        // The item is region 1 and its target region 2.
        let found = |list: &[(u16, f32, f32, usize)]| {
            let (positions, indices, region) = boxes(list);
            let v = View { name: "LOD0".into(), positions: &positions, indices: &indices, skin_index: &[], skin_weight: &[], region, source: None };
            let s = shells(&v, 1, &[2]);
            let at = |k: usize| [0, 1, 2].map(|a| positions[3 * k + a] as f64);
            let within = |corners: &[usize], shell: &[usize]| {
                let tris: Vec<[V3; 3]> = shell.chunks_exact(3).map(|t| [at(t[0]), at(t[1]), at(t[2])]).collect();
                corners.iter().filter(|&&k| wraps(at(k), &tris).round() >= 1.0).count()
            };
            (within(&s.my_corners, &s.theirs), within(&s.their_corners, &s.mine), s.their_hole, s.my_hole)
        };
        assert_eq!(found(&[(1, 0.4, 0.2, 0), (2, 0.0, 1.0, 0)]), (1, 0, false, false));
        // The same box with one face missing still surrounds it, but has no inside.
        assert_eq!(found(&[(1, 0.4, 0.2, 0), (2, 0.0, 1.0, 1)]), (0, 0, true, false));
        // The target is two boxes, and only the second is swallowed.
        assert_eq!(found(&[(1, 0.0, 1.0, 0), (2, 3.0, 0.2, 0), (2, 0.4, 0.2, 0)]), (0, 1, false, false));
        assert_eq!(found(&[(1, 0.0, 1.0, 1), (2, 3.0, 0.2, 0), (2, 0.4, 0.2, 0)]), (0, 0, false, true));
    }

    #[test]
    fn a_broad_piece_through_a_surface_is_not_loose() {
        let floor = [[[-1.0, 0.0, -1.0], [-1.0, 0.0, 1.0], [1.0, 0.0, 1.0]], [[-1.0, 0.0, -1.0], [1.0, 0.0, 1.0], [1.0, 0.0, -1.0]]];
        let slab = |up: f64| [[[-0.4, up - 0.5, 0.1], [0.4, up - 0.5, 0.1], [0.0, up + 0.5, 0.1]]];
        assert!(crosses(&slab(0.0), &floor) && crosses(&floor, &slab(0.0)));
        assert!(!crosses(&slab(0.6), &floor) && !crosses(&slab(-0.6), &floor));
        // Bounds that meet are not enough.
        assert!(!crosses(&[[[0.9, 0.3, -0.9], [0.9, -0.1, -1.4], [0.9, 0.3, -1.4]]], &floor));
        assert!(!crosses(&[], &floor));
    }

    /// A reduced-LOD configuration: the target keeps an edge A–B whose
    /// triangle's third corner is on another region, and a sliver with one
    /// target corner D runs past the appendage.
    fn measure(own: V3) -> (f64, f64) {
        let pos: Vec<V3> = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.5, -1.0, 0.0], [2.0, 0.0, 0.0], [2.0, 1.0, 0.5], [3.0, 0.2, 0.0]];
        let region = [1, 1, 2, 1, 2, 2]; // 1: the target; 2: a third region
        let indices = [0u32, 1, 2, 3, 4, 5];
        let (faces, shared) = target_faces(&indices, &|_| false, &|k| region[k] == 1);
        assert_eq!((faces.clone(), shared), (vec![[0, 1, 1], [3, 3, 3]], 0));
        let tris: Vec<[V3; 3]> = faces.iter().map(|f| f.map(|k| pos[k])).collect();
        // Everything a whole-triangle surface would have measured, for contrast.
        let whole: Vec<[V3; 3]> = indices.chunks(3).map(|t| [pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]]).collect();
        (nearest(&[own], &tris, 0.1), nearest(&[own], &whole, 0.1))
    }

    #[test]
    fn a_target_edge_counts_where_a_one_corner_sliver_does_not() {
        // Beside the edge's midpoint, clear of both its ends: too close for
        // `clear` (gap 0.1) and seated for `overlap` (tolerance 0.1).
        let (d, _) = measure([0.5, 0.05, 0.0]);
        assert!((d - 0.05).abs() < 1e-12, "{d}");
        assert!(len(sub([0.5, 0.05, 0.0], [0.0; 3])) > 0.4 && len(sub([0.5, 0.05, 0.0], [1.0, 0.0, 0.0])) > 0.4);
        // Beside the sliver, far from its one target corner: the sliver is
        // not the target's surface.
        let q = [2.6, 0.35, 0.1];
        let (d, whole) = measure(q);
        assert!(whole < 0.1, "the control sits beside the sliver: {whole}");
        assert!((d - len(sub(q, [2.0, 0.0, 0.0]))).abs() < 1e-12, "{d}");
    }
}

// BEGIN RESULT FACTS
/// Concise report-field meanings; no measurements are run by help.
pub(crate) fn result_facts(command: &str) -> &'static [(&'static str, &'static str)] {
    match command {
        "build" => &[
            ("skinTransfer", "Transfer mode, pruned influences, lost regions, and beyond-root influence evidence."),
            ("beyondRoot", "Body skin follows limb beyond its root."),
            ("fromRecipe", "Unrounded source point in ungrounded, pre-cage recipe coordinates."),
            ("toRecipe", "Unrounded target point in ungrounded, pre-cage recipe coordinates."),
            ("offLine", "Perpendicular slide deviation in recipe units, seconds."),
            ("pastLimit", "Slide exceeded declared translation bounds."),
            ("restProportions", "Rest asset width, height and depth with common-scale ratios."),
            ("cutShort", "Glide request clamped to range: excess in recipe units and seconds."),
            ("endOff", "Endpoint unreachable: displacement in recipe units and seconds."),
            ("endPointError", "Stay-solve position residual at baked keys, recipe units; before later skin effects."),
            ("endTurnError", "Stay-solve angular residual at baked keys, degrees; before later skin effects."),
            ("overLoose", "Glide root lies over loose skin that it does not follow."),
            ("skinMovedAfter", "Later skin effects moved/turned a root or dent; recipe units/degrees, seconds."),
            ("squeezedFlat", "Time in seconds when skin under a glide root has no clear facing."),
            ("tooClose", "Two glides move farther apart/together than intervening skin follows; gap/need in recipe units."),
            ("capturedTargetGap", "Grip-to-target joint origin distance in captured starting pose, recipe units; not a miss."),
            ("facingUnmeasured", "Reason hold facing was not measured."),
            ("finalTurnErrorDegrees", "Largest final facing miss in degrees; position reached is separate."),
            ("finalTurnWorstAt", "Seconds of largest final facing miss."),
            ("firmAt", "First firm hold time, seconds."),
            ("firmKeys", "Actual full-strength baked intervals, seconds; may extend to neighboring keys."),
            ("holdGapsM", "Skin-to-skin distance, metres; zero is contact/overlap, not a gate."),
            ("holdTargetGapsM", "Captured grip-to-target origin gap, metres; not a miss or all-frame result."),
            ("noClearSide", "Time skin facing was flat or inverted and the bone frame substituted."),
            ("partialHolds", "Holds with no full-strength window; unmeasured, not failed."),
            ("pressesIn", "Depth the holding limb dents skin, recipe units, and seconds."),
            ("rides", "Bones influencing skin at the grip."),
            ("skinFollows", "Grip changes the skin it holds, leaving residual movement; recipe units and seconds."),
            ("worstAt", "Time of largest hold position error, seconds."),
            ("leftOut", "Skin rings omitted by a detail level."),
            ("settled", "Spread solver converged; or settle op displacement (recipe units), time, optional tilt degrees."),
            ("skinRings", "Per-joint rings retained at each detail level; at is bone-weight share, points is count."),
            ("betweenKeys", "Pin closes on keys but drifts between them."),
            ("flipped", "A loop ends with passive joint bent differently despite driver closure."),
            ("solverCoordinateRange", "Unwrapped min/max for following joint: degrees or recipe units for slide."),
            ("atLimit", "Share of loose-skin clip at maximum displacement."),
            ("pushedOut", "Share of loose-skin clip pushed back by other parts."),
            ("stillInside", "Residual overlap beyond allowed voxel, recipe units and seconds."),
            ("stillMoving", "Residual loose-skin displacement at nonloop end, recipe units."),
            ("patchShare", "Fraction of layer admitted by material patches."),
            ("dispatch", "Clip engine/reason, operations and diagnostics."),
            ("mappedSourceFirmSpans", "Source hold firm spans mapped to destination clock, seconds; provenance only."),
            ("sourceClip", "Original source clip name for reused motion."),
            ("sourceSceneHolds", "Captured source hold IDs and mapped spans; not newly solved destination holds."),
            ("travelTimes", "Seconds of each travel row; absent means evenly spaced."),
            ("farthestFromPath", "Largest sampled along-op path miss at full strength, recipe units; before blending/holds."),
            ("limitsChecked", "Joints with authored limits measured by along op; others unchecked."),
            ("pastPathEnd", "Chain length extending beyond drawn path, recipe units."),
            ("offTheGround", "Settle op never intersects grounded time."),
            ("pressed", "Pad maximum pressed fraction (1=full depth); soft maximum inward depth in recipe units."),
            ("stillUnder", "Residual pad depth, recipe units, and seconds."),
            ("tiltDeg", "Maximum signed settle tilt in degrees."),
            ("cutting", "Count of distinct row piece pairs cutting; below quarter voxel excluded."),
            ("lifts", "Maximum clip row lift, recipe units."),
            ("opens", "Maximum clip row opening, degrees."),
            ("restLift", "Maximum row lift at rest, recipe units."),
            ("steep", "Count of row pairs crossing over 60 degrees; depth undefined."),
            ("suggest", "Sculpt fault candidate adjustment, not proof of repair."),
            ("asBuilt", "Rest overlap baseline, recipe units."),
            ("creep", "Soft material time/lag/retained depression, cap, seam and solve diagnostics."),
            ("doubt", "Reason soft overlap measurement is uncertain."),
            ("groundShift", "Floor lift in recipe units; subtract from grounded coordinates to recover construction Y."),
            ("noDent", "Touching limb with no dent throughout clip; reason identifies protection/pressure/slight contact."),
            ("noRoomFor", "Displaced skin volume not redistributed, cubic recipe units."),
            ("pressureLimit", "Material pressure/strain prevents compression here."),
            ("ranOut", "Soft morph budget exhausted before target fit."),
            ("realizedPeakEndUnits", "End maximum depression of saved shapes/pads, recipe units."),
            ("realizedPeakStartUnits", "Start maximum depression of saved shapes/pads, recipe units."),
            ("stillIn", "Residual soft overlap above one tenth depth, recipe units; sampled worst time/part."),
            ("closesAt", "Seconds when membrane closes."),
            ("neverOpen", "No sampled clip pose opens membrane."),
        ],
        "mount review" => &[
            ("seating", "Separate-shell seated/exposed area and deepest seated vertex distance (clay units); joined surface has only seam."),
            ("seatedAreaFraction", "Fraction of separate shell surface sunk inside host."),
        ],
                "rig resolve" => &[
            ("changedAttachments", "Attachments whose seat changed in the candidate."),
            ("displacedAnchors", "Anchors moved by topology edit."),
        ],
        "rig inspect" => &[
            ("axialLength", "Trunk centerline length along bend, recipe units."),
            ("forwardSpan", "Trunk Z extent, recipe units."),
            ("lateralSpan", "Trunk X extent, recipe units."),
            ("verticalSpan", "Trunk Y extent, recipe units."),
        ],
        "motion plan" => &[
            ("authoredContacts", "Declared contacts including unsupported branches (support:false)."),
        ],
        "sculpt preview" => &[
            ("suggest", "Candidate adjustment associated with specific sculpt fault, not proof of repair."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
