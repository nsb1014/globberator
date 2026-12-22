//! Version 2 trunk curve: stations in 3D with roll and asymmetric sections.
//!
//! Positions, radii and roll are interpolated against cumulative chord
//! distance with the same PCHIP the body loft uses, so mounts, bones and the
//! clay agree. The lateral axis starts horizontal and perpendicular to the
//! first tangent, then is parallel-transported along the curve (double
//! reflection, rotation-minimising), so left and right are never inferred
//! from world X on a bent trunk. Roll then turns the section about the
//! tangent. A curve that stays in the YZ plane with no roll keeps lateral =
//! +X exactly, matching the version 1 frame.
use crate::diagnostic::Diagnostic;
use crate::math::*;
use crate::pchip::Pchip;
use crate::recipe::Station;
use anyhow::Result;

/// Columns of the interpolated station table.
const X: usize = 0;
const Y: usize = 1;
const Z: usize = 2;
const ROLL: usize = 3;
const LEFT: usize = 4;
const RIGHT: usize = 5;
const DORSAL: usize = 6;
const VENTRAL: usize = 7;
const EXPONENT: usize = 8;
const COLS: usize = 9;

/// Fold ratio (curvature times the section's reach toward the bend) at which
/// the inner rings start to cross, reported as a warning.
pub const FOLD_WARN: f64 = 1.0;
/// Fold ratio at which more than a third of the inner half-section folds
/// through itself; the recipe is rejected.
pub const FOLD_ERROR: f64 = 1.5;

/// Turning angle between neighbouring chords beyond which the trunk folds
/// back on itself and has no unique frame.
pub const REVERSAL_DEGREES: f64 = 150.0;

/// One dense sample of the curve.
#[derive(Clone, Debug)]
pub struct Sample {
    pub s: f64,
    pub center: V3,
    pub tangent: V3,
    /// Transported lateral axis before roll.
    pub lateral: V3,
}

/// The evaluated section at one arc position.
#[derive(Clone, Copy, Debug)]
pub struct Section { pub left: f64, pub right: f64, pub dorsal: f64, pub ventral: f64, pub exponent: f64, pub roll: f64 }

#[derive(Clone, Debug)]
pub struct Curve {
    f: Pchip,
    arc: Vec<f64>,
    ids: Vec<String>,
    pub samples: Vec<Sample>,
    /// Worst fold: (ratio, arc position, curvature, reach).
    fold: Option<(f64, f64, f64, f64)>,
    /// Canonical contours through the stations (see `contour.rs`), present
    /// only when some station has a custom contour: [`crate::contour::SAMPLES`]
    /// (u, v) pairs per row.
    contours: Option<Pchip>,
}

fn section_of(s: &Station) -> Section {
    Section { left: s.left, right: s.right, dorsal: s.dorsal, ventral: s.ventral, exponent: s.exponent, roll: s.roll }
}

fn row(s: &Station) -> Vec<f64> {
    let mut r = vec![0.0; COLS];
    r[X] = s.x; r[Y] = s.y; r[Z] = s.z; r[ROLL] = s.roll;
    r[LEFT] = s.left; r[RIGHT] = s.right; r[DORSAL] = s.dorsal; r[VENTRAL] = s.ventral; r[EXPONENT] = s.exponent;
    r
}

/// Rotate `v` (perpendicular to unit `t`) about `t` by `deg` degrees, right-handed.
pub fn rotate_about(v: V3, t: V3, deg: f64) -> V3 {
    if deg == 0.0 { return v; }
    let (s, c) = deg.to_radians().sin_cos();
    add(scale(v, c), scale(cross(t, v), s))
}

/// Deterministic first lateral axis: horizontal and perpendicular to the
/// first tangent, signed toward +X (the creature's left). For any trunk that
/// starts in the YZ plane this is exactly +X, the version 1 frame. A trunk
/// that starts vertically falls back to world X projected off the tangent.
pub fn initial_lateral(t: V3) -> V3 {
    let h = cross([0.0, 1.0, 0.0], t);
    let l = if len(h) > 1e-3 { norm(h) } else { norm(sub([1.0, 0.0, 0.0], scale(t, t[0]))) };
    if l[0] < 0.0 { scale(l, -1.0) } else { l }
}

