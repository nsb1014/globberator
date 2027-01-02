//! Closed custom section contours for spine stations.
//!
//! A station's `contour` is a closed polygon of `[u, v]` points in its
//! section plane: `u` along the section's lateral axis (toward the left
//! extent), `v` along its up axis, in recipe units from the trunk curve.
//! The last point joins the first. Before lofting, every contour is put in
//! one canonical form so neighbours with different point counts, start
//! points or windings loft point-to-point without twisting:
//!
//! * winding counter-clockwise in (u, v) (left, then up, then right),
//! * seam origin where the ray from the curve along +u leaves the contour,
//! * resampled to [`SAMPLES`] points evenly by arc length from the seam.
//!
//! Stations without a contour are sampled the same way from their
//! ellipse or superellipse, but only when some station of the trunk has a
//! contour, so a trunk without contours keeps its section loft exactly.
use crate::curve::{section_point, Section};
use crate::diagnostic::Diagnostic;
use anyhow::Result;
use serde_json::{json, Value};

/// Points per canonical contour.
pub const SAMPLES: usize = 64;

pub type P2 = [f64; 2];

fn sub2(a: P2, b: P2) -> P2 { [a[0] - b[0], a[1] - b[1]] }
fn cross2(a: P2, b: P2) -> f64 { a[0] * b[1] - a[1] * b[0] }
fn len2(a: P2) -> f64 { a[0].hypot(a[1]) }

/// Twice the signed area (positive counter-clockwise).
pub fn area2(p: &[P2]) -> f64 {
    (0..p.len()).map(|i| cross2(p[i], p[(i + 1) % p.len()])).sum()
}

/// The first pair of non-adjacent edges that cross or touch, as edge indices.
pub fn self_crossing(p: &[P2]) -> Option<(usize, usize)> {
    let n = p.len();
    let seg = |i: usize| (p[i], p[(i + 1) % n]);
    for i in 0..n {
        for j in i + 1..n {
            if j == i + 1 || (i == 0 && j == n - 1) { continue; }
            let ((a, b), (c, d)) = (seg(i), seg(j));
            let (d1, d2) = (cross2(sub2(b, a), sub2(c, a)), cross2(sub2(b, a), sub2(d, a)));
            let (d3, d4) = (cross2(sub2(d, c), sub2(a, c)), cross2(sub2(d, c), sub2(b, c)));
            if ((d1 > 0.0) != (d2 > 0.0) || d1 == 0.0 || d2 == 0.0) && ((d3 > 0.0) != (d4 > 0.0) || d3 == 0.0 || d4 == 0.0) {
                // Collinear, separate segments do not touch.
                let on = |x: P2, y: P2, q: P2| q[0] >= x[0].min(y[0]) - 1e-12 && q[0] <= x[0].max(y[0]) + 1e-12 && q[1] >= x[1].min(y[1]) - 1e-12 && q[1] <= x[1].max(y[1]) + 1e-12;
                if d1 == 0.0 && d2 == 0.0 && !(on(a, b, c) || on(a, b, d) || on(c, d, a) || on(c, d, b)) { continue; }
                return Some((i, j));
            }
        }
    }
    None
}

/// Whether `q` is inside the closed polygon (even-odd).
pub fn inside(p: &[P2], q: P2) -> bool {
    let mut c = false;
    let n = p.len();
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        if (a[1] > q[1]) != (b[1] > q[1]) && q[0] < a[0] + (q[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) { c = !c; }
    }
    c
}

/// Signed distance from `q` to the closed polygon: negative inside.
pub fn signed_distance(p: &[P2], q: P2) -> f64 {
    let n = p.len();
    let mut best = f64::INFINITY;
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        let ab = sub2(b, a);
        let l2 = ab[0] * ab[0] + ab[1] * ab[1];
        let t = if l2 > 0.0 { ((q[0] - a[0]) * ab[0] + (q[1] - a[1]) * ab[1]) / l2 } else { 0.0 }.clamp(0.0, 1.0);
        best = best.min(len2(sub2(q, [a[0] + ab[0] * t, a[1] + ab[1] * t])));
    }
    if inside(p, q) { -best } else { best }
}

/// Where the ray from the origin along `dir` (any length) last leaves the
/// closed counter-clockwise polygon: the distance along the unit direction
/// to the outermost crossing, and the outward unit normal of the edge it
/// crosses there. Canonical form fixes the winding and the seam, not the
/// shape: a simple concave contour can cross the ray more than once, and
/// the outermost crossing is the one returned.
pub fn ray(p: &[P2], dir: P2) -> Option<(f64, P2)> {
    let l = len2(dir);
    if l < 1e-12 { return None; }
    let d = [dir[0] / l, dir[1] / l];
    let n = p.len();
    let mut best: Option<(f64, P2)> = None;
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        let e = sub2(b, a);
        // Solve a + e u = d r for r >= 0, u in [0, 1].
        let den = d[0] * e[1] - d[1] * e[0];
        if den.abs() < 1e-15 { continue; }
        let r = (a[0] * e[1] - a[1] * e[0]) / den;
        let u = (a[0] * d[1] - a[1] * d[0]) / den;
        if r < 0.0 || !(-1e-12..=1.0 + 1e-12).contains(&u) { continue; }
        let el = len2(e);
        if best.is_none_or(|(br, _)| r > br) { best = Some((r, [e[1] / el, -e[0] / el])); }
    }
    best
}

