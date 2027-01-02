//! Sculpt operations on a sampled field, before meshing.
//!
//! Each operation edits the grid's values inside its bounded box, in rest
//! space, in order. Its weight at a point is its mask's weight (1 inside the
//! mask, easing to 0 over `falloff` outside it) times one minus each
//! protected zone's weight. Outside its box every weight is exactly 0 and the
//! value is left untouched. [`apply`] with `dense` visits every cell instead
//! of the boxes; it is the slow reference the bounded path must match.
//!
//! Cells far from every primitive hold the [`OUTSIDE`] placeholder rather
//! than a distance. Before the first operation, placeholder cells inside any
//! operation's box (one cell wider) are refilled with the hard union of the
//! primitives' distances, so an edit grows or smooths against real values.
use crate::field::{Grid, OUTSIDE};
use crate::prim::{Bounds, Prim};
use anyhow::{bail, Result};
use gb_core::math::*;
use rayon::prelude::*;

/// A region of rest space, as a signed distance: negative inside.
#[derive(Clone)]
pub enum Mask {
    Sphere { c: V3, r: f64 },
    Capsule { a: V3, b: V3, r: f64 },
    /// Within `r` of the polyline.
    Curve { points: Vec<V3>, r: f64 },
    /// As a curve, once [`Mask::lay`] has put it on the skin. `on` is a region
    /// of the surface to draw on, by number.
    Path { points: Vec<V3>, r: f64, on: Option<u32>, runs: Runs,
        source_path: String, source_on: Option<serde_json::Value> },
    /// The half-space behind the plane through `p` with outward normal `n`.
    Plane { p: V3, n: V3 },
    /// Nearer the `inside` clay than the `outside` clay, within `bounds`.
    Split { inside: Vec<Prim>, outside: Vec<Prim>, bounds: Bounds },
    Union(Vec<Mask>),
    Intersect(Vec<Mask>),
    Invert(Box<Mask>),
}

/// A long line in runs of [`RUN`] pieces: a ball round each, and how far along
/// it starts. Empty for a short one.
#[derive(Clone, Default)]
pub struct Runs(Vec<(V3, f64, f64)>);
const RUN: usize = 8;

impl Runs {
    fn of(points: &[V3]) -> Runs {
        let mut along = 0.0;
        Runs((0..points.len().saturating_sub(1)).step_by(RUN).map(|i| {
            let p = &points[i..points.len().min(i + RUN + 1)];
            let c = scale(p.iter().fold([0.0; 3], |s, q| add(s, *q)), 1.0 / p.len() as f64);
            let out = (c, p.iter().map(|q| len(sub(*q, c))).fold(0.0, f64::max), along);
            along += p.windows(2).map(|w| len(sub(w[1], w[0]))).sum::<f64>();
            out
        }).collect())
    }
}

/// The place on a line nearest `p`: which piece it is on, where, and how far.
fn on_line(points: &[V3], runs: &Runs, p: V3) -> (usize, V3, f64) {
    let mut best = (0, points[0], f64::INFINITY);
    let mut look = |i: usize, w: &[V3]| { let c = on_segment(p, w[0], w[1]); let d = len(sub(p, c)); if d < best.2 { best = (i, c, d); } best.2 };
    if runs.0.is_empty() { for (i, w) in points.windows(2).enumerate() { look(i, w); } return best; }
    let mut run = |k: usize| { let i = k * RUN; let mut d = f64::INFINITY; for (j, w) in points[i..points.len().min(i + RUN + 1)].windows(2).enumerate() { d = look(i + j, w); } d };
    let far = |k: usize| len(sub(p, runs.0[k].0)) - runs.0[k].1;
    // The likeliest run first, so that most of the others need no look.
    let first = (0..runs.0.len()).min_by(|&a, &b| far(a).total_cmp(&far(b))).unwrap();
    let mut least = run(first);
    for k in 0..runs.0.len() { if k != first && far(k) < least { least = run(k); } }
    best
}

/// Distance stand-in outside a split mask's bounds.
const FAR: f64 = 1e6;

