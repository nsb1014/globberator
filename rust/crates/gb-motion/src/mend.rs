//! Works out where a patch of skin should lie in one pose that its bones spoil.
//!
//! Each place keeps its distances from those around it as they are on the skin at rest,
//! turned with them (as-rigid-as-possible, Sorkine and Alexa 2007). Skin that would pass
//! through skin is stopped half way, so the two sides of a crease meet. Around a joint
//! the patch keeps the volume it has at rest. Its edge stays where the bones put it.
use crate::skinning::{pose_at, posed_skin};
pub use crate::soft::basis;
use crate::Clip;
use gb_clay::{field::{joined, staged}, prim::{Owner, Prim}, Join};
use gb_core::{bvh::Bvh, math::*};
use gb_rig::{sculpt::Moves, Asset};
use rayon::prelude::*;
use std::collections::HashMap;

/// Some of the skin. Vertices that lie in one place, as at a hard edge, are one point.
pub struct Patch {
    pub points: Vec<Vec<usize>>,
    /// How free each is: 0 at the edge of the patch.
    pub free: Vec<f64>,
    near: Vec<Vec<usize>>,
    pub faces: Vec<[usize; 3]>,
    /// The rest of the skin's faces, by vertex.
    others: Vec<u32>,
    /// Whether skin at the second vertex can stop skin at the first.
    stops: Box<dyn Fn(usize, usize) -> bool + Sync>,
}

impl Patch {
    /// The skin where `free` is above 0, and what it borders on.
    pub fn new(asset: &Asset, free: &[f64], stops: impl Fn(usize, usize) -> bool + Sync + 'static) -> Patch {
        let at = |v: usize| [0, 1, 2].map(|k| asset.positions[3 * v + k].to_bits());
        let mut place: HashMap<[u32; 3], usize> = HashMap::new();
        let mut p = Patch { points: vec![], free: vec![], near: vec![], faces: vec![], others: vec![], stops: Box::new(stops) };
        for f in asset.indices.chunks_exact(3) {
            if f.iter().all(|v| free[*v as usize] <= 0.0) { p.others.extend_from_slice(f); continue; }
            p.faces.push([0, 1, 2].map(|k| {
                let v = f[k] as usize;
                let i = *place.entry(at(v)).or_insert_with(|| { p.points.push(vec![]); p.free.push(0.0); p.points.len() - 1 });
                if !p.points[i].contains(&v) { p.points[i].push(v); }
                p.free[i] = f64::max(p.free[i], free[v]);
                i
            }));
        }
        // What other skin shares a corner with is held, or it would tear.
        for v in &p.others { if let Some(i) = place.get(&at(*v as usize)) { p.free[*i] = 0.0; } }
        p.near = vec![vec![]; p.points.len()];
        for f in &p.faces { for k in 0..3 { for j in 1..3 { let (a, b) = (f[k], f[(k + j) % 3]); if !p.near[a].contains(&b) { p.near[a].push(b); } } } }
        p
    }

    /// The points of a skin.
    pub fn take(&self, all: &[f32]) -> Vec<V3> { self.points.iter().map(|v| [0, 1, 2].map(|k| all[3 * v[0] + k] as f64)).collect() }

    /// Each value evened out with those round it.
    pub fn even(&self, mut v: Vec<V3>, times: usize) -> Vec<V3> {
        for _ in 0..times { v = (0..v.len()).map(|i| if self.free[i] <= 0.0 { v[i] } else { scale(self.near[i].iter().fold(v[i], |s, j| add(s, v[*j])), 1.0 / (1.0 + self.near[i].len() as f64)) }).collect(); }
        v
    }

    /// The same amounts with less near where there is little, and no sudden edge: next to skin that is
    /// left alone, skin that is all moved comes out in lumps.
    pub fn faded(&self, much: &[f64]) -> Vec<f64> {
        let mut m = much.to_vec();
        for _ in 0..2 { m = (0..m.len()).map(|i| self.near[i].iter().fold(m[i], |a, j| a.min(m[*j]))).collect(); }
        for _ in 0..10 { m = (0..m.len()).map(|i| (self.near[i].iter().map(|j| m[*j]).sum::<f64>() + m[i]) / (1.0 + self.near[i].len() as f64)).collect(); }
        m
    }

    pub fn normals(&self, p: &[V3]) -> Vec<V3> {
        let mut n = vec![[0.0; 3]; p.len()];
        for f in &self.faces { let x = cross(sub(p[f[1]], p[f[0]]), sub(p[f[2]], p[f[0]])); for v in f { n[*v] = add(n[*v], x); } }
        n.into_iter().map(norm).collect()
    }

    /// How uneven the skin is: how many degrees a point faces another way than those round it do
    /// together, by the most uneven tenth.
    pub fn uneven(&self, p: &[V3]) -> f64 {
        let n = self.normals(p);
        let mut l: Vec<f64> = (0..p.len()).filter(|i| self.free[*i] > 0.0 && !self.near[*i].is_empty()).map(|i| dot(n[i], norm(self.near[i].iter().fold([0.0; 3], |s, j| add(s, n[*j])))).clamp(-1.0, 1.0).acos().to_degrees()).collect();
        l.sort_by(f64::total_cmp);
        l.get(9 * l.len() / 10).copied().unwrap_or(0.0)
    }

    /// Six times what lies between the patch and `middle`.
    fn holds(&self, p: &[V3], middle: V3) -> f64 { self.faces.iter().map(|f| { let [a, b, c] = f.map(|v| sub(p[v], middle)); dot(a, cross(b, c)) }).sum() }

