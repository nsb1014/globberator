//! Signed-distance primitives. Each is negative inside, accurate near the
//! surface and correctly signed elsewhere.
use crate::field::smin;
use gb_core::math::*;
use std::sync::Arc;

const EPS: f64 = 1e-9;
pub(crate) const STEADY_LIMIT: f64 = 1e6;

#[derive(Clone, Copy, Debug)]
pub struct Bounds { pub min: V3, pub max: V3 }
impl Bounds {
    pub fn padded(min: V3, max: V3, pad: f64) -> Self {
        Bounds { min: [min[0] - pad, min[1] - pad, min[2] - pad], max: [max[0] + pad, max[1] + pad, max[2] + pad] }
    }
    /// No point lies inside: some axis has min above max (e.g. the
    /// intersection of disjoint boxes).
    #[inline] pub fn is_empty(&self) -> bool { (0..3).any(|k| self.min[k].partial_cmp(&self.max[k]).is_none_or(|o| o.is_gt())) }
    #[inline] pub fn contains(&self, p: V3, pad: f64) -> bool {
        !(p[0] < self.min[0] - pad || p[1] < self.min[1] - pad || p[2] < self.min[2] - pad
            || p[0] > self.max[0] + pad || p[1] > self.max[1] + pad || p[2] > self.max[2] + pad)
    }
}

#[derive(Clone, Debug)]
pub struct Ring { pub c: V3, pub n: V3, pub a: V3, pub ra: f64, pub b: V3, pub rb: f64 }

/// A ring with independent extents on each side of its axes and a
/// superellipse exponent: `ring.ra` toward +a, `ra_neg` toward -a, `ring.rb`
/// toward +b, `rb_neg` toward -b. Exponent 2 is an ellipse per quadrant.
#[derive(Clone, Debug)]
pub struct SectionRing { pub ring: Ring, pub ra_neg: f64, pub rb_neg: f64, pub exponent: f64 }

/// How a loft ends: flat, with half a ball, or going on as it narrows. Half a ball starts out straight, and leaves a crease with a
/// knob behind it on a loft that narrows. Taper is the recipe default; choose Ball for an intentionally rounded end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Caps { Flat, Ball, Taper }

/// Cap mode with an optional authored axial extent in recipe units, measured
/// from the endpoint centre to the final generated ring plane. The implicit
/// length and the sampled profile are unchanged when no extent is supplied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CapSpec { pub mode: Caps, pub extent: Option<f64> }
impl From<Caps> for CapSpec {
    fn from(mode: Caps) -> Self { Self { mode, extent: None } }
}
impl Caps {
    pub fn name(self) -> &'static str { match self { Self::Flat => "flat", Self::Ball => "round", Self::Taper => "taper" } }
}

/// Shared cap fit for generation and endpoint diagnostics. Positive raw slopes
/// narrow toward the endpoint; the widening radii get rounded profiles.
pub struct CapFit {
    pub raw_slopes: Vec<f64>,
    pub taper_slopes: Vec<f64>,
    pub effective_slopes: Vec<f64>,
    pub auto_extent: f64,
    pub emitted_extent: f64,
    pub slope_limited: bool,
    pub pointed: bool,
    long: f64,
    ks: Vec<f64>,
}

pub fn resolve_end(caps: CapSpec, end: (V3, &[f64]), before: (V3, &[f64])) -> CapFit {
    let step = len(sub(end.0, before.0));
    let raw_slopes: Vec<f64> = end.1.iter().zip(before.1).map(|(r, b)| if step > 1e-9 { (b - r) / step } else { 0.0 }).collect();
    let slope: Vec<f64> = raw_slopes.iter().map(|&m| if caps.mode != Caps::Taper || m < 1e-9 { 0.0 } else { m }).collect();
    // A ball in a cone of that slope would end here (the final ring is
    // sampled at 0.97, not at the zero-radius singularity).
    let auto_long = end.1.iter().zip(&slope).map(|(r, m)| r / (m.hypot(1.0) + m)).fold(f64::INFINITY, f64::min);
    let pointed = !auto_long.is_finite() || auto_long <= 0.0;
    let auto_extent = if caps.mode == Caps::Flat || pointed { 0.0 } else { auto_long * (0.97 * 6.0 / 6.0) };
    let emitted_extent = if caps.mode == Caps::Flat || pointed { 0.0 } else { caps.extent.unwrap_or(auto_extent) };
    let long = if emitted_extent <= 0.0 { 0.0 } else { caps.extent.map_or(auto_long, |v| v / 0.97) };
    // k = m * ellipse-length / radius. For a lengthened explicit cap it
    // may exceed 1/2; limiting it keeps the profile monotone and reports
    // that the incoming slope cannot be retained at that length.
    let raw_k: Vec<f64> = if long == 0.0 { vec![] } else { end.1.iter().zip(&slope).map(|(r, m)| {
        if *m == 0.0 { 0.0 } else { m * (long / r) }
    }).collect() };
    let slope_limited = raw_k.iter().any(|&k| k > 0.5);
    let ks: Vec<f64> = raw_k.into_iter().map(|k| k.clamp(0.0, 0.5)).collect();
    let effective_slopes = end.1.iter().zip(&ks).map(|(r,k)| (r * k) / long).collect();
    CapFit { raw_slopes, taper_slopes: slope, effective_slopes, auto_extent, emitted_extent, slope_limited, pointed, long, ks }
}

