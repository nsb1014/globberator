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
use crate::skin::write_influences;
use anyhow::Result;
use gb_core::{json, math::*};
use rayon::prelude::*;
use serde_json::Value;
use std::collections::HashMap;

/// The spread at each joint, the limb's root first. One number is for the root alone.
pub fn read(limb: &Value, joints: usize) -> Result<Vec<f64>, (&'static str, &'static str)> {
    let wrong = |what| Err((what, "Give one number for the limb's root, or a list with one for each segment, from 0 (as narrow as clay.weightFalloff) to 1.5. Try 0.7"));
    let v = match limb.get("skinSpread") {
        None | Some(Value::Null) => return Ok(vec![]),
        Some(v) => v,
    };
    let list: Option<Vec<f64>> = match v { Value::Array(a) => a.iter().map(Value::as_f64).collect(), v => v.as_f64().map(|x| vec![x]) };
    match list {
        Some(l) if l.iter().any(|k| !(0.0..=1.5).contains(k)) => wrong("a spread is from 0 to 1.5"),
        Some(l) if l.len() > joints => wrong("there are more spreads than segments"),
        Some(_) if matches!(json::s(limb, "surface"), Some("independent" | "separate")) => Err(("this limb has a surface of its own, so there is no skin across its root to spread", "Remove skinSpread, or let the limb join the body with \"surface\": \"joined\"")),
        Some(l) => Ok(l),
        None => wrong("a spread is a number"),
    }
}

/// The clay's surface, and which regions may share skin.
pub struct Surface<'a> { pub positions: &'a [f32], pub indices: &'a [u32], pub region: &'a [u32], pub allowed: &'a [Vec<bool>] }

pub fn apply(lay: &Layout, bones: &HashMap<String, usize>, s: &Surface, index: &mut [u16], weight: &mut [f32]) -> Result<()> {
    for (_, limb) in &lay.limbs {
        let spreads = read(&limb.resolved, limb.bones.len()).unwrap_or_default();
        let own = lay.regions.iter().position(|r| *r == format!("{}{}", limb.uid, limb.suffix));
        // The root last, so that its share is what was asked for.
        for (i, k) in spreads.iter().enumerate().rev().filter(|(_, k)| **k > 0.0) {
            let Some(next) = limb.joints.get(i + 1) else { continue };
            let parent = if i == 0 { &limb.parent_bone } else { &limb.bones[i - 1] };
            let under = below(lay, bones, &limb.bones[i]);
            joint(s, own, *k, limb.joints[i], len(sub(*next, limb.joints[i])), &under, [bones[&limb.bones[i]], bones[parent]], &names(bones), bones, index, weight)?;
        }
    }
    Ok(())
}

fn names(bones: &HashMap<String, usize>) -> Vec<String> { let mut n = vec![String::new(); bones.len()]; for (k, i) in bones { n[*i] = k.clone(); } n }

