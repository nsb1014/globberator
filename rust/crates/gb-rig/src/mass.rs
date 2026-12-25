//! What each bone's part of the body weighs, where its middle is and how hard it is to turn.
//!
//! The closed skins are filled with thin columns. A place inside several counts once, so a plate
//! sunk into the clay or two shells that overlap don't add up. Each piece of a column goes with
//! the bones of the skin nearest to it, as that skin does when it bends.
//!
//! ```json
//! "physics": {"density": 1000, "parts": [{"on": "tail", "density": 700}, {"on": "head", "mass": 4}]}
//! ```
use crate::{sculpt::err, Asset};
use anyhow::Result;
use gb_core::{bvh::Bvh, json as j, math::*, Recipe};
use rayon::prelude::*;
use serde_json::{json, Value};
use std::collections::HashMap;

/// About that of water, and of a body.
const DENSITY: f64 = 1000.0;
/// Columns across the longest side of the creature. A thin limb then still has several.
const COLUMNS: f64 = 240.0;

/// In kilograms, metres and kilogram square metres. `at` is the centre of mass in the scene, and `turn` how hard it
/// is to turn about it: xx, yy, zz, xy, yz, zx.
#[derive(Clone, Copy, Debug, Default)]
pub struct Mass { pub mass: f64, pub at: V3, pub turn: [f64; 6] }

pub struct Masses {
    /// One for each bone, in order. A bone with no skin of its own weighs nothing.
    pub bones: Vec<Mass>,
    /// Skins that aren't closed, so that nothing is inside them: their region and area in square metres.
    pub open: Vec<(String, f64)>,
}

/// Sums from which a mass comes: how much, times where, times where twice.
#[derive(Clone, Copy, Default)]
struct Sums { m: f64, p: V3, q: [f64; 6] }
impl Sums {
    fn add(&mut self, o: &Sums, k: f64) {
        self.m += k * o.m;
        for i in 0..3 { self.p[i] += k * o.p[i]; }
        for i in 0..6 { self.q[i] += k * o.q[i]; }
    }
    /// A block with its middle at `p`.
    fn block(p: V3, size: V3) -> Sums {
        let m = size[0] * size[1] * size[2];
        let own = |k: usize| m * size[k] * size[k] / 12.0;
        Sums { m, p: scale(p, m), q: [m * p[0] * p[0] + own(0), m * p[1] * p[1] + own(1), m * p[2] * p[2] + own(2), m * p[0] * p[1], m * p[1] * p[2], m * p[2] * p[0]] }
    }
    fn mass(&self) -> Mass {
        if self.m <= 0.0 { return Mass::default(); }
        let c = scale(self.p, 1.0 / self.m);
        let q = |k: usize, a: usize, b: usize| self.q[k] - self.m * c[a] * c[b];
        let (x, y, z) = (q(0, 0, 0), q(1, 1, 1), q(2, 2, 2));
        Mass { mass: self.m, at: c, turn: [y + z, z + x, x + y, -q(3, 0, 1), -q(4, 1, 2), -q(5, 2, 0)] }
    }
}

/// Several as one.
pub fn together<'a>(all: impl IntoIterator<Item = &'a Mass>) -> Mass {
    let mut s = Sums::default();
    for m in all {
        let [xx, yy, zz, xy, yz, zx] = m.turn;
        let half = 0.5 * (xx + yy + zz);
        let (p, w) = (m.at, m.mass);
        s.add(&Sums { m: w, p: scale(p, w), q: [half - xx + w * p[0] * p[0], half - yy + w * p[1] * p[1], half - zz + w * p[2] * p[2],
            w * p[0] * p[1] - xy, w * p[1] * p[2] - yz, w * p[2] * p[0] - zx] }, 1.0);
    }
    s.mass()
}

/// What the recipe says some bones weigh.
struct Set { bones: Vec<usize>, density: Option<f64>, mass: Option<f64> }

