//! `sweep`: a round tube along a smooth path or a coil, for horns, tusks,
//! tentacles, spiral shells, coils and ridges, in one shape.
use gb_clay::Prim;
use gb_core::{json, math::*};
use serde_json::{json, Value};
use gb_core::diagnostic::{Diagnostic,pointer};
use std::f64::consts::TAU;

use gb_core::field_fact::{keys as fact_keys, FieldFact, FieldGroup};
pub const SWEEP_KEYS: &[&str] = &gb_core::recipe::PRIMS_SWEEP_KEYS;
const COIL_FIELDS: [FieldFact; 4] = [
    FieldFact::new("turns", "Positive number of coil turns, at most 102.4."),
    FieldFact::new("radius", "Positive coil radius in recipe units."),
    FieldFact::new("shrink", "Successive turn radius multiplier, >0..1; default 1."),
    FieldFact::new("rise", "First turn climb along local X in recipe units; default 0."),
];
const COIL_KEYS: &[&str] = &fact_keys(&COIL_FIELDS);
const RIDGE_FIELDS: [FieldFact; 2] = [
    FieldFact::new("count", "Required whole number 1..256 ridges along sweep."),
    FieldFact::new("height", "Required ridge height as share of radius, >0..1."),
];
const RIDGE_KEYS: [&str; 2] = fact_keys(&RIDGE_FIELDS);
pub fn field_groups() -> Vec<FieldGroup> {
    vec![FieldGroup::new("parts.params.prims.shapes.sweep.coil", &COIL_FIELDS),
         FieldGroup::new("parts.params.prims.shapes.sweep.ridges", &RIDGE_FIELDS)]
}
/// Steps between path points, around one turn of a coil, and along one ridge.
const SPAN: usize = 12;
const TURN: usize = 40;
const RIDGE: usize = 8;
const MOST: usize = 4096;

/// The curve through `p`, eased by the distance between points so that uneven
/// spacing does not make it overshoot.
pub fn through(p: &[V3], i: usize, t: f64) -> V3 {
    let (a, b) = (p[i], p[i + 1]);
    let h = len(sub(b, a));
    // The slope at a point leans to its nearer neighbor; an end carries on its own span.
    let slope = |k: usize| -> V3 {
        if k == 0 || k + 1 == p.len() { return [f64::NAN; 3]; }
        let (d0, d1) = (sub(p[k], p[k - 1]), sub(p[k + 1], p[k]));
        let (h0, h1) = (len(d0), len(d1));
        add(scale(d0, h1 / (h0 * (h0 + h1))), scale(d1, h0 / (h1 * (h0 + h1))))
    };
    let chord = scale(sub(b, a), 1.0 / h);
    let (mut m0, mut m1) = (slope(i), slope(i + 1));
    let (free0, free1) = (m0[0].is_nan(), m1[0].is_nan());
    if free0 && free1 { m0 = chord; m1 = chord; }
    else if free0 { m0 = scale(sub(scale(chord, 3.0), m1), 0.5); }
    else if free1 { m1 = scale(sub(scale(chord, 3.0), m0), 0.5); }
    let (t2, t3) = (t * t, t * t * t);
    add(add(scale(a, 2.0 * t3 - 3.0 * t2 + 1.0), scale(b, 3.0 * t2 - 2.0 * t3)),
        add(scale(m0, (t3 - 2.0 * t2 + t) * h), scale(m1, (t3 - t2) * h)))
}

