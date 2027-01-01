//! Presses in the recipe's soft skin where another part of a finished clip goes into
//! it, and lets what is pressed in come out beside it.
//!
//! Every key is worked out from the pose alone, for everything that presses at once.
//! From each place on the skin it looks along the way the skin faces for the lowest
//! face that presses on it, and puts the skin there. The skin around is drawn in with it.
//! The volume that this takes then goes to the skin near by, as far as there is room.
//!
//! Areas come one after the other. Each sees what those before it have done, and only has
//! what they left of the depth that the skin has there.
//!
//! A file can't hold a shape for each key, so a few keys' own dents are picked, and all the
//! others are made of those. Each is an ordinary shape on the skin at rest.
//!
//! What a clip says of its soft skin is measured last, on the skin as it will be, with every
//! area and pad on.
use crate::clip::Clip;
use crate::contact::Point;
use crate::skinning::{pose_at, posed_point};
use gb_core::{bvh::Bvh, math::*};
use crate::touch;
use gb_rig::{asset::Shape, soft::Soft, Asset};
use rayon::prelude::*;
use serde_json::{json, Value};
use std::sync::Arc;

mod creep;

/// What isn't nothing, by place. A limb touches little of the skin, and few keys.
pub type Row = Vec<(u32, f32)>;

fn thin(x: &[f64], from: f64) -> Row { x.iter().enumerate().filter(|x| x.1.abs() > from).map(|(i, x)| (i as u32, *x as f32)).collect() }
fn full(x: &Row, n: usize) -> Vec<f64> { let mut out = vec![0.0; n]; for (i, x) in x { out[*i as usize] = *x as f64; } out }

struct Area<'a> {
    soft: &'a Soft,
    points: Vec<Point>,
    /// How much each place answers to what is on it, goes in and swells: 0 right beside its
    /// joint, where a part that presses is one skin with what it presses.
    ask: Vec<f64>,
    close: Vec<f64>,
    rise: Vec<f64>,
    /// How far what presses is in it already as it is built. A clip didn't press that.
    built: Vec<f64>,
    /// Places close together share a node, so that a fine mesh takes no more of them than a
    /// coarse one. For each node, the places within the edge and how much of its dent they share.
    node: Vec<u32>,
    around: Vec<Vec<(u32, f32)>>,
    /// Where what is pressed in is gathered, and how it goes from there to each place.
    gather: Vec<Vec<(u32, f32)>>,
    pools: usize,
    /// The furthest any area lets each place go in and out.
    most: Vec<[f64; 2]>,
    /// The skin that can be in the way, and which of its faces press.
    others: Vec<Point>,
    faces: Vec<([u32; 3], bool)>,
    regions: Vec<u32>,
    /// The faces that move with the soft skin by its places, to measure its volume. Those at
    /// its rim have places of their own, which come after and stay.
    own: Vec<[u32; 3]>,
    rim: Vec<Point>,
}

/// A place on every bit of the skin that is `apart` wide, and which of them each place is
/// nearest to. Only skin that faces the same way shares one.
fn spread(at: &[V3], out: &[V3], some: &dyn Fn(usize) -> bool, apart: f64) -> (Vec<usize>, Vec<u32>) {
    let cell = |p: V3| p.map(|x| (x / apart).floor() as i64);
    let mut grid: std::collections::HashMap<[i64; 3], Vec<u32>> = Default::default();
    let mut picked: Vec<usize> = vec![];
    let near = |grid: &std::collections::HashMap<[i64; 3], Vec<u32>>, picked: &[usize], i: usize| {
        let c = cell(at[i]);
        let mut best: Option<(f64, u32)> = None;
        for d in 0..27 { for k in grid.get(&[c[0] + d % 3 - 1, c[1] + d / 3 % 3 - 1, c[2] + d / 9 - 1]).into_iter().flatten() {
            let j = picked[*k as usize];
            let r = len(sub(at[j], at[i]));
            if r < apart && dot(out[i], out[j]) > 0.5 && best.is_none_or(|b| (r, *k) < b) { best = Some((r, *k)); }
        } }
        best.map(|b| b.1)
    };
    for i in (0..at.len()).filter(|i| some(*i)) {
        if near(&grid, &picked, i).is_none() { grid.entry(cell(at[i])).or_default().push(picked.len() as u32); picked.push(i); }
    }
    let whose = (0..at.len()).into_par_iter().map(|i| near(&grid, &picked, i).unwrap_or(u32::MAX)).collect();
    (picked, whose)
}

impl Area<'_> {
    /// By area and distance, and not by which places share an edge: that would show the mesh.
    fn smooth(&self, x: &[f64]) -> Vec<f64> {
        let mut own = vec![[0.0; 2]; self.around.len()];
        for ((n, p), x) in self.node.iter().zip(self.soft.skin.iter()).zip(x).filter(|x| *x.0.0 != u32::MAX) { let o = &mut own[*n as usize]; o[0] += p.area * x; o[1] += p.area; }
        let (mut sum, mut all) = (vec![0.0; x.len()], vec![0.0; x.len()]);
        for (near, [x, area]) in self.around.iter().zip(own) { for (j, k) in near { sum[*j as usize] += x * *k as f64; all[*j as usize] += area * *k as f64; } }
        sum.iter().zip(&all).map(|(s, a)| if *a > 0.0 { s / a } else { 0.0 }).collect()
    }
}

impl Area<'_> {
    /// How far out shapes put each place, less than 0 for in.
    fn out(&self, on: &[(&Shape, f64)]) -> Vec<f64> { self.soft.skin.iter().map(|p| on.iter().map(|(s, w)| w * dot(s.moves[p.vertex].map(|x| x as f64), p.out)).sum()).collect() }

    /// How far each place may still go in and out, given how far out it is already. No two
    /// areas together go further than the one of them that lets it go furthest.
    fn limits(&self, before: Option<&[f64]>) -> [Vec<f64>; 2] {
        let Some(at) = before else { return [self.soft.skin.iter().map(|p| p.deep).collect(), self.soft.skin.iter().map(|p| p.swell).collect()] };
        let left = |own: f64, most: f64, gone: f64| if own <= 0.0 { 0.0 } else { (own + (-gone).max(0.0)).min(most - gone).max(0.0) };
        self.soft.skin.iter().zip(&self.most).zip(at).map(|((p, m), x)| (left(p.deep, m[0], -x), left(p.swell, m[1], *x))).unzip::<_, _, Vec<_>, Vec<_>>().into()
    }
}

pub struct Softs<'a> { asset: &'a Asset, areas: Vec<Area<'a>>, rest: Vec<V3>, enough: f64 }

/// What one key asks for: how far each place has to go in, by what, and how far it may swell.
struct Ask { need: Vec<f64>, by: Vec<u32>, room: Vec<f64>, touches: bool }

/// What a clip does to an area: how far each place goes out, less than 0 for in, at each key.
/// `short` is the most that it still needs at each, and `by` the regions that press it with
/// one place for each bit of it that they press, the deepest, and how deep. `met` is where
/// a region touches, by key and place, if its dent may be too small to end up in the file.
struct Pressed { by: Vec<(u32, u32, f64)>, met: Met, moves: Vec<Row>, touches: Vec<bool>, short: Vec<f64>, lost: Vec<f64>, round: usize, creep: Value }

type Met = std::collections::BTreeMap<u32, Vec<(u32, u32)>>;

/// What is known of an area in a clip before the skin is finished.
pub struct Told { touches: Vec<bool>, lost: Vec<f64>, round: usize, unmet: Vec<f64>, off: Value, met: Met, creep: Value }

