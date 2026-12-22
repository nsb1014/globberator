//! `along` ops: a chain of bones lies along a drawn curve. The bones keep
//! their lengths and turn no more about themselves than the curve makes them.
use super::m3::smooth;
use anyhow::{ensure, Context, Result};
use gb_core::json as j;
use gb_core::math::*;
use serde_json::Value;
use std::sync::{Arc, Mutex};

/// Straight pieces between two path points.
const FINE: usize = 24;
/// The most pieces a repeating path may take to reach the end of a chain.
const PIECES: f64 = 100_000.;

/// A path at one key, as drawn and as a fine line.
struct Drawn {
    path: Vec<V3>,
    /// The whole path, or one time through it when it repeats.
    fine: Vec<V3>,
    /// How far on each repeat starts from the one before.
    on: Option<V3>,
    long: f64,
}

impl Drawn {
    fn new(path: Vec<V3>, repeat: bool) -> Self {
        let draw = |p: &[V3], from: usize, to: usize| -> Vec<V3> {
            let mut out: Vec<V3> = (from..to).flat_map(|i| (0..FINE).map(move |k| (i, k))).map(|(i, k)| gb_parts::sweep::through(p, i, k as f64 / FINE as f64)).collect();
            out.push(p[to]);
            out
        };
        let n = path.len() - 1;
        let on = repeat.then(|| sub(path[n], path[0]));
        let fine = match on {
            None => draw(&path, 0, n),
            // Bent at its ends as it will be between two others.
            Some(on) => {
                let more: Vec<V3> = (0..3).flat_map(|c| path[..n].iter().map(move |q| add(*q, scale(on, c as f64)))).chain([add(path[0], scale(on, 3.))]).collect();
                draw(&more, n, 2 * n)
            }
        };
        let long = fine.windows(2).map(|w| len(sub(w[1], w[0]))).sum();
        Drawn { path, fine, on, long }
    }

    /// Point `i` of the line, which has no end when it repeats.
    fn at(&self, i: usize) -> V3 {
        let Some(on) = self.on else { return self.fine[i] };
        let n = self.fine.len() - 1;
        add(self.fine[i % n], scale(on, (i / n) as f64))
    }

    /// The last point, for a path that has one.
    fn last(&self) -> usize { if self.on.is_some() { usize::MAX } else { self.fine.len() - 1 } }

    /// The piece `far` along the first time through, and how much of it is behind.
    fn from(&self, mut far: f64) -> (usize, f64) {
        for (i, w) in self.fine.windows(2).enumerate() {
            let d = len(sub(w[1], w[0]));
            if far < d { return (i, far / d); }
            far -= d;
        }
        (0, 0.)
    }
}

pub struct Along {
    /// The path at each key.
    keys: Vec<(f64, Drawn)>,
    /// How many times the whole path runs down the chain in the op's window.
    cycles: f64,
    /// From each joint of the chain to the next at rest, and past the last one.
    steps: Vec<V3>,
    /// The latest fits, by time: every bone of the chain asks for the same one,
    /// and a chain that follows later asks for its own.
    recent: Mutex<Vec<((u64, u64), Arc<Fit>)>>,
}

/// How a chain lies at one time.
pub struct Fit {
    /// The offset of each bone's local rotation.
    pub turns: Vec<Quat>,
    /// The angle between each bone and the one before, in degrees; the first against its own rest.
    pub bends: Vec<f64>,
    /// The furthest the path strays from the straight bones. Nothing between two
    /// different paths, where there is no path to compare with.
    pub gap: Option<f64>,
    /// Length of chain that has no path left to lie on. Nothing between two paths.
    pub over: Option<f64>,
}

fn read_path(v: &Value, at: &str) -> Result<Vec<V3>> {
    let p: Vec<V3> = serde_json::from_value(v.clone()).with_context(|| format!("{at}: expected two or more [x, y, z] points"))?;
    ensure!(p.len() >= 2 && p.iter().flatten().all(|x| x.is_finite()), "{at}: expected two or more [x, y, z] points");
    ensure!(p.windows(2).all(|w| len(sub(w[1], w[0])) > 1e-9), "{at}: two points in a row are the same");
    Ok(p)
}