    /// How far each point is inside other skin that faces it. `margin` counts what is all but
    /// touching too.
    fn sunk(&self, fixed: &Bvh, p: &[V3], n: &[V3], far: f64, margin: f64) -> Vec<Option<f64>> {
        let at: Vec<f32> = p.iter().flatten().map(|x| *x as f32).collect();
        let own = Bvh::new(&at, &self.faces.iter().flatten().map(|i| *i as u32).collect::<Vec<_>>());
        let vertex = |skin: usize, f: usize| if skin == 0 { fixed.face(f)[0] as usize } else { self.points[own.face(f)[0] as usize][0] };
        (0..p.len()).into_par_iter().map(|i| {
            if self.free[i] <= 0.0 { return None; }
            let start = add(p[i], scale(n[i], margin));
            // It is inside if a way out of all skin leaves it once more than it enters. The skin
            // ahead may only be a crease of its own.
            let inside = |way: V3| {
                let mut layers = 0;
                for skin in [fixed, &own] {
                    let mut from = 1e-5 * far;
                    for _ in 0..24 {
                        let Some(h) = skin.raycast(start, way, from, 1e3 * far) else { break };
                        let [a, b, c] = skin.corners(h.face);
                        layers += if dot(cross(sub(b, a), sub(c, a)), way) > 0.0 { 1 } else { -1 };
                        from = h.t + 1e-6 * far;
                    }
                }
                layers > 0
            };
            // One way can slip between two faces, or count an edge twice, so three have to agree.
            let side = norm(cross(n[i], if n[i][0].abs() < 0.6 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
            let ways = [n[i], norm(add(n[i], scale(side, 0.37))), norm(add(n[i], scale(cross(n[i], side), 0.41)))];
            if !ways.into_iter().all(inside) { return None; }
            // The nearest skin that faces it is what it went in through. Where skin has only
            // folded over, that is the skin beside it, and it is hardly in at all.
            let mut best: Option<(f64, usize)> = None;
            for (k, skin) in [fixed, &own].into_iter().enumerate() {
                if let Some(h) = skin.closest(start, best.map_or(far, |b| b.0), |_, cross| dot(cross, n[i]) < 0.0) { best = Some((h.t, vertex(k, h.face))); }
            }
            best.filter(|b| (self.stops)(self.points[i][0], b.1)).map(|b| b.0 - margin)
        }).collect()
    }

    /// How deep each point is in this skin, with the patch at `p`.
    pub fn depths(&self, skin: &[f32], p: &[V3]) -> Vec<f64> {
        let size = p.iter().map(|x| len(sub(*x, p[0]))).fold(0.0, f64::max);
        self.sunk(&self.fixed(skin), p, &self.normals(p), size, 0.0).into_iter().map(|d| d.unwrap_or(0.0)).collect()
    }

    /// How deep each point of a skin is in the skin itself.
    pub fn sits(&self, skin: &[f32]) -> Vec<f64> { self.depths(skin, &self.take(skin)) }

    /// How deep the skin is in itself as it is built, by the deepest within two steps of each
    /// point: at a rim a point is in or out by a hair.
    pub fn seat(&self, asset: &Asset) -> Vec<f64> {
        let mut deep = self.sits(&asset.positions);
        for _ in 0..2 { deep = (0..deep.len()).map(|i| self.near[i].iter().map(|j| deep[*j]).fold(deep[i], f64::max)).collect(); }
        deep
    }

    /// The skin that isn't in the patch.
    fn fixed(&self, posed: &[f32]) -> Bvh { Bvh::new(posed, &self.others) }
}

/// The skin with its shapes on before its bones move it, and where they put it.
pub struct Posed { pub flat: Vec<f32>, pub skin: Vec<f32>, pub maps: Vec<[f64; 9]>, pub at: Vec<V3> }

impl Posed {
    pub fn new(asset: &Asset, clip: Option<&Clip>, t: f64) -> Posed {
        let (maps, at) = pose_at(asset, clip, t);
        let mut flat = asset.positions.clone();
        if let Some(c) = clip.filter(|c| !c.shapes.is_empty()) {
            for (k, w) in c.shape_weights(t, asset.shapes.len() + c.dents.len()).into_iter().enumerate().filter(|w| w.1 != 0.0) {
                for (p, d) in flat.iter_mut().zip(c.shape(asset, k).moves.iter().flatten()) { *p += d * w as f32; }
            }
        }
        Posed::on(asset, flat, maps, at)
    }

    /// Skin in a form of its own, on bones that stand like this.
    pub fn on(asset: &Asset, flat: Vec<f32>, maps: Vec<[f64; 9]>, at: Vec<V3>) -> Posed {
        let mut p = Posed { skin: vec![], flat, maps, at };
        p.skin = p.on_bones(asset, &p.flat);
        p
    }

    pub fn on_bones(&self, asset: &Asset, flat: &[f32]) -> Vec<f32> {
        (0..asset.vertex_count()).into_par_iter().flat_map_iter(|v| {
            let x: V3 = [0, 1, 2].map(|k| flat[3 * v + k] as f64);
            (0..4).filter(|k| asset.skin_weight[4 * v + k] > 0.0).fold([0.0; 3], |s, k| {
                let b = asset.skin_index[4 * v + k] as usize;
                add(s, scale(add(self.at[b], turn(&self.maps[b], sub(x, asset.bones[b].rest))), asset.skin_weight[4 * v + k] as f64))
            }).map(|x| x as f32)
        }).collect()
    }

    /// A move of the posed skin, as the move of the skin at rest that gives it. Where bones that
    /// point apart share a place evenly they all but flatten it, and no move at rest can lift it
    /// far. The least of the three is how much of a move is left there.
    pub fn back(&self, asset: &Asset, v: usize, by: V3) -> (V3, f64) {
        let mut m = [0.0; 9];
        for k in 0..4 { let (b, w) = (asset.skin_index[4 * v + k] as usize, asset.skin_weight[4 * v + k] as f64); for (m, x) in m.iter_mut().zip(&self.maps[b]) { *m += w * x; } }
        let cols: [V3; 3] = [0, 1, 2].map(|c| [m[3 * c], m[3 * c + 1], m[3 * c + 2]]);
        // Damped least squares: (MᵀM + e)⁻¹ Mᵀ d.
        let g = [0, 1, 2].map(|a| [0, 1, 2].map(|b| dot(cols[a], cols[b])));
        let det = |g: &[V3; 3]| dot(g[0], cross(g[1], g[2]));
        let whole = det(&g).max(0.0).sqrt();
        let damp = 0.001 + 0.1 * (1.0 - whole.min(1.0)).powi(2);
        let e = [0, 1, 2].map(|a| { let mut r = g[a]; r[a] += damp; r });
        let y = cols.map(|c| dot(c, by));
        let d = det(&e);
        let inv = [cross(e[1], e[2]), cross(e[2], e[0]), cross(e[0], e[1])];
        ([0, 1, 2].map(|a| (inv[0][a] * y[0] + inv[1][a] * y[1] + inv[2][a] * y[2]) / d), whole)
    }
}

fn turn(m: &[f64; 9], v: V3) -> V3 { [0, 1, 2].map(|r| m[r] * v[0] + m[3 + r] * v[1] + m[6 + r] * v[2]) }

/// The clay that the skin was cut from, with one joint bent. Each of its shapes turns with its bone
/// and they are blended again, so it shows the form that skin moved by its bones has lost there
/// (after implicit skinning, Vaillant and others 2013).
pub struct Clay { prims: Vec<Prim>, joins: Vec<Join>, /// How far each point of the patch lies from the clay as built.
    off: Vec<f64>, /// How much skin at rest each point stands for.
    area: Vec<f64> }

/// How far the skin that showed before a change was off the clay and is now, and the share of that
/// skin that faces into a crease now. It is measured with the rest: skin that turns away hasn't come nearer.
#[derive(Clone, Copy, Debug)]
pub struct Off { pub was: f64, pub now: f64, pub away: f64 }

impl Clay {
    /// None where the clay can't be turned in stiff pieces: at a joint inside the body, which one
    /// shape goes through, and where the patch is on more than one surface. What has another
    /// surface isn't blended with this one, so it doesn't count.
    pub fn new(asset: &Asset, patch: &Patch, bone: usize) -> Option<Clay> {
        let lay = &asset.layout;
        let shell_of = |r: u32| lay.prim_region.iter().position(|q| *q == r).and_then(|i| lay.shells.get(i)).copied().unwrap_or(0);
        let on: std::collections::BTreeSet<usize> = patch.points.iter().map(|v| asset.region[v[0]]).collect::<std::collections::BTreeSet<_>>().into_iter().map(shell_of).collect();
        let (Some(shell), 1) = (on.first().copied(), on.len()) else { return None };
        let primitives: Vec<Prim> = lay.primitives.iter().enumerate().filter(|(i, _)| lay.shells.get(*i).copied().unwrap_or(0) == shell).map(|p| p.1.clone()).collect();
        let below = |n: &str| asset.bone_index.get(n).is_some_and(|b| std::iter::successors(Some(*b), |b| asset.bones[*b].parent).any(|b| b == bone));
        let rest: Vec<V3> = patch.points.iter().map(|v| sub([0, 1, 2].map(|k| asset.positions[3 * v[0] + k] as f64), [0.0, asset.ground, 0.0])).collect();
        let turns = |p: &Prim| -> Option<bool> { match &p.owner {
            Owner::Bone(b) => Some(below(b)),
            Owner::None => Some(false),
            Owner::Weights(of) => {
                let share: Vec<f64> = rest.iter().map(|at| of(*at).iter().filter(|w| below(&w.0)).map(|w| w.1).sum()).collect();
                if share.iter().all(|s| *s < 0.01) { Some(false) } else if share.iter().all(|s| *s > 0.99) { Some(true) } else { None }
            }
        } };
        let mut moving = vec![];
        for p in &primitives { moving.push(turns(p)?); }
        if moving.iter().all(|m| *m) || !moving.iter().any(|m| *m) { return None; }
        // The blend at the root goes on past it here, so that flesh meets in a round crease.
        let joins: Vec<Join> = lay.joins.iter().map(|j| Join { floor: j.k, ..j.clone() }).collect();
        let mut c = Clay { prims: primitives, joins, off: vec![], area: vec![0.0; rest.len()] };
        for f in &patch.faces { let a = len(cross(sub(rest[f[1]], rest[f[0]]), sub(rest[f[2]], rest[f[0]]))) / 6.0; for v in f { c.area[*v] += a; } }
        c.off = { let s = staged(&c.prims, &c.joins); rest.par_iter().map(|p| joined(&s, *p)).collect() };
        // What turns is kept as it was built, and put in place by `bent`.
        for (p, m) in c.prims.iter_mut().zip(&moving) { p.tone = m.then_some(1.0); }
        Some(c)
    }

    /// With the bone turned by this about its joint.
    pub fn bent(&self, joint: V3, by: Quat) -> Clay {
        let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|a| quat_rotate(by, a));
        let prims: Vec<Prim> = self.prims.iter().map(|p| if p.tone.is_some() { p.clone().rotated_about(joint, axes) } else { p.clone() }).collect();
        let joins = self.joins.iter().map(|j| {
            let with = self.prims.iter().any(|p| p.group == j.group && p.tone.is_some()) && self.prims.iter().filter(|p| p.group == j.group).all(|p| p.tone.is_some());
            if with { Join { root: add(joint, quat_rotate(by, sub(j.root, joint))), axis: quat_rotate(by, j.axis), ..j.clone() } } else { j.clone() }
        }).collect();
        Clay { prims, joins, off: self.off.clone(), area: self.area.clone() }
    }

    /// For each point of the patch: the way out of the clay, how far out it lies, and how much
    /// that matters. In a crease the skin faces other skin and the clay has no surface there.
    pub fn lies(&self, p: &[V3], normals: &[V3], ground: f64) -> Vec<(V3, f64, f64)> {
        let s = staged(&self.prims, &self.joins);
        (0..p.len()).into_par_iter().map(|i| {
            let at = sub(p[i], [0.0, ground, 0.0]);
            const E: f64 = 1e-4;
            let f = joined(&s, at);
            let g = [0, 1, 2].map(|k| { let (mut a, mut b) = (at, at); a[k] += E; b[k] -= E; (joined(&s, a) - joined(&s, b)) / (2.0 * E) });
            let steep = len(g).max(1e-6);
            let way = scale(g, 1.0 / steep);
            (way, (f - self.off[i]) / steep.max(0.3), smoothstep(0.5, 0.9, dot(way, normals[i])))
        }).collect()
    }

    /// How far off the clay the skin is that shows in `was`, there and in `now`, leaving out the worst
    /// twentieth of it. None if none of it shows.
    pub fn off(&self, patch: &Patch, was: &[V3], now: &[V3], ground: f64) -> Option<Off> {
        let [was, now] = [was, now].map(|p| self.lies(p, &patch.normals(p), ground));
        let on: Vec<usize> = (0..was.len()).filter(|i| patch.free[*i] > 0.5 && was[*i].2 > 0.5).collect();
        let all: f64 = on.iter().map(|i| self.area[*i]).sum();
        if all <= 0.0 { return None; }
        let most = |l: &[(V3, f64, f64)]| {
            let mut d: Vec<(f64, f64)> = on.iter().map(|i| (l[*i].1.abs(), self.area[*i])).collect();
            d.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut sum = 0.0;
            d.iter().find(|x| { sum += x.1; sum >= 0.95 * all }).or(d.last()).unwrap().0
        };
        Some(Off { was: most(&was), now: most(&now), away: on.iter().filter(|i| now[**i].2 <= 0.5).map(|i| self.area[*i]).sum::<f64>() / all + 0.0 })
    }

    /// How much of each point of the patch shows: skin in a crease is left to itself.
    pub fn shows(&self, patch: &Patch, p: &[V3], ground: f64) -> Vec<f64> {
        self.lies(p, &patch.normals(p), ground).into_iter().map(|l| l.2).collect()
    }
}

/// The turn that fits `a` best, from a turn near it (Müller and others, 2016).
fn fit(a: &[V3; 3], mut q: Quat) -> Quat {
    for _ in 0..4 {
        let r = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|x| quat_rotate(q, x));
        let w = (0..3).fold([0.0; 3], |w, k| add(w, cross(r[k], a[k])));
        let w = scale(w, 1.0 / ((0..3).map(|k| dot(r[k], a[k])).sum::<f64>().abs() + 1e-12));
        let by = len(w);
        if by < 1e-7 { break; }
        q = quat_normalize(quat_mul(quat_axis_angle(scale(w, 1.0 / by), by), q));
    }
    q
}

