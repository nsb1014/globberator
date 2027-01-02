//! `skinSpread` on a limb: how widely the skin shares a joint's turn.
//!
//! When a limb turns, skin at a distance r from the joint has to close up or open by r times the
//! angle. The further out it is, the more skin has to take part, or it tears open on one side and
//! folds over itself on the other. `weightFalloff` gives every place the same narrow band. This
//! widens the band in proportion to r, so a deep haunch gets a wide one and the skin close to the
//! joint stays crisp.
//!
//! The limb's share of each vertex spreads over the surface like heat, for as long as gives a
//! width of `skinSpread` times r. It is solved for and not stepped, so the clay's voxel sets
//! neither the result nor much of the time.
use crate::layout::Layout;
use anyhow::Result;
use gb_core::{json, math::*};
use rayon::prelude::*;
use serde_json::{json as row, Value};
use std::collections::HashMap;

/// The spread at each joint, the limb's root first. One number is for the root alone.
pub fn read(limb: &Value, joints: usize) -> Result<Vec<f64>, (&'static str, Option<Value>, Value)> {
    let v = match limb.get("skinSpread") {
        None | Some(Value::Null) => return Ok(vec![]),
        Some(v) => v,
    };
    let wrong = |what| Err((what, Some(v.clone()), row!({"oneOf":[
        {"type":"number","minimum":0.0,"maximum":1.5},
        {"type":"array","maxItems":joints,"items":{"type":"number","minimum":0.0,"maximum":1.5}}
    ]})));
    let list: Option<Vec<f64>> = match v { Value::Array(a) => a.iter().map(Value::as_f64).collect(), v => v.as_f64().map(|x| vec![x]) };
    match list {
        Some(l) if l.iter().any(|k| !(0.0..=1.5).contains(k)) => wrong("a spread is from 0 to 1.5"),
        Some(l) if l.len() > joints => wrong("there are more spreads than segments"),
        Some(_) if matches!(json::s(limb, "surface"), Some("independent" | "separate")) => Err(("this limb has a surface of its own, so there is no skin across its root to spread", Some(v.clone()), row!({"const":null}))),
        Some(l) => Ok(l),
        None => wrong("a spread is a number"),
    }
}

/// The clay's surface, and which regions may share skin.
pub struct Surface<'a> { pub positions: &'a [f32], pub indices: &'a [u32], pub region: &'a [u32], pub allowed: &'a [Vec<bool>] }

/// Whether any limb asks for a spread at all.
pub fn wanted(lay: &Layout) -> bool { lay.limbs.iter().any(|(_, l)| read(&l.resolved, l.bones.len()).is_ok_and(|s| s.iter().any(|k| *k > 0.0))) }

/// What one joint's spread adds to the skin: (vertex, bone, weight), and how the solving went.
struct Change { rows: Vec<(usize, usize, f64)>, report: Value }

/// Spread every limb that asks for it. Each joint starts from the skin as it was and says what it
/// would add and take. Those add up, so it doesn't matter which side or joint comes first.
pub fn apply(lay: &Layout, bones: &HashMap<String, usize>, s: &Surface, index: &mut [u16], weight: &mut [f32]) -> Result<Vec<Value>> {
    let mut parent: Vec<Option<usize>> = vec![None; bones.len()];
    for b in &lay.bones { parent[bones[&b.name]] = b.parent.as_ref().and_then(|p| bones.get(p)).copied(); }
    let home = crate::connect::homes(lay, bones, &parent);
    let mut jobs = vec![];
    for (_, limb) in &lay.limbs {
        let own = lay.regions.iter().position(|r| *r == format!("{}{}", limb.uid, limb.suffix));
        for (i, k) in read(&limb.resolved, limb.bones.len()).unwrap_or_default().into_iter().enumerate().filter(|(_, k)| *k > 0.0) {
            let Some(next) = limb.joints.get(i + 1) else { continue };
            let above = if i == 0 { &limb.parent_bone } else { &limb.bones[i - 1] };
            jobs.push(Joint { name: &limb.bones[i], own, k, at: limb.joints[i], long: len(sub(*next, limb.joints[i])), bone: bones[&limb.bones[i]], above: bones[above] });
        }
    }
    let changes: Vec<Change> = jobs.par_iter().filter_map(|j| j.change(s, &parent, &home, index, weight)).collect();
    let mut all: std::collections::BTreeMap<usize, Vec<(usize, f64)>> = Default::default();
    let mut report = vec![];
    for c in changes {
        for (v, b, w) in c.rows { add_to(all.entry(v).or_default(), b, w); }
        report.push(c.report);
    }
    // Limbs set nearly on top of each other can together ask for more of the body's skin than
    // there is. `four` then leaves the body none, and each gets its part of what there was.
    for (v, change) in all {
        let mut mix = vec![];
        for c in 4 * v..4 * v + 4 { if weight[c] > 0.0 { add_to(&mut mix, index[c] as usize, weight[c] as f64); } }
        for (b, w) in change { add_to(&mut mix, b, w); }
        let kept = four(mix, &parent);
        for (c, k) in (4 * v..4 * v + 4).zip(0..) { (index[c], weight[c]) = kept.get(k).map_or((0, 0.0), |(b, w)| (*b as u16, *w as f32)); }
    }
    Ok(report)
}

