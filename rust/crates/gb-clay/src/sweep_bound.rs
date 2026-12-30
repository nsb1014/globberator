//! A tile bound on the *evaluated* round-cone SDF, not just the geometric
//! distance. This is used only to prove that an entire sweep tile is a no-op.
//! Every interval operation rounds outwards. Unknown ranges cannot certify a
//! skip; in particular we do not assume a bound for ellipsoid fallback balls.
use crate::prim::{Bounds, Shape};

#[derive(Clone, Copy)]
struct Range { lo: f64, hi: f64 }
impl Range {
    const UNKNOWN: Self = Self { lo: f64::NEG_INFINITY, hi: f64::INFINITY };
    #[inline] fn exact(v: f64) -> Self { Self { lo: v, hi: v } }
    #[inline] fn known(self) -> bool { self.lo.is_finite() && self.hi.is_finite() && self.lo <= self.hi }
    #[inline] fn outward(lo: f64, hi: f64) -> Self {
        if lo.is_finite() && hi.is_finite() && lo <= hi { Self { lo: lo.next_down(), hi: hi.next_up() } } else { Self::UNKNOWN }
    }
    #[inline] fn plus(self, rhs: Self) -> Self { Self::outward(self.lo + rhs.lo, self.hi + rhs.hi) }
    #[inline] fn minus(self, rhs: Self) -> Self { Self::outward(self.lo - rhs.hi, self.hi - rhs.lo) }
    #[inline] fn times(self, k: f64) -> Self {
        if k >= 0.0 { Self::outward(self.lo * k, self.hi * k) } else { Self::outward(self.hi * k, self.lo * k) }
    }
    #[inline] fn product(self, rhs: Self) -> Self {
        if !self.known() || !rhs.known() { return Self::UNKNOWN; }
        let a = self.lo * rhs.lo; let b = self.lo * rhs.hi;
        let c = self.hi * rhs.lo; let d = self.hi * rhs.hi;
        Self::outward(a.min(b).min(c).min(d), a.max(b).max(c).max(d))
    }
    #[inline] fn square(self) -> Self {
        if !self.known() { return Self::UNKNOWN; }
        let (a, b) = (self.lo.abs(), self.hi.abs());
        let low = if self.lo <= 0.0 && self.hi >= 0.0 { 0.0 } else { a.min(b) };
        let high = a.max(b);
        Self::outward(low * low, high * high)
    }
    // The inputs are known sums/products of squares with nonnegative constants.
    #[inline] fn sqrt_nonnegative(self) -> Self {
        if !self.known() || self.hi < 0.0 { return Self::UNKNOWN; }
        Self::outward(self.lo.max(0.0).sqrt(), self.hi.sqrt())
    }
    #[inline] fn sign(self) -> Self {
        if !self.known() { return Self::UNKNOWN; }
        Self { lo: gb_core::math::sgn(self.lo), hi: gb_core::math::sgn(self.hi) }
    }
    #[inline] fn above(self, limit: f64) -> bool { self.known() && self.lo >= limit }
}

/// Only this exact round-cone formula is certified. Keep all other shapes on
/// the original per-cell path. In particular, a sweep may use an ellipsoid
/// inside a very short or highly tapered span, whose SDF has an EPS branch.
pub(crate) fn supported(s: &Shape) -> bool {
    match s {
        Shape::RoundCone { a, r1, r2, ba, l2, rr, a2, il2, .. } => {
            a.iter().chain(ba).chain([r1, r2, l2, rr, a2, il2]).all(|v| v.is_finite())
                && *l2 > 0.0 && *a2 >= 0.0 && *il2 > 0.0
        }
        _ => false,
    }
}

/// Whether every evaluated SDF of a cone in this tile is at least limit.
/// Match the operation order in Prim::sdf, considering every branch that may
/// be taken. The caller may conservatively fail to skip a harmless tile.
pub(crate) fn above(s: &Shape, tile: Bounds, limit: f64) -> bool {
    let Shape::RoundCone { a, r1, r2, ba, l2, rr, a2, il2, .. } = s else { return false };
    let c = Range::exact;
    let p: [Range; 3] = std::array::from_fn(|k| Range { lo: tile.min[k], hi: tile.max[k] }.minus(c(a[k])));
    let yv = p[0].times(ba[0]).plus(p[1].times(ba[1])).plus(p[2].times(ba[2]));
    let zv = yv.minus(c(*l2));
    let q: [Range; 3] = std::array::from_fn(|k| p[k].times(*l2).minus(yv.times(ba[k])));
    let x2 = q[0].square().plus(q[1].square()).plus(q[2].square());
    let y2 = yv.square().times(*l2);
    let z2 = zv.square().times(*l2);
    let k = x2.times(gb_core::math::sgn(*rr) * rr * rr);
    let right = zv.sign().times(*a2).product(z2);
    if !right.known() || !k.known() { return false; }
    if right.hi > k.lo {
        if !x2.plus(z2).sqrt_nonnegative().times(*il2).minus(c(*r2)).above(limit) { return false; }
        if right.lo > k.hi { return true; }
    }
    let left = yv.sign().times(*a2).product(y2);
    if !left.known() { return false; }
    if left.lo < k.hi {
        if !x2.plus(y2).sqrt_nonnegative().times(*il2).minus(c(*r1)).above(limit) { return false; }
        if left.hi < k.lo { return true; }
    }
    x2.times(*a2).times(*il2).sqrt_nonnegative().plus(yv.times(*rr)).times(*il2).minus(c(*r1)).above(limit)
}