/// How hard skin round a joint is held where its bones put it, against one of the places next
/// to it. Without it a crease opens into a notch, which presses the skin least but thins the limb.
const TETHER: f64 = 0.05;

/// Where the patch should lie, looked for from `start`. `joint` is where the bones it wraps meet, at
/// rest and posed. `seat` is how deep each point is in other skin as built, which it may stay.
/// Where the `clay` shows, the skin lies on it and slides over it. With `form` that is all that is
/// asked, and skin may go on into skin as far as its bones take it.
pub fn settle(patch: &Patch, pose: &Posed, joint: Option<(V3, V3)>, seat: &[f64], clay: Option<(&Clay, f64)>, form: bool, start: Vec<V3>) -> Vec<V3> {
    let (rest, was) = (patch.take(&pose.flat), patch.take(&pose.skin));
    let mut p = start;
    let n = p.len();
    let mut q: Vec<Quat> = vec![[0.0, 0.0, 0.0, 1.0]; n];
    let size = { let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]); for p in &rest { for k in 0..3 { lo[k] = lo[k].min(p[k]); hi[k] = hi[k].max(p[k]); } } len(sub(hi, lo)) };
    let edge = patch.near.iter().enumerate().flat_map(|(i, l)| l.iter().map(move |j| (i, *j))).map(|(i, j)| len(sub(rest[i], rest[j]))).sum::<f64>() / patch.near.iter().map(Vec::len).sum::<usize>().max(1) as f64;
    let wanted = joint.map(|(r, _)| patch.holds(&rest, r));
    let mut stops: Vec<Option<(V3, V3)>> = vec![None; n];
    let fixed = patch.fixed(&pose.skin);
    let mut on: Vec<(V3, f64, f64)> = vec![];
    for round in 0..240 {
        if round % 2 == 0 {
            q = (0..n).into_par_iter().map(|i| {
                let mut a = [[0.0; 3]; 3];
                for &j in &patch.near[i] { let (r, d) = (sub(rest[i], rest[j]), sub(p[i], p[j])); for k in 0..3 { a[k] = add(a[k], scale(d, r[k])); } }
                fit(&a, q[i])
            }).collect();
        }
        if !form && round % 12 == 0 && (round >= 24 || joint.is_none()) {
            let nrm = patch.normals(&p);
            let margin = 0.25 * edge;
            stops = patch.sunk(&fixed, &p, &nrm, 0.5 * size, margin).into_iter().enumerate().map(|(i, h)| h.map(|h| h - seat[i]).filter(|h| seat[i] == 0.0 || *h > 0.0).map(|h| (sub(p[i], scale(nrm[i], 0.5 * h)), nrm[i]))).collect();
        }
        if let Some((c, ground)) = clay.filter(|_| round % 6 == 0) {
            let l = c.lies(&p, &patch.normals(&p), ground);
            let much = patch.even(l.iter().map(|l| [l.2, 0.0, 0.0]).collect(), 2);
            on = l.into_iter().zip(much).zip(&p).map(|(((way, off, _), much), at)| (way, dot(way, *at) - off, much[0])).collect();
        }
        let mut most: f64 = 0.0;
        for i in 0..n {
            if patch.free[i] <= 0.0 { continue; }
            let hold = (1.0 / patch.free[i] - 1.0) * 2.0 + if joint.is_some() { TETHER } else { 0.0 };
            let mut to = scale(was[i], hold);
            for &j in &patch.near[i] {
                let r = sub(rest[i], rest[j]);
                to = add(to, add(p[j], scale(add(quat_rotate(q[i], r), quat_rotate(q[j], r)), 0.5)));
            }
            let to = scale(to, 1.0 / (patch.near[i].len() as f64 + hold));
            let mut next = add(p[i], scale(sub(to, p[i]), 1.5));
            if let Some((way, to, much)) = on.get(i) { next = add(next, scale(*way, (to - dot(next, *way)) * much * patch.free[i])); }
            if let Some((o, n)) = stops[i] { let over = dot(sub(next, o), n); if over > 0.0 { next = sub(next, scale(n, over)); } }
            most = most.max(len(sub(next, p[i])));
            p[i] = next;
        }
        if let (Some(v), Some((_, m))) = (wanted, joint) {
            let nrm = patch.normals(&p);
            let mut area = vec![0.0; n];
            for f in &patch.faces { let a = len(cross(sub(p[f[1]], p[f[0]]), sub(p[f[2]], p[f[0]]))) / 6.0; for v in f { area[*v] += a; } }
            let all: f64 = (0..n).filter(|i| stops[*i].is_none()).map(|i| area[i] * patch.free[i]).sum();
            let by = ((v - patch.holds(&p, m)) / 6.0 / all.max(1e-30)).clamp(-0.02 * edge, 0.02 * edge);
            for i in (0..n).filter(|i| stops[*i].is_none()) { p[i] = add(p[i], scale(nrm[i], by * patch.free[i] * (1.0 - on.get(i).map_or(0.0, |c| c.2)))); }
        }
        if round > 60 && most < 1e-3 * edge { break; }
    }
    p
}

