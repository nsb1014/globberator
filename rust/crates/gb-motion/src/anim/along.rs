//! `along` ops: a chain of bones lies along a drawn curve. The bones keep
//! their lengths and turn no more about themselves than the curve makes them.
use super::m3::smooth;
use anyhow::{ensure, Context, Result};
use gb_core::json as j;
use gb_core::math::*;
use serde_json::Value;

/// Straight pieces between two path points.
const FINE: usize = 24;

pub struct Along {
    /// The path at each key.
    keys: Vec<(f64, Vec<V3>)>,
    /// The path goes on past its end by starting over from there.
    repeat: bool,
    /// How many times the whole path runs down the chain in the op's window.
    cycles: f64,
    /// From each joint of the chain to the next at rest, and past the last one.
    steps: Vec<V3>,
}

/// How a chain lies at one time.
pub struct Fit {
    /// The offset of each bone's local rotation.
    pub turns: Vec<Quat>,
    /// The angle between each bone and the one before, in degrees; the first against its own rest.
    pub bends: Vec<f64>,
    /// The furthest the path strays from the straight bones.
    pub gap: f64,
    /// Length of chain that has no path left to lie on.
    pub over: f64,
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
        Ok(Along { keys, repeat, cycles, steps })
    }

    pub fn length(&self) -> f64 { self.steps[..self.steps.len() - 1].iter().map(|s| len(*s)).sum() }

    /// Whether the last pose of a full window is the first one again.
    pub fn closes(&self) -> bool { (self.cycles - self.cycles.round()).abs() < 1e-6 && self.keys[0].1 == self.keys.last().unwrap().1 }

    /// The curve as a fine line from where the chain starts, long enough for all of it.
    fn line(&self, p: &[V3], u: f64) -> Vec<V3> {
        let draw = |p: &[V3], from: usize, to: usize| -> Vec<V3> {
            let mut out: Vec<V3> = (from..to).flat_map(|i| (0..FINE).map(move |k| (i, k))).map(|(i, k)| gb_parts::sweep::through(p, i, k as f64 / FINE as f64)).collect();
            out.push(p[to]);
            out
        };
        if !self.repeat { return draw(p, 0, p.len() - 1); }
        // One period, bent at its ends as it will be between two others.
        let n = p.len() - 1;
        let on = sub(p[n], p[0]);
        let more: Vec<V3> = (0..3).flat_map(|c| p[..n].iter().map(move |q| add(*q, scale(on, c as f64)))).chain([add(p[0], scale(on, 3.))]).collect();
        let one = draw(&more, n, 2 * n);
        let long: f64 = one.windows(2).map(|w| len(sub(w[1], w[0]))).sum();
        // Moving down the chain, the shape starts ever earlier on the path.
        let mut skip = (-self.cycles * u).rem_euclid(1.) * long;
        let copies = ((self.length() + len(*self.steps.last().unwrap())) / len(on)).ceil() as usize + 2;
        let mut all: Vec<V3> = (0..copies.min(4096)).flat_map(|c| one[..one.len() - 1].iter().map(move |q| add(*q, scale(on, c as f64)))).collect();
        let mut i = 0;
        while i + 2 < all.len() {
            let d = len(sub(all[i + 1], all[i]));
            if skip < d { all[i] = lerp3(all[i], all[i + 1], skip / d); break; }
            skip -= d;
            i += 1;
        }
        all.split_off(i)
    }

    /// Lay the chain on the path at clip time `t`, `u` of the way through the window.
    ///
    /// Between two keys each joint turns from its one bend to the other, eased
    /// like bone tracks. Blending the points instead would bunch the path up on the way.
    pub fn fit(&self, t: f64, u: f64) -> Fit {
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
        Fit { turns, bends, gap: a.gap.max(b.gap), over: a.over.max(b.over) }
    }

    /// The chain on one path.
    fn lay(&self, path: &[V3], u: f64) -> Fit {
        let line = self.line(path, u);
        let mut fit = Fit { turns: vec![], bends: vec![], gap: 0., over: 0. };
        let (mut at, mut seg, mut from) = (line[0], 0, 0.);
        let (mut turn, mut before) = (QID, None::<V3>);
        for (k, &step) in self.steps.iter().enumerate() {
            let reach = len(step);
            // The first place further on that is a bone's length away.
            let mut found = None;
            let mut stray: f64 = 0.;
            for i in seg..line.len() - 1 {
                let (a, d) = (sub(line[i], at), sub(line[i + 1], line[i]));
                let (qa, qb, qc) = (dot(d, d), 2. * dot(a, d), dot(a, a) - reach * reach);
                let root = qb * qb - 4. * qa * qc;
                if qa > 0. && root >= 0. {
                    let s = (-qb + root.sqrt()) / (2. * qa);
                    if s >= if i == seg { from } else { 0. } && s <= 1. { found = Some((i, s)); break; }
                }
            }
            let next = match found {
                Some((i, s)) => {
                    let next = lerp3(line[i], line[i + 1], s);
                    let way = norm(sub(next, at));
                    for p in &line[seg + 1..=i] { let v = sub(*p, at); stray = stray.max(len(sub(v, scale(way, dot(v, way))))); }
                    (seg, from) = (i, s);
                    next
                }
                None => {
                    // Straight on from the end of the path.
                    let last = line.len() - 1;
                    let end = norm(sub(line[last], line[last - 1]));
                    let (a, had) = (sub(line[last], at), len(sub(line[last], at)));
                    let b = dot(a, end);
                    let s = if seg == last - 1 && from >= 1. { reach } else { -b + (b * b - dot(a, a) + reach * reach).max(0.).sqrt() };
                    let next = if seg == last - 1 && from >= 1. { add(at, scale(end, reach)) } else { add(line[last], scale(end, s)) };
                    if k + 1 < self.steps.len() { fit.over += (reach - had).max(0.).max(if from >= 1. { reach } else { 0. }); }
                    (seg, from) = (last - 1, 1.);
                    next
                }
            };
            let way = norm(sub(next, at));
            fit.bends.push(dot(way, before.unwrap_or(norm(step))).clamp(-1., 1.).acos().to_degrees());
            if k + 1 < self.steps.len() { fit.gap = fit.gap.max(stray); }
            let now = quat_normalize(quat_mul(quat_from_unit_vectors(quat_rotate(turn, norm(step)), way), turn));
            fit.turns.push(quat_normalize(quat_mul(quat_conj(turn), now)));
            (turn, before, at) = (now, Some(way), next);
        }
        fit
    }
}