impl Along {
    /// `span` is the op's window. Times in `keys` are on the clip, like `start`.
    pub fn new(r: &Value, path: &str, steps: Vec<V3>, mirror: bool, span: (f64, f64)) -> Result<Self> {
        let mut keys = match (r.get("path"), r.get("keys")) {
            (Some(p), None) => vec![(span.0, read_path(p, &format!("{path}.path"))?)],
            (None, Some(k)) => {
                let rows = k.as_array().filter(|k| !k.is_empty()).with_context(|| format!("{path}.keys: expected [[time, [[x, y, z], ...]], ...]"))?;
                rows.iter().enumerate().map(|(i, k)| {
                    let at = format!("{path}.keys[{i}]");
                    let t = k[0].as_f64().filter(|t| t.is_finite()).with_context(|| format!("{at}: expected [time, [[x, y, z], ...]]"))?;
                    Ok((t, read_path(&k[1], &at)?))
                }).collect::<Result<Vec<_>>>()?
            }
            _ => anyhow::bail!("{path}: give a path, or keys that change it over time"),
        };
        ensure!(keys.windows(2).all(|w| w[1].0 > w[0].0), "{path}.keys: times must go up");
        let repeat = j::b(r, "repeat").unwrap_or(false);
        let cycles = j::f(r, "cycles", 0.);
        ensure!(cycles == 0. || repeat, "{path}.cycles: a path runs down the chain only when it repeats; add \"repeat\": true");
        if repeat { ensure!(keys.iter().all(|k| len(sub(*k.1.last().unwrap(), k.1[0])) > 1e-9), "{path}.repeat: the path ends where it starts, so it has nowhere to go on to"); }
        if mirror { for p in keys.iter_mut().flat_map(|k| &mut k.1) { p[0] = -p[0]; } }
        let reach: f64 = steps.iter().map(|s| len(*s)).sum();
        let keys: Vec<(f64, Drawn)> = keys.into_iter().map(|(t, p)| (t, Drawn::new(p, repeat))).collect();
        for d in keys.iter().map(|k| &k.1) {
            let Some(on) = d.on else { continue };
            // Past this many repeats, no point is still within reach of any bone.
            let wide = d.fine.iter().map(|p| len(sub(*p, d.fine[0]))).fold(0., f64::max);
            let times = (reach + wide * steps.len() as f64) / len(on);
            ensure!(times * (d.fine.len() - 1) as f64 <= PIECES,
                "{path}.repeat: this path moves on only {:.4} each time, so the chain, {reach:.4} long, would need up to {times:.0} repeats. Draw a longer repeat, or one with fewer points", len(on));
        }
        Ok(Along { keys, cycles, steps, recent: Mutex::new(vec![]) })
    }

    pub fn length(&self) -> f64 { self.steps[..self.steps.len() - 1].iter().map(|s| len(*s)).sum() }

    /// Whether the last pose of a full window is the first one again.
    pub fn closes(&self) -> bool { (self.cycles - self.cycles.round()).abs() < 1e-6 && self.keys[0].1.path == self.keys.last().unwrap().1.path }

    /// Clip times in a window of `span` from `start` that show what the chain does:
    /// evenly spread, at every key, and right through a running shape, however fast it runs.
    pub fn moments(&self, start: f64, span: f64, wraps: bool) -> Vec<(f64, f64)> {
        let mut u: Vec<f64> = (0..=48).map(|i| i as f64 / 48.).collect();
        if span > 0. { u.extend(self.keys.iter().map(|k| if wraps { (k.0 - start).rem_euclid(1.) } else { k.0 - start } / span).filter(|u| (0. ..=1.).contains(u))); }
        if self.cycles.abs() > 1. {
            // Once through the shape; between keys, at places spread over all of its runs.
            u.extend((0..48).map(|i| i as f64 / 48. / self.cycles.abs()));
            if self.keys.len() > 1 { u.extend((0..192).map(|i| (i as f64 + (i as f64 * 0.618_033_988_75).fract()) / 192.)); }
        }
        u.into_iter().map(|u| { let t = start + span * u; (if wraps { t.rem_euclid(1.) } else { t }, u) }).collect()
    }

    /// The chain at clip time `t`, `u` of the way through the window.
    pub fn fit(&self, t: f64, u: f64) -> Arc<Fit> {
        let key = (t.to_bits(), u.to_bits());
        let mut recent = self.recent.lock().unwrap();
        if let Some(f) = recent.iter().find(|f| f.0 == key) { return f.1.clone(); }
        let fit = Arc::new(self.solve(t, u));
        if recent.len() > 3 { recent.remove(0); }
        recent.push((key, fit.clone()));
        fit
    }