/// How the patch looks at `p`: the most that skin is pressed together and pulled out, leaving
/// out the worst hundredth, how far it is into skin, and its volume, as shares of rest.
#[derive(Clone, Copy, Debug)]
pub struct Wear { pub pressed: f64, pub pulled: f64, pub into: f64, /// The deepest that any one point is, held or not.
    pub deepest: f64, /// The share of it, by area, that faces against the skin round it.
    pub folded: f64, pub volume: f64 }

/// What is not for a mend to answer for: how deep each point is in other skin without it, and
/// the faces that are pressed or pulled out of shape without it. What goes deeper is its own.
#[derive(Clone)]
pub struct Without { pub points: Vec<f64>, pub faces: Vec<bool> }

impl Without {
    /// By how the skin lies with everything as in `posed` but for the joint in question.
    pub fn new(patch: &Patch, asset: &Asset, posed: &[f32]) -> Without {
        let (rest, p) = (patch.take(&asset.positions), patch.take(posed));
        Without { points: patch.sits(posed), faces: patch.faces.iter().map(|f| strain(f, &rest, &p).is_none_or(|x| x.0 < 0.7 || x.1 > 1.3)).collect() }
    }
}

/// How much of its area a face keeps, how far it is pulled out in its worst direction, and
/// twice its area at rest. None for a sliver, which says how it was cut and not how skin goes.
fn strain(f: &[usize; 3], rest: &[V3], p: &[V3]) -> Option<(f64, f64, f64)> {
    let ([a, b, c], [x, y, z]) = (f.map(|v| rest[v]), f.map(|v| p[v]));
    let (u, v, s, t) = (sub(b, a), sub(c, a), sub(y, x), sub(z, x));
    let whole = len(cross(u, v));
    if whole <= 0.015 * dot(u, u).max(dot(v, v)) { return None; }
    let (uu, uv, vv) = (dot(u, u), dot(u, v), dot(v, v));
    let k = 1.0 / (whole * whole);
    let trace = k * (vv * dot(s, s) - 2.0 * uv * dot(s, t) + uu * dot(t, t));
    let area = len(cross(s, t)) / whole;
    Some((area, (0.5 * (trace + (trace * trace - 4.0 * area * area).max(0.0).sqrt())).sqrt(), whole))
}

