//! Trunk generators: one loft whose surface is shared across the spine bones.
use gb_clay::{BoneWeights, Prim, Ring, SectionRing};
use gb_core::{json, linspace, math::*, Pchip, Spine};
use serde_json::Value;

pub fn spine_body(spine: &Spine, weights: BoneWeights, params: &Value) -> Prim {
    if spine.is_curved() { return curved_body(spine, weights, params); }
    let rows: Vec<Vec<f64>> = spine.stations.iter().map(|s| vec![s.y, s.z, s.w, s.h]).collect();
    let f = Pchip::new(&spine.arc, &rows);
    let l = spine.length();
    let n = json::f_or(params, "samples", 64.0) as usize;
    let rings = linspace(0.0, l, n).into_iter().map(|t| {
        let v = f.eval(t);
        let p2 = f.eval(l.min(t + 1e-3));
        let p1 = f.eval(0f64.max(t - 1e-3));
        let nn = norm([0.0, p2[0] - p1[0], p2[1] - p1[1]]);
        let a = [1.0, 0.0, 0.0];
        Ring { c: [0.0, v[0], v[1]], n: nn, a, ra: v[2], b: cross(nn, a), rb: v[3] }
    }).collect::<Vec<Ring>>();
    // Round the open ends (a flat cut shows wherever no head or tail covers them).
    let rings = if json::b(params, "caps") == Some(false) { rings } else { cap_ends(rings) };
    Prim::loft(rings).tag("body").blend(json::f_or(params, "blend", 0.0)).weights(weights)
}

/// A version 2 trunk: rings follow the transported frame, so the section's
/// lateral axis turns with the curve and its roll. Symmetric elliptical
/// sections keep the plain loft; others use the section loft.
fn curved_body(spine: &Spine, weights: BoneWeights, params: &Value) -> Prim {
    let curve = spine.curve.as_ref().expect("curved spine");
    let l = spine.length();
    let n = json::f_or(params, "samples", 64.0) as usize;
    let sections: Vec<(Ring, f64, f64, f64)> = linspace(0.0, l, n).into_iter().map(|t| {
        let (c, tangent, a, b) = curve.frame(t);
        let s = curve.section(t);
        (Ring { c, n: tangent, a, ra: s.left, b, rb: s.dorsal }, s.right, s.ventral, s.exponent)
    }).collect();
    let symmetric = sections.iter().all(|(r, right, ventral, e)| *e == 2.0 && r.ra == *right && r.rb == *ventral);
    let caps = json::b(params, "caps") != Some(false);
    let blend = json::f_or(params, "blend", 0.0);
    if curve.has_contours() {
        let rings: Vec<ContourRing> = linspace(0.0, l, n).into_iter().map(|t| {
            let (c, tangent, a, b) = curve.frame(t);
            ContourRing { c, n: tangent, a, b, points: curve.contour(t).expect("contours") }
        }).collect();
        return contour_loft(if caps { cap_contours(rings) } else { rings }).tag("body").blend(blend).weights(weights);
    }
    if symmetric {
        let rings: Vec<Ring> = sections.into_iter().map(|q| q.0).collect();
        let rings = if caps { cap_ends(rings) } else { rings };
        return Prim::loft(rings).tag("body").blend(blend).weights(weights);
    }
    let mut rings: Vec<SectionRing> = sections.into_iter()
        .map(|(ring, ra_neg, rb_neg, exponent)| SectionRing { ring, ra_neg, rb_neg, exponent }).collect();
    if caps {
        let cap = |q: &SectionRing, dir: f64| -> Vec<SectionRing> {
            let r = &q.ring;
            let l = r.ra.min(r.rb).min(q.ra_neg).min(q.rb_neg);
            (1..=6).map(|i| {
                let s = 0.97 * i as f64 / 6.0;
                let f = (1.0 - s * s).sqrt();
                SectionRing { ring: Ring { c: add(r.c, scale(r.n, dir * l * s)), n: r.n, a: r.a, ra: (r.ra * f).max(1e-4), b: r.b, rb: (r.rb * f).max(1e-4) },
                    ra_neg: (q.ra_neg * f).max(1e-4), rb_neg: (q.rb_neg * f).max(1e-4), exponent: q.exponent }
            }).collect()
        };
        let (first, last) = (rings[0].clone(), rings[rings.len() - 1].clone());
        let mut out: Vec<SectionRing> = cap(&first, -1.0).into_iter().rev().collect();
        out.append(&mut rings);
        out.extend(cap(&last, 1.0));
        rings = out;
    }
    Prim::section_loft(rings).tag("body").blend(blend).weights(weights)
}

/// Add elliptical end caps to a loft: rings shrink as sqrt(1 - s^2) over
/// a length equal to the end ring's smaller radius.
pub fn cap_ends(rings: Vec<Ring>) -> Vec<Ring> {
    let k = 6;
    let cap = |r: &Ring, dir: f64| -> Vec<Ring> {
        let l = r.ra.min(r.rb);
        (1..=k).map(|i| {
            let s = 0.97 * i as f64 / k as f64;
            let f = (1.0 - s * s).sqrt();
            Ring { c: add(r.c, scale(r.n, dir * l * s)), n: r.n, a: r.a, ra: (r.ra * f).max(1e-4), b: r.b, rb: (r.rb * f).max(1e-4) }
        }).collect()
    };
    let (first, last) = (rings[0].clone(), rings[rings.len() - 1].clone());
    let mut out: Vec<Ring> = cap(&first, -1.0).into_iter().rev().collect();
    out.extend(rings);
    out.extend(cap(&last, 1.0));
    out
}