    /// Lay the chain on the path at clip time `t`, `u` of the way through the window.
    ///
    /// Between two keys each joint turns from its one bend to the other, eased
    /// like bone tracks. Blending the points instead would bunch the path up on the way.
    fn solve(&self, t: f64, u: f64) -> Fit {
        if let Some(k) = self.keys.iter().find(|k| k.0 == t) { return self.lay(&k.1, u); }
        let i = self.keys.partition_point(|k| k.0 < t);
        if i == 0 { return self.lay(&self.keys[0].1, u); }
        let (a, Some(b)) = (&self.keys[i - 1], self.keys.get(i)) else { return self.lay(&self.keys[i - 1].1, u) };
        let s = smooth((t - a.0) / (b.0 - a.0));
        let (a, b) = (self.lay(&a.1, u), self.lay(&b.1, u));
        let turns: Vec<Quat> = a.turns.iter().zip(&b.turns).map(|(p, q)| quat_slerp(*p, *q, s)).collect();
        let (mut turn, mut before) = (QID, norm(self.steps[0]));
        let bends = turns.iter().zip(&self.steps).map(|(q, step)| {
            turn = quat_mul(turn, *q);
            let way = quat_rotate(turn, norm(*step));
            let bend = dot(way, before).clamp(-1., 1.).acos().to_degrees();
            before = way;
            bend
        }).collect();
        Fit { turns, bends, gap: None, over: None }
    }

    /// The chain on one path.
    fn lay(&self, line: &Drawn, u: f64) -> Fit {
        let (mut turns, mut bends, mut gap, mut over) = (vec![], vec![], 0f64, 0.);
        // Moving down the chain, a shape starts ever earlier on its path.
        let (mut seg, mut from) = if line.on.is_some() { line.from((-self.cycles * u).rem_euclid(1.) * line.long) } else { (0, 0.) };
        let mut at = lerp3(line.at(seg), line.at(seg + 1), from);
        let (mut turn, mut before) = (QID, None::<V3>);
        // How far the pieces from one joint to the next are from the bone between them.
        let strays = |on: std::ops::RangeInclusive<usize>, a: V3, b: V3| on.fold(0f64, |most, i| {
            let (v, d) = (sub(line.at(i), a), sub(b, a));
            most.max(len(sub(v, scale(d, (dot(v, d) / dot(d, d)).clamp(0., 1.)))))
        });
        for (k, &step) in self.steps.iter().enumerate() {
            let reach = len(step);
            // The first place further on that is a bone's length away.
            let mut found = None;
            for i in seg..line.last() {
                let (a, d) = (sub(line.at(i), at), sub(line.at(i + 1), line.at(i)));
                let (qa, qb, qc) = (dot(d, d), 2. * dot(a, d), dot(a, a) - reach * reach);
                let root = qb * qb - 4. * qa * qc;
                if qa > 0. && root >= 0. {
                    let s = (-qb + root.sqrt()) / (2. * qa);
                    if s >= if i == seg { from } else { 0. } && s <= 1. { found = Some((i, s)); break; }
                }
            }
            let inner = k + 1 < self.steps.len();
            let next = match found {
                Some((i, s)) => {
                    let next = lerp3(line.at(i), line.at(i + 1), s);
                    if inner { gap = gap.max(strays(seg + 1..=i, at, next)); }
                    (seg, from) = (i, s);
                    next
                }
                None => {
                    // Straight on from the end of the path.
                    let last = line.last();
                    let end = norm(sub(line.at(last), line.at(last - 1)));
                    let (a, had) = (sub(line.at(last), at), len(sub(line.at(last), at)));
                    let b = dot(a, end);
                    let s = if seg == last - 1 && from >= 1. { reach } else { -b + (b * b - dot(a, a) + reach * reach).max(0.).sqrt() };
                    let next = if seg == last - 1 && from >= 1. { add(at, scale(end, reach)) } else { add(line.at(last), scale(end, s)) };
                    if inner {
                        over += (reach - had).max(0.).max(if from >= 1. { reach } else { 0. });
                        // The rest of the path is all beside this one bone.
                        if from < 1. { gap = gap.max(strays(seg + 1..=last, at, next)); }
                    }
                    (seg, from) = (last - 1, 1.);
                    next
                }
            };
            let way = norm(sub(next, at));
            bends.push(dot(way, before.unwrap_or(norm(step))).clamp(-1., 1.).acos().to_degrees());
            let now = quat_normalize(quat_mul(quat_from_unit_vectors(quat_rotate(turn, norm(step)), way), turn));
            turns.push(quat_normalize(quat_mul(quat_conj(turn), now)));
            (turn, before, at) = (now, Some(way), next);
        }
        Fit { turns, bends, gap: Some(gap), over: Some(over) }
    }
}