fn on_segment(p: V3, a: V3, b: V3) -> V3 {
    let ab = sub(b, a);
    let l2 = dot(ab, ab);
    let t = if l2 > 0.0 { (dot(sub(p, a), ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
    add(a, scale(ab, t))
}

fn segment(p: V3, a: V3, b: V3) -> f64 { len(sub(p, on_segment(p, a, b))) }

fn hard_union(prims: &[Prim], p: V3) -> f64 {
    let mut f = f64::INFINITY;
    for q in prims {
        let d = q.sdf(p);
        f = if q.subtract { f.max(-d) } else { f.min(d) };
    }
    f
}

fn merge(a: Option<Bounds>, b: Option<Bounds>, union: bool) -> Option<Bounds> {
    match (a, b) {
        (Some(a), Some(b)) => Some(if union {
            Bounds { min: [0, 1, 2].map(|k| a.min[k].min(b.min[k])), max: [0, 1, 2].map(|k| a.max[k].max(b.max[k])) }
        } else {
            Bounds { min: [0, 1, 2].map(|k| a.min[k].max(b.min[k])), max: [0, 1, 2].map(|k| a.max[k].min(b.max[k])) }
        }),
        (x, None) | (None, x) => if union { None } else { x },
    }
}

impl Mask {
    pub fn distance(&self, p: V3) -> f64 {
        match self {
            Mask::Sphere { c, r } => len(sub(p, *c)) - r,
            Mask::Capsule { a, b, r } => segment(p, *a, *b) - r,
            Mask::Curve { points, r } => on_line(points, &Runs::default(), p).2 - r,
            Mask::Path { points, r, runs, .. } => on_line(points, runs, p).2 - r,
            Mask::Plane { p: o, n } => dot(sub(p, *o), *n),
            Mask::Split { inside, outside, bounds } => {
                if !bounds.contains(p, 0.0) { return FAR; }
                let din = inside.iter().filter(|q| !q.subtract).map(|q| q.sdf(p)).fold(f64::INFINITY, f64::min);
                let dout = outside.iter().filter(|q| !q.subtract).map(|q| q.sdf(p)).fold(FAR, f64::min);
                0.5 * (din - dout)
            }
            Mask::Union(m) => m.iter().map(|m| m.distance(p)).fold(f64::INFINITY, f64::min),
            Mask::Intersect(m) => m.iter().map(|m| m.distance(p)).fold(f64::NEG_INFINITY, f64::max),
            Mask::Invert(m) => -m.distance(p),
        }
    }

    /// A box holding every point at distance 0 or less, or None when the
    /// mask is unbounded (a plane or an inversion on its own).
    pub fn bounds(&self) -> Option<Bounds> {
        match self {
            Mask::Sphere { c, r } => Some(Bounds::padded(*c, *c, *r)),
            Mask::Capsule { a, b, r } => Some(Bounds::padded([0, 1, 2].map(|k| a[k].min(b[k])), [0, 1, 2].map(|k| a[k].max(b[k])), *r)),
            Mask::Curve { points, r } | Mask::Path { points, r, .. } => {
                let lo = [0, 1, 2].map(|k| points.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min));
                let hi = [0, 1, 2].map(|k| points.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max));
                Some(Bounds::padded(lo, hi, *r))
            }
            Mask::Plane { .. } | Mask::Invert(_) => None,
            Mask::Split { bounds, .. } => Some(*bounds),
            Mask::Union(m) => m.iter().map(Mask::bounds).reduce(|a, b| merge(a, b, true)).flatten(),
            Mask::Intersect(m) => m.iter().map(Mask::bounds).reduce(|a, b| merge(a, b, false)).flatten(),
        }
    }

    /// The nearest place on what the mask is drawn round (a point or a line),
    /// and the mask's radius about it. None for a mask with no such middle,
    /// which a union has only when all its members do: elsewhere its distance
    /// would be to something else.
    pub fn core(&self, p: V3) -> Option<(V3, f64)> {
        match self {
            Mask::Sphere { c, r } => Some((*c, *r)),
            Mask::Capsule { a, b, r } => Some((on_segment(p, *a, *b), *r)),
            Mask::Curve { points, r } => Some((on_line(points, &Runs::default(), p).1, *r)),
            Mask::Path { points, r, runs, .. } => Some((on_line(points, runs, p).1, *r)),
            Mask::Union(m) => {
                // The member whose distance the union gives, clipped or not.
                let mut best: (Option<(V3, f64)>, f64) = (None, f64::INFINITY);
                for m in m {
                    let (c, d) = (m.core(p)?, m.distance(p));
                    if best.0.is_none() || d < best.1 { best = (Some(c), d); }
                }
                best.0
            }
            Mask::Intersect(m) => m.iter().find_map(|m| m.core(p)),
            _ => None,
        }
    }

    /// How far along the mask's line `p` is, and how long the line is. None
    /// for a mask that isn't drawn along one line.
    pub fn along(&self, p: V3) -> Option<(f64, f64)> {
        let of = |points: &[V3], runs: &Runs| {
            let long = |a: usize, b: usize| points[a..=b].windows(2).map(|w| len(sub(w[1], w[0]))).sum::<f64>();
            let (i, c, _) = on_line(points, runs, p);
            let from = |i: usize| runs.0.get(i / RUN).map_or_else(|| long(0, i), |r| r.2 + long(i / RUN * RUN, i));
            (from(i) + len(sub(c, points[i])), from(points.len() - 2) + long(points.len() - 2, points.len() - 1))
        };
        match self {
            Mask::Capsule { a, b, .. } => Some((len(sub(on_segment(p, *a, *b), *a)), len(sub(*b, *a)))),
            Mask::Curve { points, .. } => Some(of(points, &Runs::default())),
            Mask::Path { points, runs, .. } => Some(of(points, runs)),
            Mask::Intersect(m) => m.iter().find_map(|m| m.along(p)),
            _ => None,
        }
    }

    /// How much of an open line's mark is left near `p`: none at its ends,
    /// all of it `over` further in, or a third of the way along a short line.
    fn ends(&self, p: V3, over: f64) -> f64 {
        match self {
            Mask::Curve { points, .. } | Mask::Path { points, .. } if points.first() != points.last() => {
                let (along, whole) = self.along(p).unwrap();
                let s = (along.min(whole - along) / over.min(whole / 3.0).max(1e-9)).min(1.0);
                s * (2.0 - s)
            }
            Mask::Intersect(m) => m.iter().find(|m| m.core(p).is_some()).map_or(1.0, |m| m.ends(p, over)),
            Mask::Union(m) => m.iter().min_by(|a, b| a.distance(p).total_cmp(&b.distance(p))).map_or(1.0, |m| m.ends(p, over)),
            _ => 1.0,
        }
    }

    /// Whether any part of it is a path.
    pub fn has_path(&self) -> bool {
        match self {
            Mask::Path { .. } => true,
            Mask::Union(m) | Mask::Intersect(m) => m.iter().any(Mask::has_path),
            Mask::Invert(m) => m.has_path(),
            _ => false,
        }
    }

    /// Put every path in it where `put` says its points go, on the surface it names.
    pub fn lay(&mut self, put: &dyn Fn(&[V3], Option<u32>, &str, Option<&serde_json::Value>) -> Result<Vec<V3>>) -> Result<()> {
        match self {
            Mask::Path { points, on, runs, source_path, source_on, .. } => { *points = put(points, *on, source_path, source_on.as_ref())?; *runs = Runs::of(points); }
            Mask::Union(m) | Mask::Intersect(m) => for m in m { m.lay(put)?; },
            Mask::Invert(m) => m.lay(put)?,
            _ => {}
        }
        Ok(())
    }
}

/// 1 at or inside the mask, easing to 0 at `falloff` outside it (smoothstep).
#[inline]
pub fn weight(d: f64, falloff: f64) -> f64 {
    if d <= 0.0 { return 1.0; }
    if d >= falloff { return 0.0; }
    let s = 1.0 - d / falloff;
    s * s * (3.0 - 2.0 * s)
}

#[derive(Clone, Debug)]
pub enum Kind {
    /// Move the surface out by the distance (negative: in).
    Inflate(f64),
    /// Blend each value toward its six neighbours' mean, per iteration.
    Smooth { strength: f64, iterations: usize },
    /// Carry the field along the vector.
    Grab(V3),
    /// Blend the field toward the plane through the frame origin with this normal.
    Flatten { strength: f64, normal: V3 },
    /// Turn about the frame's x axis, growing to `degrees` at `length` along z.
    Bend { degrees: f64, length: f64 },
    /// Turn about the frame's z axis, growing to `degrees` at `length` along it.
    Twist { degrees: f64, length: f64 },
    /// Scale across the frame's z axis, reaching `scale` at `length` along it.
    Taper { scale: f64, length: f64 },
    /// Value noise of this amplitude and feature size, from the seed.
    Noise { amount: f64, size: f64, seed: u64 },
    /// A soft outer envelope: move the surface out by `offset`, then relax
    /// it toward its neighbours' mean at half strength `iterations` times,
    /// so gaps and creases narrower than twice the offset close.
    Envelope { offset: f64, iterations: usize },
    /// Draw the surface toward the mask's middle by the share `pinch`, and
    /// move it out by `raise` (negative: in) with a sharp edge along that middle.
    Crease { raise: f64, pinch: f64 },
    /// Broad rolls side by side along the mask's line, each about `size` wide
    /// and round on top. `uneven` (0 to 1) varies their widths and heights and
    /// makes them wander, from the seed.
    Folds { height: f64, size: f64, uneven: f64, seed: u64 },
}

#[derive(Clone)]
pub struct Op {
    pub id: String,
    pub kind: Kind,
    pub mask: Mask,
    pub falloff: f64,
    /// Protected zones and the band over which each releases.
    pub protect: Vec<(Mask, f64)>,
    pub origin: V3,
    /// Frame axes x, y, z in world space.
    pub axes: [V3; 3],
}

impl Op {
    #[inline]
    pub fn weight(&self, p: V3) -> f64 {
        let mut w = weight(self.mask.distance(p), self.falloff);
        if w <= 0.0 { return 0.0; }
        for (m, band) in &self.protect { w *= 1.0 - weight(m.distance(p), *band); }
        w
    }

    /// A crease's weight: straight down to the middle, with no round bottom.
    /// `f` is how far `p` is from the skin, so the width is measured along the
    /// skin and the cut goes as deep as `raise` says.
    fn sharp(&self, p: V3, f: f64, raise: f64) -> f64 {
        let w = self.weight(p);
        if w <= 0.0 { return 0.0; }
        let d = self.mask.distance(p).max(0.0);
        let along = 1.0 - (d * d - f * f).max(0.0).sqrt() / self.falloff;
        let deep = raise.abs().min(0.99 * self.falloff);
        // The last is what the protected zones leave of it.
        along * along * self.mask.ends(p, self.falloff) * weight(d - deep, self.falloff - deep) * w / weight(d, self.falloff)
    }

    /// How high the rolls stand at `p`, from 0 in the valleys and past the
    /// line's ends to 1.
    fn rolls(&self, p: V3, size: f64, uneven: f64, seed: u64) -> f64 {
        let Some((s, whole)) = self.mask.along(p) else { return 0.0 };
        let count = (whole / size).round().max(1.0);
        let size = whole / count;
        // None at the ends, where the rolls meet the plain skin.
        let wander = 0.3 * uneven * s.min(whole - s).clamp(0.0, size) * noise(scale(self.local(p), 0.4 / size), seed);
        let u = (s + wander).clamp(0.0, whole) / size;
        // The valley between two rolls sits up to a quarter of a roll off.
        let valley = |i: f64| if i <= 0.0 || i >= count { i } else { i + 0.25 * uneven * hash(i as i64, 0, 1, seed) };
        let mut i = u.floor().min(count - 1.0);
        if u < valley(i) { i -= 1.0 } else if u > valley(i + 1.0) { i += 1.0 }
        let t = 2.0 * (u - valley(i)) / (valley(i + 1.0) - valley(i)) - 1.0;
        (1.0 - t * t).max(0.0) * (1.0 - 0.25 * uneven * (1.0 + hash(i as i64, 0, 2, seed)))
    }

    /// Where a pinch by `share` takes `p`, or with `back` where what is now at `p` was.
    fn pinched(&self, p: V3, share: f64, back: bool) -> V3 {
        let Some((c, r)) = self.mask.core(p).filter(|_| share > 0.0) else { return p };
        let d = len(sub(p, c));
        let w = self.weight(p);
        if d < 1e-12 || w <= 0.0 { return p; }
        let zones = w / weight(self.mask.distance(p), self.falloff);
        let to = |x: f64| x * (1.0 - share * zones * weight(x - r, self.falloff));
        if !back { return add(c, scale(sub(p, c), to(d) / d)); }
        // `to` only grows, so halving finds the one place that lands here.
        let (mut lo, mut hi) = (d, r + self.falloff);
        for _ in 0..30 { let mid = 0.5 * (lo + hi); if to(mid) < d { lo = mid } else { hi = mid } }
        add(c, scale(sub(p, c), 0.5 * (lo + hi) / d))
    }

    /// The furthest it carries skin that is in `b`.
    pub fn reach(&self, b: &Bounds) -> f64 {
        let Some(own) = self.bounds() else { return 0.0 };
        let (lo, hi) = ([0, 1, 2].map(|k| own.min[k].max(b.min[k])), [0, 1, 2].map(|k| own.max[k].min(b.max[k])));
        if (0..3).any(|k| lo[k] > hi[k]) { return 0.0; }
        const N: usize = 12;
        let mut most = 0f64;
        for i in 0..(N + 1).pow(3) {
            let at = [i % (N + 1), i / (N + 1) % (N + 1), i / (N + 1).pow(2)];
            let p = [0, 1, 2].map(|k| lo[k] + (hi[k] - lo[k]) * at[k] as f64 / N as f64);
            most = most.max(match self.kind {
                Kind::Noise { amount, .. } => amount.abs() * self.weight(p),
                Kind::Envelope { offset, .. } => offset.abs() * self.weight(p),
                _ => len(sub(self.carry(p, p, [0.0, 1.0, 0.0]), p)),
            });
        }
        most
    }

    /// Where the operation may change the field: its mask's box grown by the
    /// falloff. None when the mask is unbounded.
    pub fn bounds(&self) -> Option<Bounds> {
        self.mask.bounds().map(|b| Bounds::padded(b.min, b.max, self.falloff))
    }

    /// `p` in the op's frame. A right copy's x axis is reflected, so a
    /// pair samples mirrored patterns.
    pub fn local(&self, p: V3) -> V3 {
        let q = sub(p, self.origin);
        [dot(q, self.axes[0]), dot(q, self.axes[1]), dot(q, self.axes[2])]
    }

    /// Where the op takes a surface point that is now at `p`, having been at
    /// `rest` with outward normal `n`. The mask is read at rest, so an op
    /// moves the same skin whatever came before it.
    pub fn carry(&self, p: V3, rest: V3, n: V3) -> V3 {
        let w = self.weight(rest);
        if w <= 0.0 { return p; }
        match self.kind {
            Kind::Inflate(d) => add(p, scale(n, d * w)),
            Kind::Grab(v) => add(p, scale(v, w)),
            Kind::Flatten { strength, normal } => sub(p, scale(normal, dot(sub(p, self.origin), normal) * strength * w)),
            // A warp's source, run forward.
            Kind::Bend { degrees, length } => Op { kind: Kind::Bend { degrees: -degrees, length }, ..self.clone() }.source(p, w),
            Kind::Twist { degrees, length } => Op { kind: Kind::Twist { degrees: -degrees, length }, ..self.clone() }.source(p, w),
            Kind::Taper { scale: s, length } => {
                let z = self.axes[2];
                let q = sub(p, self.origin);
                let axial = scale(z, dot(q, z));
                let k = 1.0 + (s - 1.0) * (dot(q, z) / length.max(1e-12)).clamp(0.0, 1.0) * w;
                add(add(self.origin, axial), scale(sub(q, axial), k))
            }
            // From rest, like the mask; other moves are kept.
            Kind::Crease { raise, pinch } => add(add(p, sub(self.pinched(rest, pinch, false), rest)), scale(n, raise * self.sharp(rest, 0.0, raise))),
            Kind::Folds { height, size, uneven, seed } => add(p, scale(n, height * w * self.rolls(rest, size, uneven, seed))),
            _ => p,
        }
    }

    /// The rest-space point whose value lands at `p`, for warps.
    fn source(&self, p: V3, w: f64) -> V3 {
        let [x, _, z] = self.axes;
        let q = sub(p, self.origin);
        let along = |len: f64| (dot(q, z) / len.max(1e-12)).clamp(0.0, 1.0);
        let turn = |axis: V3, a: f64| -> V3 {
            // Rodrigues rotation of q about the unit axis by a radians.
            let (s, c) = a.sin_cos();
            add(add(scale(q, c), scale(cross(axis, q), s)), scale(axis, dot(axis, q) * (1.0 - c)))
        };
        match self.kind {
            Kind::Grab(v) => sub(p, scale(v, w)),
            Kind::Bend { degrees, length } => add(self.origin, turn(x, -(degrees * along(length) * w).to_radians())),
            Kind::Twist { degrees, length } => add(self.origin, turn(z, -(degrees * along(length) * w).to_radians())),
            Kind::Taper { scale: s, length } => {
                let k = 1.0 + (s - 1.0) * along(length) * w;
                let axial = scale(z, dot(q, z));
                add(add(self.origin, axial), scale(sub(q, axial), 1.0 / k.max(1e-6)))
            }
            _ => p,
        }
    }
}

/// What one operation changed.
#[derive(Clone, Debug)]
pub struct Applied {
    pub id: String,
    /// Cells visited (the box, or the whole grid in the dense reference).
    pub visited: usize,
    /// Cells whose value changed.
    pub changed: usize,
    /// Largest change of a value, in field units.
    pub max_change: f64,
    /// Box of the changed cells' centres.
    pub bounds: Option<Bounds>,
}

/// The cells of `b` grown by `margin`, clamped to the grid; None when that
/// holds no cell (an empty box, or one off the grid).
fn cells(grid: &Grid, b: &Bounds, margin: usize) -> Option<([usize; 3], [usize; 3])> {
    if b.is_empty() { return None; }
    let lo = [0, 1, 2].map(|k| (((b.min[k] - grid.origin[k]) / grid.voxel).floor() as i64 - margin as i64).max(0));
    let hi = [0, 1, 2].map(|k| (((b.max[k] - grid.origin[k]) / grid.voxel).ceil() as i64 + margin as i64).min(grid.dims[k] as i64 - 1));
    if (0..3).any(|k| lo[k] > hi[k]) { return None; }
    Some((lo.map(|v| v as usize), hi.map(|v| v as usize)))
}

#[inline]
fn at(grid: &Grid, i: [usize; 3]) -> V3 { [0, 1, 2].map(|k| grid.origin[k] + i[k] as f64 * grid.voxel) }

/// The values of one box before an operation (or one smoothing pass); cells
/// outside it are not changed by the operation and read from the grid.
struct Snap<'a> { grid: &'a Grid, lo: [usize; 3], dims: [usize; 3], values: Vec<f32> }

