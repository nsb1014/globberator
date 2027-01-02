//! `sections`: the flesh of a limb, as how far it reaches to each side of the
//! bones at points along them. A thigh is deep fore and aft and flat from side to
//! side, has its mass behind the bone, and begins above the hip. A round tube has
//! none of that, and looks like a pipe stuck on the body.
//!
//! Each segment is one shape on its own bone, like the round cone it replaces.
use gb_clay::Prim;
use gb_core::{json, math::*};
use serde_json::{json, Value};
use std::sync::Arc;

use gb_core::field_fact::{keys as fact_keys, FieldFact, FieldGroup};
const SECTION_FIELDS: [FieldFact; 5] = [
    FieldFact::new("at", "Fractional joint number, -1 through terminal index. 0 first joint, 1 next joint; negative extends opposite first segment. Rows must strictly increase by more than 1e-6."),
    FieldFact::new("front", "Positive extent toward section front in recipe units; absent uses interpolated circular radius."),
    FieldFact::new("back", "Positive extent toward section back in recipe units; absent uses interpolated circular radius."),
    FieldFact::new("out", "Positive extent away from body in section frame, recipe units; absent uses interpolated radius."),
    FieldFact::new("in", "Positive extent toward body in section frame, recipe units; absent uses interpolated radius."),
];
pub const KEYS: [&str; 5] = fact_keys(&SECTION_FIELDS);
pub fn field_groups() -> Vec<FieldGroup> { vec![FieldGroup::new("limbs.sections", &SECTION_FIELDS).rows()] }
const STEPS: usize = 48;

/// What is wrong, where, and what to do about it.
pub struct Wrong { pub at: String, pub what: String, pub received: Option<Value>, pub allowed: Value }

/// How far the flesh reaches at one point along the limb: front, back, out, in.
struct Knot { at: f64, reach: [f64; 4] }

/// The sections of a limb, with its radii where they say nothing.
fn read(limb: &Value) -> Result<Vec<Knot>, Wrong> {
    let radii = json::nums(limb.get("radii").unwrap_or(&Value::Null));
    let last = radii.len().saturating_sub(1) as f64;
    let bad = |at: String, what: String, received: Option<Value>, allowed: Value| Wrong { at: format!("sections{at}"), what, received, allowed };
    let Some(rows) = limb["sections"].as_array().filter(|a| !a.is_empty()) else { return Err(bad(String::new(), "sections is a list of points along the limb".into(), limb.get("sections").cloned(),json!({"type":"array","minItems":1,"items":{"type":"object"}}))) };
    if limb.get("shapes").is_some_and(Value::is_array) { return Err(bad(String::new(), "a limb has sections or shapes, and not both".into(), limb.get("sections").cloned(),json!({"not":{}}))); }
    let tube = |at: f64| { let at = at.clamp(0.0, last); let i = (at as usize).min(radii.len().saturating_sub(2)); lerp(radii[i], radii[(i + 1).min(radii.len() - 1)], at - i as f64) };
    let mut out: Vec<Knot> = vec![];
    for (k, row) in rows.iter().enumerate() {
        let Some(o) = row.as_object() else { return Err(bad(format!("/{k}"), "a section is an object".into(), Some(row.clone()),json!({"type":"object"}))) };
        if let Some(key) = o.keys().find(|k| !KEYS.contains(&k.as_str())) { return Err(bad(format!("/{k}/{}",gb_core::diagnostic::pointer(key)), format!("a section has no field {key:?}"), Some(json!(key)),json!({"enum":KEYS}))); }
        let Some(at) = o.get("at").and_then(Value::as_f64).filter(|t| (-1.0..=last).contains(t)) else {
            return Err(bad(format!("/{k}/at"), format!("at is a place along the limb from -1 to {last}"), o.get("at").cloned(),json!({"type":"number","minimum":-1,"maximum":last}))) };
        if out.last().is_some_and(|p| at <= p.at + 1e-6) { return Err(bad(format!("/{k}/at"), "each section is further along than the one before".into(), o.get("at").cloned(),json!({"type":"number","exclusiveMinimum":out.last().unwrap().at+1e-6,"maximum":last}))); }
        let mut reach = [tube(at); 4];
        for (r, key) in reach.iter_mut().zip(&KEYS[1..]) {
            let Some(v) = o.get(*key) else { continue };
            *r = match v.as_f64() { Some(x) if x > 0.0 => x, _ => return Err(bad(format!("/{k}/{key}"), format!("{key} is a distance above 0, and not {v}"), Some(v.clone()),json!({"type":"number","exclusiveMinimum":0}))) };
        }
        out.push(Knot { at, reach });
    }
    // The joints before the first section and past the last one keep their radius.
    let (from, to) = (out[0].at, out[out.len() - 1].at);
    let joint = |i: usize| Knot { at: i as f64, reach: [radii[i]; 4] };
    let mut all: Vec<Knot> = (0..radii.len()).filter(|i| (*i as f64) < from - 1e-6).map(joint).collect();
    all.extend(out);
    all.extend((0..radii.len()).filter(|i| *i as f64 > to + 1e-6).map(joint));
    Ok(all)
}