fn add_to(mix: &mut Vec<(usize, f64)>, bone: usize, w: f64) { match mix.iter_mut().find(|e| e.0 == bone) { Some(e) => e.1 += w, None => mix.push((bone, w)) } }

/// The skin holds four bones. One that has to go gives its weight to the nearest that stays, a
/// knee's to the hip or the ankle and not to the body, so that a limb keeps its share.
fn four(mut mix: Vec<(usize, f64)>, parent: &[Option<usize>]) -> Vec<(usize, f64)> {
    mix.retain(|e| e.1 > 0.0);
    mix.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    for (b, w) in mix.split_off(mix.len().min(4)) {
        if let Some(k) = nearest(b, mix.iter().map(|e| e.0).enumerate(), parent) { mix[k].1 += w; }
    }
    let sum: f64 = mix.iter().map(|e| e.1).sum();
    mix.iter_mut().for_each(|e| e.1 /= sum.max(1e-12));
    mix.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    mix
}

/// Which of some bones, each with its key, is the fewest steps through the tree from `bone`, and for as many
/// steps the one that shares more of the way up.
pub(crate) fn nearest(bone: usize, among: impl Iterator<Item = (usize, usize)>, parent: &[Option<usize>]) -> Option<usize> {
    let up = |b: usize| -> Vec<usize> { std::iter::successors(Some(b), |b| parent[*b]).collect() };
    let from = up(bone);
    among.min_by_key(|(_, b)| {
        let to = up(*b);
        let same = from.iter().rev().zip(to.iter().rev()).take_while(|(a, b)| a == b).count();
        (from.len() + to.len() - 2 * same, usize::MAX - same)
    }).map(|(k, _)| k)
}

struct Joint<'a> { name: &'a str, own: Option<usize>, k: f64, at: V3, long: f64, bone: usize, above: usize }