/// The rings that round off the end: how far each is past the last section,
/// and what share of each radius it retains. Without an explicit extent,
/// this uses the original inward-tapered ellipse or half-ball precisely.
pub fn rounded_end(caps: impl Into<CapSpec>, end: (V3, &[f64]), before: (V3, &[f64])) -> Vec<(f64, Vec<f64>)> {
    let caps = caps.into();
    let fit = resolve_end(caps, end, before);
    if fit.emitted_extent <= 0.0 { return vec![]; }
    (1..=6).map(|i| {
        let s = 0.97 * i as f64 / 6.0;
        let d = if caps.extent.is_some() { fit.emitted_extent * (i as f64 / 6.0) } else { fit.long * s };
        (d, fit.ks.iter().map(|k| {
            if *k == 0.0 { (1.0 - s * s).sqrt() } else { ((1.0 - s) * (1.0 + (1.0 - 2.0 * k) * s)).sqrt() }
        }).collect())
    }).collect()
}

/// Both ends of a section loft, rounded.
pub fn round_section_ends(rings: Vec<SectionRing>, caps: [CapSpec; 2]) -> Vec<SectionRing> {
    let radii = |q: &SectionRing| [q.ring.ra, q.ring.rb, q.ra_neg, q.rb_neg];
    let cap = |q: &SectionRing, next: &SectionRing, dir: f64, caps: CapSpec| -> Vec<SectionRing> {
        let r = &q.ring;
        rounded_end(caps, (r.c, &radii(q)), (next.ring.c, &radii(next))).into_iter().map(|(d, f)| SectionRing {
            ring: Ring { c: add(r.c, scale(r.n, dir * d)), n: r.n, a: r.a, ra: (r.ra * f[0]).max(1e-4), b: r.b, rb: (r.rb * f[1]).max(1e-4) },
            ra_neg: (q.ra_neg * f[2]).max(1e-4), rb_neg: (q.rb_neg * f[3]).max(1e-4), exponent: q.exponent }).collect()
    };
    let n = rings.len();
    if n < 2 { return rings; }
    let (first, last) = (cap(&rings[0], &rings[1], -1.0, caps[0]), cap(&rings[n - 1], &rings[n - 2], 1.0, caps[1]));
    first.into_iter().rev().chain(rings).chain(last).collect()
}

/// A surface spanning several bones (the trunk): position -> [(bone, weight)].
pub type BoneWeights = Arc<dyn Fn(V3) -> Vec<(String, f64)> + Send + Sync>;
pub type CustomSdf = Arc<dyn Fn(V3) -> f64 + Send + Sync>;

#[derive(Clone)]
pub enum Owner { Bone(String), Weights(BoneWeights), None }

#[derive(Clone)]
pub enum Shape {
    RoundCone { a: V3, b: V3, r1: f64, r2: f64, ba: V3, l2: f64, rr: f64, a2: f64, il2: f64 },
    Ellipsoid { center: V3, axes: [V3; 3], radii: V3 },
    Loft { rings: Vec<Ring> },
    SectionLoft { rings: Vec<SectionRing> },
    Custom(CustomSdf),
}

/// What a primitive is there for: the clay's form, whose the skin on it is, or both.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role { Both, Form, Skin }

/// How far a point is from each of the shapes that share a cut form, worked out
/// together. Kept for the last point asked about, as each shape asks in turn.
pub struct Shares { id: u64, all: Box<dyn Fn(V3) -> Vec<f64> + Send + Sync> }

impl Shares {
    fn new(all: impl Fn(V3) -> Vec<f64> + Send + Sync + 'static) -> Arc<Self> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Arc::new(Shares { id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed), all: Box::new(all) })
    }

