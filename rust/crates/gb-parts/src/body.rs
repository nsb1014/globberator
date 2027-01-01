//! Trunk generators: one loft whose surface is shared across the spine bones.
use gb_clay::{rounded_end, round_section_ends, resolve_end, BoneWeights, Caps, CapSpec, Prim, Ring, SectionRing};
use gb_core::{diagnostic::{pointer, Diagnostic}, json, linspace, math::*, Pchip, Spine};
use serde_json::{json as value, Value};

/// The trunk: rings follow the transported frame, so the section's lateral
/// axis turns with the curve and its roll. Symmetric elliptical sections keep
/// the plain loft; others use the section loft.
fn sampled_sections(spine: &Spine, n: usize) -> Vec<(Ring, f64, f64, f64)> {
    let curve = &spine.curve;
    linspace(0.0, spine.length(), n).into_iter().map(|t| {
        let (c, tangent, a, b) = curve.frame(t);
        let s = curve.section(t);
        (Ring { c, n: tangent, a, ra: s.left, b, rb: s.dorsal }, s.right, s.ventral, s.exponent)
    }).collect()
}

fn symmetric_sections(sections: &[(Ring, f64, f64, f64)]) -> bool {
    sections.iter().all(|(r, right, ventral, e)| *e == 2.0 && r.ra == *right && r.rb == *ventral)
}

fn sampled_contours(spine: &Spine, n: usize) -> Vec<ContourRing> {
    let curve = &spine.curve;
    linspace(0.0, spine.length(), n).into_iter().map(|t| {
        let (c, tangent, a, b) = curve.frame(t);
        ContourRing { c, n: tangent, a, b, points: curve.contour(t).expect("contours") }
    }).collect()
}

pub fn spine_body(spine: &Spine, weights: BoneWeights, params: &Value, n: usize, caps: [CapSpec; 2]) -> Prim {
    let sections = sampled_sections(spine, n);
    let symmetric = symmetric_sections(&sections);
    let blend = json::f_or(params, "blend", 0.0);
    if spine.curve.has_contours() {
        let rings = sampled_contours(spine, n);
        return contour_loft(cap_contours(rings, caps)).tag("body").blend(blend).weights(weights);
    }
    if symmetric {
        let rings: Vec<Ring> = sections.into_iter().map(|q| q.0).collect();
        return Prim::loft(cap_ends(rings, caps)).tag("body").blend(blend).weights(weights);
    }
    let rings: Vec<SectionRing> = sections.into_iter()
        .map(|(ring, ra_neg, rb_neg, exponent)| SectionRing { ring, ra_neg, rb_neg, exponent }).collect();
    Prim::section_loft(round_section_ends(rings, caps)).tag("body").blend(blend).weights(weights)
}