/// With `form`, how far it is into skin goes by the skin that is free, and leaves out the worst
/// hundredth of that too: a point at the rim or in a crease says nothing of what shows.
pub fn wear(patch: &Patch, pose: &Posed, p: &[V3], joint: Option<(V3, V3)>, without: &Without, form: bool) -> Wear {
    let rest = patch.take(&pose.flat);
    let n = patch.normals(p);
    let mut folded = 0.0;
    let mut all: Vec<(f64, f64, f64)> = patch.faces.iter().zip(&without.faces).filter(|x| !x.1).filter_map(|(f, _)| {
        let s = strain(f, &rest, p)?;
        let way = cross(sub(p[f[1]], p[f[0]]), sub(p[f[2]], p[f[0]]));
        if dot(way, f.iter().fold([0.0; 3], |s, v| add(s, n[*v]))) < 0.0 { folded += s.2; }
        Some(s)
    }).collect();
    let total: f64 = all.iter().map(|x| x.2).sum();
    let mut worst = |by: &dyn Fn(&(f64, f64, f64)) -> f64| { all.sort_by(|a, b| by(a).total_cmp(&by(b))); let mut sum = 0.0; all.iter().find(|x| { sum += x.2; sum > 0.01 * total }).map_or(1.0, |x| by(x).abs()) };
    let (pressed, pulled) = (worst(&|x| x.0), worst(&|x| -x.1));
    let deep: Vec<f64> = patch.depths(&pose.skin, p).into_iter().zip(&without.points).map(|(d, s)| (d - s).max(0.0)).collect();
    let deepest = deep.iter().copied().fold(0.0, f64::max);
    let into = if form {
        let mut area = vec![0.0; p.len()];
        for f in &patch.faces { let a = len(cross(sub(rest[f[1]], rest[f[0]]), sub(rest[f[2]], rest[f[0]]))); for v in f { area[*v] += a; } }
        let mut l: Vec<(f64, f64)> = deep.iter().zip(area).zip(&patch.free).filter(|x| *x.1 > 0.5).map(|x| (*x.0.0, x.0.1)).collect();
        l.sort_by(|a, b| b.0.total_cmp(&a.0));
        let all: f64 = l.iter().map(|x| x.1).sum();
        let mut sum = 0.0;
        l.iter().find(|x| { sum += x.1; sum > 0.01 * all }).map_or(0.0, |x| x.0)
    } else { deepest };
    Wear { pressed, pulled, into, deepest, folded: folded / total.max(1e-30),
        volume: joint.map_or(1.0, |(r, m)| patch.holds(p, m) / patch.holds(&rest, r)) }
}

