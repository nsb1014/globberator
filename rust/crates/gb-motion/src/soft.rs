//! Presses in the recipe's soft skin where another part of a finished clip goes into
//! it, and lets what is pressed in come out beside it.
//!
//! Every key is worked out from the pose alone, for everything that presses at once.
//! From each place on the skin it looks along the way the skin faces for the lowest
//! face that presses on it, and puts the skin there. The skin around is drawn in with it.
//! The volume that this takes then goes to the skin near by, as far as there is room.
//!
//! A file can't hold a shape for each key, so a few keys' own dents are picked, and all the
//! others are made of those. Each is an ordinary shape on the skin at rest.
use crate::clip::Clip;
use crate::contact::Point;
use crate::skinning::{pose_at, posed_point};
use gb_core::{bvh::Bvh, math::*};
use gb_rig::{asset::Shape, soft::Soft, Asset};
use rayon::prelude::*;
use serde_json::{json, Value};
use std::sync::Arc;

struct Area<'a> {
    soft: &'a Soft,
    points: Vec<Point>,
    /// How much each place answers to what is on it: 0 right beside its joint, where a part
    /// that presses is one skin with what it presses.
    ask: Vec<f64>,
    /// The places within the edge of each, and how much of its dent they share.
    around: Vec<Vec<(u32, f32)>>,
    /// Where what is pressed in is gathered, and how it goes from there to each place.
    gather: Vec<Vec<(u32, f32)>>,
    pools: usize,
    /// The skin that can be in the way, and which of its faces press.
    others: Vec<Point>,
    faces: Vec<([u32; 3], bool)>,
    regions: Vec<u32>,
    /// The faces that move with the soft skin by its places, to measure its volume. Those at
    /// its rim have places of their own, which come after and stay.
    own: Vec<[u32; 3]>,
    rim: Vec<Point>,
}

impl Area<'_> {
    /// By area and distance, and not by which places share an edge: that would show the mesh.
    fn smooth(&self, x: &[f64]) -> Vec<f64> {
        let (mut sum, mut all) = (vec![0.0; x.len()], vec![0.0; x.len()]);
        for ((near, p), x) in self.around.iter().zip(self.soft.skin.iter()).zip(x) { for (j, k) in near { let w = p.area * *k as f64; sum[*j as usize] += w * x; all[*j as usize] += w; } }
        sum.iter().zip(&all).map(|(s, a)| if *a > 0.0 { s / a } else { 0.0 }).collect()
    }
}

pub struct Softs<'a> { asset: &'a Asset, areas: Vec<Area<'a>>, rest: Vec<V3>, enough: f64 }

/// What one key asks for: how far each place has to go in, by what, and how far it may swell.
struct Ask { need: Vec<f64>, by: Vec<u32>, room: Vec<f64>, touches: bool }

/// What a clip does to an area: how far each place goes out, less than 0 for in, at each key.
struct Pressed { asks: Vec<Ask>, moves: Vec<Vec<f32>>, lost: Vec<f64>, round: usize }

/// The most shapes that an area may have, over all clips built together.
const SHAPES: usize = 24;