use gb_core::field_fact::{keys as fact_keys, FieldAlias, FieldFact, FieldGroup};
const CAP_SPEC_FIELDS: [FieldFact; 2] = [
    FieldFact::with_example("mode", "taper (default), round or flat; booleans rejected.", r#""taper""#),
    FieldFact::new("extent", "Finite nonnegative extension in recipe units; 0 adds no cap; omitted chooses automatic extent. Flat cannot specify positive extent."),
];
const CAP_END_FIELDS: [FieldFact; 2] = [
    FieldFact::new("start", "Start cap, named mode or {mode,extent}; omitted taper."),
    FieldFact::new("end", "End cap, named mode or {mode,extent}; omitted taper."),
];
const CAP_SPEC_KEYS: [&str; 2] = fact_keys(&CAP_SPEC_FIELDS);
const CAP_END_KEYS: [&str; 2] = fact_keys(&CAP_END_FIELDS);
pub fn field_groups() -> Vec<FieldGroup> {
    vec![FieldGroup::new("body.params.spine_body.caps", &CAP_SPEC_FIELDS),
         FieldGroup::new("body.params.spine_body.caps", &CAP_END_FIELDS),
         FieldGroup::new("body.params.spine_body.caps.start", &CAP_SPEC_FIELDS),
         FieldGroup::new("body.params.spine_body.caps.end", &CAP_SPEC_FIELDS)]
}
pub fn field_aliases() -> Vec<FieldAlias> {
    vec![FieldAlias::new("parts.params.volume.caps", "body.params.spine_body.caps")]
}

/// Parse named modes, optional explicit extent, or separate start/end specifications
/// in authored path order. An omitted mode or end keeps taper.
pub fn caps(v: Option<&Value>, id: &str, path: &str) -> Result<[CapSpec; 2], Diagnostic> {
    fn mode(v: Option<&Value>, id: &str, path: &str) -> Result<Caps, Diagnostic> {
        match v {
            None => Ok(Caps::Taper),
            Some(v) if v == "round" => Ok(Caps::Ball),
            Some(v) if v == "flat" => Ok(Caps::Flat),
            Some(v) if v == "taper" => Ok(Caps::Taper),
            Some(Value::Bool(_)) => Err(Diagnostic::error("recipe.invalidField", id, path, "boolean caps are no longer accepted", "Replace true with \"round\" or false with \"flat\"; omit the mode for \"taper\"")),
            _ => Err(Diagnostic::error("recipe.invalidField", id, path, "expected \"round\", \"flat\" or \"taper\"", "Use \"round\" for an intentionally rounded end, \"flat\" for a flat end, or \"taper\" to continue a narrowing profile")),
        }
    }
    fn one(v: Option<&Value>, id: &str, path: &str) -> Result<CapSpec, Diagnostic> {
        let Some(obj) = v.and_then(Value::as_object) else { return Ok(mode(v, id, path)?.into()); };
        for key in obj.keys() {
            if !CAP_SPEC_KEYS.contains(&key.as_str()) {
                return Err(Diagnostic::error("recipe.unknownField", id, format!("{path}/{}", pointer(key)), "cap specification has only mode and extent", "Write {mode: \"taper\", extent: 0.035} in recipe units"));
            }
        }
        let mode = mode(obj.get("mode"), id, &format!("{path}/mode"))?;
        let extent = obj.get("extent").map(|v| v.as_f64().filter(|n| n.is_finite() && *n >= 0.0 && (n / 0.97).is_finite())
            .ok_or_else(|| Diagnostic::error("recipe.invalidField", id, format!("{path}/extent"), "cap extent must be a finite nonnegative number of recipe units", "Set extent to 0 for no added cap, or omit for the automatic extent"))).transpose()?;
        if mode == Caps::Flat && extent.is_some_and(|x| x > 0.0) {
            return Err(Diagnostic::error("recipe.invalidField", id, format!("{path}/extent"), "flat caps cannot have a positive extent", "Use taper or round for a shaped extension, or set extent to 0"));
        }
        Ok(CapSpec { mode, extent })
    }
    if let Some(obj) = v.and_then(Value::as_object).filter(|o| !o.contains_key("mode") && !o.contains_key("extent")) {
        for key in obj.keys() {
            if !CAP_END_KEYS.contains(&key.as_str()) {
                return Err(Diagnostic::error("recipe.unknownField", id, format!("{path}/{}", pointer(key)), "caps has only start and end, or mode and extent", "Use the authored path order, e.g. {\"start\": \"flat\", \"end\": \"taper\"}"));
            }
        }
        Ok([one(obj.get("start"), id, &format!("{path}/start"))?, one(obj.get("end"), id, &format!("{path}/end"))?])
    } else {
        Ok([one(v, id, path)?; 2])
    }
}

/// Number of trunk rings. Never construct a loft with fewer than two.
/// Bound allocation as for other sampled features, without silently clamping.
pub fn samples(v: Option<&Value>) -> Result<usize, Diagnostic> {
    match v {
        None => Ok(64),
        Some(v) => v.as_f64().filter(|n| n.is_finite() && n.fract() == 0.0 && (2.0..=4096.0).contains(n))
            .map(|n| n as usize).ok_or_else(|| Diagnostic::error("recipe.invalidField", "body", "/body/params/samples", "samples must be an integer from 2 to 4096", "Use at least two trunk rings; the default is 64")),
    }
}

/// The exact sampled endpoint neighbourhoods and emitted cap fit. This is the
/// primitive before clay blending/meshing/grounding, not a final skin bound.
pub fn spine_cap_report(spine: &Spine, n: usize, caps: [CapSpec; 2]) -> Value {
    let sections = sampled_sections(spine, n);
    let report = |c: V3, tangent: V3, end: &[f64], neighbor_c: V3, before: &[f64], dir: f64, spec: CapSpec, radius_source: &str| {
        let fit = resolve_end(spec, (c, end), (neighbor_c, before));
        let axis = scale(tangent, dir);
        value!({"mode": spec.mode.name(), "requestedExtent": spec.extent, "autoExtent": fit.auto_extent,
            "emittedExtent": fit.emitted_extent, "endpointCenter": c, "adjacentCenter": neighbor_c,
            "outwardAxis": axis, "finalRingCenter": add(c, scale(axis, fit.emitted_extent)),
            "radiusSource": radius_source, "endpointRadii": end, "adjacentRadii": before,
            "rawNarrowingSlopes": fit.raw_slopes, "requestedTaperSlopes": fit.taper_slopes, "effectiveInitialTaperSlopes": fit.effective_slopes,
            "taperIsRounded": spec.mode == Caps::Taper && fit.emitted_extent > 0.0 && fit.taper_slopes.iter().all(|m| *m == 0.0),
            "slopeLimited": spec.extent.is_some() && fit.slope_limited,
            "pointedEnd": fit.pointed})
    };
    let [start, end] = if spine.curve.has_contours() {
        let rings = sampled_contours(spine, n);
        let cap = |i: usize, j: usize, k: usize, dir: f64| {
            let (r, next) = (&rings[i], &rings[j]);
            report(r.c, r.n, &contour_radii(r), next.c, &contour_radii(next), dir, caps[k], "contour radial distances in canonical point order")
        };
        [cap(0, 1, 0, -1.0), cap(n-1, n-2, 1, 1.0)]
    } else {
        let symmetric = symmetric_sections(&sections);
        let radii = |q: &(Ring, f64, f64, f64)| if symmetric { vec![q.0.ra, q.0.rb] } else { vec![q.0.ra, q.0.rb, q.1, q.2] };
        let cap = |i: usize, j: usize, k: usize, dir: f64| {
            let (r, next) = (&sections[i], &sections[j]);
            report(r.0.c, r.0.n, &radii(r), next.0.c, &radii(next), dir, caps[k],
                if symmetric { "lateral, up (symmetric)" } else { "left, dorsal, right, ventral" })
        };
        [cap(0, 1, 0, -1.0), cap(n-1, n-2, 1, 1.0)]
    };
    value!({"units":"recipe units before grounding/scale", "scope":"generated spine loft before blend and mesh", "samples":n,
        "note":"The taper only continues inward-narrowing radii. Equal or widening adjacent radii use the rounded profile. Explicit extent limits the axial extension without changing stations or spine binds. A pointed end emits no rings.",
        "start":start, "end":end})
}

/// Round both ends of a loft: see `rounded_end`.
fn cap_ends(rings: Vec<Ring>, caps: [CapSpec; 2]) -> Vec<Ring> {
    let cap = |r: &Ring, next: &Ring, dir: f64, caps: CapSpec| -> Vec<Ring> {
        rounded_end(caps, (r.c, &[r.ra, r.rb]), (next.c, &[next.ra, next.rb])).into_iter().map(|(d, f)| Ring { c: add(r.c, scale(r.n, dir * d)), n: r.n, a: r.a, ra: (r.ra * f[0]).max(1e-4), b: r.b, rb: (r.rb * f[1]).max(1e-4) }).collect()
    };
    let n = rings.len();
    if n < 2 { return rings; }
    let (first, last) = (cap(&rings[0], &rings[1], -1.0, caps[0]), cap(&rings[n - 1], &rings[n - 2], 1.0, caps[1]));
    first.into_iter().rev().chain(rings).chain(last).collect()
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

/// Round the open ends: each point of the end contour closes on the curve as a radius does in `rounded_end`.
fn contour_radii(r: &ContourRing) -> Vec<f64> { r.points.iter().map(|q| q[0].hypot(q[1])).collect() }

fn cap_contours(rings: Vec<ContourRing>, caps: [CapSpec; 2]) -> Vec<ContourRing> {
    let cap = |r: &ContourRing, next: &ContourRing, dir: f64, caps: CapSpec| -> Vec<ContourRing> {
        rounded_end(caps, (r.c, &contour_radii(r)), (next.c, &contour_radii(next))).into_iter().map(|(d, f)| ContourRing { c: add(r.c, scale(r.n, dir * d)), n: r.n, a: r.a, b: r.b,
            points: r.points.iter().zip(f).map(|(q, f)| [q[0] * f.max(1e-3), q[1] * f.max(1e-3)]).collect() }).collect()
    };
    let n = rings.len();
    if n < 2 { return rings; }
    let (first, last) = (cap(&rings[0], &rings[1], -1.0, caps[0]), cap(&rings[n - 1], &rings[n - 2], 1.0, caps[1]));
    first.into_iter().rev().chain(rings).chain(last).collect()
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