/// Rest vertices of newly turned faces, evaluated with exactly the
/// face/normal rule used by wear; keep only new folds, not old creases.
pub fn new_fold_vertices(patch:&Patch,flat:&[f32],before:&[f32],after:&[f32],without:&Without)->Vec<usize>{
    let rest=patch.take(flat);let a=patch.take(before);let b=patch.take(after);
    let an=patch.normals(&a);let bn=patch.normals(&b);
    let folded=|f:&[usize;3],p:&[V3],n:&[V3]|
        dot(cross(sub(p[f[1]],p[f[0]]),sub(p[f[2]],p[f[0]])),f.iter().fold([0.;3],|s,v|add(s,n[*v])))<0.;
    patch.faces.iter().zip(&without.faces).filter(|(f,d)|!**d&&strain(f,&rest,&b).is_some()&&!folded(f,&a,&an)&&folded(f,&b,&bn))
        .flat_map(|(f,_)|f.iter().flat_map(|i|patch.points[*i].iter().copied())).collect()
}

/// A place in the patch that has no like on the other side of the middle: skin that lies `within`
/// of its mirror image, and is as free to move. What is protected or carries a part on one side
/// only is not alike. `matter` is how much a shape moves each point: the skin is never cut quite
/// the same on both sides, so a twentieth of that may differ.
pub fn unlike(asset: &Asset, patch: &Patch, there: &[f64], matter: &[f64], within: f64) -> Option<V3> {
    let near: Vec<u32> = asset.indices.chunks_exact(3).filter(|f| f.iter().any(|v| there[*v as usize] > 0.0)).flatten().copied().collect();
    let first = |i: usize| -> V3 { let v = patch.points[i][0]; [0, 1, 2].map(|k| asset.positions[3 * v + k] as f64) };
    let moved: Vec<usize> = (0..patch.points.len()).filter(|i| patch.free[*i] > 0.1).collect();
    if near.is_empty() { return moved.first().map(|i| first(*i)); }
    let skin = Bvh::new(&asset.positions, &near);
    // What is only free over there has no like here either.
    let own: Vec<u32> = patch.faces.iter().flatten().map(|i| *i as u32).collect();
    let mine = Bvh::new(&(0..patch.points.len()).flat_map(|i| first(i).map(|x| x as f32)).collect::<Vec<_>>(), &own);
    let free: Vec<usize> = (0..there.len()).filter(|v| there[*v] > 0.25).collect();
    let alone: Vec<usize> = free.par_iter().copied().filter(|&v| {
        let p = [0, 1, 2].map(|k| asset.positions[3 * v + k] as f64);
        mine.closest([-p[0], p[1], p[2]], within, |_, _| true).is_none_or(|h| mine.face(h.face).iter().all(|i| patch.free[*i as usize] < there[v] - 0.25))
    }).collect();
    if 20 * alone.len() > free.len() { let v = alone[alone.len() / 2]; return Some([0, 1, 2].map(|k| asset.positions[3 * v + k] as f64 * if k == 0 { -1.0 } else { 1.0 })); }
    let odd: Vec<usize> = moved.par_iter().copied().filter(|&i| {
        let p = first(i);
        let Some(h) = skin.closest([-p[0], p[1], p[2]], within, |_, _| true) else { return true };
        let (lo, hi) = skin.face(h.face).iter().fold((f64::MAX, f64::MIN), |s, v| (s.0.min(there[*v as usize]), s.1.max(there[*v as usize])));
        patch.free[i] < lo - 0.25 || patch.free[i] > hi + 0.25
    }).collect();
    let sum = |l: &[usize]| l.iter().map(|i| matter[*i]).sum::<f64>();
    (sum(&odd) > 0.05 * sum(&moved)).then(|| first(odd.into_iter().max_by(|a, b| matter[*a].total_cmp(&matter[*b])).unwrap()))
}