impl Curve {
    /// Build and check the curve. Reports coincident neighbours, reversals and
    /// foldovers with the station IDs involved.
    pub fn new(stations: &[Station], arc: &[f64]) -> Result<Curve> {
        let ids: Vec<String> = stations.iter().map(|s| s.id.clone()).collect();
        let p: Vec<V3> = stations.iter().map(Station::p).collect();
        for i in 0..p.len().saturating_sub(1) {
            if len(sub(p[i + 1], p[i])) < 1e-6 {
                return Err(Diagnostic::error("spine.coincident", ids[i + 1].clone(), format!("/spine/{}", i + 1),
                    format!("stations {} and {} are at the same point", ids[i], ids[i + 1]),
                    "Move one station or remove it").into());
            }
        }
        for i in 0..p.len().saturating_sub(2) {
            let (a, b) = (norm(sub(p[i + 1], p[i])), norm(sub(p[i + 2], p[i + 1])));
            let turn = dot(a, b).clamp(-1.0, 1.0).acos().to_degrees();
            if turn > REVERSAL_DEGREES {
                // Suggest a point that rounds the corner: beside the middle
                // station, half a chord out, perpendicular to the incoming chord.
                let chord = len(sub(p[i + 1], p[i])).min(len(sub(p[i + 2], p[i + 1])));
                let mut out = cross(a, initial_lateral(a));
                if len(out) < 1e-9 { out = [0.0, 1.0, 0.0]; }
                let q = add(scale(add(p[i], p[i + 1]), 0.5), scale(norm(out), 0.5 * chord));
                return Err(Diagnostic::error("spine.reversal", ids[i + 1].clone(), format!("/spine/{}", i + 1),
                    format!("the trunk turns {turn:.0} degrees at station {} between {} and {}, so it has no unique frame",
                        ids[i + 1], ids[i], ids[i + 2]),
                    format!("Insert a station between {} and {} near [{:.3}, {:.3}, {:.3}], or reduce the turn below {REVERSAL_DEGREES} degrees",
                        ids[i], ids[i + 1], q[0], q[1], q[2])).into());
            }
        }
        let rows: Vec<Vec<f64>> = stations.iter().map(row).collect();
        let f = Pchip::new(arc, &rows);
        let length = *arc.last().unwrap();
        let n = (32 * (stations.len() - 1)).max(128);
        let contours = stations.iter().any(|s| s.contour.is_some()).then(|| {
            let rows: Vec<Vec<f64>> = stations.iter().map(|st| {
                let c = match &st.contour { Some(c) => crate::contour::canonical(c), None => crate::contour::of_section(&section_of(st)) };
                c.into_iter().flatten().collect()
            }).collect();
            Pchip::new(arc, &rows)
        });
        let mut curve = Curve { f, arc: arc.to_vec(), ids, samples: Vec::with_capacity(n + 1), fold: None, contours };
        for k in 0..=n {
            let s = length * k as f64 / n as f64;
            let (center, tangent) = (curve.center(s), curve.tangent(s));
            let lateral = match curve.samples.last() {
                None => initial_lateral(tangent),
                Some(prev) => transport(prev, center, tangent),
            };
            curve.samples.push(Sample { s, center, tangent, lateral });
        }
        curve.fold = curve.worst_fold();
        Ok(curve)
    }

    pub fn length(&self) -> f64 { *self.arc.last().unwrap() }

    fn eval(&self, s: f64) -> Vec<f64> { self.f.eval(s.clamp(0.0, self.length())) }

    pub fn center(&self, s: f64) -> V3 { let v = self.eval(s); [v[X], v[Y], v[Z]] }

    /// Unit tangent from the exact PCHIP derivative of the centre.
    pub fn tangent(&self, s: f64) -> V3 {
        let s = s.clamp(0.0, self.length());
        norm([self.f.derivative(X, s), self.f.derivative(Y, s), self.f.derivative(Z, s)])
    }

    /// Whether the trunk lofts through custom contours.
    pub fn has_contours(&self) -> bool { self.contours.is_some() }