impl Joint<'_> {
    fn change(&self, s: &Surface, parent: &[Option<usize>], home: &[Vec<usize>], index: &[u16], weight: &[f32]) -> Option<Change> {
        let (at, long) = (self.at, self.long);
        let under: Vec<bool> = (0..parent.len()).map(|b| std::iter::successors(Some(b), |b| parent[*b]).any(|b| b == self.bone)).collect();
        let p = |v: usize| [0, 1, 2].map(|c| s.positions[3 * v + c] as f64);
        let may = |a: usize, b: usize| s.allowed.get(a).and_then(|r| r.get(b)).copied().unwrap_or(true);
        // Skin of a region that isn't joined to this limb keeps its weights, and holds what is
        // beside it to them so that no edge appears between the two.
        let open = |v: usize| self.own.is_none_or(|o| may(o, s.region[v] as usize));
        let mut local = vec![u32::MAX; s.positions.len() / 3];
        let mut all = vec![];
        for (v, l) in local.iter_mut().enumerate() { if len(sub(p(v), at)) < 3.0 * long { *l = all.len() as u32; all.push(v); } }
        let mixed = |v: usize| (4 * v..4 * v + 4).map(|c| (index[c] as usize, weight[c] as f64)).filter(|e| e.1 > 0.0);
        let was: Vec<f64> = all.iter().map(|v| mixed(*v).filter(|e| under[e.0]).map(|e| e.1).sum()).collect();
        if was.iter().all(|w| *w > 0.999) || was.iter().all(|w| *w < 0.001) { return None; }
        let width: Vec<f64> = all.iter().map(|v| {
            let r = len(sub(p(*v), at));
            if open(*v) { self.k * r.min(long) * (1.0 - smoothstep(2.0, 3.0, r / long)) } else { 0.0 }
        }).collect();
        let heat = Heat::new(s, &local, &all, &width);
        // Skin that was the limb's alone and now follows the body in part needs to know which of
        // the body's bones. Those spread into it in the same way, but never another limb's.
        let of_region = |b: usize, r: usize| home[b].is_empty() || home[b].iter().any(|h| may(r, *h));
        let ours = |b: usize| !under[b] && self.own.is_none_or(|o| of_region(b, o));
        let mut rest: Vec<usize> = all.iter().zip(&was).filter(|(_, w)| **w < 0.999).flat_map(|(v, _)| mixed(*v).map(|e| e.0)).filter(|b| ours(*b)).collect();
        rest.sort_unstable();
        rest.dedup();
        let mut fields: Vec<(Vec<f64>, usize)> = rest.par_iter().map(|b| all.iter().map(|v| mixed(*v).filter(|e| e.0 == *b).map(|e| e.1).sum()).collect::<Vec<f64>>()).chain([was.clone()]).map(|w| heat.spread(&w)).collect();
        let steps = fields.iter().map(|f| f.1).max().unwrap_or(0);
        let now = fields.pop()?.0;
        let mut rows = vec![];
        let mut seen = 0;
        for (i, &v) in all.iter().enumerate().filter(|(_, v)| open(**v)) {
            let (was, now) = (was[i], now[i].clamp(0.0, 1.0));
            let more = now - was;
            if more.abs() < 1e-4 { continue; }
            // What the limb gets goes to the joint's bone. What the body gets goes to its bones as
            // they lie around here, or to the nearest one up from the joint that may hold this
            // skin. With none, the skin stays as it is.
            let to: Vec<(usize, f64)> = if more > 0.0 { vec![(self.bone, 1.0)] } else {
                let here = |b: usize| of_region(b, s.region[v] as usize);
                let near: Vec<(usize, f64)> = rest.iter().zip(&fields).filter(|(b, _)| here(**b)).map(|(b, f)| (*b, f.0[i].max(0.0))).collect();
                if near.iter().map(|o| o.1).sum::<f64>() > 1e-9 { near } else {
                    std::iter::successors(Some(self.above), |b| parent[*b]).find(|b| here(*b) && ours(*b)).map(|b| (b, 1.0)).into_iter().collect()
                }
            };
            let sum: f64 = to.iter().map(|t| t.1).sum();
            if sum <= 0.0 { continue; }
            seen += 1;
            // The side that gives keeps its own mix of bones.
            let (from, share) = if more > 0.0 { (false, more / (1.0 - was)) } else { (true, -more / was) };
            rows.extend(mixed(v).filter(|e| under[e.0] == from).map(|(b, w)| (v, b, -w * share)));
            rows.extend(to.into_iter().map(|(b, w)| (v, b, more.abs() * w / sum)));
        }
        Some(Change { rows, report: row!({"bone": self.name, "spread": self.k, "vertices": seen, "steps": steps, "settled": steps < MOST}) })
    }
}

/// Far more than it takes: the finest clay needs a few hundred.
const MOST: usize = 2000;

/// Heat over a patch of the surface, for longer where `width` is greater.
struct Heat { near: Vec<(u32, f64)>, first: Vec<usize>, hold: Vec<f64>, diag: Vec<f64> }