    fn one(&self, p: V3, i: usize) -> f64 {
        thread_local! { static LAST: std::cell::RefCell<(u64, V3, Vec<f64>)> = const { std::cell::RefCell::new((0, [0.0; 3], vec![])) }; }
        if let Some(d) = LAST.with_borrow(|l| (l.0 == self.id && l.1 == p).then(|| l.2[i])) { return d; }
        let all = (self.all)(p);
        let d = all[i];
        LAST.set((self.id, p, all));
        d
    }
}

#[derive(Clone)]
pub struct Prim {
    pub shape: Shape,
    pub bounds: Bounds,
    pub blend: f64,
    pub tone: Option<f64>,
    pub owner: Owner,
    pub tag: String,
    pub subtract: bool,
    pub role: Role,
    /// The shapes it shares a cut form with.
    shares: Option<Arc<Shares>>,
    /// Clay group: 0 is the base (body, head and the parts on them); each
    /// appendage, with what is mounted on it, is its own group and joins the
    /// rest only through its `Join` (see `field::Join`).
    pub group: u32,
    /// Eligible for the bounded sweep shortcut; false always forces original sampling.
    pub steady: bool,
    /// Keep the permission attached to the certified closure and its original bounds.
    steady_source: Option<(CustomSdf, Bounds)>,
}