impl<'a> Snap<'a> {
    fn take(grid: &'a Grid, lo: [usize; 3], hi: [usize; 3]) -> Self {
        let dims = [0, 1, 2].map(|k| hi[k] + 1 - lo[k]);
        let [nx, ny, _] = grid.dims;
        let mut values = Vec::with_capacity(dims[0] * dims[1] * dims[2]);
        for z in lo[2]..=hi[2] { for y in lo[1]..=hi[1] {
            let row = (z * ny + y) * nx;
            values.extend_from_slice(&grid.values[row + lo[0]..=row + hi[0]]);
        } }
        Snap { grid, lo, dims, values }
    }
    #[inline]
    fn get(&self, x: usize, y: usize, z: usize) -> f32 {
        let (a, b, c) = (x.wrapping_sub(self.lo[0]), y.wrapping_sub(self.lo[1]), z.wrapping_sub(self.lo[2]));
        if a < self.dims[0] && b < self.dims[1] && c < self.dims[2] { self.values[(c * self.dims[1] + b) * self.dims[0] + a] }
        else { let [nx, ny, _] = self.grid.dims; self.grid.values[(z * ny + y) * nx + x] }
    }
}

/// Trilinear sample of `values` at `p`; OUTSIDE beyond the grid.
fn sample(grid: &Grid, values: &Snap, p: V3) -> f64 {
    let g = [0, 1, 2].map(|k| (p[k] - grid.origin[k]) / grid.voxel);
    if (0..3).any(|k| !(g[k] >= 0.0 && g[k] <= (grid.dims[k] - 1) as f64)) { return OUTSIDE as f64; }
    let i = [0, 1, 2].map(|k| (g[k].floor() as usize).min(grid.dims[k] - 2));
    let t = [0, 1, 2].map(|k| g[k] - i[k] as f64);
    let v = |x: usize, y: usize, z: usize| values.get(x, y, z) as f64;
    let mut out = 0.0;
    for c in 0..8 {
        let (dx, dy, dz) = (c & 1, (c >> 1) & 1, (c >> 2) & 1);
        let w = (if dx == 1 { t[0] } else { 1.0 - t[0] }) * (if dy == 1 { t[1] } else { 1.0 - t[1] }) * (if dz == 1 { t[2] } else { 1.0 - t[2] });
        if w != 0.0 { out += w * v(i[0] + dx, i[1] + dy, i[2] + dz); }
    }
    out
}