/// `n` points evenly by arc length round the closed polygon, from point 0.
pub fn resample(p: &[P2], n: usize) -> Vec<P2> {
    let m = p.len();
    let edge: Vec<f64> = (0..m).map(|i| len2(sub2(p[(i + 1) % m], p[i]))).collect();
    let total: f64 = edge.iter().sum();
    let mut out = Vec::with_capacity(n);
    let (mut i, mut walked) = (0, 0.0);
    for k in 0..n {
        let target = total * k as f64 / n as f64;
        while i < m - 1 && walked + edge[i] < target { walked += edge[i]; i += 1; }
        let t = if edge[i] > 0.0 { ((target - walked) / edge[i]).clamp(0.0, 1.0) } else { 0.0 };
        let (a, b) = (p[i], p[(i + 1) % m]);
        out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
    }
    out
}

/// Counter-clockwise, starting where the +u ray from the origin leaves the
/// polygon (a new vertex is inserted there), resampled to `SAMPLES`.
pub fn canonical(points: &[P2]) -> Vec<P2> {
    let mut p = points.to_vec();
    if area2(&p) < 0.0 { p.reverse(); }
    // The farthest crossing of the +u ray (v = 0, u > 0).
    let n = p.len();
    let mut seam: Option<(f64, usize, P2)> = None;
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        if (a[1] <= 0.0 && b[1] > 0.0) || (a[1] > 0.0 && b[1] <= 0.0) || (a[1] == 0.0 && b[1] == 0.0) {
            let t = if b[1] != a[1] { -a[1] / (b[1] - a[1]) } else { 0.0 };
            let x = [a[0] + (b[0] - a[0]) * t, 0.0];
            if x[0] > 0.0 && seam.is_none_or(|s| x[0] > s.0) { seam = Some((x[0], i, x)); }
        }
    }
    let (_, i, x) = seam.expect("origin inside the contour");
    let mut ring = vec![x];
    for k in 1..=n { ring.push(p[(i + k) % n]); }
    ring.dedup_by(|a, b| len2(sub2(*a, *b)) < 1e-12);
    if ring.len() > 1 && len2(sub2(ring[0], *ring.last().unwrap())) < 1e-12 { ring.pop(); }
    // Points in the middle of a straight run are not corners: drop them (the
    // seam stays) so the form depends on the shape, not on how it was written.
    let mut k = 1;
    while k < ring.len() && ring.len() > 3 {
        let (a, b, c) = (ring[k - 1], ring[k], ring[(k + 1) % ring.len()]);
        let (u, v) = (sub2(b, a), sub2(c, b));
        if cross2(u, v).abs() <= 1e-9 * len2(u) * len2(v) && u[0] * v[0] + u[1] * v[1] > 0.0 { ring.remove(k); } else { k += 1; }
    }
    resample_keeping(&ring, SAMPLES)
}