impl Prim {
    fn new(shape: Shape, bounds: Bounds) -> Self {
        Prim { shape, bounds, blend: 0.0, tone: None, owner: Owner::None, tag: String::new(), subtract: false, role: Role::Both, shares: None, group: 0, steady: false, steady_source: None }
    }
    /// A range from one sample, only inside the tested coordinate domain.
    /// Unknown or changed shapes must take the original sampling path.
    pub(crate) fn span(&self, lo: V3, hi: V3) -> Option<[f64; 2]> {
        let (source, bounds) = self.steady_source.as_ref()?;
        let Shape::Custom(sdf) = &self.shape else { return None; };
        if !self.steady || !Arc::ptr_eq(source, sdf) || self.bounds.min != bounds.min || self.bounds.max != bounds.max
            || !self.blend.is_finite() || (0..3).any(|i| lo[i] > hi[i] || bounds.min[i] > bounds.max[i])
            || lo.iter().chain(&hi).chain(&bounds.min).chain(&bounds.max)
                .any(|v| !v.is_finite() || v.abs() > STEADY_LIMIT) { return None; }
        // Tested rounding allowance, growing with both the sample box and the shape.
        let far = (0..3).flat_map(|i| [lo[i], hi[i], bounds.min[i], bounds.max[i]]).fold(0.0, |m: f64, v| m.max(v.abs()));
        let mid = self.sdf([0, 1, 2].map(|i| 0.5 * (lo[i] + hi[i])));
        let reach = 0.5 * len(sub(hi, lo)) + 1e-7 * far;
        if !mid.is_finite() || !reach.is_finite() { return None; }
        let range = [(mid - reach).next_down(), (mid + reach).next_up()];
        range.iter().all(|v| v.is_finite()).then_some(range)
    }
    /// Whether blending this shape in leaves every held f32 unchanged.
    pub(crate) fn leaves<'a>(&self, lo: V3, hi: V3, mut held: impl Iterator<Item = &'a f32>) -> bool {
        let Some(most) = held.try_fold(f64::NEG_INFINITY, |m, v| {
            v.is_finite().then(|| m.max(if self.subtract { -*v as f64 } else { *v as f64 }))
        }) else { return false; };
        let limit = (most + self.blend.max(0.0)).next_up();
        limit.is_finite() && self.span(lo, hi).is_some_and(|range| range[0] >= limit)
    }
    pub fn blend(mut self, k: f64) -> Self { self.blend = k; self }
    pub fn tone(mut self, t: Option<f64>) -> Self { self.tone = t; self }
    pub fn bone(mut self, b: &str) -> Self { self.owner = Owner::Bone(b.to_string()); self }
    pub fn weights(mut self, w: BoneWeights) -> Self { self.owner = Owner::Weights(w); self }
    pub fn tag(mut self, t: &str) -> Self { self.tag = t.to_string(); self }
    pub fn bone_name(&self) -> Option<&str> { if let Owner::Bone(b) = &self.owner { Some(b) } else { None } }
    pub fn kind(&self) -> &'static str {
        match self.shape { Shape::RoundCone { .. } => "roundCone", Shape::Ellipsoid { .. } => "ellipsoid", Shape::Loft { .. } => "loft", Shape::SectionLoft { .. } => "sectionLoft", Shape::Custom(_) => "custom" }
    }

    /// Capsule whose radius varies linearly from r1 at a to r2 at b (exact).
    pub fn round_cone(a: V3, b: V3, r1: f64, r2: f64) -> Self {
        let ba = sub(b, a);
        let l2 = dot(ba, ba);
        // Two ends in almost the same place are one ball. The cone's sums lose their scale there.
        if l2 < EPS {
            return Prim::ellipsoid(if r1 >= r2 { a } else { b }, [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], [r1.max(r2).max(EPS); 3]);
        }
        let rr = r1 - r2;
        let a2 = l2 - rr * rr;
        let il2 = 1.0 / l2;
        let r = r1.max(r2);
        let bounds = Bounds::padded(
            [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])],
            [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])], r);
        Prim::new(Shape::RoundCone { a, b, r1, r2, ba, l2, rr, a2, il2 }, bounds)
    }

    /// Oriented ellipsoid, bounded approximation k0(k0-1)/k1.
    pub fn ellipsoid(center: V3, axes: [V3; 3], radii: V3) -> Self {
        let [u, v, w] = axes;
        let ext: Vec<f64> = (0..3).map(|i| ((u[i] * radii[0]).powi(2) + (v[i] * radii[1]).powi(2) + (w[i] * radii[2]).powi(2)).sqrt()).collect();
        let bounds = Bounds::padded(
            [center[0] - ext[0], center[1] - ext[1], center[2] - ext[2]],
            [center[0] + ext[0], center[1] + ext[1], center[2] + ext[2]], 0.0);
        Prim::new(Shape::Ellipsoid { center, axes, radii }, bounds)
    }

    /// Generalised cylinder through elliptical rings with flat end caps.
    pub fn loft(rings: Vec<Ring>) -> Self {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for r in &rings {
            for k in 0..3 {
                let e = hypot2(r.a[k] * r.ra, r.b[k] * r.rb);
                min[k] = min[k].min(r.c[k] - e);
                max[k] = max[k].max(r.c[k] + e);
            }
        }
        Prim::new(Shape::Loft { rings }, Bounds::padded(min, max, 0.0))
    }

    /// Loft through rings with asymmetric or superellipse sections.
    pub fn section_loft(rings: Vec<SectionRing>) -> Self {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for s in &rings {
            let r = &s.ring;
            for k in 0..3 {
                // A superellipse reaches past the ellipse toward the corners.
                let e = (r.a[k].abs() * r.ra.max(s.ra_neg) + r.b[k].abs() * r.rb.max(s.rb_neg)).max(
                    hypot2(r.a[k] * r.ra.max(s.ra_neg), r.b[k] * r.rb.max(s.rb_neg)));
                min[k] = min[k].min(r.c[k] - e);
                max[k] = max[k].max(r.c[k] + e);
            }
        }
        Prim::new(Shape::SectionLoft { rings }, Bounds::padded(min, max, 0.0))
    }

    /// The same primitive turned rigidly about `pivot` by the rotation whose
    /// columns are `axes` (images of X, Y and Z). Distances are preserved, so
    /// the field stays exact; the identity returns the primitive unchanged.
    pub fn rotated_about(self, pivot: V3, axes: [V3; 3]) -> Prim {
        if is_identity(axes) { return self; }
        let [ax, ay, az] = axes;
        let to_local = move |p: V3| { let d = sub(p, pivot); add(pivot, [dot(d, ax), dot(d, ay), dot(d, az)]) };
        let to_world = move |q: V3| { let d = sub(q, pivot); add(pivot, add(add(scale(ax, d[0]), scale(ay, d[1])), scale(az, d[2]))) };
        let (lo, hi) = (self.bounds.min, self.bounds.max);
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for k in 0..8 {
            let c = to_world([if k & 1 == 0 { lo[0] } else { hi[0] }, if k & 2 == 0 { lo[1] } else { hi[1] }, if k & 4 == 0 { lo[2] } else { hi[2] }]);
            for i in 0..3 { min[i] = min[i].min(c[i]); max[i] = max[i].max(c[i]); }
        }
        let owner = match self.owner.clone() {
            Owner::Weights(f) => Owner::Weights(Arc::new(move |p: V3| f(to_local(p)))),
            o => o,
        };
        let inner = Arc::new(self.clone());
        let mut out = Prim::custom(Arc::new(move |p: V3| inner.sdf(to_local(p))), min, max);
        out.blend = self.blend; out.tone = self.tone; out.owner = owner; out.tag = self.tag;
        out.subtract = self.subtract; out.role = self.role; out.group = self.group;
        out
    }

    /// What `parts` make together, blended in order, that is also inside `by`,
    /// with the new edge rounded over about `round`. Cuts among them come first
    /// in what is returned, as they also cut whatever was there before.
    pub fn within(parts: Vec<Prim>, by: &Prim, round: f64) -> Vec<Prim> {
        let form: Vec<Prim> = parts.iter().filter(|p| p.role != Role::Skin).cloned().collect();
        let solid: Vec<&Prim> = form.iter().filter(|p| !p.subtract).collect();
        // A blend reaches a quarter of its radius outside the shapes it joins.
        let blend = solid.iter().map(|p| p.blend).fold(0.0, f64::max);
        let pad = 0.25 * solid.iter().map(|p| p.blend).sum::<f64>();
        let min = [0, 1, 2].map(|k| (solid.iter().map(|p| p.bounds.min[k]).fold(f64::INFINITY, f64::min) - pad).max(by.bounds.min[k]));
        let max = [0, 1, 2].map(|k| (solid.iter().map(|p| p.bounds.max[k]).fold(f64::NEG_INFINITY, f64::max) + pad).min(by.bounds.max[k]));
        let by = by.clone();
        let whole: CustomSdf = Arc::new(move |p: V3| {
            let mut f = f64::INFINITY;
            for q in &form {
                let d = q.sdf(p);
                f = if f == f64::INFINITY { if q.subtract { f } else { d } } else if q.subtract { -smin(-f, d, q.blend) } else { smin(f, d, q.blend) };
            }
            -smin(-f, -by.sdf(p), round)
        });
        let (mut out, skins): (Vec<Prim>, Vec<Prim>) = parts.into_iter().filter(|p| p.role != Role::Form).partition(|p| p.subtract);
        let like = |q: &Prim, sdf: CustomSdf, role: Role| {
            let mut n = Prim::custom(sdf, min, max);
            n.blend = blend; n.tone = q.tone; n.owner = q.owner.clone(); n.tag = q.tag.clone(); n.group = q.group; n.role = role;
            n
        };
        if let [one] = &skins[..] { out.push(like(one, whole, Role::Both)); return out; }
        // Each shape stays nearest where it was, for the bone and tone it gives.
        // Those an earlier cut left are asked for together, so that cut after
        // cut costs a little more each time and not many times more.
        let mut from: Vec<Result<Arc<Shares>, Prim>> = vec![];
        for q in &skins {
            match &q.shares {
                Some(s) => if !matches!(from.last(), Some(Ok(l)) if l.id == s.id) { from.push(Ok(s.clone())); },
                None => from.push(Err(q.clone())),
            }
        }
        let form = whole.clone();
        let shares = Shares::new(move |p: V3| {
            let mut d: Vec<f64> = vec![];
            for f in &from { match f { Ok(s) => d.extend((s.all)(p)), Err(q) => d.push(q.sdf(p)) } }
            let (whole, near) = (form(p), d.iter().copied().fold(f64::INFINITY, f64::min));
            for x in &mut d { *x = whole + (*x - near); }
            d
        });
        for (i, q) in skins.iter().enumerate() {
            let of = shares.clone();
            let mut n = like(q, Arc::new(move |p: V3| of.one(p, i)), Role::Skin);
            n.shares = Some(shares.clone());
            out.push(n);
        }
        out.push(like(&skins[0], whole, Role::Form));
        out
    }

    /// Whether none of it can be there. False when in doubt: it stops looking at
    /// boxes smaller than `fine`, and after enough of them.
    pub fn is_empty(&self, fine: f64) -> bool {
        if self.bounds.is_empty() { return true; }
        let mut left = vec![(self.bounds.min, self.bounds.max)];
        for _ in 0..100_000 {
            let Some((lo, hi)) = left.pop() else { return true };
            let (c, out) = (scale(add(lo, hi), 0.5), 0.5 * len(sub(hi, lo)));
            let d = self.sdf(c);
            if d < 0.0 { return false; }
            // Some distances are estimates, so leave room.
            if d > 2.0 * out { continue; }
            if out < 0.5 * fine { return false; }
            let k = (0..3).max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b]))).unwrap();
            let (mut a, mut b) = (hi, lo);
            a[k] = c[k];
            b[k] = c[k];
            left.push((lo, a));
            left.push((b, hi));
        }
        false
    }

    /// One solid through sweep stations already placed in the world.
    /// Only this constructor can create a matching steady certificate.
    pub fn sweep_stations(p: &[(V3, f64)]) -> Prim {
        let cones: Vec<Prim> = p.windows(2).map(|w| {
            let ((a, r1), (b, r2)) = (w[0], w[1]);
            if len(sub(b, a)) <= (r1 - r2).abs() + 1e-9 {
                let (c, r) = if r1 >= r2 { (a, r1) } else { (b, r2) };
                return Prim::ellipsoid(c, [[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]], [r.max(1e-9); 3]);
            }
            Prim::round_cone(a, b, r1, r2)
        }).collect();
        // Fallback balls jump near their middle; out-of-range, malformed
        // or empty sweeps are not certified.
        let plain = !cones.is_empty() && p.iter().all(|(c, r)| *r >= 0.0 && r.is_finite() && c.iter().all(|v| v.is_finite()))
            && cones.iter().all(|c| matches!(c.shape, Shape::RoundCone { a2, l2, .. } if a2 > 0.0 && l2 > 1e-9)
                && c.bounds.min.iter().chain(&c.bounds.max).all(|v| v.abs() < STEADY_LIMIT));
        let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for c in &cones { for k in 0..3 { min[k] = min[k].min(c.bounds.min[k]); max[k] = max[k].max(c.bounds.max[k]); } }
        let outside = |b: &Bounds, p: V3| hypot3((b.min[0] - p[0]).max(p[0] - b.max[0]).max(0.0), (b.min[1] - p[1]).max(p[1] - b.max[1]).max(0.0), (b.min[2] - p[2]).max(p[2] - b.max[2]).max(0.0));
        let sdf: CustomSdf = Arc::new(move |p: V3| {
            let mut best = f64::INFINITY;
            // A cone is no nearer than its box, so most are passed over.
            for c in &cones { if outside(&c.bounds, p) < best.max(1e-12) { best = best.min(c.sdf(p)); } }
            best
        });
        let mut out = Prim::custom(sdf.clone(), min, max);
        if plain {
            out.steady = true;
            out.steady_source = Some((sdf, out.bounds));
        }
        out
    }

    pub fn custom(sdf: CustomSdf, min: V3, max: V3) -> Self {
        Prim::new(Shape::Custom(sdf), Bounds::padded(min, max, 0.0))
    }

    #[inline]
    pub fn sdf(&self, p: V3) -> f64 {
        match &self.shape {
            Shape::RoundCone { a, r1, r2, ba, l2, rr, a2, il2, .. } => {
                let pa = sub(p, *a);
                let yv = dot(pa, *ba);
                let zv = yv - l2;
                let q = sub(scale(pa, *l2), scale(*ba, yv));
                let x2 = dot(q, q);
                let y2 = yv * yv * l2;
                let z2 = zv * zv * l2;
                let k = sgn(*rr) * rr * rr * x2;
                if sgn(zv) * a2 * z2 > k { return (x2 + z2).sqrt() * il2 - r2; }
                if sgn(yv) * a2 * y2 < k { return (x2 + y2).sqrt() * il2 - r1; }
                ((x2 * a2 * il2).sqrt() + yv * rr) * il2 - r1
            }
            Shape::Ellipsoid { center, axes, radii } => {
                let d = sub(p, *center);
                let (lu, lv, lw) = (dot(d, axes[0]), dot(d, axes[1]), dot(d, axes[2]));
                let [ra, rb, rc] = *radii;
                let k0 = hypot3(lu / ra, lv / rb, lw / rc);
                let k1 = hypot3(lu / (ra * ra), lv / (rb * rb), lw / (rc * rc));
                if k1 < EPS { return -ra.min(rb).min(rc); }
                k0 * (k0 - 1.0) / k1
            }
            Shape::Loft { rings } => loft_sdf(rings, p),
            Shape::SectionLoft { rings } => section_loft_sdf(rings, p),
            Shape::Custom(f) => f(p),
        }
    }
}