impl<'a> Softs<'a> {
    pub fn new(asset: &'a Asset) -> Self {
        let rest: Vec<V3> = asset.bones.iter().map(|b| b.rest).collect();
        let place = |v: usize| [0, 1, 2].map(|k| asset.positions[3 * v + k] as f64);
        let faces: Vec<[u32; 3]> = if asset.layout.soft.is_empty() { vec![] } else { asset.indices.chunks_exact(3).map(|f| [f[0], f[1], f[2]]).collect() };
        let height = { let y = asset.positions.iter().skip(1).step_by(3); y.clone().copied().fold(f32::MIN, f32::max) - y.copied().fold(f32::MAX, f32::min) } as f64;
        let areas = asset.layout.soft.iter().filter(|s| !s.skin.is_empty()).map(|soft| {
            let skin = &soft.skin;
            let presses = |v: u32| soft.by.contains(&asset.region[v as usize]);
            // Where a part that presses joins the skin. The distance to it is to its faces and not
            // to some points of it, or everything that fades with it would show those as spokes.
            let joined: Vec<u32> = faces.iter().filter(|f| f.iter().any(|v| presses(*v)) && !f.iter().all(|v| presses(*v))).flatten().copied().collect();
            let joined = (!joined.is_empty()).then(|| Bvh::new(&asset.positions, &joined));
            let beside: Vec<f64> = skin.par_iter().map(|p| joined.as_ref().and_then(|j| j.closest(place(p.vertex), 2.0 * soft.edge.max(soft.depth), |_, _| true)).map_or(f64::INFINITY, |h| h.t)).collect();
            let fade = |lo: f64, hi: f64| -> Vec<f64> { beside.iter().map(|d| smoothstep(lo, hi, *d)).collect() };
            // It is asked to give right from the joint on, but closes there, or it would tear.
            // What swells rises slowly: the limb doesn't rise with it, and that shows as a groove.
            let (ask, close, rise) = (fade(0.0, 1.2 * soft.depth), fade(0.0, soft.depth), fade(0.0, 2.0 * soft.edge));
            let (at, out): (Vec<V3>, Vec<V3>) = skin.iter().map(|p| (place(p.vertex), p.out)).unzip();
            let (nodes, node) = spread(&at, &out, &|i| skin[i].deep > 0.0, soft.edge / 6.0);
            let node = node.iter().zip(skin.iter()).map(|(n, p)| if p.deep > 0.0 { *n } else { u32::MAX }).collect();
            // Over the skin, and not through the body to the other side.
            let around = nodes.par_iter().map(|&i| {
                let (from, mut seen, mut todo) = (at[i], std::collections::HashSet::from([i as u32]), vec![i as u32]);
                let mut near = vec![];
                while let Some(j) = todo.pop() {
                    let r = len(sub(at[j as usize], from)) / soft.edge;
                    if r >= 1.0 || dot(out[j as usize], out[i]) < -0.2 { continue; }
                    near.push((j, ((1.0 - r * r).powi(2)) as f32));
                    for u in &skin[j as usize].near { if seen.insert(*u) { todo.push(*u); } }
                }
                near
            }).collect();
            // Pools half a spread apart are close enough for a swelling that wide.
            let pools = spread(&at, &out, &|_| true, 0.5 * soft.spread).0;
            let mut grid: std::collections::HashMap<[i64; 3], Vec<u32>> = Default::default();
            let cell = |p: V3| p.map(|x| (x / (1.5 * soft.spread)).floor() as i64);
            for (k, i) in pools.iter().enumerate() { grid.entry(cell(at[*i])).or_default().push(k as u32); }
            let gather: Vec<Vec<(u32, f32)>> = (0..skin.len()).into_par_iter().map(|j| {
                let c = cell(at[j]);
                (0..27).filter_map(|d| grid.get(&[c[0] + d % 3 - 1, c[1] + d / 3 % 3 - 1, c[2] + d / 9 - 1])).flatten().filter_map(|&k| {
                    let i = pools[k as usize];
                    let r = len(sub(at[i], at[j])) / soft.spread;
                    // Less and less round the body, and none on its other side. It runs out where it ends.
                    let same = dot(out[i], out[j]);
                    (r < 1.5 && same > 0.0).then(|| (k, (same * ((-2.0 * r * r).exp() - (-4.5f64).exp())) as f32))
                }).collect()
            }).collect();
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
            Area { soft, points: skin.iter().map(|p| Point::of(asset, p.vertex, 0.0)).collect(), ask, rise, close, built: vec![0.0; skin.len()], node, around, gather, pools: pools.len(), most: vec![], others, faces: some, regions, own, rim }
        }).collect();
        let mut all = Softs { asset, areas, rest, enough: 1e-3 * height };
        let mut most: std::collections::HashMap<usize, [f64; 2]> = Default::default();
        for p in asset.layout.soft.iter().flat_map(|s| s.skin.iter()) { let m = most.entry(p.vertex).or_default(); *m = [m[0].max(p.deep), m[1].max(p.swell)]; }
        for a in &mut all.areas { a.most = a.soft.skin.iter().map(|p| most[&p.vertex]).collect(); }
        let still: Vec<Ask> = all.areas.iter().map(|a| { let (wm, wp) = all.still(); all.ask(a, &wm, &wp, &[], true) }).collect();
        for (a, s) in all.areas.iter_mut().zip(still) {
            // A line that just misses the edge of what presses would hit it in the next pose, so
            // a place has as much as those beside it.
            a.built = s.need;
            for _ in 0..2 { a.built = a.soft.skin.iter().enumerate().map(|(i, p)| p.near.iter().fold(a.built[i], |m, u| m.max(a.built[*u as usize]))).collect(); }
        }
        all
    }

    fn still(&self) -> (Vec<[f64; 9]>, Vec<V3>) { (vec![[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]; self.rest.len()], self.rest.clone()) }

    /// A place as it is posed, with the shapes that are on.
    fn posed(&self, p: &Point, wm: &[[f64; 9]], wp: &[V3], on: &[(&Shape, f64)]) -> (V3, V3) {
        if on.is_empty() { return posed_point(p, wm, wp, &self.rest); }
        let sum = |of: &dyn Fn(&Shape) -> [f32; 3], base: V3| on.iter().fold(base, |s, (k, w)| add(s, scale(of(k).map(|x| x as f64), *w)));
        let moved = Point { rest: sum(&|k| k.moves[p.vertex], p.rest), normal: sum(&|k| k.normals[p.vertex], p.normal), ..p.clone() };
        posed_point(&moved, wm, wp, &self.rest)
    }