/// How free the skin is around `bone`: where it shares a place with the bone above it, and
/// less and less for as far again.
pub fn around_joint(asset: &Asset, bone: usize) -> (Vec<f64>, Vec<f64>) {
    let below: Vec<bool> = (0..asset.bones.len()).map(|b| std::iter::successors(Some(b), |b| asset.bones[*b].parent).any(|b| b == bone)).collect();
    let share: Vec<f64> = (0..asset.vertex_count()).map(|v| (0..4).filter(|k| below[asset.skin_index[4 * v + k] as usize]).map(|k| asset.skin_weight[4 * v + k] as f64).sum()).collect();
    let at = |v: usize| -> V3 { [0, 1, 2].map(|k| asset.positions[3 * v + k] as f64) };
    let joint = asset.bones[bone].rest;
    // Fingers and the like share it too, further down: only what lies nearest to this joint counts.
    let own: Vec<usize> = (0..share.len()).filter(|&v| share[v] > 0.05 && share[v] < 0.95 && {
        let d = len(sub(at(v), joint)); asset.bones.iter().enumerate().all(|(b, x)| b == bone || !below[b] || len(sub(at(v), x.rest)) >= d) }).collect();
    let mut thick: Vec<f64> = own.iter().filter(|v| (share[**v] - 0.5).abs() < 0.25).map(|v| len(sub(at(*v), joint))).collect();
    thick.sort_by(f64::total_cmp);
    let Some(&thick) = thick.get(thick.len() / 2) else { return (vec![0.0; share.len()], vec![0.0; share.len()]) };
    let far = along(asset, &own, thick);
    // Skin that hangs on other bones is left to their joints.
    let parent = asset.bones[bone].parent;
    // A limb that glides hangs from a bone of its own, which took its skin from those of the body.
    let above: Vec<usize> = parent.into_iter().chain(asset.lent.iter().filter(|l| Some(l.to as usize) == parent).map(|l| l.from as usize)).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    let two: Vec<f64> = (0..share.len()).map(|v| (0..4).filter(|k| { let b = asset.skin_index[4 * v + k] as usize; below[b] || above.contains(&b) }).map(|k| asset.skin_weight[4 * v + k] as f64).sum()).collect();
    ((0..share.len()).map(|v| (1.0 - smoothstep(0.3 * thick, thick, far[v])) * smoothstep(0.5, 1.0, two[v])).collect(), two)
}

/// How far each vertex is from the nearest of `from`, along the skin, as what is near by may
/// belong to something else. Past `most` it isn't looked for.
pub fn along(asset: &Asset, from: &[usize], most: f64) -> Vec<f64> {
    let at = |v: usize| -> V3 { [0, 1, 2].map(|k| asset.positions[3 * v + k] as f64) };
    let n = asset.vertex_count();
    let mut near = vec![vec![]; n];
    let mut twins: HashMap<[u32; 3], usize> = HashMap::new();
    for v in 0..n { let first = *twins.entry([0, 1, 2].map(|k| asset.positions[3 * v + k].to_bits())).or_insert(v); if first != v { near[v].push(first); near[first].push(v); } }
    for f in asset.indices.chunks_exact(3) { for k in 0..3 { let (a, b) = (f[k] as usize, f[(k + 1) % 3] as usize); near[a].push(b); near[b].push(a); } }
    let mut far = vec![f64::INFINITY; n];
    let mut open: std::collections::BTreeSet<(u64, usize)> = from.iter().map(|v| (0, *v)).collect();
    for v in from { far[*v] = 0.0; }
    while let Some((_, v)) = open.pop_first() {
        for &u in &near[v] { let d = far[v] + len(sub(at(u), at(v))); if d < far[u] && d < most { far[u] = d; open.insert(((d * 1e9) as u64, u)); } }
    }
    far
}

/// The skin of both sides that is in the other at each of these times, and how much deeper it
/// is at most than it was built.
/// `side` is 1 or 2 for each vertex, and 0 for the rest.
pub fn meeting(asset: &Asset, clip: &Clip, times: &[f64], side: &[u8], enough: f64) -> Vec<(Vec<usize>, f64)> {
    let own = side.to_vec();
    let free: Vec<f64> = side.iter().map(|s| (*s > 0) as u8 as f64).collect();
    let all = Patch::new(asset, &free, move |a, b| own[a] + own[b] == 3 && own[a] != 0 && own[b] != 0);
    let still = all.seat(asset);
    times.par_iter().map(|t| {
        let posed = posed_skin(asset, Some(clip), *t).0;
        let at = all.take(&posed);
        let size = 0.5 * at.iter().map(|x| len(sub(*x, at[0]))).fold(0.0, f64::max);
        let deep = all.sunk(&all.fixed(&posed), &at, &all.normals(&at), size, 0.0);
        let on: Vec<(usize, f64)> = deep.into_iter().enumerate().filter_map(|(i, d)| Some((i, d? - still[i]))).filter(|(_, d)| *d > enough).collect();
        (on.iter().flat_map(|(i, _)| all.points[*i].iter().copied()).collect(), on.iter().map(|x| x.1).fold(0.0, f64::max))
    }).collect()
}