fn hash(x: i64, y: i64, z: i64, seed: u64) -> f64 {
    let mut h = seed ^ 0x9E37_79B9_7F4A_7C15;
    for v in [x, y, z] {
        h ^= v as u64;
        h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h ^= h >> 31;
    }
    (h >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
}

/// Smooth value noise in [-1, 1].
pub fn noise(p: V3, seed: u64) -> f64 {
    let i = p.map(|v| v.floor());
    let f = [0, 1, 2].map(|k| { let t = p[k] - i[k]; t * t * (3.0 - 2.0 * t) });
    let mut out = 0.0;
    for c in 0..8 {
        let d = [c & 1, (c >> 1) & 1, (c >> 2) & 1];
        let w: f64 = (0..3).map(|k| if d[k] == 1 { f[k] } else { 1.0 - f[k] }).product();
        out += w * hash(i[0] as i64 + d[0] as i64, i[1] as i64 + d[1] as i64, i[2] as i64 + d[2] as i64, seed);
    }
    out
}

/// The part of the field that has to be known for `ops` to come out right inside
/// `region`: a warp or a pinch brings values from elsewhere, and smoothing mixes
/// neighbours. `step` is how closely the sources are looked for, `voxel` the cell size.
pub fn needed(ops: &[Op], region: &Bounds, step: f64, voxel: f64) -> Bounds {
    let mut r = *region;
    for op in ops.iter().rev() {
        let Some(b) = op.bounds() else { continue };
        let lo = [0, 1, 2].map(|k| b.min[k].max(r.min[k]));
        let hi = [0, 1, 2].map(|k| b.max[k].min(r.max[k]));
        if (0..3).any(|k| lo[k] > hi[k]) { continue; }
        // A pass moves a share of a value one cell along one of three axes, so many spread it
        // as a bell curve. Past four of its widths nothing that shows is left.
        let spread = |passes: usize, share: f64| (4.0 * (passes as f64 * share / 3.0).sqrt() + 1.0) * voxel;
        let grow = match op.kind {
            Kind::Smooth { iterations, strength } => spread(iterations.max(1), strength),
            Kind::Envelope { iterations, .. } => spread(iterations, 0.5),
            Kind::Grab(_) | Kind::Bend { .. } | Kind::Twist { .. } | Kind::Taper { .. } | Kind::Crease { .. } => {
                let n = [0, 1, 2].map(|k| ((hi[k] - lo[k]) / step).ceil().clamp(1.0, 32.0) as usize);
                let (mut from, mut to) = (r.min, r.max);
                for z in 0..=n[2] { for y in 0..=n[1] { for x in 0..=n[0] {
                    let p = [0, 1, 2].map(|k| lo[k] + (hi[k] - lo[k]) * [x, y, z][k] as f64 / n[k] as f64);
                    let w = op.weight(p);
                    if w <= 0.0 { continue; }
                    let q = if let Kind::Crease { pinch, .. } = op.kind { op.pinched(p, pinch, true) } else { op.source(p, w) };
                    for k in 0..3 { from[k] = from[k].min(q[k]); to[k] = to[k].max(q[k]); }
                } } }
                r = Bounds { min: from, max: to };
                // Between two places that were looked at.
                step.max((0..3).map(|k| (hi[k] - lo[k]) / n[k] as f64).fold(0.0, f64::max))
            }
            _ => continue,
        };
        r = Bounds::padded(r.min, r.max, grow);
    }
    r
}

/// Apply the operations in order. `prims` refill placeholder cells inside
/// the boxes. With `dense`, every cell of the grid is visited.
pub fn apply(grid: &mut Grid, prims: &[Prim], ops: &[Op], dense: bool) -> Result<Vec<Applied>> {
    if grid.values.is_empty() { bail!("sculpt needs a dense grid"); }
    let boxes: Vec<Bounds> = ops.iter().map(|o| o.bounds().ok_or_else(|| anyhow::anyhow!("sculpt operation {} has an unbounded mask", o.id))).collect::<Result<_>>()?;
    let [nx, ny, _] = grid.dims;
    let plane = nx * ny;
    // Refill placeholders inside every box (and one cell round it), the same
    // way in both modes.
    for b in &boxes {
        // An empty selection (disjoint intersected masks) touches nothing.
        let Some((lo, hi)) = cells(grid, b, 2) else { continue };
        let g: &Grid = grid;
        let fills: Vec<(usize, f32)> = (lo[2]..=hi[2]).into_par_iter().flat_map_iter(|z| {
            let mut out = vec![];
            for y in lo[1]..=hi[1] { for x in lo[0]..=hi[0] {
                let i = (z * ny + y) * nx + x;
                if g.values[i] >= OUTSIDE { out.push((i, hard_union(prims, at(g, [x, y, z])).min(OUTSIDE as f64) as f32)); }
            } }
            out
        }).collect();
        for (i, v) in fills { grid.values[i] = v; }
    }
    let mut report = vec![];
    for (op, b) in ops.iter().zip(&boxes) {
        let range = if dense { Some(([0; 3], grid.dims.map(|d| d - 1))) } else { cells(grid, b, 0) };
        let Some((lo, hi)) = range.filter(|_| !b.is_empty()) else {
            report.push(Applied { id: op.id.clone(), visited: 0, changed: 0, max_change: 0.0, bounds: None });
            continue;
        };
        let visited = (hi[0] + 1 - lo[0]) * (hi[1] + 1 - lo[1]) * (hi[2] + 1 - lo[2]);
        let passes = match op.kind { Kind::Smooth { iterations, .. } => iterations.max(1), Kind::Envelope { iterations, .. } => 1 + iterations, _ => 1 };
        let before = Snap::take(grid, lo, hi).values;
        for pass in 0..passes {
            let g: &Grid = grid;
            let snap = Snap::take(g, lo, hi);
            let updates: Vec<(usize, f32)> = (lo[2]..=hi[2]).into_par_iter().flat_map_iter(|z| {
                let mut out = vec![];
                for y in lo[1]..=hi[1] { for x in lo[0]..=hi[0] {
                    let p = at(g, [x, y, z]);
                    let w = op.weight(p);
                    if w <= 0.0 { continue; }
                    let i = (z * ny + y) * nx + x;
                    let f = snap.get(x, y, z) as f64;
                    let mean = || -> f64 {
                        let n = |dx: i64, dy: i64, dz: i64| -> f64 {
                            let c = [x as i64 + dx, y as i64 + dy, z as i64 + dz];
                            if (0..3).any(|k| c[k] < 0 || c[k] >= g.dims[k] as i64) { return f; }
                            snap.get(c[0] as usize, c[1] as usize, c[2] as usize) as f64
                        };
                        (n(1, 0, 0) + n(-1, 0, 0) + n(0, 1, 0) + n(0, -1, 0) + n(0, 0, 1) + n(0, 0, -1)) / 6.0
                    };
                    let v = match op.kind {
                        Kind::Inflate(a) => f - a * w,
                        Kind::Smooth { strength, .. } => f + strength * w * (mean() - f),
                        Kind::Envelope { offset, .. } => if pass == 0 { f - offset * w } else { f + 0.5 * w * (mean() - f) },
                        Kind::Flatten { strength, normal } => f + strength * w * (dot(sub(p, op.origin), normal) - f),
                        Kind::Noise { amount, size, seed } => f - amount * w * noise(scale(op.local(p), 1.0 / size.max(1e-9)), seed),
                        Kind::Folds { height, size, uneven, seed } => f - height * w * op.rolls(p, size, uneven, seed),
                        Kind::Grab(_) | Kind::Bend { .. } | Kind::Twist { .. } | Kind::Taper { .. } => sample(g, &snap, op.source(p, w)),
                        Kind::Crease { raise, pinch } => { let f = sample(g, &snap, op.pinched(p, pinch, true)); f - raise * op.sharp(p, f, raise) }
                    };
                    out.push((i, v.min(OUTSIDE as f64) as f32));
                }}
                out
            }).collect();
            for (i, v) in updates { grid.values[i] = v; }
        }
        let mut changed = 0;
        let mut max_change = 0f64;
        let (mut bmin, mut bmax) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        let (bx, by) = (hi[0] + 1 - lo[0], hi[1] + 1 - lo[1]);
        for z in lo[2]..=hi[2] { for y in lo[1]..=hi[1] { for x in lo[0]..=hi[0] {
            let i = z * plane + y * nx + x;
            let was = before[((z - lo[2]) * by + (y - lo[1])) * bx + (x - lo[0])];
            if grid.values[i] != was {
                changed += 1;
                max_change = max_change.max((grid.values[i] as f64 - was as f64).abs());
                let p = at(grid, [x, y, z]);
                for k in 0..3 { bmin[k] = bmin[k].min(p[k]); bmax[k] = bmax[k].max(p[k]); }
            }
        }}}
        report.push(Applied { id: op.id.clone(), visited, changed, max_change, bounds: (changed > 0).then_some(Bounds { min: bmin, max: bmax }) });
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prim::Prim;

    fn ball_grid(dense: bool) -> (Grid, Vec<Prim>) {
        let prims = vec![Prim::ellipsoid([0.0; 3], [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], [0.3, 0.2, 0.25])];
        let mut g = if dense { Grid::new_dense(crate::field::primitive_bounds(&prims, 0.02), 0.02).unwrap() } else { Grid::new(crate::field::primitive_bounds(&prims, 0.02), 0.02).unwrap() };
        g.sample(&prims, &[]).unwrap();
        (g, prims)
    }

    fn op(id: &str, kind: Kind, mask: Mask) -> Op {
        Op { id: id.into(), kind, mask, falloff: 0.04, protect: vec![], origin: [0.3, 0.0, 0.0], axes: [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]] }
    }

    fn stack() -> Vec<Op> {
        vec![
            op("ridge", Kind::Inflate(0.03), Mask::Capsule { a: [0.3, -0.1, 0.0], b: [0.3, 0.1, 0.0], r: 0.03 }),
            op("smooth", Kind::Smooth { strength: 0.6, iterations: 3 }, Mask::Sphere { c: [0.3, 0.0, 0.0], r: 0.08 }),
            op("twist", Kind::Twist { degrees: 30.0, length: 0.1 }, Mask::Sphere { c: [0.3, 0.0, 0.0], r: 0.06 }),
            op("folds", Kind::Folds { height: 0.01, size: 0.05, uneven: 0.5, seed: 3 }, Mask::Capsule { a: [-0.1, 0.0, 0.0], b: [0.1, 0.0, 0.0], r: 0.2 }),
            op("noise", Kind::Noise { amount: 0.01, size: 0.05, seed: 7 }, Mask::Sphere { c: [0.0, 0.2, 0.0], r: 0.05 }),
            op("crease", Kind::Crease { raise: -0.03, pinch: 0.5 }, Mask::Path { points: vec![[0.0, 0.0, 0.25], [0.05, 0.05, 0.24], [0.1, 0.1, 0.2]], r: 1e-6, on: None, runs: Runs::default(), source_path: String::new(), source_on: None }),
        ]
    }

    #[test]
    fn bounded_matches_the_dense_reference_and_leaves_the_rest() {
        let (base, prims) = ball_grid(true);
        let (mut a, _) = ball_grid(true);
        let (mut b, _) = ball_grid(true);
        let ra = apply(&mut a, &prims, &stack(), false).unwrap();
        let rb = apply(&mut b, &prims, &stack(), true).unwrap();
        assert_eq!(a.values, b.values, "bounded and dense reference differ");
        assert!(ra.iter().all(|r| r.changed > 0), "{ra:?}");
        assert!(ra.iter().zip(&rb).all(|(x, y)| x.visited < y.visited && x.changed == y.changed));
        // Nothing changes beyond the boxes, apart from refilled placeholders.
        let boxes: Vec<Bounds> = stack().iter().map(|o| o.bounds().unwrap()).collect();
        for (i, (x, y)) in a.values.iter().zip(&base.values).enumerate() {
            if x == y || *y >= OUTSIDE { continue; }
            let [nx, ny, _] = a.dims;
            let p = at(&a, [i % nx, (i / nx) % ny, i / (nx * ny)]);
            assert!(boxes.iter().any(|b| b.contains(p, 1e-9)), "changed outside every box at {p:?}");
        }
    }

    #[test]
    fn inflate_moves_the_surface_by_its_amount_and_protection_holds() {
        let (mut g, prims) = ball_grid(true);
        let mask = Mask::Sphere { c: [0.3, 0.0, 0.0], r: 0.05 };
        let mut o = op("bump", Kind::Inflate(0.02), mask.clone());
        apply(&mut g, &prims, std::slice::from_ref(&o), false).unwrap();
        // On the +x axis the surface moved from 0.3 to 0.32.
        let s = |g: &Grid, x: f64| sample(g, &Snap::take(g, [0; 3], [0; 3]), [x, 0.0, 0.0]);
        assert!(s(&g, 0.32).abs() < 0.004, "{}", s(&g, 0.32));
        // Protecting the same spot cancels it.
        let (mut h, _) = ball_grid(true);
        o.protect = vec![(Mask::Sphere { c: [0.3, 0.0, 0.0], r: 0.1 }, 0.02)];
        let r = apply(&mut h, &prims, &[o], false).unwrap();
        assert_eq!(r[0].changed, 0);
    }

    #[test]
    fn masks_combine_and_report_their_bounds() {
        let a = Mask::Sphere { c: [0.0; 3], r: 1.0 };
        let p = Mask::Plane { p: [0.0; 3], n: [1.0, 0.0, 0.0] };
        assert!(p.bounds().is_none() && Mask::Invert(Box::new(a.clone())).bounds().is_none());
        let half = Mask::Intersect(vec![a.clone(), p]);
        assert!(half.distance([-0.5, 0.0, 0.0]) < 0.0 && half.distance([0.5, 0.0, 0.0]) > 0.0);
        assert_eq!(half.bounds().unwrap().max, [1.0; 3]);
        assert_eq!(weight(0.0, 0.1), 1.0);
        assert_eq!(weight(0.1, 0.1), 0.0);
        assert!((weight(0.05, 0.1) - 0.5).abs() < 1e-12);
        assert!((-1.0..=1.0).contains(&noise([0.3, 1.7, -2.2], 3)));
        assert_eq!(noise([0.3, 1.7, -2.2], 3), noise([0.3, 1.7, -2.2], 3));
    }

    #[test]
    fn folds_are_round_rolls_with_valleys_between() {
        let o = |uneven| op("folds", Kind::Inflate(0.0), Mask::Capsule { a: [0.0; 3], b: [0.4, 0.0, 0.0], r: 0.2 }).rolls_along(uneven);
        let valleys = |row: &[f64]| (1..row.len() - 1).filter(|&i| row[i] < row[i - 1] && row[i] <= row[i + 1]).count();
        let even = o(0.0);
        assert_eq!(valleys(&even), 3, "four rolls of 0.1");
        assert!(even[50] > 0.99 && even[100] < 0.05 && even[0] == 0.0 && even[400] < 1e-9);
        let loose = o(1.0);
        assert_eq!(valleys(&loose), 3);
        assert!(loose[0] == 0.0);
        // Ten times closer together it changes ten times less: it has no steps.
        let o = op("folds", Kind::Inflate(0.0), Mask::Capsule { a: [0.0; 3], b: [0.4, 0.0, 0.0], r: 0.2 });
        let fine: Vec<f64> = (0..=4000).map(|i| o.rolls([i as f64 / 10_000.0, 0.1, 0.0], 0.1, 1.0, 5)).collect();
        let jump = fine.windows(2).map(|w| (w[0] - w[1]).abs()).fold(0.0, f64::max);
        assert!(jump < 0.02, "{jump}");
        assert!(loose.iter().zip(&even).any(|(a, b)| (a - b).abs() > 0.2));
    }

    impl Op {
        fn rolls_along(&self, uneven: f64) -> Vec<f64> { (0..=400).map(|i| self.rolls([i as f64 / 1000.0, 0.1, 0.0], 0.1, uneven, 5)).collect() }
    }

    #[test]
    fn a_pinch_run_back_undoes_itself() {
        let mut o = op("pinch", Kind::Crease { raise: 0.0, pinch: 0.8 }, Mask::Curve { points: vec![[0.0; 3], [0.1, 0.0, 0.0], [0.2, 0.05, 0.0]], r: 0.005 });
        o.protect = vec![];
        for i in 0..200 {
            let p = [0.001 * i as f64, 0.0002 * i as f64 + 0.001, 0.0001 * (i % 37) as f64];
            let Some((c, _)) = o.mask.core(p) else { panic!() };
            let q = o.pinched(p, 0.8, false);
            // The same place on the line, so it comes back the same way.
            if len(sub(o.mask.core(q).unwrap().0, c)) < 1e-9 { assert!(len(sub(o.pinched(q, 0.8, true), p)) < 1e-6, "{p:?} {q:?}"); }
        }
    }
}