/// `n` points round the closed polygon that include every vertex (so
/// corners stay sharp), the rest spread along each edge in proportion to its
/// length. With more vertices than `n`, an even resample.
fn resample_keeping(p: &[P2], n: usize) -> Vec<P2> {
    let m = p.len();
    if m >= n { return resample(p, n); }
    let edge: Vec<f64> = (0..m).map(|i| len2(sub2(p[(i + 1) % m], p[i]))).collect();
    let total: f64 = edge.iter().sum();
    // Largest remainder: every edge keeps its start vertex.
    let share: Vec<f64> = edge.iter().map(|e| e / total * n as f64).collect();
    let mut count: Vec<usize> = share.iter().map(|x| (x.floor() as usize).max(1)).collect();
    while count.iter().sum::<usize>() > n {
        let i = (0..m).filter(|&i| count[i] > 1).max_by(|&a, &b| (count[a] as f64 - share[a]).total_cmp(&(count[b] as f64 - share[b]))).unwrap();
        count[i] -= 1;
    }
    while count.iter().sum::<usize>() < n {
        let i = (0..m).max_by(|&a, &b| (share[a] - count[a] as f64).total_cmp(&(share[b] - count[b] as f64))).unwrap();
        count[i] += 1;
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..m {
        let (a, b) = (p[i], p[(i + 1) % m]);
        for k in 0..count[i] {
            let t = k as f64 / count[i] as f64;
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    out
}

/// The ellipse or superellipse of a section in canonical form.
pub fn of_section(sec: &Section) -> Vec<P2> {
    // Dense by angle, counter-clockwise from +u, then even by arc length.
    let dense: Vec<P2> = (0..720).map(|k| {
        let (u, v) = section_point(sec, k as f64 * 0.5, 1.0, 1.0);
        [u, v]
    }).collect();
    resample(&dense, SAMPLES)
}

/// Read and check a station's `contour`: three or more finite points, a
/// simple polygon with area, enclosing the curve. Errors point at the
/// station's contour (or the bad point) and name the crossing edges.
pub fn read(v: &Value, id: &str, i: usize) -> Result<Vec<P2>> {
    let at = format!("/spine/{i}/contour");
    let bad = |path: String, message: String, received: &Value, allowed: Value| -> anyhow::Error { Diagnostic::error("recipe.invalidContour", id, path, message, Some(received.clone()), allowed).into() };
    let arr = v.as_array().ok_or_else(|| bad(at.clone(), format!("station {id} contour is not an array of [u, v] points"), v, json!({"type":"array","minItems":3})))?;
    if arr.len() < 3 { return Err(bad(at.clone(), format!("station {id} contour has {} points; a closed contour needs at least 3", arr.len()), v, json!({"type":"array","minItems":3}))); }
    let mut p = vec![];
    for (k, q) in arr.iter().enumerate() {
        let xy = q.as_array().filter(|a| a.len() == 2).and_then(|a| Some([a[0].as_f64()?, a[1].as_f64()?])).filter(|xy| xy.iter().all(|x| x.is_finite()))
            .ok_or_else(|| bad(format!("{at}/{k}"), format!("station {id} contour point {k} is {q}, expected [u, v] finite numbers"), q, json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}})))?;
        p.push(xy);
    }
    p.dedup_by(|a, b| len2(sub2(*a, *b)) < 1e-12);
    if p.len() > 1 && len2(sub2(p[0], *p.last().unwrap())) < 1e-12 { p.pop(); }
    if let Some((a, b)) = self_crossing(&p) {
        return Err(Diagnostic::error("spine.selfCrossingContour", id, at,
            format!("station {id} contour crosses itself: edge {a} (points {a}-{}) meets edge {b} (points {b}-{})", (a + 1) % p.len(), (b + 1) % p.len()),
            Some(v.clone()), json!({"type":"array","simplePolygon":true})).into());
    }
    let span = p.iter().fold(0.0f64, |m, q| m.max(len2(*q)));
    if area2(&p).abs() < 1e-6 * span * span {
        return Err(bad(at, format!("station {id} contour encloses no area (twice-area magnitude {}, squared span {})",area2(&p).abs(),span*span), v, json!({"type":"array","twiceAreaOverSquaredSpan":{"minimum":1e-6}})));
    }
    if !inside(&p, [0.0, 0.0]) {
        return Err(bad(at, format!("station {id} contour does not enclose the trunk curve (u = 0, v = 0)"), v, json!({"type":"array","encloses":[0,0]})));
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(n: usize) -> Vec<P2> {
        // A square with corners at +-1, `n` points per side, starting at a corner.
        let c = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
        (0..4).flat_map(|s| (0..n).map(move |k| { let t = k as f64 / n as f64; let (a, b) = (c[s], c[(s + 1) % 4]); [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t] })).collect()
    }

    #[test]
    fn canonical_form_ignores_start_point_winding_and_count() {
        let a = canonical(&square(1));
        let mut b = square(5);
        b.rotate_left(7);
        b.reverse();
        let b = canonical(&b);
        assert_eq!(a.len(), SAMPLES);
        assert!((a[0][0] - 1.0).abs() < 1e-12 && a[0][1].abs() < 1e-12, "seam on +u: {:?}", a[0]);
        assert!(area2(&a) > 0.0);
        for (p, q) in a.iter().zip(&b) { assert!(len2(sub2(*p, *q)) < 1e-9, "{p:?} {q:?}"); }
    }

    #[test]
    fn crossings_area_and_distance() {
        let bow = [[1.0, 1.0], [-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0]];
        assert!(self_crossing(&bow).is_some());
        assert!(self_crossing(&square(3)).is_none());
        let sq = square(2);
        assert!((signed_distance(&sq, [0.0, 0.0]) + 1.0).abs() < 1e-12);
        assert!((signed_distance(&sq, [3.0, 0.0]) - 2.0).abs() < 1e-12);
        assert!((area2(&sq) - 8.0).abs() < 1e-12);
        let e = of_section(&Section { left: 2.0, right: 1.0, dorsal: 1.0, ventral: 0.5, exponent: 2.0, roll: 0.0 });
        assert!((e[0][0] - 2.0).abs() < 1e-9 && e[0][1].abs() < 1e-9);
        assert!(area2(&e) > 0.0);
    }
}