/// Centers and radii along a sweep, in the shape's own frame.
pub fn stations(s: &Value) -> Result<Vec<(V3, f64)>, Diagnostic> { stations_at(s,"sweep","") }
pub fn stations_at(s: &Value,id:&str,path:&str) -> Result<Vec<(V3, f64)>, Diagnostic> {
    let bad=|at:&str,message:String,received:Option<Value>,allowed:Value| Diagnostic::error("sweep.input",id,format!("{path}{at}"),message,received,allowed);
    let number=|v:Option<&Value>,at:&str| v.and_then(Value::as_f64).filter(|x|x.is_finite()).ok_or_else(||bad(at,"expected a finite number".into(),v.cloned(),json!({"type":"number"})));
    let radii = match &s["r"] {
        Value::Array(a) => a.iter().enumerate().map(|(i,v)| number(Some(v), &format!("/r/{i}"))).collect::<Result<Vec<_>, _>>()?,
        _ => vec![number(s.get("r"), "/r")?],
    };
    if radii.is_empty() || radii.iter().any(|r| *r < 0.0) || radii.iter().all(|r| *r == 0.0) { return Err(bad("/r","radii must be nonnegative with at least one positive".into(),s.get("r").cloned(),json!({"anyOf":[{"type":"number","exclusiveMinimum":0},{"type":"array","minItems":1,"items":{"type":"number","minimum":0},"contains":{"exclusiveMinimum":0}}]}))); }
    let ends = |t: f64| if radii.len() == 1 { radii[0] } else { radii[0] * (1.0 - t) + radii[1] * t };
    let mut out: Vec<(V3, f64)> = vec![];
    match (s.get("path"), s.get("coil")) {
        (Some(path), None) => {
            let p = path.as_array().map(|a| a.iter().map(|v| json::v3(v).filter(|p| v.as_array().is_some_and(|a| a.len() == 3) && p.iter().all(|x| x.is_finite()))).collect::<Option<Vec<V3>>>());
            let Some(p) = p.flatten().filter(|p| p.len() >= 2) else { return Err(bad("/path","path must be two or more [x,y,z] points".into(),Some(path.clone()),json!({"type":"array","minItems":2,"items":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"}}}))) };
            if let Some(i)=p.windows(2).position(|w|len(sub(w[1],w[0]))<1e-9){return Err(bad(&format!("/path/{}",i+1),"consecutive path points must be separated".into(),Some(json!(p[i+1])),json!({"minDistanceFromPrevious":1e-9})));}
            if radii.len() > 2 && radii.len() != p.len() { return Err(bad("/r",format!("r has {} radii for {} path points",radii.len(),p.len()),s.get("r").cloned(),json!({"anyOf":[{"type":"number"},{"type":"array","minItems":1,"maxItems":2},{"type":"array","minItems":p.len(),"maxItems":p.len()}]}))); }
            if p.len() * SPAN > MOST { return Err(bad("/path",format!("path can have at most {} points",MOST/SPAN),Some(json!(p.len())),json!({"type":"integer","maximum":MOST/SPAN}))); }
            for i in 0..p.len() - 1 {
                for k in 0..SPAN { out.push((through(&p, i, k as f64 / SPAN as f64), 0.0)); }
            }
            out.push((p[p.len() - 1], 0.0));
            let total = length(&out);
            let mut at = 0.0;
            for i in 0..out.len() {
                if i > 0 { at += len(sub(out[i].0, out[i - 1].0)); }
                out[i].1 = if radii.len() > 2 {
                    let (k, t) = (i / SPAN, (i % SPAN) as f64 / SPAN as f64);
                    if t == 0.0 { radii[k] } else { radii[k] * (1.0 - t) + radii[k + 1] * t }
                } else { ends(at / total) };
            }
        }
        (None, Some(c)) => {
            let o = c.as_object().ok_or_else(||bad("/coil","coil must be an object".into(),Some(c.clone()),json!({"type":"object"})))?;
            if let Some(k) = o.keys().find(|k| !COIL_KEYS.contains(&k.as_str())) { return Err(bad(&format!("/coil/{}",pointer(k)),format!("unknown coil key {k:?}"),Some(json!(k)),json!({"enum":COIL_KEYS}))); }
            let get = |k: &str, d: Option<f64>| match (c.get(k), d) { (Some(v), _) => number(Some(v), &format!("/coil/{k}")), (None, Some(d)) => Ok(d), (None, None) => Err(bad(&format!("/coil/{k}"),format!("coil needs {k}"),None,json!({"type":"number"}))) };
            let (turns, radius, shrink, rise) = (get("turns", None)?, get("radius", None)?, get("shrink", Some(1.0))?, get("rise", Some(0.0))?);
            if !(turns > 0.0 && turns * TURN as f64 <= MOST as f64) { return Err(bad("/coil/turns","coil turns out of range".into(),Some(json!(turns)),json!({"type":"number","exclusiveMinimum":0,"maximum":MOST as f64/TURN as f64}))); }
            if radius <= 0.0 { return Err(bad("/coil/radius","coil radius must be above 0".into(),Some(json!(radius)),json!({"type":"number","exclusiveMinimum":0}))); }
            if !(shrink > 0.0 && shrink <= 1.0) { return Err(bad("/coil/shrink","coil shrink out of range".into(),Some(json!(shrink)),json!({"type":"number","exclusiveMinimum":0,"maximum":1}))); }
            if radii.len() > 2 { return Err(bad("/r","coil takes one or two radii".into(),s.get("r").cloned(),json!({"anyOf":[{"type":"number"},{"type":"array","minItems":1,"maxItems":2}]}))); }
            // Steps of a fixed angle, so that a shorter coil has the same stations as a longer one.
            let n = (turns * TURN as f64 - 1e-9).ceil() as usize;
            for i in 0..=n {
                let u = (i as f64 / TURN as f64).min(turns);
                let k = shrink.powf(u);
                let climb = if shrink < 1.0 { (1.0 - k) / (1.0 - shrink) } else { u };
                let (sin, cos) = (TAU * u).sin_cos();
                out.push(([rise * climb, radius * (1.0 - k * cos), radius * k * sin], k * ends(u / turns)));
            }
        }
        _ => return Err(bad("","sweep needs exactly one of path or coil".into(),Some(json!({"path":s.get("path").is_some(),"coil":s.get("coil").is_some()})),json!({"oneOf":[{"properties":{"path":{"const":true},"coil":{"const":false}}},{"properties":{"path":{"const":false},"coil":{"const":true}}}]}))),
    }
    if let Some(r) = s.get("ridges") {
        let o = r.as_object().ok_or_else(||bad("/ridges","ridges must be an object".into(),Some(r.clone()),json!({"type":"object"})))?;
        if let Some(k) = o.keys().find(|k| !RIDGE_KEYS.contains(&k.as_str())) { return Err(bad(&format!("/ridges/{}",pointer(k)),format!("unknown ridge key {k:?}"),Some(json!(k)),json!({"enum":RIDGE_KEYS}))); }
        let Some(count) = r["count"].as_u64().filter(|c| (1..=256).contains(c)) else { return Err(bad("/ridges/count","ridge count out of range".into(),r.get("count").cloned(),json!({"type":"integer","minimum":1,"maximum":256}))) };
        let height = number(r.get("height"), "/ridges/height")?;
        if !(height > 0.0 && height <= 1.0) { return Err(bad("/ridges/height","ridge height out of range".into(),Some(json!(height)),json!({"type":"number","exclusiveMinimum":0,"maximum":1}))); }
        let total = length(&out);
        let (more, at) = refine(&out, total / (count as usize * RIDGE) as f64);
        out = more;
        for (s, at) in out.iter_mut().zip(at) { s.1 *= 1.0 + height * (0.5 - 0.5 * (TAU * count as f64 * at / total).cos()); }
    }
    Ok(out)
}

fn length(p: &[(V3, f64)]) -> f64 { p.windows(2).map(|w| len(sub(w[1].0, w[0].0))).sum() }

/// The same line with stations added at every multiple of `step`, and how far
/// along each one is. The stations it had stay, so it takes the same course, and
/// one already close to a multiple serves for it.
fn refine(p: &[(V3, f64)], step: f64) -> (Vec<(V3, f64)>, Vec<f64>) {
    let (mut out, mut at, mut passed, mut next) = (vec![p[0]], vec![0.0], 0.0, 1.0);
    let close = 0.05 * step;
    for w in p.windows(2) {
        let l = len(sub(w[1].0, w[0].0));
        while next * step < passed + l - close {
            let t = (next * step - passed) / l;
            if t * l > close { out.push((add(scale(w[0].0, 1.0 - t), scale(w[1].0, t)), w[0].1 * (1.0 - t) + w[1].1 * t)); at.push(next * step); }
            next += 1.0;
        }
        passed += l;
        if (next * step - passed).abs() <= close { next += 1.0; }
        out.push(w[1]);
        at.push(passed);
    }
    (out, at)
}

/// One solid through stations already placed in the world.
pub fn solid(p: &[(V3, f64)]) -> Prim { Prim::sweep_stations(p) }

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_path_is_smooth_and_passes_its_points() {
        let s = stations(&json!({"path": [[0,0,0],[0,1,0],[0,1.5,0.5],[0,1.5,2]], "r": [0.2,0.3,0.1,0.05]})).unwrap();
        for (k, (p, r)) in [([0.0, 1.0, 0.0], 0.3), ([0.0, 1.5, 0.5], 0.1)].iter().enumerate() {
            let (c, got) = s[(k + 1) * SPAN];
            assert!(len(sub(c, *p)) < 1e-12 && (got - r).abs() < 1e-12);
        }
        for w in s.windows(3) {
            let (a, b) = (norm(sub(w[1].0, w[0].0)), norm(sub(w[2].0, w[1].0)));
            assert!(dot(a, b) > 20f64.to_radians().cos(), "a corner of {}", dot(a, b).acos().to_degrees());
        }
        let straight = stations(&json!({"path": [[0,0,0],[0,0,2]], "r": [0.2, 0.1]})).unwrap();
        assert!(straight.iter().all(|(c, r)| (r - (0.2 - 0.05 * c[2])).abs() < 1e-12));
    }

    #[test]
    fn a_coil_is_the_same_shape_at_every_turn() {
        let at = |turns: f64| stations(&json!({"coil": {"turns": turns, "radius": 0.5, "shrink": 0.5, "rise": 0.2}, "r": 0.1})).unwrap();
        let s = at(2.0);
        let (one, two) = (s[TURN], s[2 * TURN]);
        assert!(len(sub(one.0, [0.2, 0.25, 0.0])) < 1e-9 && (one.1 - 0.05).abs() < 1e-12, "{one:?}");
        assert!(len(sub(two.0, [0.3, 0.375, 0.0])) < 1e-9 && (two.1 - 0.025).abs() < 1e-12, "{two:?}");
        // A shorter coil is the start of a longer one, whole turns or not, so it can hollow it out.
        for turns in [1.0, 0.85, 0.333] {
            let short = at(turns);
            let shared = (turns * TURN as f64) as usize;
            for k in 0..=shared { assert!(len(sub(short[k].0, s[k].0)) < 1e-12 && (short[k].1 - s[k].1).abs() < 1e-12, "{turns} {k}"); }
            // Its end lies on the longer one's line, to within the bow of one step.
            let end = short[short.len() - 1].0;
            assert!(super::solid(&s).sdf(end) < 0.0 && s.windows(2).any(|w| { let d = sub(w[1].0, w[0].0); len(sub(end, add(w[0].0, scale(d, (dot(sub(end, w[0].0), d) / dot(d, d)).clamp(0.0, 1.0))))) < 0.002 }), "{turns}");
        }
        // A taper runs over the whole length given: the same one over half as long is twice as steep.
        let taper = |turns: f64, r: [f64; 2]| stations(&json!({"coil": {"turns": turns, "radius": 0.5, "shrink": 0.5}, "r": r})).unwrap();
        let (long, short) = (taper(2.0, [0.1, 0.02]), taper(1.0, [0.1, 0.06]));
        for (a, b) in short.iter().zip(&long) { assert!((a.1 - b.1).abs() < 1e-12); }
    }

    #[test]
    fn ridges_stand_out_and_the_solid_matches_its_stations() {
        let s = stations(&json!({"path": [[0,0,0],[0,1,0]], "r": 0.1, "ridges": {"count": 4, "height": 0.5}})).unwrap();
        // A tight bend on a short span beside a long one keeps its course and its radii.
        let path = json!([[0,0,0],[0,2,0],[0,2.05,0.05],[0,2,0.1]]);
        let plain = stations(&json!({"path": path, "r": [0.1, 0.02, 0.04, 0.01]})).unwrap();
        let ridged = stations(&json!({"path": path, "r": [0.1, 0.02, 0.04, 0.01], "ridges": {"count": 5, "height": 0.2}})).unwrap();
        for (c, r) in &plain { assert!(ridged.iter().any(|(d, q)| d == c && *q >= r - 1e-12 && *q <= r * 1.2 + 1e-12), "{c:?}"); }
        assert!((length(&plain) - length(&ridged)).abs() < 1e-9);
        assert_eq!(s.windows(3).filter(|w| w[1].1 > w[0].1 && w[1].1 > w[2].1).count(), 4);
        assert!((s.iter().map(|x| x.1).fold(0.0, f64::max) - 0.15).abs() < 1e-9);
        let coil = stations(&json!({"coil": {"turns": 3, "radius": 0.5, "shrink": 0.4}, "r": [0.2, 0.01]})).unwrap();
        let solid = solid(&coil);
        for (c, r) in &coil { assert!(solid.sdf(*c) <= -r + 1e-9 && solid.bounds.contains(*c, 0.0)); }
        // Skipping far cones never changes the answer.
        let all: Vec<Prim> = coil.windows(2).map(|w| super::solid(w)).collect();
        for k in 0..500 {
            let p = [((k * 7) % 11) as f64 / 11.0 - 0.5, ((k * 5) % 17) as f64 / 12.0 - 0.2, ((k * 3) % 13) as f64 / 10.0 - 0.6];
            let plain = all.iter().map(|c| c.sdf(p)).fold(f64::INFINITY, f64::min);
            assert!((solid.sdf(p) - plain).abs() < 1e-9 || plain < 0.0 && solid.sdf(p) < 0.0, "{p:?}");
        }
    }

    #[test]
    fn no_piece_swells_past_its_stations() {
        // Many ridge counts put a ridge's stations almost on top of a coil's own.
        for count in 1..=48 {
            let s = stations(&json!({"coil": {"turns": 1.3, "radius": 0.13, "shrink": 0.7, "rise": 0.12}, "r": [0.05, 0.02], "ridges": {"count": count, "height": 0.18}})).unwrap();
            for w in s.windows(2).chain([&[([0.0; 3], 0.05), ([1e-5, 0.0, 0.0], 0.050002)][..]]) {
                let (one, gap) = (solid(w), len(sub(w[1].0, w[0].0)));
                for k in 0..200 {
                    let f = |m: usize| ((k * m) % 199) as f64 / 199.0 - 0.5;
                    let p = add(w[0].0, [f(7) * 0.4, f(31) * 0.4, f(113) * 0.4]);
                    let ball = |(c, r): (V3, f64)| len(sub(p, c)) - r;
                    let near = ball(w[0]).min(ball(w[1]));
                    assert!(one.sdf(p) > near - gap - 1e-4, "{count} ridges, stations {gap} apart: {} where the nearest is {near}", one.sdf(p));
                }
            }
        }
    }

    #[test]
    fn mistakes_are_named() {
        for (s, at) in [
            (json!({"r": 0.1}), ""),
            (json!({"path": [[0,0,0]], "r": 0.1}), "/path"),
            (json!({"path": [[0,0,0],[0,0,0]], "r": 0.1}), "/path/1"),
            (json!({"path": [[0,0,0],[0,1,0]], "r": [1,1,1]}), "/r"),
            (json!({"path": [[0,0,0],[0,1,0]]}), "/r"),
            (json!({"coil": {"radius": 1}, "r": 0.1}), "/coil/turns"),
            (json!({"coil": {"turns": 1, "radius": 1, "shrink": 2}, "r": 0.1}), "/coil/shrink"),
            (json!({"coil": {"turns": 1, "radius": 1, "pitch": 2}, "r": 0.1}), "/coil/pitch"),
            (json!({"path": [[0,0,0],[0,1,0]], "r": 0.1, "ridges": {"count": 0, "height": 0.1}}), "/ridges/count"),
        ] {
            let e = stations(&s).unwrap_err();
            assert_eq!((e.code,e.path.as_str()),("sweep.input",at));
        }
    }

    #[test]
    fn skipping_tiles_never_changes_a_value() {
        use gb_clay::{primitive_bounds, Grid};
        let mut seed = 7u64;
        let mut rnd = move || { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) as f64 / (1u64 << 31) as f64 };
        let mut skipped = 0;
        for n in 0..400 {
            let far = [0.0, 0.0, 30.0, 1e4, 1e7][n % 5];
            let at = |v: V3| [v[0] + far, v[1] - far, v[2] + 0.3 * far];
            let count = 2 + (rnd() * 4.0) as usize;
            // Every third is steeply tapered, or has two stations almost in one place.
            let mut p: Vec<(V3, f64)> = (0..count).map(|_| (at([rnd() - 0.5, rnd() - 0.5, 0.4 * rnd()]), 0.002 + 0.06 * rnd() * rnd())).collect();
            if n % 3 == 0 { let l = p[0]; p[1] = (add(l.0, [0.05, 1e-3, 0.0]), l.1 + 0.05 * (1.0 - 1e-6)); }
            let mut fast = solid(&p).blend([0.0, 0.003, 0.03][n % 3]);
            fast.subtract = n % 2 == 1;
            skipped += fast.steady as usize;
            let mut slow = fast.clone();
            slow.steady = false;
            let body = Prim::ellipsoid(at([0.0; 3]), [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], [0.45, 0.35, 0.3]);
            let (a, b) = ([body.clone(), fast], [body, slow]);
            let bounds = primitive_bounds(&a, 0.013);
            let (mut x, mut y) = (Grid::new_dense(bounds, 0.013).unwrap(), Grid::new_dense(bounds, 0.013).unwrap());
            x.sample(&a, &[]).unwrap(); y.sample(&b, &[]).unwrap();
            assert!(x.values.iter().zip(&y.values).all(|(a, b)| a.to_bits() == b.to_bits()), "{n}: {p:?}");
        }
        assert!(skipped > 200, "{skipped}");
    }

    #[test]
    fn fine_clay_is_the_same_whether_or_not_grooves_are_skipped() {
        use gb_clay::{primitive_bounds, surface_nets, Grid};
        for n in 0..4 {
            let line = |i: usize| (0..9).map(|j| ([-0.5 + 0.125 * j as f64, 0.28 * (0.7 * j as f64 + i as f64).sin(), 0.2 * (i as f64 + 0.3 * j as f64).cos()], 0.004 + 0.003 * n as f64)).collect::<Vec<_>>();
            let body = Prim::ellipsoid([0.0; 3], [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], [0.5, 0.35, 0.3]);
            let set = |steady: bool| std::iter::once(body.clone()).chain((0..6).map(|i| { let mut q = solid(&line(i)).blend(0.004 * n as f64); assert!(q.steady); q.subtract = i % 2 == 0; q.steady = steady; q })).collect::<Vec<_>>();
            let mesh = |p: Vec<Prim>| { let mut g = Grid::new(primitive_bounds(&p, 0.0035), 0.0035).unwrap(); assert!(g.values.is_empty()); g.sample(&p, &[]).unwrap(); format!("{:?}", surface_nets(&g)) };
            assert!(mesh(set(true)) == mesh(set(false)), "{n}");
        }
    }

    #[test]
    fn a_ball_or_an_extreme_coordinate_is_never_skipped() {
        for (a, r1, b, r2) in [([1e-3; 3], 1000.0, [1.1e-3, 1e-3, 1e-3], 999.0), ([1e12, 0.0, -1.0], 1e12, [1e12, 0.0, 1.0], 1e12), ([0.0; 3], 2f64.powi(136), [0.0, 0.0, 2f64.powi(140)], 2f64.powi(136))] {
            assert!(!solid(&[(a, r1), (b, r2)]).steady);
        }
        assert!(solid(&[([0.0; 3], 0.1), ([0.0, 1.0, 0.0], 0.05)]).steady);
        assert!(solid(&[([999_999.0, 0.0, 0.0], 0.1), ([999_999.5, 0.0, 0.0], 0.1)]).steady);
        assert!(!solid(&[([999_999.9, 0.0, 0.0], 0.2), ([999_999.9, 0.5, 0.0], 0.2)]).steady);
        let l = 1e-9f64.sqrt();
        assert!(!solid(&[([0.; 3], 0.01), ([0., l * 0.999, 0.], 0.01)]).steady);
        assert!(solid(&[([0.; 3], 0.01), ([0., l * 1.001, 0.], 0.01)]).steady);
        assert!(!solid(&[([0.; 3], 0.11 - 0.5e-9), ([0., 0.1, 0.], 0.01)]).steady);
        assert!(solid(&[([0.; 3], 0.11 - 2e-9), ([0., 0.1, 0.], 0.01)]).steady);
    }
}