    /// The canonical contour at arc position `s`, in the rolled section
    /// frame, when the trunk has custom contours.
    pub fn contour(&self, s: f64) -> Option<Vec<crate::contour::P2>> {
        let v = self.contours.as_ref()?.eval(s.clamp(0.0, self.length()));
        Some(v.chunks(2).map(|c| [c[0], c[1]]).collect())
    }

    pub fn section(&self, s: f64) -> Section {
        let v = self.eval(s);
        Section { left: v[LEFT], right: v[RIGHT], dorsal: v[DORSAL], ventral: v[VENTRAL], exponent: v[EXPONENT].max(1.0), roll: v[ROLL] }
    }

    /// Centre, tangent, lateral and up at arc position `s`, roll applied.
    pub fn frame(&self, s: f64) -> (V3, V3, V3, V3) {
        let s = s.clamp(0.0, self.length());
        let center = self.center(s);
        let tangent = self.tangent(s);
        // One more transport step from the sample at or before s, so the
        // frame between samples is as accurate as at them.
        let k = self.samples.partition_point(|q| q.s <= s).clamp(1, self.samples.len());
        let lateral0 = transport(&self.samples[k - 1], center, tangent);
        let lateral = rotate_about(lateral0, tangent, self.section(s).roll);
        let up = norm(cross(tangent, lateral));
        (center, tangent, lateral, up)
    }