fn read(recipe: &Recipe, a: &Asset) -> Result<(f64, Vec<Set>)> {
    let wrong = |at: String, what: String, fix: &str| err("recipe.invalidField", recipe.name(), format!("/physics{at}"), what, fix);
    let v = recipe.get("physics");
    let more = |v: &Value, at: &str| match v {
        Value::Null => Ok(None),
        v => match v.as_f64().filter(|x| *x > 0.0 && *x <= 1e9) { Some(x) => Ok(Some(x)), None => Err(wrong(at.into(), format!("it is {v}"), "Give a number above 0: density in kilograms for each cubic metre, mass in kilograms")) },
    };
    let mut sets: Vec<Set> = vec![];
    let mut named: HashMap<usize, usize> = HashMap::new();
    for (i, row) in j::arr(v, "parts").iter().enumerate() {
        let at = format!("/parts/{i}");
        let Some(on) = row["on"].as_str() else { return Err(wrong(format!("{at}/on"), "it names no part of the body".into(), "Give the name of a bone or a limb")) };
        let bones = a.named(on);
        if bones.is_empty() {
            return Err(wrong(format!("{at}/on"), format!("no bone or limb is called {on:?}"), &format!("Bones are {}. Leave out _L and _R for both sides", a.bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>().join(", "))));
        }
        let (density, mass) = (more(&row["density"], &format!("{at}/density"))?, more(&row["mass"], &format!("{at}/mass"))?);
        if density.is_some() == mass.is_some() { return Err(wrong(at, "it needs a density or a mass, and not both".into(), "Give one of them")); }
        for b in &bones {
            if let Some(o) = named.insert(*b, i) { return Err(wrong(format!("{at}/on"), format!("{} is in parts/{o} as well", a.bones[*b].name), "Name each bone once. Use a bone's name in place of a limb's to leave the rest of the limb out")); }
        }
        sets.push(Set { bones, density, mass });
    }
    Ok((more(&v["density"], "/density")?.unwrap_or(DENSITY), sets))
}

/// Which connected piece each triangle is of, and for each piece whether it is closed. Points at the same place are one.
fn pieces(a: &Asset) -> (Vec<usize>, Vec<bool>) {
    let mut same: HashMap<[u32; 3], u32> = HashMap::new();
    let of: Vec<u32> = a.positions.chunks_exact(3).enumerate().map(|(i, p)| *same.entry([p[0], p[1], p[2]].map(|x| (x + 0.0).to_bits())).or_insert(i as u32)).collect();
    let mut up: Vec<u32> = (0..of.len() as u32).collect();
    fn top(up: &mut [u32], mut v: u32) -> u32 { while up[v as usize] != v { up[v as usize] = up[up[v as usize] as usize]; v = up[v as usize]; } v }
    // An edge that is passed as often one way as the other has skin on both its sides.
    let mut edges: HashMap<[u32; 2], i32> = HashMap::new();
    for f in a.indices.chunks_exact(3) {
        let f = [f[0], f[1], f[2]].map(|v| of[v as usize]);
        for k in 0..3 {
            let (x, y) = (f[k], f[(k + 1) % 3]);
            if x == y { continue; }
            *edges.entry([x.min(y), x.max(y)]).or_default() += if x < y { 1 } else { -1 };
            let (p, q) = (top(&mut up, x), top(&mut up, y));
            up[p.max(q) as usize] = p.min(q);
        }
    }
    let (mut number, mut closed) = (HashMap::<u32, usize>::new(), vec![]);
    let piece: Vec<usize> = a.indices.chunks_exact(3).map(|f| { let t = top(&mut up, of[f[0] as usize]); *number.entry(t).or_insert_with(|| { closed.push(true); closed.len() - 1 }) }).collect();
    for (e, n) in edges { if n != 0 { closed[number[&top(&mut up, e[0])]] = false; } }
    (piece, closed)
}