/// Rows `[dorsalY, dorsalZ, ventralY, ventralZ, halfBreadth]`, rear to front.
pub fn profile_body(weights: BoneWeights, params: &Value) -> Prim {
    let rows = json::rows(params.get("profile").unwrap_or(&Value::Null));
    let xs: Vec<f64> = (0..rows.len()).map(|i| i as f64).collect();
    let f = Pchip::new(&xs, &rows);
    let n = json::f_or(params, "samples", 82.0) as usize;
    let rings = linspace(0.0, (rows.len() - 1) as f64, n).into_iter().map(|t| {
        let v = f.eval(t);
        let dorsal = [0.0, v[0], v[1]];
        let ventral = [0.0, v[2], v[3]];
        let c = scale(add(dorsal, ventral), 0.5);
        let span = sub(dorsal, ventral);
        let rb = len(span) / 2.0;
        let b = norm(span);
        let a = [1.0, 0.0, 0.0];
        Ring { c, n: cross(a, b), a, ra: v[4], b, rb }
    }).collect();
    Prim::loft(rings).tag("body").blend(json::f_or(params, "blend", 0.0)).weights(weights)
}

/// One ring of a contour loft: a canonical contour (`contour.rs`) placed in
/// the section plane at `c` with lateral `a` and up `b`.
#[derive(Clone, Debug)]
pub struct ContourRing { pub c: V3, pub n: V3, pub a: V3, pub b: V3, pub points: Vec<[f64; 2]> }

/// Round the open ends: each end contour shrinks toward the curve as
/// sqrt(1 - s^2) over a length equal to its nearest point's distance.
fn cap_contours(rings: Vec<ContourRing>) -> Vec<ContourRing> {
    let cap = |r: &ContourRing, dir: f64| -> Vec<ContourRing> {
        let l = r.points.iter().map(|q| q[0].hypot(q[1])).fold(f64::INFINITY, f64::min);
        (1..=6).map(|i| {
            let s = 0.97 * i as f64 / 6.0;
            let f = (1.0 - s * s).sqrt().max(1e-3);
            ContourRing { c: add(r.c, scale(r.n, dir * l * s)), n: r.n, a: r.a, b: r.b, points: r.points.iter().map(|q| [q[0] * f, q[1] * f]).collect() }
        }).collect()
    };
    let (first, last) = (rings[0].clone(), rings[rings.len() - 1].clone());
    let mut out: Vec<ContourRing> = cap(&first, -1.0).into_iter().rev().collect();
    out.extend(rings);
    out.extend(cap(&last, 1.0));
    out
}

/// Signed distance in the section plane to the contour between two rings'
/// contours at fraction `t` (point-to-point, so seams stay aligned).
fn between(p0: &[[f64; 2]], p1: &[[f64; 2]], t: f64, q: [f64; 2]) -> f64 {
    let n = p0.len();
    let at = |i: usize| { let (a, b) = (p0[i % n], p1[i % n]); [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t] };
    let (mut best, mut inside) = (f64::INFINITY, false);
    let mut a = at(0);
    for i in 0..n {
        let b = at(i + 1);
        let ab = [b[0] - a[0], b[1] - a[1]];
        let l2 = ab[0] * ab[0] + ab[1] * ab[1];
        let u = if l2 > 0.0 { (((q[0] - a[0]) * ab[0] + (q[1] - a[1]) * ab[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
        best = best.min((q[0] - a[0] - ab[0] * u).hypot(q[1] - a[1] - ab[1] * u));
        if (a[1] > q[1]) != (b[1] > q[1]) && q[0] < a[0] + (q[1] - a[1]) / (b[1] - a[1]) * ab[0] { inside = !inside; }
        a = b;
    }
    if inside { -best } else { best }
}

/// A loft through contour rings, as a distance field with the same slab
/// rule as the section loft: between consecutive rings the section is the
/// pointwise blend of their contours; beyond the ends, flat caps.
pub fn contour_loft(rings: Vec<ContourRing>) -> Prim {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for r in &rings {
        for q in &r.points {
            let w = add(r.c, add(scale(r.a, q[0]), scale(r.b, q[1])));
            for k in 0..3 { min[k] = min[k].min(w[k]); max[k] = max[k].max(w[k]); }
        }
    }
    let rings = std::sync::Arc::new(rings);
    Prim::custom(std::sync::Arc::new(move |p: V3| {
        let n = rings.len();
        let sv = |i: usize| dot(sub(p, rings[i].c), rings[i].n);
        let mut best = f64::INFINITY;
        let s_first = sv(0);
        let (mut s0, mut s_last) = (s_first, s_first);
        for i in 0..n - 1 {
            let s1 = sv(i + 1);
            s_last = s1;
            if !(s0 < 0.0 || s1 >= 0.0) {
                let t = s0 / (s0 - s1);
                let (r0, r1) = (&rings[i], &rings[i + 1]);
                let d = sub(p, lerp3(r0.c, r1.c, t));
                let e = between(&r0.points, &r1.points, t, [dot(d, lerp3(r0.a, r1.a, t)), dot(d, lerp3(r0.b, r1.b, t))]);
                if e < best { best = e; }
            }
            s0 = s1;
        }
        let cap = |i: usize, axial: f64| {
            let r = &rings[i];
            let d = sub(p, r.c);
            let dr = between(&r.points, &r.points, 0.0, [dot(d, r.a), dot(d, r.b)]);
            if dr < 0.0 { dr.max(axial) } else { dr.hypot(axial) }
        };
        if s_first < 0.0 { best = best.min(cap(0, -s_first)); }
        if s_last >= 0.0 { best = best.min(cap(n - 1, s_last)); }
        best
    }), min, max)
}