    /// `bare` is all that is there, and else only what is more than as built, and less
    /// beside the joint.
    fn ask(&self, a: &Area, wm: &[[f64; 9]], wp: &[V3], on: &[(&Shape, f64)], bare: bool) -> Ask {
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
            let need = if bare { need } else { (need - a.built[i]) * a.ask[i] };
            if need > 0.0 { out.touches |= need > self.enough; out.need[i] = need; out.by[i] = a.regions[keep[face]]; }
        }
        out
    }

    /// How far each place goes in for what is asked: there, and less and less up to the edge.
    /// What presses at this very key gets all that it needs. What it leaves behind, or will
    /// need, is only smoothed, or the skin would keep a mark for every key of a moving limb.
    fn dent(&self, a: &Area, eased: &[f64], need: &[f64], deep: &[f64]) -> Vec<f64> {
        let skin = &a.soft.skin;
        let want: Vec<f64> = need.iter().zip(deep).map(|(n, p)| n.min(*p)).collect();
        // Looked at past the edge of a limb, one place can seem deep under it with all around it
        // free. Nothing has to go in further than the second deepest of those beside it.
        let want: Vec<f64> = want.iter().zip(skin.iter()).map(|(w, p)| { if *w == 0.0 { return 0.0; } let (_, b) = p.near.iter().map(|u| want[*u as usize]).fold((0.0, 0.0), |(a, b), x| if x > a { (x, a) } else { (a, f64::max(b, x)) }); w.min(b) }).collect();
        // Smoothing takes some of the depth away, so ask for as much more and do it again.
        let mut asked: Vec<f64> = want.iter().zip(eased).map(|(a, b)| a.max(*b)).collect();
        let mut out = vec![];
        for _ in 0..4 {
            let mut own = vec![0.0; a.around.len()];
            for (n, w) in a.node.iter().zip(&asked).filter(|x| *x.0 != u32::MAX) { let o = &mut own[*n as usize]; *o = f64::max(*o, *w); }
            out = vec![0.0; want.len()];
            for (near, w) in a.around.iter().zip(own).filter(|x| x.1 > 0.0) { for (j, k) in near { let x = &mut out[*j as usize]; *x = f64::max(*x, w * (*k * *k) as f64); } }
            out = a.smooth(&out);
            let mut short: f64 = 0.0;
            for ((x, w), o) in asked.iter_mut().zip(&want).zip(&out) { let by = f64::max(0.0, w - o); short = short.max(by); *x += by; }
            if short < self.enough { break; }
        }
        // Beside its joint, the limb and the skin are one, and to draw that in would turn it over.
        for ((x, p), on) in out.iter_mut().zip(deep).zip(&a.close) { *x = (*x * on).min(*p); }
        out
    }

    /// How far each place comes out for what is pressed in, and the volume that found no room.
    fn swell(&self, a: &Area, ins: &[f64], room: &[f64], out: &[f64], more: f64) -> (Vec<f64>, f64) {
        let skin = &a.soft.skin;
        let (mut pools, mut ways) = (vec![0.0; a.pools], vec![[0.0; 3]; a.pools]);
        for ((x, p), g) in ins.iter().zip(skin.iter()).zip(&a.gather).filter(|x| *x.0.0 > 0.0) {
            let sum: f64 = g.iter().map(|x| x.1 as f64).sum();
            for (k, w) in g { let by = x * p.area * *w as f64 / sum.max(1e-12); pools[*k as usize] += by; ways[*k as usize] = add(ways[*k as usize], scale(p.out, by)); }
        }
        let volume = more * a.soft.bulge * ins.iter().zip(skin.iter()).map(|(x, p)| x * p.area).sum::<f64>();
        let most = ins.iter().copied().fold(0.0, f64::max);
        if volume <= 0.0 { return (vec![0.0; ins.len()], 0.0); }
        // Where the skin is free, outside the dent. It rises over as far as the dent fades, or it
        // would stand as a rim round it. And on the side that is pressed, not round the body from it.
        let side: Vec<f64> = skin.iter().zip(&a.gather).map(|(p, g)| {
            let (way, all) = g.iter().fold(([0.0; 3], 0.0), |(v, s), (k, w)| (add(v, scale(ways[*k as usize], *w as f64)), s + pools[*k as usize] * *w as f64));
            if all > 0.0 { smoothstep(0.42, 0.9, dot(p.out, way) / all) } else { 0.0 }
        }).collect();
        let pull: Vec<f64> = ins.iter().zip(&a.gather).zip(&side).map(|((x, g), side)| { let free = (1.0 - x / (0.05 * most)).max(0.0); if free == 0.0 { 0.0 } else { side * free * free * g.iter().map(|(k, w)| pools[*k as usize] * *w as f64).sum::<f64>() } }).collect();
        let pull: Vec<f64> = pull.iter().zip(a.smooth(&pull)).zip(skin.iter()).map(|((x, s), p)| if p.deep > 0.0 { s } else { *x }).collect();
        // Beside its joint, a limb and what it presses are one skin, and that would crease.
        let cap: Vec<f64> = room.iter().zip(out).zip(&a.rise).map(|((r, p), on)| (p * on).min(*r)).collect();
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
    pub fn apply(&self, clips: &mut [Clip]) -> Vec<Vec<Told>> {
        self.areas.iter().map(|a| {
            let mut all: Vec<Pressed> = clips.iter().map(|c| self.press(a, c)).collect();
            let within = (0.04 * a.soft.depth).max(0.2 * self.enough);
            let (picked, mut weights) = few(self, a, clips, &all, a.points.len(), within, a.soft.shapes);
            let told = clips.iter().zip(&mut all).zip(&mut weights).map(|((c, p), w)| self.hold(a, c, p, &picked, w, within)).collect();
            let shapes: Vec<Arc<Shape>> = picked.par_iter().enumerate().map(|(k, m)| Arc::new(self.shape(a, k, m))).collect();
            for ((c, p), w) in clips.iter_mut().zip(&all).zip(weights) {
                // A clip that is posed once more keeps what it had: what goes in with a dent would seem to make it.
                if !c.pressed.iter().any(|x| x.0 == a.soft.name) { c.pressed.push((a.soft.name.clone(), p.by.iter().map(|(r, v, deep)| (self.asset.regions[*r as usize].clone(), a.points[*v as usize].rest, *deep)).collect())); }
                for (k, s) in shapes.iter().enumerate() {
                    let on: Vec<f32> = (0..c.times.len()).map(|i| w[i % p.round][k] as f32).collect();
                    if on.iter().all(|x| *x == 0.0) { continue; }
                    c.shapes.push((self.asset.shapes.len() + c.dents.len(), on));
                    c.dents.push(s.clone());
                }
            }
            told
        }).collect()
    }

    /// Keep what the shapes make together within what the skin may do, and say how near it
    /// is to what each key asked for.
    fn hold(&self, a: &Area, clip: &Clip, p: &mut Pressed, picked: &[Row], weights: &mut [Vec<f64>], within: f64) -> Told {
        let picked:Vec<_>=picked.iter().collect();
        let keys: Vec<(f64, f64, f64)> = weights.par_iter_mut().enumerate().map(|(i, w)| {
            let want = full(&p.moves[i], a.points.len());
            if w.iter().all(|x| *x == 0.0) && p.moves[i].is_empty() { return (0.0, 0.0, 0.0); }
            let before=self.before(a,clip,i);
            let (x,by)=bound_key(a,&picked,w,&want,before.as_deref());
            let (mut far, mut sum, mut all): (f64, f64, f64) = (0.0, 0.0, 0.0);
            for ((x, m), p) in x.iter().zip(&want).zip(a.soft.skin.iter()) { let d = (by * x - m).abs(); far = far.max(d); if *m != 0.0 || *x != 0.0 { sum += d * p.area; all += p.area; } }
            let unmet = x.iter().zip(&want).map(|(x, m)| by * x - m).fold(0.0, f64::max);
            (far, sum / all.max(1e-12), unmet)
        }).collect();
        let worst = (0..keys.len()).max_by(|x, y| keys[*x].0.total_cmp(&keys[*y].0).then(y.cmp(x))).unwrap_or(0);
        let mut off = json!(null);
        if let Some((far, mean, _)) = keys.get(worst).filter(|k| k.0 > 0.0) {
            off = json!({"most": round_dp(*far, 5), "mean": round_dp(*mean, 5), "time": round_dp(clip.times[worst] as f64, 4)});
            if *far > 1.5 * within && picked.len() >= a.soft.shapes { off["ranOut"] = json!(a.soft.shapes); }
        }
        Told { met: std::mem::take(&mut p.met), touches: p.touches.clone(), lost: p.lost.clone(), round: p.round, unmet: keys.iter().zip(&p.short).map(|(k, s)| k.2 + s).collect(), off, creep: p.creep.clone() }
    }

    /// How far out each place is already at a key, for the areas before this one.
    fn before(&self, a: &Area, clip: &Clip, i: usize) -> Option<Vec<f64>> {
        let own = self.asset.shapes.len();
        let on: Vec<(&Shape, f64)> = clip.shapes.iter().filter(|(k, w)| *k >= own && w[i] != 0.0).map(|(k, w)| (clip.shape(self.asset, *k), w[i] as f64)).collect();
        (!on.is_empty()).then(|| a.out(&on))
    }

    fn shape(&self, a: &Area, k: usize, by: &Row) -> Shape {
        let host = self.asset.cover.first().map_or(self.asset.vertex_count(),|p|p.vertices.start);
        let mut moves = vec![[0f32; 3]; host - a.soft.carried.len()];
        for (v, x) in by { let p = &a.soft.skin[*v as usize]; moves[p.vertex] = scale(p.out, *x as f64).map(|x| x as f32); }
        let more: Vec<[f32; 3]> = a.soft.carried.iter().map(|u| u.map_or([0.0; 3], |u| moves[u])).collect();
        moves.extend(more);
        moves.resize(self.asset.vertex_count(),[0.0;3]);
        gb_rig::cover::carry_moves(&self.asset.cover,&mut moves);
        let normals = gb_rig::asset::turned(&self.asset.positions, &moves, &self.asset.normals, &self.asset.indices);
        Shape { name: format!("soft_{}_{}", a.soft.name, k + 1), moves, normals }
    }

    fn on<'b>(&'b self, clip: &'b Clip, i: usize) -> Vec<(&'b Shape, f64)> { clip.shapes.iter().filter(|(_, w)| w[i] != 0.0).map(|(k, w)| (clip.shape(self.asset, *k), w[i] as f64)).collect() }

    fn press(&self, a: &Area, clip: &Clip) -> Pressed {
        let n = clip.times.len();
        let looped = clip.report["loop"].as_bool() != Some(false) && n > 2;
        // The last key of a loop is its first.
        let round = if looped { n - 1 } else { n };
        let count = a.points.len();
        let depth = a.soft.depth;
        // What it needs, and how much less than the depth it has room to swell.
        let asks: Vec<(Row, Row, bool, Vec<([u32; 3], f64)>, Vec<[u32; 2]>)> = (0..round).into_par_iter().map(|i| {
            let (wm, wp) = pose_at(self.asset, Some(clip), clip.times[i] as f64);
            let x = self.ask(a, &wm, &wp, &self.on(clip, i), false);
            (if x.touches { thin(&x.need, 0.0) } else { vec![] }, thin(&x.room.iter().map(|r| depth - r.min(depth)).collect::<Vec<_>>(), 0.0), x.touches,
                if x.touches { (0..count).filter(|v| x.need[*v] > self.enough && a.node[*v] != u32::MAX).map(|v| ([x.by[v], a.node[v], v as u32], x.need[v])).collect() } else { vec![] },
                (0..count).filter(|v| x.need[*v] > self.enough).map(|v| [x.by[v], v as u32]).collect())
        }).collect();
        let touches: Vec<bool> = asks.iter().map(|x| x.2).collect();
        let tau = a.soft.physical.as_ref().and_then(|p| p.retardation());
        if !touches.contains(&true) {
            let creep = tau.map_or(Value::Null, |tau| json!({"targetSampling":"pressure-driven free response; linear contact stop and safe cap at clip keys",
                "initial": if looped {"periodic"} else {"unloaded"}, "retardationSeconds":tau,
                "startUnits":0.0, "endUnits":0.0, "targetEndUnits":0.0,
                "stateSeamMaxUnits": if looped { json!(0.0) } else { Value::Null }}));
            return Pressed { by: vec![], met: Default::default(), moves: vec![vec![]; round], touches, short: vec![0.0; round], lost: vec![0.0; round], round, creep };
        }
        let small = 0.02 * self.enough;
        let (ins, tight, creep) = if let Some(tau) = tau {
            // No anticipatory geometric ease and no instantaneous loading floor.
            // The spatial geometric dent is a contact stop, not the force target.
            // Free loading heads for the LOCAL material allowance, or what remains
            // after earlier areas, then stops at the required dent. Do not let
            // prior swelling raise the driving allowance above its own cap.
            let limits = |i: usize| {
                let [mut deep, _] = a.limits(self.before(a, clip, i).as_deref());
                for (d,p) in deep.iter_mut().zip(a.soft.skin.iter()) { *d=d.min(p.deep); }
                deep
            };
            let stop: Vec<Row> = asks.par_iter().enumerate().map(|(i,x)| {
                if x.0.is_empty() { return vec![]; }
                thin(&self.dent(a, &vec![0.0; count], &full(&x.0, count), &limits(i)), 0.0)
            }).collect();
            let (ins, report) = creep::respond(&stop, &clip.times, count, looped, tau, small, limits);
            (ins, asks.iter().map(|x| x.1.clone()).collect::<Vec<Row>>(), report)
        } else {
            // The edge of what presses comes over a place all at once, so a dent starts a moment
            // before. The highest of the keys near by, and then the middle of those, is smooth and is
            // never less than was asked for. In seconds, so that more keys make it no quicker.
            let whole = (clip.times[n - 1] - clip.times[0]) as f64;
            let half = 0.5 * a.soft.ease + 1e-6;
            let gap = |i: usize| if i + 1 < round { (clip.times[i + 1] - clip.times[i]) as f64 } else if looped { (clip.times[n - 1] - clip.times[i]) as f64 } else { 0.0 };
            let before = |i: usize| if i > 0 { gap(i - 1) } else if looped { gap(round - 1) } else { 0.0 };
            let near: Vec<Vec<(usize, f64)>> = (0..round).map(|i| {
                let mut out = vec![(i, 0.5 * (gap(i) + before(i)))];
                for way in [1i64, -1] {
                    let (mut k, mut far) = (i, 0.0);
                    loop {
                        let step = if way > 0 { gap(k) } else { before(k) };
                        far += step;
                        if step <= 0.0 || far > half || far >= 0.5 * whole { break; }
                        k = (k as i64 + way).rem_euclid(round as i64) as usize;
                        out.push((k, 0.5 * (gap(k) + before(k))));
                    }
                }
                out
            }).collect();
            let ease = |of: &[&Row]| -> Vec<Row> {
                if near.iter().all(|k| k.len() == 1) { return of.iter().map(|r| (*r).clone()).collect(); }
                let top: Vec<Row> = near.par_iter().map(|k| { let mut x = vec![0f32; count]; for (k, _) in k { for (v, y) in of[*k] { let x = &mut x[*v as usize]; *x = x.max(*y); } } x.iter().enumerate().filter(|x| *x.1 > 0.0).map(|(v, x)| (v as u32, *x)).collect() }).collect();
                near.par_iter().map(|k| { let all: f64 = k.iter().map(|x| x.1).sum(); let mut x = vec![0.0; count]; for (k, w) in k { for (v, y) in &top[*k] { x[*v as usize] += w / all * *y as f64; } } thin(&x, 0.0) }).collect()
            };
            let needs: Vec<Row> = asks.iter().map(|x| x.0.iter().map(|(v, n)| (*v, n.min(a.most[*v as usize][0] as f32))).filter(|x| x.1 > 0.0).collect()).collect();
            let mut ins = ease(&needs.iter().collect::<Vec<_>>());
            let tight = ease(&asks.iter().map(|x| &x.1).collect::<Vec<_>>());
            // A dent takes a moment to fill. Twice round a loop, so that it ends as it began.
            if a.soft.release > 0.0 {
                let mut now = vec![0.0; count];
                for i in 0..if looped { 2 * round } else { round } {
                    // Two thirds of it in a third of the time.
                    let keeps = (-3.0 * before(i % round) / a.soft.release).exp();
                    for x in &mut now { *x *= keeps; }
                    for (v, x) in &ins[i % round] { let now = &mut now[*v as usize]; *now = now.max(*x as f64); }
                    if !looped || i >= round { ins[i % round] = thin(&now, small); }
                }
            }
            // Last, so that where a limb sweeps over the skin its keys leave no marks of their own.
            let ins: Vec<Row> = ins.par_iter().enumerate().map(|(i, x)| {
                if x.iter().all(|x| (x.1 as f64) < small) { return vec![]; }
                thin(&self.dent(a, &full(x, count), &full(&asks[i].0, count), &a.limits(self.before(a, clip, i).as_deref())[0]), small)
            }).collect();
            (ins, tight, Value::Null)
        };
        let short = asks.iter().zip(&ins).map(|(x, i)| { let i = full(i, count); x.0.iter().filter(|(v, _)| a.ask[*v as usize] > 0.5).map(|(v, n)| *n as f64 - i[*v as usize]).fold(0.0, f64::max) }).collect();
        let swell = |i: usize, more: f64| self.swell(a, &full(&ins[i], count), &full(&tight[i], count).iter().map(|x| depth - x).collect::<Vec<_>>(), &a.limits(self.before(a, clip, i).as_deref())[1], more);
        // What swells spreads as it goes out, so it holds more than it does flat. Measured on
        // the closed skin at the fullest key, and made up for at every key.
        let sum = |i: usize| ins[i].iter().map(|(v, x)| *x as f64 * a.soft.skin[*v as usize].area).sum::<f64>();
        let most = (0..round).max_by(|x, y| sum(*x).total_cmp(&sum(*y)).then(y.cmp(x))).unwrap();
        let mut more = 1.0;
        for _ in 0..2 {
            let (out, left) = swell(most, more);
            let (took, gave) = self.volumes(a, clip, most, &self.on(clip, most), &full(&ins[most], count).iter().map(|x| -x).collect::<Vec<_>>(), &out);
            let want = took * a.soft.bulge - left;
            if gave < 1e-12 || want <= 0.0 { break; }
            more *= clamp(want / gave, 0.5, 2.0);
        }
        let (moves, lost) = (0..round).into_par_iter().map(|i| {
            if ins[i].is_empty() { return (vec![], 0.0); }
            let (mut out, left) = swell(i, more);
            for (v, x) in &ins[i] { out[*v as usize] -= *x as f64; }
            (thin(&out, 0.0), left / more)
        }).unzip();
        let mut gave: std::collections::BTreeMap<u32, f64> = Default::default();
        for (x, ins) in asks.iter().zip(&ins).filter(|x| !x.0.4.is_empty()) { let ins = full(ins, count); for [r, v] in &x.4 { let g = gave.entry(*r).or_default(); *g = g.max(ins[*v as usize]); } }
        let mut met = Met::new();
        for (i, x) in asks.iter().enumerate() { for [r, v] in x.4.iter().filter(|x| gave[&x[0]] < 0.1 * depth + 2.0 * self.enough) { met.entry(*r).or_default().push((i as u32, *v)); } }
        let mut by: std::collections::BTreeMap<(u32, u32), (u32, f64)> = Default::default();
        for ([r, n, v], deep) in asks.iter().flat_map(|x| &x.3) { let at = by.entry((*r, *n)).or_insert((*v, *deep)); if *deep > at.1 { *at = (*v, *deep); } }
        Pressed { by: by.into_iter().map(|((r, _), (v, deep))| (r, v, deep)).collect(), met, moves, touches, short, lost, round, creep }
    }

    /// The volume that goes in and that comes out at a key, on the closed skin.
    fn volumes(&self, a: &Area, clip: &Clip, i: usize, on: &[(&Shape, f64)], ins: &[f64], outs: &[f64]) -> (f64, f64) {
        let (wm, wp) = pose_at(self.asset, Some(clip), clip.times[i] as f64);
        let took = self.volume(a, &wm, &wp, on, ins);
        (0.0 - took, self.volume(a, &wm, &wp, on, &ins.iter().zip(outs).map(|(i, o)| i + o).collect::<Vec<_>>()) - took)
    }

    /// Say what the finished skin does, with every area and pad on, and what is still in it.
    pub fn tell(&self, recipe: &gb_core::Recipe, clips: &mut [Clip], told: &[Vec<Told>]) {
        if self.areas.is_empty() || clips.is_empty() { return; }
        let pads: std::collections::BTreeSet<usize> = gb_rig::pads::shapes(self.asset).into_iter().flat_map(|p| p.1).collect();
        let look = Look::new(self, recipe);
        for (a, told) in self.areas.iter().zip(told) {
            let rows: Vec<Value> = clips.iter().zip(told).map(|(c, t)| self.report(a, c, t, &pads, &look)).collect();
            for (c, row) in clips.iter_mut().zip(rows) { c.report["soft"][&a.soft.name] = row; }
        }
    }

    /// Why a part that touches the skin at these keys and places makes no dent in any of them, on
    /// the finished skin, and the key at which it touches the most.
    fn mute(&self, a: &Area, clip: &Clip, round: usize, at: &[(u32, u32)]) -> Option<(usize, &'static str, &'static str)> {
        let own = self.asset.shapes.len();
        let mut on = vec![vec![]; round];
        for (i, v) in at { on[*i as usize].push(*v as usize); }
        let gives = on.par_iter().enumerate().filter(|x| !x.1.is_empty()).any(|(i, places)| {
            let dents: Vec<(&Shape, f64)> = clip.shapes.iter().filter(|(k, w)| *k >= own && w[i] != 0.0).map(|(k, w)| (clip.shape(self.asset, *k), w[i] as f64)).collect();
            let out = if dents.is_empty() { return false } else { a.out(&dents) };
            places.iter().any(|v| -out[*v] > self.enough)
        });
        if gives { return None; }
        let firm = 2 * at.iter().filter(|(_, v)| a.most[*v as usize][0] < self.enough).count() > at.len();
        let limited = 2 * at.iter().filter(|(_, v)| a.soft.skin[*v as usize].limited && a.most[*v as usize][0] < self.enough).count() > at.len();
        let (why, reason) = if limited { ("pressureLimit", "the prescribed material pressure and strain allow little or no compression here; change the motion rather than exceeding the material limit") }
            else if firm { ("firm", "the skin that it touches doesn't give: it is outside the area or where it fades out, or it is protected") }
            else { ("small", "what it touches is too little or too shallow to press in, or right beside its own joint. motion touch says how deep it goes elsewhere") };
        Some(((0..round).max_by(|x, y| on[*x].len().cmp(&on[*y].len()).then(y.cmp(x)))?, why, reason))
    }

    /// When each part that presses is furthest behind the skin, in each stretch of the clip, and by how much more than as built.
    /// It looks at some places of both, at every key and between them, so it is quick and rough:
    /// it says where to measure, and not how deep.
    fn buried(&self, a: &Area, clip: &Clip, least: f64) -> Vec<(u32, f64, f64)> {
        let some = |of: Vec<u32>, most: usize| -> Vec<u32> { let step = of.len().div_ceil(most).max(1); of.into_iter().step_by(step).collect() };
        let skin = some((0..a.points.len() as u32).collect(), 256);
        let mut parts: std::collections::BTreeMap<u32, std::collections::BTreeSet<u32>> = Default::default();
        for ((f, presses), r) in a.faces.iter().zip(&a.regions) { if *presses { parts.entry(*r).or_default().extend(f); } }
        let parts: Vec<(u32, Vec<u32>)> = parts.into_iter().map(|(r, v)| (r, some(v.into_iter().collect(), 64))).collect();
        let behind = |wm: &[[f64; 9]], wp: &[V3], on: &[(&Shape, f64)]| -> Vec<Vec<f64>> {
            let at: Vec<(V3, V3)> = skin.iter().map(|i| self.posed(&a.points[*i as usize], wm, wp, on)).collect();
            parts.iter().map(|(_, v)| v.iter().map(|i| {
                let p = self.posed(&a.others[*i as usize], wm, wp, on).0;
                let far = |q: V3| { let d = sub(q, p); dot(d, d) };
                at.iter().map(|(q, n)| (far(*q), q, n)).min_by(|x, y| x.0.total_cmp(&y.0)).map_or(0.0, |(_, q, n)| dot(sub(*q, p), *n).max(0.0))
            }).collect()).collect()
        };
        let (wm, wp) = self.still();
        let built = behind(&wm, &wp, &[]);
        let times: Vec<f64> = clip.times.windows(2).flat_map(|t| [t[0] as f64, 0.5 * (t[0] as f64 + t[1] as f64)]).chain(clip.times.last().map(|t| *t as f64)).collect();
        let count = self.asset.shapes.len() + clip.dents.len();
        let more: Vec<Vec<f64>> = times.par_iter().map(|&t| {
            let (wm, wp) = pose_at(self.asset, Some(clip), t);
            let weights = clip.shape_weights(t, count);
            let on: Vec<(&Shape, f64)> = weights.iter().enumerate().filter(|x| *x.1 != 0.0).map(|(k, w)| (clip.shape(self.asset, k), *w as f64)).collect();
            behind(&wm, &wp, &on).iter().zip(&built).map(|(x, b)| x.iter().zip(b).map(|(x, b)| x - b).fold(0.0, f64::max)).collect()
        }).collect();
        // What looks deepest can be the fold at the limb's own root, which is no contact, with the
        // real one at another time. So the worst of each stretch of the clip.
        let stretch = times.len().div_ceil(MOMENTS);
        parts.iter().enumerate().flat_map(|(k, (by, _))| {
            let more = &more;
            let times = &times;
            (0..times.len()).step_by(stretch).filter_map(move |from| {
                let i = (from..(from + stretch).min(times.len())).max_by(|x, y| more[*x][k].total_cmp(&more[*y][k]).then(y.cmp(x)))?;
                (more[i][k] > least).then_some((*by, times[i], more[i][k]))
            })
        }).collect()
    }

    fn report(&self, a: &Area, clip: &Clip, t: &Told, pads: &std::collections::BTreeSet<usize>, look: &Look) -> Value {
        let touching: Vec<usize> = (0..t.round).filter(|i| t.touches[*i]).collect();
        // Less than this doesn't show.
        let shows = (2.0 * self.enough).max(0.1 * a.soft.depth);
        // The lines that shape a dent don't see what is far under the skin, or comes and goes between
        // two keys. And a second area may have nothing left to do on skin that the first one moved.
        let deepest = self.buried(a, clip, 2.0 * shows);
        let time = |t: f64| round_dp(t, 4);
        let key = |i: usize| clip.times[i] as f64;
        // What gives way, by any area or pad, and all else that has a shape.
        let own = self.asset.shapes.len();
        let gives: Vec<_> = clip.shapes.iter().filter(|(k, _)| *k >= own || pads.contains(k)).collect();
        let on = |of: &[&'_ (usize, Vec<f32>)], i: usize| -> Vec<(&Shape, f64)> { of.iter().filter(|s| s.1[i] != 0.0).map(|(k, w)| (clip.shape(self.asset, *k), w[i] as f64)).collect() };
        let deep: Vec<f64> = (0..t.round).into_par_iter().map(|i| { let on = on(&gives, i); if on.is_empty() { 0.0 } else { -a.out(&on).into_iter().fold(0.0, f64::min) } }).collect();
        let worst = (0..t.round).max_by(|x, y| deep[*x].total_cmp(&deep[*y]).then(y.cmp(x))).unwrap();
        let with_material = |mut row: Value| {
            if let Some(physical) = &a.soft.physical { row["physical"] = physical.report(); }
            if a.soft.skin.iter().any(|p| p.material) { row["materialConstrained"] = json!(true); }
            if !t.creep.is_null() {
                row["creep"] = t.creep.clone();
                let end = clip.times.len() - 1;
                let realized_end = -a.out(&on(&gives, end)).into_iter().fold(0.0, f64::min);
                row["creep"]["realizedPeakStartUnits"] = json!(deep[0]);
                row["creep"]["realizedPeakEndUnits"] = json!(realized_end);
            }
            row
        };
        if touching.is_empty() && deepest.is_empty() && deep[worst] <= 0.0 { return with_material(json!({"pressed": 0.0, "touches": 0.0})); }
        // The volume of the dents alone. A pad keeps its own by moving skin along as well as out.
        let (dents, under): (Vec<_>, Vec<_>) = clip.shapes.iter().partition(|(k, _)| *k >= own);
        let (ins, outs): (Vec<f64>, Vec<f64>) = a.out(&on(&dents, worst)).iter().map(|x| (x.min(0.0), x.max(0.0))).unzip();
        let (took, gave) = self.volumes(a, clip, worst, &on(&under, worst), &ins, &outs);
        let mut row = json!({"pressed": round_dp(deep[worst], 5), "time": time(key(worst)), "touches": round_dp(touching.len() as f64 / t.round as f64, 3), "volume": {"in": round_dp(took, 7), "out": round_dp(gave, 7)}});
        if t.lost[worst] > 0.05 * took { row["volume"]["noRoomFor"] = json!(round_dp(t.lost[worst], 7)); }
        if !t.off.is_null() { row["off"] = t.off.clone(); }
        // One limb that makes a dent says nothing of another that makes none.
        let mute: Vec<Value> = t.met.iter().filter_map(|(r, at)| self.mute(a, clip, t.round, at).map(|(i, why, reason)|
            json!({"part": self.asset.regions[*r as usize], "time": time(key(i)), "because": why, "reason": reason}))).collect();
        if !mute.is_empty() { row["noDent"] = json!(mute); }
        // Where it touches, and between the keys. The ones that were least met, and some of all.
        let mut looks: Vec<f64> = vec![];
        let mut order = touching.clone();
        if order.len() > LOOKS / 2 {
            order.sort_by(|x, y| t.unmet[*y].total_cmp(&t.unmet[*x]).then(x.cmp(y)));
            order.truncate(LOOKS / 4);
            order.extend((0..LOOKS / 4).map(|k| touching[k * touching.len() / (LOOKS / 4)]));
            order.sort_unstable();
            order.dedup();
        }
        for i in order { looks.push(key(i)); if i + 1 < clip.times.len() { looks.push(0.5 * (key(i) + key(i + 1))); } }
        let residual = |at: f64| -> std::collections::BTreeMap<u32, f64> {
            let (wm, wp) = pose_at(self.asset, Some(clip), at);
            let weights = clip.shape_weights(at, own + clip.dents.len());
            let on: Vec<(&Shape, f64)> = weights.iter().enumerate().filter(|x| *x.1 != 0.0).map(|(k, w)| (clip.shape(self.asset, k), *w as f64)).collect();
            let x = self.ask(a, &wm, &wp, &on, true);
            let mut far: std::collections::BTreeMap<u32, f64> = Default::default();
            // Nothing right beside the joint, where the two are one skin.
            for (v, n) in x.need.iter().enumerate().filter(|(v, n)| **n > 0.0 && a.ask[*v] > 0.5) { let f = far.entry(x.by[v]).or_default(); *f = f.max(n - a.built[v]); }
            far
        };
        let left: Vec<_> = looks.par_iter().map(|at| (*at, residual(*at))).collect();
        // A line through the skin at a slant says more than there is, so how deep each part is
        // comes from the same query as motion touch, at the moments that look worst.
        let mut worst: std::collections::BTreeMap<u32, (f64, f64)> = Default::default();
        for (by, at, more) in left.iter().flat_map(|(at, x)| x.iter().map(|(by, more)| (*by, *at, *more))) { let w = worst.entry(by).or_insert((at, more)); if more > w.1 { *w = (at, more); } }
        let mut when: Vec<(f64, u32)> = worst.iter().filter(|x| x.1.1 > shows).map(|(by, x)| (x.0, *by)).collect();
        if let Some(least) = touching.iter().copied().max_by(|x, y| t.unmet[*x].total_cmp(&t.unmet[*y]).then(y.cmp(x))).filter(|k| t.unmet[*k] > shows) { when.extend(worst.keys().map(|by| (key(least), *by))); }
        let past = |at: f64, by: u32| {
            let (r, built) = (look.at(self, a, by, Some((clip, at)))?, look.at(self, a, by, None)?.depth);
            // Deeper than as built, or as deep in another place.
            let lines = |x: &std::collections::BTreeMap<u32, f64>| x.get(&by).copied().unwrap_or(0.0);
            let more = left.iter().find(|x| x.0 == at).map_or_else(|| lines(&residual(at)), |x| lines(&x.1));
            let rough = || deepest.iter().find(|x| x.0 == by && x.1 == at).map_or(0.0, |x| x.2);
            // Where only the rough look found something, it has to be deeper than anything was as built.
            let past = if r.doubt.is_some() { if more > 0.0 { more } else { rough() } }
                else if more <= shows && rough() > 0.0 { r.depth - built }
                else { more.min(r.depth).max(r.depth - built).max(r.more) };
            (past > shows).then_some((past, by, at, r, built))
        };
        let deeper = |x: &(f64, u32, f64, Found, f64), y: &(f64, u32, f64, Found, f64)| x.0.total_cmp(&y.0);
        // Of the rough finds, the worst of each part, and if there is nothing in that, the others.
        let mut rough: Vec<(f64, u32, f64)> = deepest.iter().map(|(by, at, more)| (*more, *by, *at)).collect();
        rough.sort_by(|x, y| y.0.total_cmp(&x.0));
        let mut first = std::collections::BTreeSet::new();
        let (first, others): (Vec<_>, Vec<_>) = rough.into_iter().partition(|x| first.insert(x.1));
        when.extend(first.iter().map(|x| (x.2, x.1)));
        let mut still = when.into_iter().filter_map(|(at, by)| past(at, by)).max_by(deeper).or_else(|| others.into_iter().find_map(|(_, by, at)| past(at, by)));
        // What goes in far further than the skin can is past where those lines look, so once
        // there is something to tell, the rest of the contact is measured too.
        if let Some(by) = still.as_ref().map(|s| s.1) {
            let some = if touching.is_empty() { (0..t.round).collect() } else { touching.clone() };
            for k in 0..8 {
                let Some(s) = past(key(some[(2 * k + 1) * some.len() / 16]), by) else { continue };
                if still.as_ref().is_none_or(|t| s.0 > t.0) { still = Some(s); }
            }
        }
        if let Some((_, by, at, Found { depth, into, doubt, .. }, built)) = still {
            row["stillIn"] = json!({"by": round_dp(depth, 5), "time": time(at), "part": self.asset.regions[by as usize], "into": self.asset.regions[into as usize], "on": "clay"});
            if built > self.enough { row["stillIn"]["asBuilt"] = json!(round_dp(built, 5)); }
            if let Some(d) = doubt { row["stillIn"]["doubt"] = json!(d); }
        }
        with_material(row)
    }
}