    /// Arc position of the closest point on the sampled curve.
    pub fn project(&self, p: V3) -> f64 {
        let mut best = (f64::INFINITY, 0.0);
        for w in self.samples.windows(2) {
            let ab = sub(w[1].center, w[0].center);
            let l2 = dot(ab, ab);
            let t = if l2 > 0.0 { (dot(sub(p, w[0].center), ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let d = len(sub(p, add(w[0].center, scale(ab, t))));
            if d < best.0 { best = (d, w[0].s + t * (w[1].s - w[0].s)); }
        }
        best.1
    }

    /// The station pair whose span contains arc position `s`.
    pub fn span_ids(&self, s: f64) -> (&str, &str) {
        let i = self.arc.partition_point(|a| *a <= s).clamp(1, self.arc.len() - 1);
        (&self.ids[i - 1], &self.ids[i])
    }

    /// Rings fold over where the curvature radius is smaller than the section
    /// reaches toward the centre of the bend. Returns the worst span.
    fn worst_fold(&self) -> Option<(f64, f64, f64, f64)> {
        let mut worst: Option<(f64, f64, f64, f64)> = None;
        for w in self.samples.windows(2) {
            let ds = w[1].s - w[0].s;
            let dt = sub(w[1].tangent, w[0].tangent);
            let kappa = len(dt) / ds.max(1e-12);
            if kappa < 1e-9 { continue; }
            let inward = norm(dt);
            let s = 0.5 * (w[0].s + w[1].s);
            let (_, _, lateral, up) = self.frame(s);
            let sec = self.section(s);
            let (lu, uu) = (dot(inward, lateral), dot(inward, up));
            let wide = if lu >= 0.0 { sec.left } else { sec.right };
            let tall = if uu >= 0.0 { sec.dorsal } else { sec.ventral };
            let reach = ((lu * wide).powi(2) + (uu * tall).powi(2)).sqrt();
            if worst.map_or(true, |q| kappa * reach > q.0) { worst = Some((kappa * reach, s, kappa, reach)); }
        }
        worst
    }

    /// The foldover of a trunk lofted from these sections: a warning from
    /// FOLD_WARN, an error from FOLD_ERROR, with the station pair.
    pub fn foldover(&self) -> Option<Diagnostic> {
        let (ratio, s, kappa, reach) = self.fold.filter(|q| q.0 >= FOLD_WARN)?;
        let (a, b) = self.span_ids(s);
        let message = format!("the section folds over between stations {a} and {b}: bend radius {:.4} is smaller than \
            the section's reach {:.4} toward the bend (fold ratio {ratio:.2}; rejected from {FOLD_ERROR})", 1.0 / kappa, reach);
        let fix = format!("Spread stations {a} and {b} further apart, soften the bend, or narrow the section there");
        Some(if ratio >= FOLD_ERROR { Diagnostic::error("spine.foldover", b, "/spine", message, fix) }
            else { Diagnostic::warning("spine.foldover", b, "/spine", message, fix) })
    }
}

/// Double-reflection transport of the previous sample's lateral axis.
fn transport(prev: &Sample, center: V3, tangent: V3) -> V3 {
    let v1 = sub(center, prev.center);
    let c1 = dot(v1, v1);
    if c1 < 1e-18 { return prev.lateral; }
    let r_l = sub(prev.lateral, scale(v1, 2.0 / c1 * dot(v1, prev.lateral)));
    let t_l = sub(prev.tangent, scale(v1, 2.0 / c1 * dot(v1, prev.tangent)));
    let v2 = sub(tangent, t_l);
    let c2 = dot(v2, v2);
    let r = if c2 < 1e-18 { r_l } else { sub(r_l, scale(v2, 2.0 / c2 * dot(v2, r_l))) };
    norm(sub(r, scale(tangent, dot(r, tangent))))
}

/// A point on a superellipse section at parametric angle `theta` (degrees
/// measured from +lateral toward +up), scaled by `depth`, in (lateral, up)
/// coordinates. `side` mirrors the lateral component for a right instance.
pub fn section_point(sec: &Section, theta_deg: f64, depth: f64, side: f64) -> (f64, f64) {
    let (s, c) = theta_deg.to_radians().sin_cos();
    let (c, s) = if sec.exponent == 2.0 { (c, s) } else {
        let e = 2.0 / sec.exponent;
        (c.signum() * c.abs().powf(e), s.signum() * s.abs().powf(e))
    };
    let lat = c * side;
    let wide = if lat >= 0.0 { sec.left } else { sec.right };
    let tall = if s >= 0.0 { sec.dorsal } else { sec.ventral };
    (lat * wide * depth, s * tall * depth)
}

/// The outward normal, as (lateral, up) components, of the section at the
/// point [`section_point`] gives for an angle with sine `s` and cosine `c`:
/// the gradient of `|x/a|^n + |y/b|^n`. Exponent 2 gives the ellipse normal.
pub fn section_normal(sec: &Section, s: f64, c: f64, side: f64) -> (f64, f64) {
    let p = 2.0 - 2.0 / sec.exponent;
    let pw = |v: f64| if v == 0.0 { 0.0 } else if p == 1.0 { v } else { v.signum() * v.abs().powf(p) };
    let lat = c * side;
    let wide = if lat >= 0.0 { sec.left } else { sec.right };
    let tall = if s >= 0.0 { sec.dorsal } else { sec.ventral };
    (pw(lat) / wide, pw(s) / tall)
}

/// The inverse of [`section_point`]: the side, `theta` (degrees, -90 to 90)
/// and `depth` of a point at `lat` along the lateral axis and `up` along the
/// up axis, measured with the same extents and exponent. Remounting the
/// result with `section_point` returns the point.
pub fn section_inverse(sec: &Section, lat: f64, up: f64) -> (f64, f64, f64) {
    let side = if lat < 0.0 { -1.0 } else { 1.0 };
    let wide = if lat >= 0.0 { sec.left } else { sec.right };
    let tall = if up >= 0.0 { sec.dorsal } else { sec.ventral };
    let (x, y) = (lat.abs() / wide, up / tall);
    let n = sec.exponent;
    let depth = if n == 2.0 { x.hypot(y) } else { (x.powf(n) + y.abs().powf(n)).powf(1.0 / n) };
    if depth <= 0.0 { return (side, 0.0, 0.0); }
    // Undo the superellipse warp: c' = sgn(c)|c|^(2/n), so |c| = |c'|^(n/2).
    let (c, s) = if n == 2.0 { (x / depth, y / depth) } else {
        let h = n / 2.0;
        ((x / depth).powf(h), (y / depth).signum() * (y / depth).abs().powf(h))
    };
    (side, s.atan2(c).to_degrees(), depth)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::{Recipe, Spine};
    use serde_json::json;

    fn st(id: &str, x: f64, y: f64, z: f64) -> Station {
        Station { id: id.into(), x, y, z, w: 0.1, h: 0.1, roll: 0.0, left: 0.1, right: 0.1, dorsal: 0.1, ventral: 0.1, exponent: 2.0, contour: None }
    }
    /// The roadmap's resolver tolerance, in recipe units.
    const RESOLVER: f64 = 1e-5;
    fn curved(stations: Vec<Station>) -> Spine { Spine::curved(stations).unwrap() }
    fn close(a: V3, b: V3, tol: f64) -> bool { len(sub(a, b)) <= tol }
    fn orthonormal(f: (V3, V3, V3, V3)) {
        let (_, t, l, u) = f;
        for v in [t, l, u] { assert!((len(v) - 1.0).abs() < 1e-9, "{v:?}"); }
        assert!(dot(t, l).abs() < 1e-9 && dot(t, u).abs() < 1e-9 && dot(l, u).abs() < 1e-9);
        assert!(close(cross(l, u), t, 1e-9), "frame is not right-handed");
    }

    /// Independent rotation-minimising frame: project the previous lateral
    /// onto each new normal plane over many small steps (the projection
    /// method, which converges to the same transport as double reflection).
    fn reference_lateral(c: &Curve, s_end: f64) -> V3 {
        let steps = 200_000;
        let mut l = initial_lateral(c.tangent(0.0));
        for k in 1..=steps {
            let t = c.tangent(s_end * k as f64 / steps as f64);
            l = norm(sub(l, scale(t, dot(l, t))));
        }
        l
    }

    #[test]
    fn straight_trunk_matches_the_version_1_frame() {
        let stations = vec![st("a", 0.0, 0.5, -0.5), st("b", 0.0, 0.62, 0.0), st("c", 0.0, 0.55, 0.5)];
        let v1 = Spine::new(stations.clone());
        let v2 = curved(stations);
        for u in [0.0, 0.2, 0.5, 0.77, 1.0] {
            let f = v2.frame_at_arc(u * v2.length()).unwrap();
            assert_eq!(f.lateral, [1.0, 0.0, 0.0], "a YZ trunk keeps lateral exactly +X at u={u}");
            assert!((f.up[0]).abs() == 0.0 && f.up[1] > 0.0);
        }
        for id in ["a", "b", "c"] {
            let (a, b) = (v1.frame_at(&json!([id, id, 0])).unwrap(), v2.frame_at(&json!([id, id, 0])).unwrap());
            assert!(close(a.center, b.center, 1e-12), "station {id} moved");
            assert_eq!(a.lateral, b.lateral);
        }
    }

    #[test]
    fn vertical_section_has_a_deterministic_finite_frame() {
        let sp = curved(vec![st("a", 0.0, 0.0, 0.0), st("b", 0.0, 0.5, 0.0), st("c", 0.0, 1.0, 0.0)]);
        let c = sp.curve.as_ref().unwrap();
        for k in 0..=10 {
            let f = c.frame(c.length() * k as f64 / 10.0);
            orthonormal(f);
            assert!(close(f.2, [1.0, 0.0, 0.0], 1e-12), "vertical trunk lateral {:?}", f.2);
        }
    }

    #[test]
    fn sideways_s_bend_keeps_up_vertical_through_the_inflection() {
        let sp = curved(vec![st("a", 0.0, 0.5, -0.6), st("b", 0.2, 0.5, -0.2), st("c", -0.2, 0.5, 0.2), st("d", 0.0, 0.5, 0.6)]);
        let c = sp.curve.as_ref().unwrap();
        let n = 400;
        let mut prev: Option<(V3, V3)> = None;
        for k in 0..=n {
            let f = c.frame(c.length() * k as f64 / n as f64);
            orthonormal(f);
            // A horizontal bend has a vertical binormal, so transport keeps up = +Y.
            assert!(close(f.3, [0.0, 1.0, 0.0], 1e-9), "up {:?} at sample {k}", f.3);
            if let Some((t, l)) = prev {
                // Continuity: no flip across the inflection between b and c.
                assert!(dot(t, f.1) > 0.99 && dot(l, f.2) > 0.99, "frame jumps at sample {k}");
            }
            prev = Some((f.1, f.2));
        }
    }

    #[test]
    fn transported_lateral_matches_an_independent_rotation_minimising_frame() {
        // The integration slice probe: mid moved 0.35 along +X on a rising trunk.
        let sp = curved(vec![st("r0", 0.0, 0.5, -0.5), st("mid", 0.35, 0.63, 0.0), st("r1", 0.0, 0.5, 0.5)]);
        let c = sp.curve.as_ref().unwrap();
        for s in [0.3 * c.length(), sp.arc[1], 0.9 * c.length()] {
            let (_, t, l, _) = c.frame(s);
            let r = reference_lateral(c, s);
            assert!(close(l, r, RESOLVER), "lateral {l:?} vs reference {r:?} at s={s}");
            assert!(dot(l, t).abs() < 1e-9);
        }
        // At the station the centre is the authored point and the trunk runs along +Z.
        let (center, tangent, _, _) = c.frame(sp.arc[1]);
        assert!(close(center, [0.35, 0.63, 0.0], 1e-12));
        assert!(close(tangent, [0.0, 0.0, 1.0], 1e-6), "{tangent:?}");
    }

    #[test]
    fn roll_turns_the_section_and_asymmetric_extents_pick_their_side() {
        let mut stations = vec![st("a", 0.0, 0.5, -0.5), st("b", 0.0, 0.5, 0.5)];
        for s in &mut stations { s.roll = 90.0; s.left = 0.3; s.right = 0.1; s.dorsal = 0.2; s.ventral = 0.05; }
        let sp = curved(stations);
        let f = sp.frame_at(&json!(["a", "b", 0.5])).unwrap();
        // Positive roll turns lateral (+X) toward up about +Z.
        assert!(close(f.lateral, [0.0, 1.0, 0.0], 1e-12), "{:?}", f.lateral);
        assert!(close(f.up, [-1.0, 0.0, 0.0], 1e-12), "{:?}", f.up);
        let m = |theta: f64, side: f64| sp.mount_point(&json!({"bind": ["a", "b", 0.5], "theta": theta, "depth": 1.0}), side).unwrap().point;
        assert!(close(m(0.0, 1.0), [0.0, 0.8, 0.0], 1e-12), "left extent along the rolled lateral");
        assert!(close(m(0.0, -1.0), [0.0, 0.4, 0.0], 1e-12), "right extent on the mirrored side");
        assert!(close(m(90.0, 1.0), [-0.2, 0.5, 0.0], 1e-12), "dorsal extent along the rolled up");
        assert!(close(m(-90.0, 1.0), [0.05, 0.5, 0.0], 1e-12), "ventral extent");
    }

    #[test]
    fn section_inverse_round_trips_superellipse_mounts() {
        // The reviewer's control: equal radii, exponent 4, 45 degrees at depth 1.
        let sq = Section { left: 1.0, right: 1.0, dorsal: 1.0, ventral: 1.0, exponent: 4.0, roll: 0.0 };
        let (a, b) = section_point(&sq, 45.0, 1.0, 1.0);
        assert!((a - 0.840896).abs() < 1e-6 && (b - 0.840896).abs() < 1e-6, "{a} {b}");
        let (side, theta, depth) = section_inverse(&sq, a, b);
        assert!(side == 1.0 && (theta - 45.0).abs() < 1e-9 && (depth - 1.0).abs() < 1e-12, "{theta} {depth}");
        for sec in [sq, Section { left: 0.16, right: 0.21, dorsal: 0.2, ventral: 0.13, exponent: 3.3, roll: 0.0 },
                    Section { left: 0.16, right: 0.21, dorsal: 0.2, ventral: 0.13, exponent: 2.0, roll: 0.0 }] {
            for side in [1.0, -1.0] {
                for theta in [-90.0, -63.0, -20.0, 0.0, 30.0, 71.0, 90.0] {
                    for depth in [0.4, 1.0, 1.3] {
                        let (a, b) = section_point(&sec, theta, depth, side);
                        let (s2, t2, d2) = section_inverse(&sec, a, b);
                        let (a2, b2) = section_point(&sec, t2, d2, s2);
                        assert!((a - a2).abs() < 1e-12 && (b - b2).abs() < 1e-12, "{sec:?} {side} {theta} {depth}");
                        assert!((d2 - depth).abs() < 1e-12 && (t2 - theta).abs() < 1e-9, "{sec:?} {theta} {depth}: {t2} {d2}");
                        if theta.abs() < 90.0 { assert_eq!(s2, side); }
                    }
                }
            }
        }
    }
    #[test]
    fn section_normal_is_the_superellipse_gradient() {
        let sec = Section { left: 0.16, right: 0.21, dorsal: 0.2, ventral: 0.13, exponent: 4.0, roll: 0.0 };
        for side in [1.0, -1.0] {
            for theta in [-70.0f64, -30.0, 10.0, 45.0, 80.0] {
                // The normal is perpendicular to the boundary's tangent.
                let at = |t: f64| section_point(&sec, t, 1.0, side);
                let (a, b) = (at(theta - 1e-4), at(theta + 1e-4));
                let (s, c) = theta.to_radians().sin_cos();
                let (nl, nu) = section_normal(&sec, s, c, side);
                let (tl, tu) = (b.0 - a.0, b.1 - a.1);
                let cos = (nl * tl + nu * tu) / (nl.hypot(nu) * tl.hypot(tu));
                assert!(cos.abs() < 1e-6, "{side} {theta}: {cos}");
                // And outward.
                let (pl, pu) = at(theta);
                assert!(nl * pl + nu * pu > 0.0);
            }
        }
        let ell = Section { exponent: 2.0, ..sec };
        let (s, c) = 30f64.to_radians().sin_cos();
        assert_eq!(section_normal(&ell, s, c, 1.0), (c / 0.16, s / 0.2));
    }
    #[test]
    fn superellipse_points_lie_on_the_section() {
        let sec = Section { left: 0.3, right: 0.1, dorsal: 0.2, ventral: 0.05, exponent: 4.0, roll: 0.0 };
        for k in 0..36 {
            let (u, v) = section_point(&sec, k as f64 * 10.0, 1.0, 1.0);
            let a = if u >= 0.0 { sec.left } else { sec.right };
            let b = if v >= 0.0 { sec.dorsal } else { sec.ventral };
            let f = (u / a).abs().powi(4) + (v / b).abs().powi(4);
            assert!((f - 1.0).abs() < 1e-9, "theta {} gives {f}", k * 10);
        }
    }

    #[test]
    fn a_reversal_names_the_station_and_suggests_a_point() {
        let err = Spine::curved(vec![st("a", 0.0, 0.5, -0.5), st("b", 0.0, 0.5, 0.0), st("c", 0.0, 0.52, -0.4)]).unwrap_err();
        let d = err.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!((d.code, d.id.as_str(), d.path.as_str()), ("spine.reversal", "b", "/spine/1"));
        assert!(d.message.contains("between a and c") && d.fix.contains("Insert a station between a and b near ["), "{d:?}");
        let err = Spine::curved(vec![st("a", 0.0, 0.5, 0.0), st("b", 0.0, 0.5, 0.0)]).unwrap_err();
        assert_eq!(err.downcast_ref::<Diagnostic>().unwrap().code, "spine.coincident");
    }

    #[test]
    fn a_folded_profile_fails_with_a_station_id() {
        let recipe = |w: f64| Recipe(json!({"format": crate::FORMAT, "version": 2, "name": "fold",
            "spine": [{"id": "a", "y": 0.5, "z": -0.4, "w": w, "h": w}, {"id": "b", "y": 0.5, "z": 0.0, "w": w, "h": w},
                      {"id": "bend", "x": 0.18, "y": 0.5, "z": 0.12, "w": w, "h": w}, {"id": "back", "x": 0.3, "y": 0.5, "z": -0.05, "w": w, "h": w}],
            "body": {"part": "spine_body", "params": {}}}));
        recipe(0.02).validate().expect("a thin trunk takes the turn");
        let err = recipe(0.25).validate().unwrap_err();
        let d = err.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!(d.code, "spine.foldover", "{d:?}");
        assert!(["b", "bend", "back"].contains(&d.id.as_str()) && d.message.contains("between stations"), "{d:?}");
    }
}