/// `s` is how many metres a unit is. The rest pose is measured, with its feet on the ground.
pub fn masses(a: &Asset, recipe: &Recipe, s: f64) -> Result<Masses> {
    let (density, sets) = read(recipe, a)?;
    let (piece, closed) = pieces(a);
    let at = |v: u32| [0, 1, 2].map(|k| a.positions[3 * v as usize + k] as f64);
    let mut open: Vec<(String, f64)> = vec![];
    for (f, _) in a.indices.chunks_exact(3).zip(&piece).filter(|x| !closed[*x.1]) {
        let [x, y, z] = [f[0], f[1], f[2]].map(at);
        let name = a.region.get(f[0] as usize).and_then(|r| a.regions.get(*r as usize)).cloned().unwrap_or_default();
        let area = 0.5 * len(cross(sub(y, x), sub(z, x))) * s * s;
        match open.iter_mut().find(|o| o.0 == name) { Some(o) => o.1 += area, None => open.push((name, area)) }
    }
    let (lo, hi) = a.bounds();
    let h = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max) / COLUMNS;
    let mut bones = vec![Sums::default(); a.bones.len()];
    if h > 0.0 {
        // Where each closed skin crosses each upright column, and which way.
        let wide = [(((hi[0] - lo[0]) / h).ceil() as usize).max(1), (((hi[2] - lo[2]) / h).ceil() as usize).max(1)];
        let step = [(hi[0] - lo[0]) / wide[0] as f64, (hi[2] - lo[2]) / wide[1] as f64];
        let mut columns: Vec<Vec<(f64, bool, usize)>> = vec![vec![]; wide[0] * wide[1]];
        for (f, p) in a.indices.chunks_exact(3).zip(&piece).filter(|x| closed[*x.1]) {
            let ids = [f[0], f[1], f[2]];
            let t = ids.map(at);
            // From above: which side of an edge a column is on. The two triangles of an edge work it out from the same end.
            let side = |i: usize, k: usize, x: f64, z: f64| {
                let (i, k, by) = if t[i] < t[k] { (i, k, 1.0) } else { (k, i, -1.0) };
                by * ((t[k][0] - t[i][0]) * (z - t[i][2]) - (t[k][2] - t[i][2]) * (x - t[i][0]))
            };
            let range = |k: usize, c: usize| {
                let (a, b) = (t.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min), t.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max));
                let cell = |x: f64| (((x - lo[k]) / step[c]).floor().max(0.0) as usize).min(wide[c] - 1);
                cell(a)..=cell(b)
            };
            for i in range(0, 0) { for k in range(2, 1) {
                let (x, z) = (lo[0] + (i as f64 + 0.5) * step[0], lo[2] + (k as f64 + 0.5) * step[1]);
                let w = [side(1, 2, x, z), side(2, 0, x, z), side(0, 1, x, z)];
                let up = w.map(|w| w >= 0.0);
                if up[0] != up[1] || up[1] != up[2] { continue; }
                let all: f64 = w.iter().sum();
                if all == 0.0 { continue; }
                columns[i * wide[1] + k].push(((w[0] * t[0][1] + w[1] * t[1][1] + w[2] * t[2][1]) / all, up[0], *p));
            } }
        }
        let near = Bvh::new(&a.positions, &a.indices);
        // Which bones the skin nearest to a place goes with, of the pieces that it is inside of.
        let owners = |p: V3, inside: &[i32]| -> [(usize, f64); 12] {
            let mut out = [(0, 0.0); 12];
            if let Some(hit) = near.closest(p, f64::INFINITY, |f, _| inside[piece[f]] != 0) {
                let f = near.face(hit.face);
                let [x, y, z] = f.map(at);
                let n = cross(sub(y, x), sub(z, x));
                let part = |a: V3, b: V3| (dot(cross(sub(a, hit.point), sub(b, hit.point)), n) / dot(n, n).max(1e-300)).clamp(0.0, 1.0);
                let w = [part(y, z), part(z, x), part(x, y)];
                let all = w.iter().sum::<f64>().max(1e-12);
                for i in 0..3 { for k in 0..4 { let c = 4 * f[i] as usize + k; out[4 * i + k] = (a.skin_index[c] as usize, w[i] / all * a.skin_weight[c] as f64); } }
            }
            out
        };
        let parts: Vec<Vec<Sums>> = columns.par_iter_mut().enumerate().with_min_len(64).fold(|| (vec![Sums::default(); a.bones.len()], vec![0i32; closed.len()]), |(mut sums, mut inside), (c, hits)| {
            let (x, z) = (lo[0] + ((c / wide[1]) as f64 + 0.5) * step[0], lo[2] + ((c % wide[1]) as f64 + 0.5) * step[1]);
            hits.sort_by(|a, b| a.0.total_cmp(&b.0));
            for k in 0..hits.len() {
                inside[hits[k].2] += if hits[k].1 { 1 } else { -1 };
                let Some(next) = hits.get(k + 1) else { break };
                let (y0, y1) = (hits[k].0, next.0);
                if y1 <= y0 || inside.iter().all(|n| *n == 0) { continue; }
                let n = ((y1 - y0) / h).ceil().max(1.0);
                for i in 0..n as usize {
                    let p = [x, y0 + (i as f64 + 0.5) * (y1 - y0) / n, z];
                    let block = Sums::block(p, [step[0], (y1 - y0) / n, step[1]]);
                    for (b, w) in owners(p, &inside) { if w > 0.0 { sums[b].add(&block, w); } }
                }
            }
            inside.iter_mut().for_each(|n| *n = 0);
            (sums, inside)
        }).map(|x| x.0).collect();
        for p in &parts { for (b, o) in bones.iter_mut().zip(p) { b.add(o, 1.0); } }
    }
    // Volumes in units become kilograms and metres.
    let mut dense = vec![density; bones.len()];
    for set in &sets {
        let of = match (set.density, set.mass) {
            (Some(d), _) => d,
            (_, Some(m)) => { let v: f64 = set.bones.iter().map(|b| bones[*b].m).sum(); if v > 0.0 { m / (v * s * s * s) } else { 0.0 } }
            _ => unreachable!(),
        };
        for b in &set.bones { dense[*b] = of; }
    }
    let bones = bones.iter().zip(&dense).map(|(b, d)| {
        let m = b.mass();
        let k = d * s * s * s;
        Mass { mass: m.mass * k, at: scale(m.at, s), turn: m.turn.map(|x| x * k * s * s) }
    }).collect();
    Ok(Masses { bones, open })
}