/// How many poses of a clip are looked at for what is still in the skin.
const LOOKS: usize = 24;
/// How many stretches of a clip are each looked at for what is far under the skin.
const MOMENTS: usize = 8;

/// How deep, how much deeper it is than it was set there, into which part of the area, and
/// why that is only an estimate.
struct Found { depth: f64, more: f64, into: u32, doubt: Option<&'static str> }

/// How deep parts are in each other, as `motion touch` measures it. Made only if it is asked for.
struct Look { graph: Vec<Vec<bool>>, part: Vec<u32>, mesh: std::cell::OnceCell<touch::Mesh>, pairs: std::cell::RefCell<std::collections::HashMap<(u32, u32), Arc<touch::Pair>>>, last: std::cell::RefCell<Option<(String, u64, Arc<touch::Posed>)>>, built: std::cell::OnceCell<Arc<touch::Posed>> }

impl Look {
    fn new(s: &Softs, recipe: &gb_core::Recipe) -> Look {
        Look { graph: gb_rig::connect::region_graph(&s.asset.layout, recipe), part: touch::face_parts(&s.asset.indices, &s.asset.region), mesh: Default::default(), pairs: Default::default(), last: Default::default(), built: Default::default() }
    }

    /// As built if there is no clip.
    fn at(&self, s: &Softs, a: &Area, by: u32, when: Option<(&Clip, f64)>) -> Option<Found> {
        let mesh = self.mesh.get_or_init(|| touch::Mesh::new(s.asset.positions.clone(), s.asset.indices.clone()));
        let make = |c: Option<&Clip>, t: f64| { let (p, n) = crate::skinning::posed_skin(s.asset, c, t); Arc::new(touch::Posed::new(p, n)) };
        let pose = match when {
            None => self.built.get_or_init(|| make(None, 0.0)).clone(),
            Some((c, t)) => {
                let mut last = self.last.borrow_mut();
                if last.as_ref().is_none_or(|l| l.0 != c.name || l.1 != t.to_bits()) { *last = Some((c.name.clone(), t.to_bits(), make(Some(c), t))); }
                last.as_ref().unwrap().2.clone()
            }
        };
        // A zero-pressure material has no movable nodes, but it still owns
        // a contact patch. Measure what presses into it rather than hiding a collision.
        let homes: std::collections::BTreeSet<u32> = a.soft.skin.iter().filter(|p| p.deep > 0.0 || p.limited).map(|p| s.asset.region[p.vertex]).collect();
        homes.into_iter().map(|home| {
            let pair = self.pairs.borrow_mut().entry((home, by)).or_insert_with(|| {
                let patch = |r: u32| Arc::new(touch::Patch::new(mesh, &|f| self.part[f] == r));
                Arc::new(touch::Pair::new(mesh, patch(home), Some(patch(by)), None, &|f, g| { let (p, q) = (self.part[f as usize] as usize, self.part[g as usize] as usize); p == q || self.graph.get(p).and_then(|r| r.get(q)) == Some(&true) }))
            }).clone();
            let r = pair.measure_touch(mesh, &pose, s.enough);
            // What was set into the skin says how much deeper it is than that on its own.
            let set = if pair.one_skin() { (0.0, 0.0) } else { (r.set, r.seat) };
            Found { depth: r.depth.max(set.0), more: set.1, into: home, doubt: r.doubt }
        }).max_by(|x, y| x.depth.total_cmp(&y.depth))
    }
}

/// Project a key's actual shape mixture through the same overlap limits
/// used by the saved clip. Also used to evaluate basis selection, without
/// allocating all frames' bounds or rebuilding their contact requests.
fn bound_key(a:&Area<'_>,picked:&[&Row],w:&mut[f64],want:&[f64],before:Option<&[f64]>)->(Vec<f64>,f64) {
    let mut x = vec![0.0; want.len()];
    for (s, w) in picked.iter().zip(&*w).filter(|s| *s.1 != 0.0) { for (v, m) in s.iter() { x[*v as usize] += w * *m as f64; } }
    // Two mixed can go further than either. All of it is on less, then.
    let [deep, out] = a.limits(before);
    let mut by = x.iter().enumerate().fold(1.0, |by: f64, (v, x)| { let most = if *x < 0.0 { deep[v] } else { out[v] }; if x.abs() > most * (1.0 + 1e-6) { by.min(most / x.abs()) } else { by } });
    if before.is_some() && by < 1.0 {
        // The shape approximation tolerance is not an additional
        // physical allowance shared between overlapping areas.
        // Reduce contributing shapes first so a constrained vertex
        // need not suppress an unrelated dent. Re-fit inside the
        // same hard limits for every area, material or ordinary.
        let bounds: Vec<[f64;2]> = deep.iter().zip(&out).map(|(d,o)| [-*d,*o]).collect();
        refit_bounded(picked, w, &mut x, want, &bounds);
        by=1.0;
    } else {
        for w in w.iter_mut() { *w *= by; }
    }
    (x,by)
}

/// A few of the keys, retaining the existing shape budget. An earlier
/// area may make an otherwise good unconstrained basis mixture infeasible.
fn few(softs:&Softs<'_>,area:&Area<'_>,clips:&[Clip],all:&[Pressed], count: usize, within: f64, most: usize) -> (Vec<Row>, Vec<Vec<Vec<f64>>>) {
    let keys: Vec<&Row> = all.iter().flat_map(|p| &p.moves).collect();
    let rows:Vec<_>=clips.iter().zip(all).flat_map(|(clip,p)|(0..p.moves.len()).map(move |i|(clip,i))).collect();
    let project=|i:usize,picked:&[&Row],w:&[f64],raw_error:f64| {
        let (clip,frame)=rows[i];
        if clip.dents.is_empty(){return raw_error;}
        let Some(before)=softs.before(area,clip,frame) else{return raw_error;};
        if before.iter().all(|v|*v==0.){return raw_error;}
        let want=full(keys[i],count);
        let mut w=w.to_vec();
        let (x,by)=bound_key(area,picked,&mut w,&want,Some(&before));
        x.iter().zip(&want).map(|(x,m)|(by*x-m).abs()).fold(0.,f64::max)
    };
    let refine=clips.iter().any(|c|!c.dents.is_empty());
    let (picked, mix) = basis_projected(&keys,count,within,most,refine.then_some(&project as &ProjectRow<'_>));
    let picked: Vec<Row> = picked.into_iter().map(|k| keys[k].clone()).collect();
    let mut mix = mix.into_iter();
    (picked, all.iter().map(|p| mix.by_ref().take(p.moves.len()).collect()).collect())
}

/// Improve the nonnegative morph fit from a feasible starting mix. Each
/// coordinate's allowable step is the intersection of all of its vertices'
/// inward/outward intervals. The objective is the same least-squares distance
/// as the ordinary basis fit; unlike a second unconstrained fit, no step can
/// spend another area's inward/outward allowance. Only used when an earlier
/// area has already spent some of the budget and the new mix needs shrink.
fn refit_bounded(shapes: &[&Row], weights: &mut [f64], x: &mut [f64], want: &[f64], bounds: &[[f64;2]]) {
    let safe_scale = |x: &[f64]| x.iter().zip(bounds).fold(1.0, |f:f64,(q,[lo,hi])| {
        // Numerical roundoff only (not the geometry's physical tolerance).
        let eps=1e-12*1.0f64.max(lo.abs()).max(hi.abs()).max(q.abs());
        if *q > *hi+eps {f.min(hi/q)} else if *q < *lo-eps {f.min(lo/q)} else {f}
    });
    // Up to 32 local corrections to the most offending point. Only
    // contributors that push it farther out of bounds lose weight.
    // The fallback ensures feasibility even in densely overlapping shapes.
    for _ in 0..32 {
        let mut worst = None;
        let mut excess = 1e-12;
        for (v, (q, [lo, hi])) in x.iter().zip(bounds).enumerate() {
            let e = (q - hi).max(lo - q);
            if e > excess { excess = e; worst = Some((v, if q > hi { 1.0 } else { -1.0 })); }
        }
        let Some((v, sign)) = worst else { break };
        let contributes = |s: &Row| s.binary_search_by_key(&(v as u32), |&(v, _)| v)
            .map_or(0.0, |i| sign * s[i].1 as f64);
        let total: f64 = shapes.iter().zip(weights.iter()).map(|(s, w)| contributes(s).max(0.0)*w).sum();
        if total <= 0.0 { break; }
        let fraction = (excess/total).min(1.0);
        for (s, w) in shapes.iter().zip(weights.iter_mut()) {
            if contributes(s) <= 0.0 { continue; }
            let dw = *w * fraction;
            *w -= dw;
            for &(v,m) in s.iter() { x[v as usize] -= dw * m as f64; }
        }
    }
    // Global shrink remains the fallback. Then fit only within the limits.
    let f=safe_scale(x);
    for w in weights.iter_mut(){*w*=f;}
    for q in x.iter_mut(){*q*=f;}
    let norm:Vec<f64>=shapes.iter().map(|s|s.iter().map(|&(_,m)|(m as f64).powi(2)).sum()).collect();
    for _ in 0..12 {
        let mut largest=0.0f64;
        for (k,shape) in shapes.iter().enumerate(){
            if norm[k]<=1e-30 {continue;}
            let (mut lo,mut hi,mut dot)=(-weights[k],f64::INFINITY,0.0);
            for &(v,m) in shape.iter(){
                let v=v as usize;let m=m as f64;
                if m==0.0 {continue;}
                dot+=m*(want[v]-x[v]);
                let a=(bounds[v][0]-x[v])/m;
                let b=(bounds[v][1]-x[v])/m;
                lo=lo.max(a.min(b));hi=hi.min(a.max(b));
            }
            if lo>hi {continue;}
            let step=(dot/norm[k]).clamp(lo,hi);
            if step==0.0 {continue;}
            weights[k]+=step;
            for &(v,m) in shape.iter(){x[v as usize]+=step*m as f64;}
            largest=largest.max(step.abs());
        }
        if largest<1e-6 {break;}
    }
    // Reconstruct once from the actual saved weights to contain accumulated
    // arithmetic error, then enforce the same caps again.
    x.fill(0.0);
    for (s,w) in shapes.iter().zip(weights.iter()){for &(v,m) in s.iter(){x[v as usize]+=w*m as f64;}}
    let f=safe_scale(x);
    for w in weights.iter_mut(){*w*=f;}
    for q in x.iter_mut(){*q*=f;}
}

/// A few of `keys`, by number, and how much of each makes every one of them. No key has a
/// place past `count`.
pub fn basis(keys: &[&Row], count: usize, within: f64, most: usize) -> (Vec<usize>, Vec<Vec<f64>>) {
    basis_projected(keys,count,within,most,None)
}
type ProjectRow<'a> = dyn Fn(usize,&[&Row],&[f64],f64)->f64+Sync+'a;
fn basis_projected(keys:&[&Row],count:usize,within:f64,most:usize,project:Option<&ProjectRow<'_>>)->(Vec<usize>,Vec<Vec<f64>>) {
    let mut chosen: Vec<usize> = vec![];
    let mut unconstrained_error:Option<f64>=None;
    let mut picked: Vec<&Row> = vec![];
    // How each picked key goes with every key, and with each other.
    let mut with: Vec<Vec<f64>> = vec![];
    let mut mix: Vec<Vec<f64>> = vec![vec![]; keys.len()];
    while !keys.is_empty() && picked.len() < most {
        let off: Vec<f64> = keys.par_iter().zip(&mix).map_init(|| vec![0f32; count], |x, (k, w)| {
            let mut far = 0f32;
            for (v, m) in k.iter() { x[*v as usize] = *m; }
            let on = || picked.iter().zip(w).filter(|s| *s.1 != 0.0);
            for (s, w) in on() { let w = *w as f32; for (v, m) in s.iter() { x[*v as usize] -= w * m; } }
            for (v, _) in k.iter().chain(on().flat_map(|s| s.0.iter())) { let x = &mut x[*v as usize]; far = far.max(x.abs()); *x = 0.0; }
            far as f64
        }).collect();
        let Some(mut next) = (0..keys.len()).filter(|i| !chosen.contains(i)).max_by(|a, b| off[*a].total_cmp(&off[*b]).then(b.cmp(a))) else { break };
        if off[next] <= within {
            let Some(project)=project else{break;};
            // Only after the original basis is good enough, spend any
            // remaining keys to recover the same approximation quality
            // under the actual cap. Keep deterministic original selection
            // when no prior deformation makes the fit worse.
            let goal=*unconstrained_error.get_or_insert_with(||off.iter().copied().fold(0.,f64::max));
            let safe:Vec<f64>=(0..keys.len()).into_par_iter().map(|i| {
                if chosen.contains(&i){off[i]}else{project(i,&picked,&mix[i],off[i])}
            }).collect();
            next=(0..keys.len()).filter(|i|!chosen.contains(i)).max_by(|a,b|safe[*a].total_cmp(&safe[*b]).then(b.cmp(a))).unwrap();
            if safe[next]<=goal+1e-7{break;}
        }
        chosen.push(next);
        picked.push(keys[next]);
        let mut new = vec![0f32; count];
        for (v, m) in keys[next] { new[*v as usize] = *m; }
        with.push(keys.par_iter().map(|k| k.iter().map(|(v, a)| *a as f64 * new[*v as usize] as f64).sum()).collect());
        // The nearest mix that takes nothing away, so that no mix goes further than its keys.
        mix = (0..keys.len()).into_par_iter().map(|i| {
            let mut w = vec![0.0; chosen.len()];
            if let Some(k) = chosen.iter().position(|c| *c == i) { w[k] = 1.0; return w; }
            if keys[i].is_empty() { return w; }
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
    if mix.iter().any(|w| w.len() != chosen.len()) { mix = vec![vec![0.0; chosen.len()]; keys.len()]; }
    (chosen, mix)
}

/// What presses a shape in, when it is a dent, and where.
pub(crate) fn pressed_by(clip: &Clip, shape: &str) -> Vec<(String, V3, f64)> {
    let area = shape.strip_prefix("soft_").and_then(|s| s.rsplit_once('_')).map(|s| s.0);
    clip.pressed.iter().find(|p| Some(p.0.as_str()) == area).map_or(vec![], |p| p.1.clone())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tight_point_does_not_shrink_every_unrelated_shape() {
        let shapes=vec![vec![(0,-0.01),(1,-0.04)],vec![(2,-0.03)]];
        // At vertex zero the first area has spent all its inward allowance.
        // This forced a global zero fit, hiding the unrelated dent at vertex two.
        let mut w=vec![1.0,1.0];let mut x=vec![-0.01f32 as f64,-0.04f32 as f64,-0.03f32 as f64];
        let want=vec![0.0,-0.04,-0.03];
        let bounds=vec![[0.0,0.0],[-0.04,0.0],[-0.03,0.0]];
        refit_bounded(&shapes.iter().collect::<Vec<_>>(),&mut w,&mut x,&want,&bounds);
        assert_eq!(x[0],0.0);assert_eq!(x[1],0.0);
        assert!((x[2]+0.03).abs()<1e-9,"{x:?}");
        assert_eq!(w[0],0.0);assert!(w[1]>0.99);
    }

    #[test]
    fn bounded_basis_adds_the_affected_row_within_the_same_budget() {
        // The third row is close to a mixture of the first two, but its
        // first vertex has no remaining inward allowance. A component
        // that helps the other vertex cannot be used on that frame.
        let rows:Vec<Row>=vec![vec![(0,-0.01),(1,-0.04)],vec![(2,-0.05)],vec![(1,-0.038),(2,-0.025)]];
        let keys:Vec<_>=rows.iter().collect();
        let err=|i:usize,picked:&[&Row],w:&[f64],raw:f64|{
            if i!=2{return raw;}
            let mut w=w.to_vec();let mut x=vec![0.;3];
            for (s,w) in picked.iter().zip(&w){for &(v,m) in s.iter(){x[v as usize]+=w*m as f64;}}
            let want=full(keys[i],3);
            refit_bounded(picked,&mut w,&mut x,&want,&[[0.,0.],[-0.05,0.],[-0.05,0.]]);
            assert!(x[0].abs()<1e-10);
            x.iter().zip(want).map(|(x,y)|(x-y).abs()).fold(0.,f64::max)
        };
        let (ordinary,_)=basis(&keys,3,0.012,3);
        assert_eq!(ordinary.len(),2);
        let (selected,mix)=basis_projected(&keys,3,0.012,3,Some(&err));
        assert_eq!(selected.len(),3);
        let picked:Vec<_>=selected.iter().map(|&i|keys[i]).collect();
        assert!(err(2,&picked,&mix[2],0.)<1e-7);
        let (limited,_)=basis_projected(&keys,3,0.012,2,Some(&err));
        assert_eq!(limited,ordinary);
        let (unchanged,_)=basis_projected(&keys,3,0.012,3,Some(&|_,_,_,raw|raw));
        assert_eq!(unchanged,ordinary);
    }

    /// A place has as many nodes near it on a fine mesh as on a coarse one, and each place
    /// has one close by.
    #[test]
    fn a_finer_mesh_has_no_more_nodes() {
        let count = |n: usize| {
            let at: Vec<V3> = (0..n * n).map(|i| [(i % n) as f64 / n as f64, 0.0, (i / n) as f64 / n as f64]).collect();
            let out = vec![[0.0, 1.0, 0.0]; at.len()];
            let (nodes, whose) = spread(&at, &out, &|_| true, 0.05);
            for (p, k) in at.iter().zip(&whose) { assert!(len(sub(*p, at[nodes[*k as usize]])) < 0.05); }
            for (i, a) in nodes.iter().enumerate() { for b in &nodes[..i] { assert!(len(sub(at[*a], at[*b])) >= 0.05 - 1e-12); } }
            nodes.len()
        };
        let (coarse, fine) = (count(40), count(200));
        assert!(fine < 2 * coarse && fine < 600, "{coarse} {fine}");
        // Coarser than that, each place is its own.
        assert_eq!(count(15), 225);
    }

    /// Two sides of a thin sheet don't share one.
    #[test]
    fn the_two_sides_of_something_thin_are_apart() {
        let (nodes, whose) = spread(&[[0.0; 3], [0.0, 0.001, 0.0]], &[[0.0, -1.0, 0.0], [0.0, 1.0, 0.0]], &|_| true, 0.1);
        assert!(nodes.len() == 2 && whose == [0, 1]);
    }

    /// Every key is a mix that takes nothing away, and is as near as was asked if there may be enough.
    #[test]
    fn a_few_keys_make_the_rest() {
        let bump = |c: f64| -> Row { thin(&(0..60).map(|i| (1.0 - ((i as f64 - c) / 6.0).powi(2)).max(0.0)).collect::<Vec<_>>(), 0.0) };
        let keys: Vec<Row> = (0..40).map(|k| bump(5.0 + k as f64)).chain([vec![]]).collect();
        let off = |most: usize| {
            let (picked, mix) = basis(&keys.iter().collect::<Vec<_>>(), 60, 0.02, most);
            assert!(picked.len() <= most && mix.iter().flatten().all(|w| *w >= 0.0) && mix[40].iter().all(|w| *w == 0.0));
            keys.iter().zip(&mix).map(|(k, w)| { let mut x = full(k, 60); for (p, w) in picked.iter().zip(w) { for (v, m) in &keys[*p] { x[*v as usize] -= w * *m as f64; } } x.iter().fold(0.0, |a: f64, b| a.max(b.abs())) }).fold(0.0, f64::max)
        };
        assert!(off(40) <= 0.0201 && off(3) > 0.3);
    }
}