impl Heat {
    fn new(s: &Surface, local: &[u32], all: &[usize], width: &[f64]) -> Self {
        let p = |v: usize| [0, 1, 2].map(|c| s.positions[3 * v + c] as f64);
        let mut near: Vec<Vec<(u32, f64)>> = vec![vec![]; all.len()];
        let mut area = vec![0.0; all.len()];
        for t in s.indices.chunks_exact(3) {
            let l = [0, 1, 2].map(|k| local[t[k] as usize]);
            if l.contains(&u32::MAX) { continue; }
            let q = [0, 1, 2].map(|k| p(t[k] as usize));
            let two = len(cross(sub(q[1], q[0]), sub(q[2], q[0])));
            for k in 0..3 {
                area[l[k] as usize] += two / 6.0;
                let (a, b) = ((k + 1) % 3, (k + 2) % 3);
                // The usual cotangent weight, kept positive so that no share leaves 0 to 1.
                let w = (0.5 * dot(sub(q[a], q[k]), sub(q[b], q[k])) / two.max(1e-30)).clamp(0.01, 10.0);
                for (i, j) in [(l[a], l[b]), (l[b], l[a])] {
                    match near[i as usize].iter_mut().find(|e| e.0 == j) { Some(e) => e.1 += w, None => near[i as usize].push((j, w)) }
                }
            }
        }
        // Heat for a time T spreads by 2T along each way: a width over the surface of 2 sqrt(T).
        // Two steps of half of it come close to the bell shape.
        let least = 1e-3 * width.iter().copied().fold(1e-12, f64::max);
        let hold: Vec<f64> = area.iter().zip(width).map(|(a, w)| a.max(1e-30) * 8.0 / w.max(least).powi(2)).collect();
        let diag = hold.iter().zip(&near).map(|(h, n)| h + n.iter().map(|e| e.1).sum::<f64>()).collect();
        let first = std::iter::once(0).chain(near.iter().scan(0, |at, n| { *at += n.len(); Some(*at) })).collect();
        Self { near: near.concat(), first, hold, diag }
    }

    /// The result, and the most rounds a step took.
    fn spread(&self, from: &[f64]) -> (Vec<f64>, usize) { let (half, a) = self.step(from); let (all, b) = self.step(&half); (all, a.max(b)) }

    /// One implicit step: conjugate gradients on (hold + K) x = hold * from.
    fn step(&self, from: &[f64]) -> (Vec<f64>, usize) {
        let n = from.len();
        let times = |x: &[f64]| -> Vec<f64> { (0..n).map(|i| self.diag[i] * x[i] - self.near[self.first[i]..self.first[i + 1]].iter().map(|(j, w)| w * x[*j as usize]).sum::<f64>()).collect() };
        let inner = |a: &[f64], b: &[f64]| -> f64 { a.iter().zip(b).map(|(a, b)| a * b).sum() };
        let mut x = from.to_vec();
        let mut r: Vec<f64> = times(&x).iter().enumerate().map(|(i, a)| self.hold[i] * from[i] - a).collect();
        let mut z: Vec<f64> = r.iter().zip(&self.diag).map(|(r, d)| r / d).collect();
        let mut d = z.clone();
        let mut rz = inner(&r, &z);
        for round in 0..MOST {
            // Until the last correction is too small to see in a stored weight.
            if z.iter().all(|z| z.abs() < 1e-5) { return (x, round); }
            let ad = times(&d);
            let a = rz / inner(&d, &ad).max(1e-300);
            for i in 0..n { x[i] += a * d[i]; r[i] -= a * ad[i]; z[i] = r[i] / self.diag[i]; }
            let next = inner(&r, &z);
            let b = next / rz.max(1e-300);
            rz = next;
            for i in 0..n { d[i] = z[i] + b * d[i]; }
        }
        (x, MOST)
    }
}

#[cfg(test)]
mod factual_error_tests {
    use super::*;

    #[test]
    fn invalid_spread_reports_the_accepted_form_and_range() {
        let bad = serde_json::json!({"skinSpread": 1.6});
        let (_, received, allowed) = read(&bad, 1).unwrap_err();
        assert_eq!(received,Some(row!(1.6)));
        assert_eq!(allowed, row!({"oneOf":[{"type":"number","minimum":0.0,"maximum":1.5},{"type":"array","maxItems":1,"items":{"type":"number","minimum":0.0,"maximum":1.5}}]}));
        assert_eq!(read(&row!({"skinSpread":1.5}),1).unwrap(), vec![1.5]);
    }
}