impl Asset {
    /// The bones that a name means: a bone, both sides of one, or all of a limb's.
    pub fn named(&self, name: &str) -> Vec<usize> {
        let mut bones: Vec<usize> = self.layout.limbs.iter().filter(|(_, l)| l.uid == name || format!("{}{}", l.uid, l.suffix) == name)
            .flat_map(|(_, l)| l.bones.iter().filter_map(|b| self.bone_index.get(b).copied())).collect();
        if bones.is_empty() { bones.extend(["", "_L", "_R"].iter().filter_map(|s| self.bone_index.get(&format!("{name}{s}")))); }
        bones.sort_unstable();
        bones.dedup();
        bones
    }
}

/// For an agent: what each bone weighs, and what all that hangs on it does.
pub fn report(a: &Asset, recipe: &Recipe, s: f64) -> Result<Value> {
    let m = masses(a, recipe, s)?;
    let r = |x: f64| round_sig(x, 4);
    let units = |p: V3| scale(p, 1.0 / s).map(|x| round_dp(x, 4));
    let below = |b: usize| (0..a.bones.len()).filter(move |x| std::iter::successors(Some(*x), |x| a.bones[*x].parent).any(|x| x == b));
    let all = together(&m.bones);
    let rows: Vec<Value> = a.bones.iter().enumerate().filter_map(|(i, b)| {
        let hangs = together(below(i).map(|x| &m.bones[x]));
        if hangs.mass <= 0.0 { return None; }
        let own = &m.bones[i];
        let mut row = json!({"bone": b.name, "kg": r(own.mass), "withAllBelowKg": r(hangs.mass)});
        if own.mass > 0.0 { row["centre"] = json!(units(own.at)); row["inertia"] = json!(own.turn.map(r)); }
        // By as much as its centre is off to the side.
        let off = sub(hangs.at, scale(b.rest, s));
        if b.parent.is_some() { row["weightTurnsNm"] = json!(r(9.81 * hangs.mass * hypot2(off[0], off[2]))); }
        Some(row)
    }).collect();
    let mut out = json!({"kg": r(all.mass), "centre": units(all.at), "inertia": all.turn.map(r), "metersPerUnit": s, "bones": rows,
        "note": "kg, metres and newton metres, in the rest pose. centre is in recipe units with the feet on the ground. inertia is about the centre: xx, yy, zz, xy, yz, zx. weightTurnsNm is how hard the weight of all below a joint turns it, if nothing else holds that up."});
    if !m.open.is_empty() { out["notCounted"] = json!(m.open.iter().map(|(n, x)| json!({"region": n, "areaM2": r(*x), "why": "its skin is not closed, so nothing is inside it"})).collect::<Vec<_>>()); }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A creature whose skin is only these boxes, each by its middle, size and bone.
    fn boxes(list: &[(V3, V3, u16)]) -> (Asset, Recipe) {
        let r = Recipe::from_value(serde_json::from_str(include_str!("../../gb-tools/tests/fixtures/bodies/walker.json")).unwrap()).unwrap();
        let mut a = crate::asset::draft(&r).unwrap();
        for (c, size, bone) in list {
            let first = a.vertex_count() as u32;
            for i in 0..8 { a.positions.extend((0..3).map(|k| (c[k] + size[k] * (((i >> k) & 1) as f64 - 0.5)) as f32)); a.skin_index.extend([*bone, 0, 0, 0]); a.skin_weight.extend([1.0, 0.0, 0.0, 0.0]); a.region.push(0); }
            a.indices.extend([0, 2, 1, 1, 2, 3, 4, 5, 6, 5, 7, 6, 0, 1, 4, 1, 5, 4, 2, 6, 3, 3, 6, 7, 0, 4, 2, 2, 4, 6, 1, 3, 5, 3, 7, 5].map(|i| first + i));
        }
        a.report = json!({});
        (a, r)
    }
    fn near(a: f64, b: f64, by: f64) { assert!((a - b).abs() <= by * b.abs().max(1e-9), "{a} is not {b}"); }

    #[test]
    fn a_block_weighs_and_turns_as_the_formula_says() {
        let (a, r) = boxes(&[([0.3, 1.0, -0.2], [0.2, 0.5, 0.3], 3)]);
        let m = masses(&a, &r, 2.0).unwrap();
        assert!(m.open.is_empty() && m.bones.iter().enumerate().all(|(i, b)| (b.mass > 0.0) == (i == 3)));
        let (b, size) = (m.bones[3], [0.4, 1.0, 0.6]);
        near(b.mass, 240.0, 1e-5);
        for (k, want) in [0.6, 2.0, -0.4].iter().enumerate() { near(b.at[k], *want, 1e-5); }
        for k in 0..3 { near(b.turn[k], 20.0 * (size[(k + 1) % 3] * size[(k + 1) % 3] + size[(k + 2) % 3] * size[(k + 2) % 3]), 1e-4); assert!(b.turn[3 + k].abs() < 1e-3); }
    }

    #[test]
    fn what_two_share_counts_once_and_the_halves_make_the_whole() {
        // One half in the other, one inside it, and one beside it.
        let (a, r) = boxes(&[([0.0, 0.5, 0.0], [0.4, 0.4, 0.4], 2), ([0.2, 0.5, 0.0], [0.4, 0.4, 0.4], 3), ([0.0, 0.5, 0.0], [0.1, 0.1, 0.1], 4), ([0.6, 0.5, 0.0], [0.4, 0.4, 0.4], 5)]);
        let m = masses(&a, &r, 1.0).unwrap();
        let all = together(&m.bones);
        near(all.mass, 1000.0 * 1.0 * 0.4 * 0.4, 1e-3);
        near(all.at[0], 0.3, 1e-3);
        near(all.turn[1], all.mass / 12.0 * (1.0 + 0.16), 2e-3);
        near(all.turn[0], all.mass / 12.0 * 0.32, 2e-3);
    }

    #[test]
    fn an_open_skin_holds_nothing_and_is_listed() {
        let (mut a, r) = boxes(&[([0.0, 0.5, 0.0], [0.4, 0.4, 0.4], 2), ([1.0, 0.5, 0.0], [0.2, 0.2, 0.2], 3)]);
        let n = a.indices.len();
        a.indices.truncate(n - 3);
        let m = masses(&a, &r, 1.0).unwrap();
        // The box doesn't end on the edge of a column.
        near(together(&m.bones).mass, 64.0, 1e-2);
        assert!(m.open.len() == 1);
        near(m.open[0].1, 6.0 * 0.04 - 0.02, 1e-4);
    }
}