/// True when `axes` are the world axes to within rounding.
pub fn is_identity(axes: [V3; 3]) -> bool {
    let id = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    (0..3).all(|i| (0..3).all(|k| (axes[i][k] - id[i][k]).abs() <= 1e-12))
}

#[inline]
fn ellipse(u: f64, v: f64, a: f64, b: f64) -> f64 {
    let k0 = hypot2(u / a, v / b);
    let k1 = hypot2(u / (a * a), v / (b * b));
    if k1 < EPS { return -a.min(b); }
    k0 * (k0 - 1.0) / k1
}

fn loft_sdf(rings: &[Ring], p: V3) -> f64 {
    let n = rings.len();
    let sv = |i: usize| dot(sub(p, rings[i].c), rings[i].n);
    let mut best = f64::INFINITY;
    let s_first = sv(0);
    let mut s0 = s_first;
    let mut s_last = s_first;
    for i in 0..n - 1 {
        let s1 = sv(i + 1);
        s_last = s1;
        if !(s0 < 0.0 || s1 >= 0.0) {
            let t = s0 / (s0 - s1);
            let mt = 1.0 - t;
            let (r0, r1) = (&rings[i], &rings[i + 1]);
            let c = [r0.c[0] * mt + r1.c[0] * t, r0.c[1] * mt + r1.c[1] * t, r0.c[2] * mt + r1.c[2] * t];
            let d = sub(p, c);
            let ax = [r0.a[0] * mt + r1.a[0] * t, r0.a[1] * mt + r1.a[1] * t, r0.a[2] * mt + r1.a[2] * t];
            let bx = [r0.b[0] * mt + r1.b[0] * t, r0.b[1] * mt + r1.b[1] * t, r0.b[2] * mt + r1.b[2] * t];
            let u = d[0] * ax[0] + d[1] * ax[1] + d[2] * ax[2];
            let v = d[0] * bx[0] + d[1] * bx[1] + d[2] * bx[2];
            let e = ellipse(u, v, r0.ra * mt + r1.ra * t, r0.rb * mt + r1.rb * t);
            if e < best { best = e; }
        }
        s0 = s1;
    }
    let cap = |i: usize, axial: f64| {
        let r = &rings[i];
        let d = sub(p, r.c);
        let dr = ellipse(dot(d, r.a), dot(d, r.b), r.ra, r.rb);
        if dr < 0.0 { dr.max(axial) } else { hypot2(dr, axial) }
    };
    if s_first < 0.0 { best = best.min(cap(0, -s_first)); }
    if s_last >= 0.0 { best = best.min(cap(n - 1, s_last)); }
    best
}