/// Whether a limb's sections can be built.
pub fn check(limb: &Value) -> Result<(), Wrong> { if limb.get("sections").is_some_and(|v| !v.is_null()) { read(limb).and_then(|_| front(limb)).map(|_| ()) } else { Ok(()) } }

/// A curve through points that never goes past them (Fritsch and Carlson), so that a
/// section doesn't swell or pinch between two that were given.
fn curve(p: &[(f64, f64)], x: f64) -> f64 {
    if p.len() == 1 || x <= p[0].0 { return p[0].1; }
    if x >= p[p.len() - 1].0 { return p[p.len() - 1].1; }
    let i = p.partition_point(|q| q.0 <= x) - 1;
    let step = |k: usize| (p[k + 1].1 - p[k].1) / (p[k + 1].0 - p[k].0);
    let slope = |k: usize| if k == 0 || k + 1 == p.len() { 0.0 } else {
        let (a, b, h, g) = (step(k - 1), step(k), p[k].0 - p[k - 1].0, p[k + 1].0 - p[k].0);
        if a * b <= 0.0 { 0.0 } else { 3.0 * (h + g) / ((2.0 * g + h) / a + (g + 2.0 * h) / b) } };
    let h = p[i + 1].0 - p[i].0;
    let t = (x - p[i].0) / h;
    let (t2, t3) = (t * t, t * t * t);
    p[i].1 * (2.0 * t3 - 3.0 * t2 + 1.0) + h * slope(i) * (t3 - 2.0 * t2 + t) + p[i + 1].1 * (3.0 * t2 - 2.0 * t3) + h * slope(i + 1) * (t3 - t2)
}

/// Which way front and out are on each segment. On the first one: forward and away from the body
/// if the limb hangs straight down, and turned with it the shortest way when it points elsewhere,
/// so that on a flipper held out to the side, out is its top. Straight up there is no shortest
/// way, and `sectionsFront` says it instead. Every other segment turns on from the one before it,
/// so that the flesh doesn't twist at a joint. Only a bone laid right back along the one before it
/// could go either way.
fn frames(along: &[V3], front: Option<V3>) -> Vec<[V3; 2]> {
    let turn = |from: V3, to: V3, of: [V3; 2]| {
        // Folded right back on itself, it has bent as a knee does.
        let q = if dot(from, to) < -1.0 + 1e-9 { quat_axis_angle(of[1], std::f64::consts::PI) } else { quat_from_unit_vectors(from, to) };
        of.map(|v| quat_rotate(q, v))
    };
    let mut now = match front {
        Some(f) => { let f = norm(sub(f, scale(along[0], dot(f, along[0])))); [f, cross(f, along[0])] }
        None => turn([0.0, -1.0, 0.0], along[0], [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0]]),
    };
    let mut out = vec![now];
    for w in along.windows(2) { now = turn(w[0], w[1], now); out.push(now); }
    out
}