/// The best few places that give `goal`, the move of each point of the skin at rest, and the most
/// that any point is off. More places are taken until it is off by less than `within`.
pub fn places(skin: &[(V3, V3)], goal: &[V3], within: f64, most: usize) -> (Moves, f64) {
    let widest = goal.iter().map(|g| len(*g)).fold(0.0, f64::max);
    let moved: Vec<usize> = (0..goal.len()).filter(|i| len(goal[*i]) > 0.03 * widest).collect();
    let size = { let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]); for i in &moved { for k in 0..3 { lo[k] = lo[k].min(skin[*i].0[k]); hi[k] = hi[k].max(skin[*i].0[k]); } } len(sub(hi, lo)) };
    let mut best: Option<(Moves, f64)> = None;
    for reach in [0.45, 0.32, 0.23, 0.16, 0.115, 0.08].map(|r| r * size) {
        // Spread evenly, the furthest from the others first, also over the rim that stays.
        let there: Vec<usize> = (0..goal.len()).filter(|i| moved.iter().any(|m| len(sub(skin[*m].0, skin[*i].0)) < 0.6 * reach)).collect();
        let mut picked = vec![(0..goal.len()).max_by(|a, b| len(goal[*a]).total_cmp(&len(goal[*b]))).unwrap()];
        let apart = |a: usize, b: usize| len(sub(skin[a].0, skin[b].0)) * (1.0 + 0.5 * (1.0 - dot(skin[a].1, skin[b].1)));
        let mut far: Vec<f64> = there.iter().map(|i| apart(*i, picked[0])).collect();
        while picked.len() <= most {
            let Some((k, d)) = far.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)) else { break };
            if d < 0.5 * reach { break; }
            picked.push(there[k]);
            for (f, i) in far.iter_mut().zip(&there) { *f = f.min(apart(*i, there[k])); }
        }
        if picked.len() > most { break; }
        let mut m = Moves { at: picked.iter().map(|i| [skin[*i].0, goal[*i]]).collect(), reach, firm: vec![] };
        // What a mix of places gives falls short of each, so each is sent on by what is missing round it.
        let shares: Vec<Vec<(usize, f64)>> = skin.par_iter().map(|(p, n)| picked.iter().enumerate().map(|(k, i)| (k, m.share(skin[*i].0, skin[*i].1, *p, *n))).filter(|x| x.1 > 0.0).collect()).collect();
        let give = |m: &Moves| -> Vec<V3> { shares.par_iter().map(|s| { let all: f64 = s.iter().map(|x| x.1).sum(); scale(s.iter().fold([0.0; 3], |v, (k, w)| add(v, scale(m.at[*k][1], *w))), 1.0 / all.max(0.3)) }).collect() };
        for _ in 0..30 {
            let now = give(&m);
            let mut sum = vec![([0.0; 3], 0.0); picked.len()];
            for (i, s) in shares.iter().enumerate() { let miss = sub(goal[i], now[i]); for (k, w) in s { let w = w * w; sum[*k].0 = add(sum[*k].0, scale(miss, w)); sum[*k].1 += w; } }
            for (at, (s, w)) in m.at.iter_mut().zip(sum) { if w > 0.0 { at[1] = add(at[1], scale(s, 1.0 / w)); } }
        }
        for row in &mut m.at { for v in row { *v = v.map(|x| round_dp(x, 5)); } }
        m.reach = round_dp(m.reach, 5);
        let off = give(&m).iter().zip(goal).map(|(a, b)| len(sub(*a, *b))).fold(0.0, f64::max);
        if best.as_ref().is_none_or(|b| off < b.1) { best = Some((m, off)); }
        if off <= within { break; }
    }
    best.unwrap()
}

/// How a bend is shared out: each step's share of the turn at which it starts and is all on.
/// `at` is what each even step of the turn needs, from none. As few as come within `within`.
pub fn steps(at: &[Vec<V3>], within: f64, most: usize) -> (Vec<usize>, f64) {
    let n = at.len() - 1;
    let off = |knots: &[usize]| -> f64 {
        (0..=n).into_par_iter().map(|k| {
            let i = knots.partition_point(|x| *x <= k);
            let (a, b) = if i == 0 { return at[k].iter().map(|v| len(*v)).fold(0.0, f64::max) } else if i == knots.len() { return 0.0 } else { (knots[i - 1], knots[i]) };
            let x = (k - a) as f64 / (b - a) as f64;
            let from = |i: usize| if a == knots[0] { [0.0; 3] } else { at[a][i] };
            (0..at[k].len()).map(|i| len(sub(at[k][i], lerp3(from(i), at[b][i], x)))).fold(0.0, f64::max)
        }).reduce(|| 0.0, f64::max)
    };
    let mut best = (vec![0, n], f64::INFINITY);
    for count in 1..=most.min(n) {
        // Every way to set the inner ends; the last is the whole turn.
        let mut ways: Vec<Vec<usize>> = (0..n).map(|k| vec![k]).collect();
        for _ in 1..count { ways = ways.into_iter().flat_map(|w| (w[w.len() - 1] + 1..n).map(move |k| { let mut w = w.clone(); w.push(k); w })).collect(); }
        for mut w in ways { w.push(n); let o = off(&w); if o < best.1 { best = (w, o); } }
        if best.1 <= within { break; }
    }
    best
}