impl<'a> Softs<'a> {
    pub fn new(asset: &'a Asset) -> Self {
        let rest: Vec<V3> = asset.bones.iter().map(|b| b.rest).collect();
        let place = |v: usize| [0, 1, 2].map(|k| asset.positions[3 * v + k] as f64);
        let faces: Vec<[u32; 3]> = if asset.layout.soft.is_empty() { vec![] } else { asset.indices.chunks_exact(3).map(|f| [f[0], f[1], f[2]]).collect() };
        let height = { let y = asset.positions.iter().skip(1).step_by(3); y.clone().copied().fold(f32::MIN, f32::max) - y.copied().fold(f32::MAX, f32::min) } as f64;
        let areas = asset.layout.soft.iter().filter(|s| !s.skin.is_empty()).map(|soft| {
            let skin = &soft.skin;
            let presses = |v: u32| soft.by.contains(&asset.region[v as usize]);
            let mut joined: Vec<V3> = faces.iter().filter(|f| f.iter().any(|v| presses(*v)) && !f.iter().all(|v| presses(*v))).flatten().map(|v| place(*v as usize)).collect();
            let step = (joined.len() / 256).max(1);
            joined = joined.into_iter().step_by(step).collect();
            let ask = skin.par_iter().map(|p| { let at = place(p.vertex); smoothstep(0.3 * soft.depth, 1.2 * soft.depth, joined.iter().map(|q| len(sub(*q, at))).fold(f64::INFINITY, f64::min)) }).collect();
            // Over the skin, and not through the body to the other side.
            let around = skin.par_iter().enumerate().map(|(i, p)| {
                if p.deep <= 0.0 { return vec![]; }
                let (at, mut seen, mut todo) = (place(p.vertex), std::collections::HashSet::from([i as u32]), vec![i as u32]);
                let mut out = vec![];
                while let Some(j) = todo.pop() {
                    let q = &skin[j as usize];
                    let r = len(sub(place(q.vertex), at)) / soft.edge;
                    if r >= 1.0 || dot(q.out, p.out) < -0.2 { continue; }
                    out.push((j, ((1.0 - r * r).powi(2)) as f32));
                    for u in &q.near { if seen.insert(*u) { todo.push(*u); } }
                }
                out
            }).collect();
            // Pools half a spread apart are close enough for a swelling that wide.
            let mut pools: Vec<usize> = vec![];
            let mut far = vec![f64::INFINITY; skin.len()];
            loop {
                let Some((i, d)) = far.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0))) else { break };
                if d < 0.5 * soft.spread || pools.len() == 400 { break; }
                pools.push(i);
                let at = place(skin[i].vertex);
                for (f, p) in far.iter_mut().zip(skin.iter()) { *f = f.min(len(sub(place(p.vertex), at))); }
            }
            let gather: Vec<Vec<(u32, f32)>> = skin.par_iter().map(|p| { let at = place(p.vertex); pools.iter().enumerate().filter_map(|(k, &i)| {
                let r = len(sub(place(skin[i].vertex), at)) / soft.spread;
                (r < 1.5 && dot(skin[i].out, p.out) > -0.2).then(|| (k as u32, (-2.0 * r * r).exp() as f32))
            }).collect() }).collect();
            let home: std::collections::BTreeSet<u32> = skin.iter().map(|p| asset.region[p.vertex]).collect();
            let some: Vec<([u32; 3], bool)> = faces.iter().filter(|f| f.iter().all(|v| !home.contains(&asset.region[*v as usize]) || presses(*v))).map(|f| (*f, f.iter().all(|v| presses(*v)))).collect();
            let mut index = vec![u32::MAX; asset.vertex_count()];
            let mut others = vec![];
            let regions = some.iter().map(|f| asset.region[f.0[0] as usize]).collect();
            let some = some.into_iter().map(|(f, p)| (f.map(|v| { let i = &mut index[v as usize]; if *i == u32::MAX { *i = others.len() as u32; others.push(Point::of(asset, v as usize, 0.0)); } *i }), p)).collect();
            index.fill(u32::MAX);
            for (i, p) in skin.iter().enumerate() { index[p.vertex] = i as u32; }
            let mut rim = vec![];
            let own = faces.iter().filter(|f| f.iter().any(|v| (index[*v as usize] as usize) < skin.len())).copied().collect::<Vec<_>>().into_iter().map(|f| f.map(|v| {
                let i = &mut index[v as usize]; if *i == u32::MAX { *i = (skin.len() + rim.len()) as u32; rim.push(Point::of(asset, v as usize, 0.0)); } *i
            })).collect();
            Area { soft, points: skin.iter().map(|p| Point::of(asset, p.vertex, 0.0)).collect(), ask, around, gather, pools: pools.len(), others, faces: some, regions, own, rim }
        }).collect();
        let mut all = Softs { asset, areas, rest, enough: 1e-3 * height };
        // What is in the skin already as it is built isn't pressed there by a clip.
        let id = vec![[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]; all.rest.len()];
        let still: Vec<Ask> = all.areas.iter().map(|a| all.ask(a, &id, &all.rest, &[])).collect();
        for (a, s) in all.areas.iter_mut().zip(still) { for (x, n) in a.ask.iter_mut().zip(s.need) { if n > all.enough { *x = 0.0; } } }
        all
    }

    /// A place as it is posed, with the shapes that are on.
    fn posed(&self, p: &Point, wm: &[[f64; 9]], wp: &[V3], on: &[(&Shape, f64)]) -> (V3, V3) {
        if on.is_empty() { return posed_point(p, wm, wp, &self.rest); }
        let sum = |of: &dyn Fn(&Shape) -> [f32; 3], base: V3| on.iter().fold(base, |s, (k, w)| add(s, scale(of(k).map(|x| x as f64), *w)));
        let moved = Point { rest: sum(&|k| k.moves[p.vertex], p.rest), normal: sum(&|k| k.normals[p.vertex], p.normal), ..p.clone() };
        posed_point(&moved, wm, wp, &self.rest)
    }

    fn ask(&self, a: &Area, wm: &[[f64; 9]], wp: &[V3], on: &[(&Shape, f64)]) -> Ask {
        let n = a.points.len();
        let mut out = Ask { need: vec![0.0; n], by: vec![0; n], room: vec![f64::INFINITY; n], touches: false };
        let depth = a.soft.depth;
        // Up to here above the skin, and down to here below it.
        let (up, down) = (1.5 * depth, 4.0 * depth);
        let at: Vec<V3> = a.others.iter().map(|p| self.posed(p, wm, wp, on).0).collect();
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for (f, _) in a.faces.iter().filter(|f| f.1) { for v in f { for k in 0..3 { let x = at[*v as usize][k]; lo[k] = lo[k].min(x); hi[k] = hi[k].max(x); } } }
        let within = |p: &V3, by: f64| (0..3).all(|k| p[k] > lo[k] - by && p[k] < hi[k] + by);
        // Only skin near what presses can be pressed, and swell by enough to need its room known.
        let wide = down + a.soft.edge + 1.5 * a.soft.spread;
        let skin: Vec<Option<(V3, V3)>> = a.points.iter().map(|p| { let s = self.posed(p, wm, wp, on); within(&s.0, wide).then_some(s) }).collect();
        let (mut keep, mut flat, mut idx, mut own) = (vec![], Vec::with_capacity(3 * at.len()), vec![], vec![]);
        for p in &at { flat.extend(p.map(|x| x as f32)); }
        for (i, (f, p)) in a.faces.iter().enumerate() { if f.iter().any(|v| within(&at[*v as usize], wide + down)) { keep.push(i); idx.extend(f); if *p { own.extend(f); } } }
        if own.is_empty() || skin.iter().all(Option::is_none) { return out; }
        let (tree, presses) = (Bvh::new(&flat, &idx), Bvh::new(&flat, &own));
        let nearest = |p: V3| presses.closest(p, up + down, |_, _| true).map_or(down, |h| h.t);
        for (i, s) in skin.iter().enumerate() {
            let Some((p, n)) = s else { continue };
            let (from, way) = (add(*p, scale(*n, up)), scale(*n, -1.0));
            let comes_out = |f: usize| { let [x, y, z] = a.faces[keep[f]].0.map(|v| at[v as usize]); dot(cross(sub(y, x), sub(z, x)), *n) < 0.0 };
            // Whatever is above it, it may swell no further than that.
            let Some(first) = tree.raycast(from, way, 0.0, up + down) else { continue };
            if first.t < up { out.room[i] = up - first.t; }
            if !within(p, down) || a.ask[i] == 0.0 { continue; }
            // The skin has to be where the lowest of what presses comes out again.
            // One that is only met further in than the skin can go is on the body's other side.
            // A limb is open where it joins the body, so from inside the body it can be left without
            // being entered. Then the skin is in it only if it is left the other way as well.
            let (mut need, mut near, mut inside, mut last, mut entered) = (None, 0.0, None, 0.0, false);
            let around = |x: V3| tree.raycast_on(x, *n, 1e-6, 20.0 * depth, |f| a.faces[keep[f]].1).is_some_and(|h| !comes_out(h.face));
            for _ in 0..12 {
                let Some(h) = tree.raycast_on(from, way, near, up + down, |f| a.faces[keep[f]].1) else { break };
                if h.t < up { inside = (!comes_out(h.face)).then_some(h.face); }
                if comes_out(h.face) && !entered && h.t > up && !around(*p) { break; }
                entered = !comes_out(h.face);
                if comes_out(h.face) { need = Some((h.t - up, h.face)); last = f64::max(0.0, h.t - up); }
                else if h.t - up > last + depth { break; }
                near = h.t + 1e-6;
            }
            // Where it is met at a slant that is much further than the short way out, and the
            // skin beside it goes in as well.
            if let Some(f) = inside { let short = 2.0 * nearest(*p); need = Some(need.map_or((short, f), |(x, r)| (x.min(short), r))); }
            let Some((need, face)) = need else { continue };
            out.room[i] = out.room[i].min(-need).max(0.0);
            if need > 0.0 { out.touches |= need * a.ask[i] > self.enough; out.need[i] = need * a.ask[i]; out.by[i] = a.regions[keep[face]]; }
        }
        out
    }

    /// How far each place goes in for what is asked: there, and less and less up to the edge.
    /// What presses at this very key gets all that it needs. What it leaves behind, or will
    /// need, is only smoothed, or the skin would keep a mark for every key of a moving limb.
    fn dent(&self, a: &Area, eased: &[f64], need: &[f64]) -> Vec<f64> {
        let skin = &a.soft.skin;
        let want: Vec<f64> = need.iter().zip(skin.iter()).map(|(n, p)| n.min(p.deep)).collect();
        // Looked at past the edge of a limb, one place can seem deep under it with all around it
        // free. Nothing has to go in further than the second deepest of those beside it.
        let want: Vec<f64> = want.iter().zip(skin.iter()).map(|(w, p)| { if *w == 0.0 { return 0.0; } let (_, b) = p.near.iter().map(|u| want[*u as usize]).fold((0.0, 0.0), |(a, b), x| if x > a { (x, a) } else { (a, f64::max(b, x)) }); w.min(b) }).collect();
        // Smoothing takes some of the depth away, so ask for as much more and do it again.
        let mut asked: Vec<f64> = want.iter().zip(eased).map(|(a, b)| a.max(*b)).collect();
        let mut out = vec![];
        for _ in 0..4 {
            out = vec![0.0; want.len()];
            for (i, w) in asked.iter().enumerate().filter(|x| *x.1 > 0.0) { for (j, k) in &a.around[i] { let x = &mut out[*j as usize]; *x = f64::max(*x, w * (*k * *k) as f64); } }
            out = a.smooth(&out);
            let mut short: f64 = 0.0;
            for ((x, w), o) in asked.iter_mut().zip(&want).zip(&out) { let by = f64::max(0.0, w - o); short = short.max(by); *x += by; }
            if short < self.enough { break; }
        }
        for (x, p) in out.iter_mut().zip(skin.iter()) { *x = x.min(p.deep); }
        out
    }

    /// How far each place comes out for what is pressed in, and the volume that found no room.
    fn swell(&self, a: &Area, ins: &[f64], room: &[f64], more: f64) -> (Vec<f64>, f64) {
        let skin = &a.soft.skin;
        let mut pools = vec![0.0; a.pools];
        for ((x, p), g) in ins.iter().zip(skin.iter()).zip(&a.gather).filter(|x| *x.0.0 > 0.0) {
            let sum: f64 = g.iter().map(|x| x.1 as f64).sum();
            for (k, w) in g { pools[*k as usize] += x * p.area * *w as f64 / sum.max(1e-12); }
        }
        let volume = more * a.soft.bulge * ins.iter().zip(skin.iter()).map(|(x, p)| x * p.area).sum::<f64>();
        let most = ins.iter().copied().fold(0.0, f64::max);
        if volume <= 0.0 { return (vec![0.0; ins.len()], 0.0); }
        // Most just outside the dent, where the skin is free.
        let pull: Vec<f64> = ins.iter().zip(&a.gather).map(|(x, g)| { let free = (1.0 - x / (0.2 * most)).max(0.0); if free == 0.0 { 0.0 } else { free * free * g.iter().map(|(k, w)| pools[*k as usize] * *w as f64).sum::<f64>() } }).collect();
        // Beside its joint, a limb and what it presses are one skin, and that would crease.
        let cap: Vec<f64> = room.iter().zip(skin.iter()).zip(&a.ask).map(|((r, p), on)| (p.swell * on).min(*r)).collect();
        let cap: Vec<f64> = cap.iter().zip(a.smooth(&cap)).zip(skin.iter()).map(|((c, s), p)| if p.deep > 0.0 { c.min(s) } else { *c }).collect();
        let at = |by: f64| -> Vec<f64> { pull.iter().zip(&cap).map(|(x, c)| if *c <= 0.0 || *x == 0.0 { 0.0 } else { c * (1.0 - (-by * x / c).exp()) }).collect() };
        let held = |x: &[f64]| x.iter().zip(skin.iter()).map(|(x, p)| x * p.area).sum::<f64>();
        let flat = held(&pull);
        if flat <= 0.0 { return (vec![0.0; ins.len()], volume); }
        // No place swells by more than this times what an even share would be, however little room there is.
        let (mut lo, mut hi) = (0.0, 4.0 * volume / flat);
        if held(&at(hi)) > volume { for _ in 0..24 { let m = 0.5 * (lo + hi); if held(&at(m)) < volume { lo = m; } else { hi = m; } } }
        let out = at(hi);
        let left = (volume - held(&out)).max(0.0);
        (out, left)
    }

    /// How much the body gains when its soft skin moves from one to the other.
    fn volume(&self, a: &Area, wm: &[[f64; 9]], wp: &[V3], on: &[(&Shape, f64)], moves: &[f64]) -> f64 {
        let still = a.rim.iter().map(|p| (p, [0.0; 3], &0.0));
        let both: Vec<[V3; 2]> = a.points.iter().zip(a.soft.skin.iter()).zip(moves).map(|((p, s), x)| (p, s.out, x)).chain(still).map(|(p, out, x)| {
            let base = on.iter().fold(p.rest, |r, (k, w)| add(r, scale(k.moves[p.vertex].map(|x| x as f64), *w)));
            [0.0, *x].map(|x| posed_point(&Point { rest: add(base, scale(out, x)), ..p.clone() }, wm, wp, &self.rest).0)
        }).collect();
        let o = both[0][0];
        let six = |c: [V3; 3]| { let [x, y, z] = c.map(|p| sub(p, o)); dot(x, cross(y, z)) };
        a.own.iter().map(|f| { let c = f.map(|v| both[v as usize]); (six(c.map(|p| p[1])) - six(c.map(|p| p[0]))) / 6.0 }).sum()
    }

    /// Press every area in every clip. Clips given together share their shapes.
    pub fn apply(&self, clips: &mut [Clip]) {
        for a in &self.areas {
            let all: Vec<Pressed> = clips.iter().map(|c| self.press(a, c)).collect();
            let (picked, weights) = few(&all, (0.04 * a.soft.depth).max(0.2 * self.enough), SHAPES);
            let shapes: Vec<Arc<Shape>> = picked.par_iter().enumerate().map(|(k, m)| Arc::new(self.shape(a, k, m))).collect();
            for ((c, p), w) in clips.iter_mut().zip(&all).zip(weights) {
                let row = self.report(a, c, p, &picked, &w);
                c.report["soft"][&a.soft.name] = row;
                for (k, s) in shapes.iter().enumerate() {
                    let on: Vec<f32> = (0..c.times.len()).map(|i| w[i % p.round][k] as f32).collect();
                    if on.iter().all(|x| *x == 0.0) { continue; }
                    c.shapes.push((self.asset.shapes.len() + c.dents.len(), on));
                    c.dents.push(s.clone());
                }
            }
        }
    }

    fn shape(&self, a: &Area, k: usize, by: &[f32]) -> Shape {
        let mut moves = vec![[0f32; 3]; self.asset.vertex_count() - a.soft.carried.len()];
        for (p, x) in a.soft.skin.iter().zip(by) { moves[p.vertex] = scale(p.out, *x as f64).map(|x| x as f32); }
        let more: Vec<[f32; 3]> = a.soft.carried.iter().map(|u| u.map_or([0.0; 3], |u| moves[u])).collect();
        moves.extend(more);
        let normals = gb_rig::asset::turned(&self.asset.positions, &moves, &self.asset.normals, &self.asset.indices);
        Shape { name: format!("soft_{}_{}", a.soft.name, k + 1), moves, normals }
    }

    fn on<'b>(&'b self, clip: &'b Clip, i: usize) -> Vec<(&'b Shape, f64)> { clip.shapes.iter().filter(|(_, w)| w[i] != 0.0).map(|(k, w)| (clip.shape(self.asset, *k), w[i] as f64)).collect() }

    fn press(&self, a: &Area, clip: &Clip) -> Pressed {
        let n = clip.times.len();
        let looped = clip.report["loop"].as_bool() != Some(false) && n > 2;
        // The last key of a loop is its first.
        let round = if looped { n - 1 } else { n };
        let asks: Vec<Ask> = (0..round).into_par_iter().map(|i| { let (wm, wp) = pose_at(self.asset, Some(clip), clip.times[i] as f64); self.ask(a, &wm, &wp, &self.on(clip, i)) }).collect();
        if asks.iter().all(|x| !x.touches) { return Pressed { asks, moves: vec![], lost: vec![], round }; }
        let beside = |i: usize, d: i64| { let k = i as i64 + d; if looped { k.rem_euclid(round as i64) as usize } else { k.clamp(0, n as i64 - 1) as usize } };
        // The edge of what presses comes over a place all at once. The highest of three keys, and
        // then the middle of three of those, is smooth and is never less than was asked for.
        let count = a.points.len();
        let over = |of: &[&[f64]], how: fn(f64, f64) -> f64| -> Vec<f64> { (0..count).map(|v| how(how(of[0][v], of[1][v]), of[2][v])).collect() };
        let ease = |of: &[Vec<f64>], how: fn(f64, f64) -> f64| -> Vec<Vec<f64>> {
            let top: Vec<Vec<f64>> = (0..round).into_par_iter().map(|i| over(&[-1, 0, 1].map(|d| &of[beside(i, d)][..]), how)).collect();
            (0..round).into_par_iter().map(|i| over(&[-1, 0, 1].map(|d| &top[beside(i, d)][..]), |a, b| a + b).into_iter().map(|x| x / 3.0).collect()).collect()
        };
        let needs: Vec<Vec<f64>> = asks.iter().map(|x| if x.touches { x.need.iter().zip(a.soft.skin.iter()).map(|(n, p)| n.min(p.deep)).collect() } else { vec![0.0; count] }).collect();
        let mut ins = ease(&needs, f64::max);
        // What there is no limit to is still a number that can be averaged.
        let rooms: Vec<Vec<f64>> = asks.iter().map(|x| x.room.iter().map(|r| r.min(a.soft.depth)).collect()).collect();
        let room = ease(&rooms, f64::min);
        // A dent takes a moment to fill. Twice round a loop, so that it ends as it began.
        if a.soft.release > 0.0 {
            for i in 1..if looped { 2 * round + 1 } else { round } {
                let (i, before) = (i % round, (i - 1) % round);
                let dt = if i == 0 { clip.duration - clip.times[round - 1] as f64 } else { (clip.times[i] - clip.times[i - 1]) as f64 };
                // Two thirds of it in a third of the time.
                let keeps = (-3.0 * dt / a.soft.release).exp();
                let was = std::mem::take(&mut ins[before]);
                for (x, w) in ins[i].iter_mut().zip(&was) { *x = x.max(w * keeps); }
                ins[before] = was;
            }
        }
        // Last, so that where a limb sweeps over the skin its keys leave no marks of their own.
        ins = ins.par_iter().zip(&needs).map(|(x, need)| if x.iter().all(|x| *x < 0.02 * self.enough) { vec![0.0; count] } else { self.dent(a, x, need) }).collect();
        for x in ins.iter_mut().flatten() { if *x < 0.02 * self.enough { *x = 0.0; } }
        // What swells spreads as it goes out, so it holds more than it does flat. Measured on
        // the closed skin at the fullest key, and made up for at every key.
        let sum = |i: usize| ins[i].iter().zip(a.soft.skin.iter()).map(|(x, p)| x * p.area).sum::<f64>();
        let full = (0..round).max_by(|x, y| sum(*x).total_cmp(&sum(*y)).then(y.cmp(x))).unwrap();
        let mut more = 1.0;
        for _ in 0..2 {
            let (out, left) = self.swell(a, &ins[full], &room[full], more);
            let (took, gave) = self.volumes(a, clip, full, &ins[full].iter().map(|x| -x).collect::<Vec<_>>(), &out);
            let want = took * a.soft.bulge - left;
            if gave < 1e-12 || want <= 0.0 { break; }
            more *= clamp(want / gave, 0.5, 2.0);
        }
        let (moves, lost) = ins.par_iter().zip(&room).map(|(x, r)| { let (out, left) = self.swell(a, x, r, more); (x.iter().zip(&out).map(|(i, o)| (o - i) as f32).collect::<Vec<f32>>(), left / more) }).unzip();
        Pressed { asks, moves, lost, round }
    }

    /// The volume that goes in and that comes out at a key, on the closed skin.
    fn volumes(&self, a: &Area, clip: &Clip, i: usize, ins: &[f64], outs: &[f64]) -> (f64, f64) {
        let (wm, wp) = pose_at(self.asset, Some(clip), clip.times[i] as f64);
        let on = self.on(clip, i);
        let took = self.volume(a, &wm, &wp, &on, ins);
        (-took, self.volume(a, &wm, &wp, &on, &ins.iter().zip(outs).map(|(i, o)| i + o).collect::<Vec<_>>()) - took)
    }

    /// What the picked shapes do in the clip, and not what was asked of them.
    fn report(&self, a: &Area, clip: &Clip, p: &Pressed, picked: &[Vec<f32>], weights: &[Vec<f64>]) -> Value {
        if p.moves.is_empty() { return json!({"pressed": 0.0, "touches": 0.0}); }
        let shown = |i: usize| -> Vec<f64> { let mut x = vec![0.0; a.points.len()]; for (s, w) in picked.iter().zip(&weights[i]).filter(|s| *s.1 != 0.0) { for (x, m) in x.iter_mut().zip(s) { *x += w * *m as f64; } } x };
        let time = |i: usize| round_dp(clip.times[i] as f64, 4);
        let (deep, still): (Vec<f64>, Vec<(f64, usize)>) = (0..p.round).into_par_iter().map(|i| {
            let x = shown(i);
            let still = p.asks[i].need.iter().enumerate().filter(|(v, n)| **n > 0.0 && a.ask[*v] > 0.5).map(|(v, n)| (n + x[v], v)).fold((0.0, 0), |a, b| if b.0 > a.0 { b } else { a });
            (-x.iter().copied().fold(0.0, f64::min), still)
        }).unzip();
        let worst = (0..p.round).max_by(|x, y| deep[*x].total_cmp(&deep[*y]).then(y.cmp(x))).unwrap();
        let touching = p.asks.iter().filter(|x| x.touches).count();
        let x = shown(worst);
        let (ins, outs): (Vec<f64>, Vec<f64>) = x.iter().map(|x| (x.min(0.0), x.max(0.0))).unzip();
        let (took, gave) = self.volumes(a, clip, worst, &ins, &outs);
        let mut row = json!({"pressed": round_dp(deep[worst], 5), "time": time(worst), "touches": round_dp(touching as f64 / p.round as f64, 3), "volume": {"in": round_dp(took, 7), "out": round_dp(gave, 7)}});
        if p.lost[worst] > 0.05 * took { row["volume"]["noRoomFor"] = json!(round_dp(p.lost[worst], 7)); }
        // Less than this doesn't show.
        let far = (0..p.round).max_by(|x, y| still[*x].0.total_cmp(&still[*y].0).then(y.cmp(x))).unwrap();
        let (by, v) = still[far];
        if by > (2.0 * self.enough).max(0.1 * a.soft.depth) { row["stillIn"] = json!({"by": round_dp(by, 5), "time": time(far), "part": self.asset.regions[p.asks[far].by[v] as usize], "into": self.asset.regions[self.asset.region[a.points[v].vertex] as usize]}); }
        row
    }
}