/// Which way the limb says its front is, in its own frame.
fn front(limb: &Value) -> Result<Option<V3>, Wrong> {
    let first = limb["segments"].get(0).and_then(json::v3).map(norm);
    let wrong = |what: &str| Err(Wrong { at: "sectionsFront".into(), what: what.into(), received: limb.get("sectionsFront").cloned(), allowed:json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"},"minLengthVector":1e-9,"crossLengthExclusiveMinimum":0.1}) });
    match (limb.get("sectionsFront").filter(|v| !v.is_null()), first) {
        (None, Some(u)) if u[1] > 0.985 => wrong("the first bone points straight up, so it isn't clear which side is the front"),
        (None, _) => Ok(None),
        (Some(v), u) => match json::v3(v).filter(|p| v.as_array().is_some_and(|a| a.len() == 3) && p.iter().all(|x| x.is_finite()) && len(*p) > 1e-9) {
            Some(p) if u.is_none_or(|u| len(cross(norm(p), u)) > 0.1) => Ok(Some(p)),
            Some(_) => wrong("the front can't face along the first bone"),
            None => wrong("the front is a direction, [x, y, z]"),
        },
    }
}

/// One shape for each segment, on the bones between these joints. `side` is -1 on the right.
///
/// The bones stay straight and each end is a round of the limb's full width about its joint, as
/// the cones have. A smooth curve through the joints would take the knee out of a leg.
pub fn build(limb: &Value, joints: &[V3], side: f64) -> Vec<Prim> {
    let (Ok(knots), Ok(facing)) = (read(limb), front(limb)) else { return vec![] };
    let sc = json::f(limb, "scale", 1.0);
    let n = joints.len() - 1;
    let long: Vec<f64> = (0..n).map(|i| len(sub(joints[i + 1], joints[i]))).collect();
    let starts: Vec<f64> = (0..=n).map(|i| long[..i].iter().sum()).collect();
    // By length and not by joint, or it would have a kink where a long bone meets a short one.
    let place = |at: f64| if at < 0.0 { at * long[0] } else { let i = (at as usize).min(n - 1); starts[i] + (at - i as f64) * long[i] };
    let sides: Vec<Vec<(f64, f64)>> = (0..4).map(|k| knots.iter().map(|q| (place(q.at), q.reach[k] * sc)).collect()).collect();
    let along: Vec<V3> = (0..n).map(|i| norm(sub(joints[i + 1], joints[i]))).collect();
    let frames = frames(&along.iter().map(|u| [u[0] * side, u[1], u[2]]).collect::<Vec<_>>(), facing);
    (0..n).map(|i| {
        let u = along[i];
        let [front, out] = frames[i].map(|v| [v[0] * side, v[1], v[2]]);
        let (from, to) = (if i == 0 { place(knots[0].at).min(0.0) } else { starts[i] }, starts[i + 1]);
        // Every section that was given is in the table, however close two of them are.
        let mut at: Vec<f64> = (0..=STEPS).map(|k| from + (to - from) * k as f64 / STEPS as f64).chain(knots.iter().map(|q| place(q.at)).filter(|a| *a > from && *a < to)).collect();
        at.sort_by(f64::total_cmp);
        at.dedup_by(|a, b| *a - *b < 1e-12);
        let table: Vec<[f64; 4]> = at.iter().map(|a| [0, 1, 2, 3].map(|s| curve(&sides[s], *a))).collect();
        let base = add(joints[i], scale(u, -starts[i]));
        let most = table.iter().flatten().fold(0.0f64, |a, b| a.max(*b));
        // A pointed end is a very thin one, so that nothing is divided by nothing.
        let thin = (1e-4 * most).max(1e-9);
        let table: Vec<[f64; 4]> = table.into_iter().map(|r| r.map(|x| x.max(thin))).collect();
        let (a, b) = (add(base, scale(u, from)), add(base, scale(u, to)));
        let away = move |p: V3| -> f64 {
            let d = sub(p, base);
            let along = dot(d, u);
            let here = along.clamp(from, to);
            let (x, y) = (dot(d, front), dot(d, out));
            let k = at.partition_point(|a| *a <= here).clamp(1, at.len() - 1) - 1;
            let step = at[k + 1] - at[k];
            let f = (here - at[k]) / step;
            let r = |s: usize| { let (a, b) = (table[k][s], table[k + 1][s]); (lerp(a, b, f), (b - a) / step) };
            let ((rx, sx), (ry, sy)) = (r(if x >= 0.0 { 0 } else { 1 }), r(if y >= 0.0 { 2 } else { 3 }));
            // Past an end it is as round as it is deep, so that it closes the outside of a bend.
            let over = along - here;
            let k0 = hypot3(x / rx, y / ry, over / rx);
            let k1 = hypot3(x / (rx * rx), y / (ry * ry), over / (rx * rx));
            if k1 < 1e-9 { return -rx.min(ry); }
            // Where it widens fast, the surface leans, and is nearer than straight out.
            let lean = if over == 0.0 { let (a, b) = ((x / rx).powi(2), (y / ry).powi(2)); (a * sx + b * sy) / (a + b).max(1e-12) } else { 0.0 };
            k0 * (k0 - 1.0) / k1 / hypot2(1.0, lean)
        };
        Prim::custom(Arc::new(away), [0, 1, 2].map(|k| a[k].min(b[k]) - most), [0, 1, 2].map(|k| a[k].max(b[k]) + most))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn thigh() -> Value { json!({"segments": [[0, -0.4, 0], [0, -0.3, 0]], "radii": [0.1, 0.05, 0.03], "sections": [{"at": -0.25, "back": 0.12}, {"at": 0.25, "front": 0.14, "back": 0.2, "out": 0.08, "in": 0.05}]}) }
    const DOWN: [V3; 3] = [[0.0, 0.0, 0.0], [0.0, -0.4, 0.0], [0.0, -0.7, 0.0]];
    /// How far out the surface is from a point, on a line.
    fn out(p: &Prim, from: V3, way: V3) -> f64 { let (mut a, mut b) = (0.0, 1.0); for _ in 0..50 { let m = 0.5 * (a + b); if p.sdf(add(from, scale(way, m))) < 0.0 { a = m } else { b = m } } a }

    #[test]
    fn each_side_reaches_as_far_as_it_says() {
        let p = &build(&thigh(), &DOWN, 1.0)[0];
        for (way, far) in [([0.0, 0.0, 1.0], 0.14), ([0.0, 0.0, -1.0], 0.2), ([1.0, 0.0, 0.0], 0.08), ([-1.0, 0.0, 0.0], 0.05)] {
            let d = out(p, [0.0, -0.1, 0.0], way);
            assert!((d - far).abs() < 1e-3, "{way:?} {d}");
        }
        // It begins above the joint, and the knee keeps its radius.
        assert!(p.sdf([0.0, 0.15, 0.0]) < 0.0);
        for q in &build(&thigh(), &DOWN, 1.0) { assert!((out(q, DOWN[1], [0.0, 0.0, 1.0]) - 0.05).abs() < 1e-3); }
    }

    #[test]
    fn the_right_side_is_the_mirror_image_and_front_turns_with_the_limb() {
        let j: [V3; 3] = [[0.0; 3], [0.2, -0.1, 0.1], [0.4, -0.1, -0.05]];
        let (l, r) = (build(&thigh(), &j, 1.0), build(&thigh(), &j.map(|p| [-p[0], p[1], p[2]]), -1.0));
        for k in 0..200 { let p = [(k % 7) as f64 * 0.07, (k % 5) as f64 * 0.06 - 0.2, (k % 11) as f64 * 0.04 - 0.2]; for (a, b) in l.iter().zip(&r) { assert!((a.sdf(p) - b.sdf([-p[0], p[1], p[2]])).abs() < 1e-12); } }
        let near = |a: V3, b: V3| assert!(len(sub(a, b)) < 1e-9, "{a:?} {b:?}");
        let one = |u: V3| frames(&[u], None)[0];
        near(one([0.0, -1.0, 0.0])[0], [0.0, 0.0, 1.0]);
        near(one([0.0, -1.0, 0.0])[1], [1.0, 0.0, 0.0]);
        near(one([1.0, 0.0, 0.0])[0], [0.0, 0.0, 1.0]);
        near(one([1.0, 0.0, 0.0])[1], [0.0, 1.0, 0.0]);
        near(one([0.0, 0.0, 1.0])[0], [0.0, 1.0, 0.0]);
        near(one([0.0, 0.0, -1.0])[0], [0.0, -1.0, 0.0]);
    }

    /// Moving any joint a little turns the sections a little, wherever the limb points.
    #[test]
    fn a_folded_or_raised_limb_doesnt_flip_its_front() {
        let chains: [(&[V3], Option<V3>); 4] = [
            (&[[0.1, -1.0, 0.1], [0.1, 0.9, -0.6], [0.5, 0.2, -0.6]], None),
            (&[[0.8, -0.5, 0.1], [0.3, 1.0, 0.02], [-0.02, 1.0, 0.01]], None),
            (&[[0.0, 1.0, 0.0], [0.3, 0.9, 0.2], [0.0, 1.0, 0.0]], Some([0.0, 0.0, 1.0])),
            (&[[0.4, -0.6, 0.5], [-0.5, -0.4, 0.6], [0.3, 0.8, -0.4]], None)];
        for (chain, front) in chains {
            let of = |c: &[V3]| frames(&c.iter().map(|u| norm(*u)).collect::<Vec<_>>(), front);
            let was = of(chain);
            for ([f, o], u) in was.iter().zip(chain) { let u = norm(*u); assert!(dot(*f, *o).abs() < 1e-9 && dot(*f, u).abs() < 1e-9 && dot(*o, u).abs() < 1e-9 && dot(cross(u, *o), *f) > 1.0 - 1e-9, "{f:?} {o:?} {u:?}"); }
            for i in 0..chain.len() { for k in 0..3 { for e in [0.03, -0.03] {
                let mut c = chain.to_vec();
                c[i][k] += e;
                for (a, b) in was.iter().zip(of(&c)) { for s in 0..2 { assert!(dot(a[s], b[s]) > 0.95, "{chain:?} {i} {k}: {:?} {:?}", a[s], b[s]); } }
            } } }
        }
        // Straight up, the limb has to say.
        let mut up = thigh();
        up["segments"] = json!([[0, 0.4, 0.01], [0, 0.3, 0]]);
        assert_eq!(check(&up).err().unwrap().at, "sectionsFront");
        up["sectionsFront"] = json!([0, 1, 0]);
        assert_eq!(check(&up).err().unwrap().at, "sectionsFront");
        up["sectionsFront"] = json!([0, 0, 1]);
        assert!(check(&up).is_ok());
        // Raised past the side, out has come round to face the body.
        let p = &build(&up, &[[0.0; 3], [0.0, 0.4, 0.01], [0.0, 0.7, 0.01]], 1.0)[0];
        assert!((out(p, [0.0, 0.1, 0.0025], [0.0, 0.0, 1.0]) - 0.14).abs() < 2e-3 && (out(p, [0.0, 0.1, 0.0025], [-1.0, 0.0, 0.0]) - 0.08).abs() < 2e-3);
    }

    /// A ridge between two sections that are very close is as high as it says.
    #[test]
    fn a_narrow_bulge_is_kept() {
        let mut l = thigh();
        l["sections"] = json!([{"at": 0.297, "back": 0.06}, {"at": 0.301, "back": 0.09}, {"at": 0.305, "back": 0.06}]);
        let p = &build(&l, &DOWN, 1.0)[0];
        let d = |at: f64| out(p, [0.0, -0.4 * at, 0.0], [0.0, 0.0, -1.0]);
        assert!((d(0.301) - 0.09).abs() < 1e-6 && (d(0.297) - 0.06).abs() < 1e-6 && (d(0.305) - 0.06).abs() < 1e-6, "{} {} {}", d(0.297), d(0.301), d(0.305));
    }

    /// A limb may end in a point. The distance to it is a number everywhere.
    #[test]
    fn a_pointed_tip_is_finite() {
        let mut l = thigh();
        l["radii"] = json!([0.1, 0.05, 0.0]);
        let all = build(&l, &DOWN, 1.0);
        for p in [DOWN[2], DOWN[1], [0.0, -0.6999, 0.0], [0.0, -0.75, 0.0], [0.01, -0.7, 0.0], [0.0, -0.69, 0.02], [0.3, -0.9, -0.2]] { for q in &all { assert!(q.sdf(p).is_finite(), "{p:?}"); } }
        assert!((all[1].sdf([0.0, -0.8, 0.0]) - 0.1).abs() < 1e-3 && (all[1].sdf([0.05, -0.7, 0.0]) - 0.05).abs() < 1e-3);
        assert!((out(&all[1], [0.0, -0.55, 0.0], [1.0, 0.0, 0.0]) - 0.025).abs() < 0.012);
    }

    #[test]
    fn it_never_swells_between_two_sections_and_the_distance_never_overshoots() {
        let p = [(0.0, 0.1), (0.1, 0.1), (0.2, 0.3), (0.7, 0.3), (1.0, 0.02)];
        for k in 0..=1000 { let x = k as f64 / 1000.0; let i = p.partition_point(|q| q.0 <= x).clamp(1, 4); let v = curve(&p, x); assert!(v >= p[i - 1].1.min(p[i].1) - 1e-12 && v <= p[i - 1].1.max(p[i].1) + 1e-12, "{x} {v}"); }
        // Clay is only looked for within the distance that a shape claims, so it must not claim too much.
        let q = &build(&thigh(), &DOWN, 1.0)[0];
        let at = |k: usize| [((k * 37) % 41) as f64 * 0.02 - 0.4, ((k * 17) % 43) as f64 * 0.02 - 0.6, ((k * 29) % 47) as f64 * 0.02 - 0.45];
        let skin: Vec<V3> = (0..3000).map(|k| { let a = k as f64 * 2.399963; let from = [0.0, -0.39 + 0.48 * (k as f64 / 3000.0), 0.0]; let w = [a.cos(), 0.0, a.sin()]; add(from, scale(w, out(q, from, w))) }).collect();
        for k in 0..600 { let p = at(k); let d = q.sdf(p); if d > 0.0 { let near = skin.iter().map(|s| len(sub(*s, p))).fold(f64::INFINITY, f64::min); assert!(d < 1.35 * near, "{p:?} {d} {near}"); } }
    }

    #[test]
    fn a_wrong_one_says_where() {
        let wrong = |f: &dyn Fn(&mut Value), at: &str| { let mut l = thigh(); f(&mut l); let e = check(&l).err().unwrap_or_else(|| panic!("{at} is fine")); assert_eq!(e.at, at, "{}", e.what); };
        wrong(&|l| l["sections"] = json!([]), "sections");
        wrong(&|l| l["shapes"] = json!([]), "sections");
        wrong(&|l| l["sections"][1]["at"] = json!(-0.5), "sections/1/at");
        wrong(&|l| l["sections"][1]["at"] = json!(3), "sections/1/at");
        wrong(&|l| l["sections"][0]["back"] = json!(0), "sections/0/back");
        wrong(&|l| l["sections"][0]["top"] = json!(1), "sections/0/top");
        assert!(check(&thigh()).is_ok());
    }
}