/// Distance to a quadrant-wise superellipse: radii chosen by the signs of u
/// and v. Exponent 2 uses the ellipse estimate above (continuous across the
/// axes, since each radius drops out where its coordinate is zero); other
/// exponents use the gradient-normalised implicit value.
#[inline]
fn section(u: f64, v: f64, ra: f64, ra_neg: f64, rb: f64, rb_neg: f64, e: f64) -> f64 {
    let a = if u >= 0.0 { ra } else { ra_neg };
    let b = if v >= 0.0 { rb } else { rb_neg };
    if e == 2.0 { return ellipse(u, v, a, b); }
    let (x, y) = ((u / a).abs(), (v / b).abs());
    let f = (x.powf(e) + y.powf(e)).powf(1.0 / e);
    if f < EPS { return -a.min(b); }
    // grad f = f^(1-e) (x^(e-1)/a, y^(e-1)/b)
    let k = f.powf(1.0 - e);
    let g = hypot2(k * x.powf(e - 1.0) / a, k * y.powf(e - 1.0) / b);
    if g < EPS { return -a.min(b); }
    (f - 1.0) / g
}

fn section_loft_sdf(rings: &[SectionRing], p: V3) -> f64 {
    let n = rings.len();
    let sv = |i: usize| dot(sub(p, rings[i].ring.c), rings[i].ring.n);
    let mut best = f64::INFINITY;
    let s_first = sv(0);
    let mut s0 = s_first;
    let mut s_last = s_first;
    for i in 0..n - 1 {
        let s1 = sv(i + 1);
        s_last = s1;
        if !(s0 < 0.0 || s1 >= 0.0) {
            let t = s0 / (s0 - s1);
            let (q0, q1) = (&rings[i], &rings[i + 1]);
            let (r0, r1) = (&q0.ring, &q1.ring);
            let d = sub(p, lerp3(r0.c, r1.c, t));
            let u = dot(d, lerp3(r0.a, r1.a, t));
            let v = dot(d, lerp3(r0.b, r1.b, t));
            let e = section(u, v, lerp(r0.ra, r1.ra, t), lerp(q0.ra_neg, q1.ra_neg, t),
                lerp(r0.rb, r1.rb, t), lerp(q0.rb_neg, q1.rb_neg, t), lerp(q0.exponent, q1.exponent, t));
            if e < best { best = e; }
        }
        s0 = s1;
    }
    let cap = |i: usize, axial: f64| {
        let q = &rings[i];
        let r = &q.ring;
        let d = sub(p, r.c);
        let dr = section(dot(d, r.a), dot(d, r.b), r.ra, q.ra_neg, r.rb, q.rb_neg, q.exponent);
        if dr < 0.0 { dr.max(axial) } else { hypot2(dr, axial) }
    };
    if s_first < 0.0 { best = best.min(cap(0, -s_first)); }
    if s_last >= 0.0 { best = best.min(cap(n - 1, s_last)); }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The end sets out with the slope that the loft arrives with, for every radius, and it closes no further on than a ball in a cone.
    #[test]
    fn a_rounded_end_goes_on_as_the_loft_narrows() {
        for m in [[0.0, 0.0], [0.3, 0.3], [0.8, 0.1], [0.0, 1.5]] {
            let r = [0.11, 0.14];
            let before = [r[0] + 0.01 * m[0], r[1] + 0.01 * m[1]];
            let rows = rounded_end(Caps::Taper, ([0.0; 3], &r), ([0.0, 0.0, 0.01], &before));
            for k in 0..2 {
                // It bends in and never out: each step is steeper than the last, and the first is as steep as the loft.
                let mut at = vec![(-0.01, before[k]), (0.0, r[k])];
                at.extend(rows.iter().map(|(d, f)| (*d, r[k] * f[k])));
                let slopes: Vec<f64> = at.windows(2).map(|w| (w[0].1 - w[1].1) / (w[1].0 - w[0].0)).collect();
                assert!(slopes.windows(2).all(|w| w[1] > w[0] - 1e-9), "{m:?} {k}: {slopes:?}");
                assert!(rows[5].1[k] < 0.3, "{m:?} {k}: {:?}", rows[5]);
            }
        }
        // One that doesn't narrow, or grows, gets half a ball, and so does any that asks for it.
        for (caps, before) in [(Caps::Taper, [0.11, 0.14]), (Caps::Taper, [0.05, 0.14]), (Caps::Ball, [0.3, 0.2])] {
            for (i, (d, f)) in rounded_end(caps, ([0.0; 3], &[0.11, 0.14]), ([0.0, 0.0, 0.01], &before)).into_iter().enumerate() {
                let s = 0.97 * (i + 1) as f64 / 6.0;
                assert_eq!((d, f), (0.11 * s, vec![(1.0 - s * s).sqrt(); 2]));
            }
        }
    }

    #[test]
    fn explicit_cap_extent_keeps_profile_and_handles_zero_and_limits() {
        let r = [0.12, 0.08, 0.10, 0.06];
        let near = [0.13, 0.10, 0.11, 0.08];
        let end = ([0.0;3], r.as_slice());
        let before = ([0.0,0.0,0.1], near.as_slice());
        let spec = |mode, extent| CapSpec { mode, extent: Some(extent) };
        for m in [Caps::Ball, Caps::Taper] {
            let fit = resolve_end(spec(m, 0.02), end, before);
            assert_eq!(fit.emitted_extent, 0.02);
            assert!(fit.auto_extent > 0.02 && !fit.slope_limited);
            assert!(fit.effective_slopes.iter().zip(&fit.taper_slopes).all(|(a,b)|(a-b).abs()<1e-12));
            let rows = rounded_end(spec(m, 0.02), end, before);
            assert_eq!(rows.last().unwrap().0, 0.02);
            assert!(rows.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1.iter().zip(&w[1].1).all(|(a,b)| a>b)));
            assert!(rounded_end(spec(m, 0.0), end, before).is_empty());
        }
        let fit = resolve_end(spec(Caps::Taper, 1.0), end, before);
        assert!(fit.slope_limited);
        assert_eq!(rounded_end(spec(Caps::Taper, 1.0), end, before).last().unwrap().0, 1.0);
        let fit = resolve_end(spec(Caps::Taper, 0.03), ([0.0;3], &[0.0,0.1]), ([0.0,0.0,0.1], &[0.03,0.14]));
        assert!(fit.pointed && fit.emitted_extent == 0.0);
    }

    #[test]
    fn steep_unequal_tapers_have_finite_positive_rings() {
        for m in [8_900.0, 15_000.0, 1e8] {
            let step = 0.00001;
            let r = [0.001, 0.14, 0.08, 0.001];
            let before = [r[0] + step * m, r[1] + step * 0.01, r[2], r[3] + step * 0.2];
            let rows = rounded_end(Caps::Taper, ([0.0; 3], &r), ([0.0, 0.0, step], &before));
            assert_eq!(rows.len(), 6);
            assert!(rows.iter().all(|(d, f)| d.is_finite() && *d > 0.0 && f.iter().all(|x| x.is_finite() && *x > 0.0 && *x < 1.0)));
            assert!(rows.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1.iter().zip(&w[1].1).all(|(a, b)| a > b)));
        }
        assert!(rounded_end(Caps::Taper, ([0.0; 3], &[0.0, 0.0]), ([0.0, 0.0, 0.1], &[0.1, 0.1])).is_empty());
    }

}