/// A few of the keys, so that every other is near a mix of them, and each clip's mix at each
/// of its keys. No place is off by more than `within`, unless that takes more than `most`.
fn few(all: &[Pressed], within: f64, most: usize) -> (Vec<Vec<f32>>, Vec<Vec<Vec<f64>>>) {
    let (picked, mix) = basis(&all.iter().flat_map(|p| &p.moves).collect::<Vec<_>>(), within, most);
    let mut mix = mix.into_iter();
    let weights = all.iter().map(|p| {
        let mut w: Vec<Vec<f64>> = mix.by_ref().take(p.moves.len()).collect();
        if w.is_empty() { w = vec![vec![0.0; picked.len()]; p.round]; }
        w
    }).collect();
    (picked, weights)
}

/// A few of `keys`, and how much of each makes every one of them.
pub fn basis(keys: &[&Vec<f32>], within: f64, most: usize) -> (Vec<Vec<f32>>, Vec<Vec<f64>>) {
    let mut picked: Vec<Vec<f32>> = vec![];
    // How each picked key goes with every key, and with each other.
    let mut with: Vec<Vec<f64>> = vec![];
    let mut mix: Vec<Vec<f64>> = vec![vec![]; keys.len()];
    let mut chosen: Vec<usize> = vec![];
    while !keys.is_empty() && picked.len() < most {
        let off: Vec<f64> = keys.par_iter().zip(&mix).map(|(k, w)| {
            let mut x: Vec<f32> = (*k).clone();
            for (s, w) in picked.iter().zip(w).filter(|s| *s.1 != 0.0) { let w = *w as f32; for (x, m) in x.iter_mut().zip(s) { *x -= w * m; } }
            x.iter().fold(0f32, |a, b| a.max(b.abs())) as f64
        }).collect();
        let Some(next) = (0..keys.len()).filter(|i| !chosen.contains(i)).max_by(|a, b| off[*a].total_cmp(&off[*b]).then(b.cmp(a))) else { break };
        if off[next] <= within { break; }
        chosen.push(next);
        picked.push(keys[next].clone());
        let new = &picked[picked.len() - 1];
        with.push(keys.par_iter().map(|k| k.iter().zip(new).map(|(a, b)| *a as f64 * *b as f64).sum()).collect());
        // The nearest mix that takes nothing away, so that no mix goes further than its keys.
        mix = (0..keys.len()).into_par_iter().map(|i| {
            let mut w = vec![0.0; chosen.len()];
            if let Some(k) = chosen.iter().position(|c| *c == i) { w[k] = 1.0; return w; }
            for _ in 0..200 {
                let mut step: f64 = 0.0;
                for k in 0..w.len() {
                    let own = with[k][chosen[k]];
                    let rest: f64 = (0..w.len()).filter(|j| *j != k).map(|j| w[j] * with[j][chosen[k]]).sum();
                    let x = ((with[k][i] - rest) / own.max(1e-30)).max(0.0);
                    step = step.max((x - w[k]).abs());
                    w[k] = x;
                }
                if step < 1e-5 { break; }
            }
            for x in &mut w { if *x < 1e-4 { *x = 0.0; } }
            w
        }).collect();
    }
    (picked, mix)
}

/// Give the asset the shapes that its clips brought, when the clips are finished.
pub fn adopt(asset: &mut Asset, clips: &mut [Clip]) {
    let own = asset.shapes.len();
    let mut taken: Vec<Arc<Shape>> = vec![];
    for c in clips {
        let to: Vec<usize> = std::mem::take(&mut c.dents).into_iter().map(|d| own + taken.iter().position(|t| Arc::ptr_eq(t, &d)).unwrap_or_else(|| { taken.push(d); taken.len() - 1 })).collect();
        for s in c.shapes.iter_mut().filter(|s| s.0 >= own) { s.0 = to[s.0 - own]; }
    }
    asset.shapes.extend(taken.into_iter().map(|s| (*s).clone()));
}