/// Which bones turn with this one.
fn below(lay: &Layout, bones: &HashMap<String, usize>, root: &str) -> Vec<bool> {
    let parent: HashMap<&str, &str> = lay.bones.iter().filter_map(|b| Some((b.name.as_str(), b.parent.as_deref()?))).collect();
    let mut out = vec![false; bones.len()];
    for (name, i) in bones {
        let mut at = Some(name.as_str());
        while let Some(n) = at { if n == root { out[*i] = true; break; } at = parent.get(n).copied(); }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn joint(s: &Surface, own: Option<usize>, k: f64, at: V3, long: f64, under: &[bool], [bone, parent]: [usize; 2], names: &[String], bones: &HashMap<String, usize>, index: &mut [u16], weight: &mut [f32]) -> Result<()> {
    let far = 3.0 * long;
    let p = |v: usize| [0, 1, 2].map(|c| s.positions[3 * v + c] as f64);
    let ok = |v: usize| match (own, s.region.get(v)) { (Some(a), Some(&b)) => s.allowed.get(a).and_then(|r| r.get(b as usize)).copied().unwrap_or(true), _ => true };
    // Only the skin round the joint takes part.
    let mut local = vec![u32::MAX; s.positions.len() / 3];
    let mut all = vec![];
    for (v, l) in local.iter_mut().enumerate() { if len(sub(p(v), at)) < far && ok(v) { *l = all.len() as u32; all.push(v); } }
    let share = |v: usize| -> f64 { (0..4).filter(|c| under[index[4 * v + c] as usize]).map(|c| weight[4 * v + c] as f64).sum() };
    let was: Vec<f64> = all.iter().map(|v| share(*v)).collect();
    if was.iter().all(|w| *w > 0.999) || was.iter().all(|w| *w < 0.001) { return Ok(()); }
    let width: Vec<f64> = all.iter().map(|v| {
        let r = len(sub(p(*v), at));
        k * r.min(long) * (1.0 - smoothstep(2.0, 3.0, r / long))
    }).collect();
    let heat = Heat::new(s, &local, &all, &width);
    // Skin that was the limb's alone and now follows the body in part needs to know which of the
    // body's bones. Those spread into it in the same way.
    let mut rest: Vec<usize> = vec![];
    for (v, w) in all.iter().zip(&was) { if *w < 0.999 { for c in 0..4 { let b = index[4 * v + c] as usize; if weight[4 * v + c] > 0.0 && !under[b] && !rest.contains(&b) { rest.push(b); } } } }
    rest.sort_unstable();
    let of = |v: usize, b: usize| -> f64 { (0..4).filter(|c| index[4 * v + c] as usize == b).map(|c| weight[4 * v + c] as f64).sum() };
    let mut into: Vec<Vec<f64>> = rest.par_iter().map(|b| all.iter().map(|v| of(*v, *b)).collect::<Vec<_>>()).chain([was.clone()]).map(|w| heat.spread(&w)).collect();
    let now = into.pop().unwrap();
    let mut done = vec![];
    for (i, (&v, (&was, &now))) in all.iter().zip(was.iter().zip(&now)).enumerate() {
        let now = now.clamp(0.0, 1.0);
        if (now - was).abs() < 1e-4 { continue; }
        let mut acc: Vec<(String, f64)> = vec![];
        let mut put = |b: usize, w: f64| if w > 0.0 { match acc.iter_mut().find(|(n, _)| *n == names[b]) { Some(e) => e.1 += w, None => acc.push((names[b].clone(), w)) } };
        // Its own mix of bones on each side counts for as much of that side as it had.
        for c in 0..4 {
            let (b, w) = (index[4 * v + c] as usize, weight[4 * v + c] as f64);
            put(b, if under[b] { now * w } else { (1.0 - now) * w });
        }
        put(bone, now * (1.0 - was));
        let sum: f64 = into.iter().map(|o| o[i].max(0.0)).sum();
        if sum > 1e-9 { for (b, o) in rest.iter().zip(&into) { put(*b, (1.0 - now) * was * o[i].max(0.0) / sum); } } else { put(parent, (1.0 - now) * was); }
        let (mut a, mut w) = ([0u16; 4], [0f32; 4]);
        write_influences(&acc, bones, &mut a, &mut w)?;
        done.push((v, a, w));
    }
    for (v, a, w) in done { index[4 * v..4 * v + 4].copy_from_slice(&a); weight[4 * v..4 * v + 4].copy_from_slice(&w); }
    Ok(())
}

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

    fn spread(&self, from: &[f64]) -> Vec<f64> { let half = self.step(from); self.step(&half) }

    /// One implicit step: conjugate gradients on (hold + K) x = hold * from.
    fn step(&self, from: &[f64]) -> Vec<f64> {
        let n = from.len();
        let times = |x: &[f64]| -> Vec<f64> { (0..n).map(|i| self.diag[i] * x[i] - self.near[self.first[i]..self.first[i + 1]].iter().map(|(j, w)| w * x[*j as usize]).sum::<f64>()).collect() };
        let inner = |a: &[f64], b: &[f64]| -> f64 { a.iter().zip(b).map(|(a, b)| a * b).sum() };
        let mut x = from.to_vec();
        let mut r: Vec<f64> = times(&x).iter().enumerate().map(|(i, a)| self.hold[i] * from[i] - a).collect();
        let mut z: Vec<f64> = r.iter().zip(&self.diag).map(|(r, d)| r / d).collect();
        let mut d = z.clone();
        let mut rz = inner(&r, &z);
        for _ in 0..2000 {
            // Until the last correction is too small to see in a stored weight.
            if z.iter().all(|z| z.abs() < 1e-5) { break; }
            let ad = times(&d);
            let a = rz / inner(&d, &ad).max(1e-300);
            for i in 0..n { x[i] += a * d[i]; r[i] -= a * ad[i]; z[i] = r[i] / self.diag[i]; }
            let next = inner(&r, &z);
            let b = next / rz.max(1e-300);
            rz = next;
            for i in 0..n { d[i] = z[i] + b * d[i]; }
        }
        x
    }
}
