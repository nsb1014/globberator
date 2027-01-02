//! A limb whose root glides over the body it hangs from, as a shoulder blade does
//! over the ribs.
//!
//! ```json
//! "rig": {"glides": {
//!   "scapula": {"bone": "arm_0", "pair": true, "along": {"way": [0, 0, 1], "range": [-0.1, 0.1]}}
//! }}
//! ```
//!
//! The way it goes is worked out once, on the host's own clay without the limb: straight
//! on over the surface from where the root is, to the ends of its range, a small step at a
//! time. That gives a patch of places, each held by the host's bones like skin. In a clip the
//! patch bends with the body, and the root goes to its place on it. Nothing is ever looked up
//! as the nearest skin, so it can't jump to another fold or to the far side.
//!
//! The patch moves an extra bone between the root and its parent. The limb keeps every turn
//! and length of its own, and the skin around it can follow the glide without the limb's turns.
use crate::sculpt::{err, unknown};
use anyhow::Result;
use gb_clay::Prim;
use gb_core::{json as j, math::*};
use gb_parts::BoneSpec;
use serde_json::{json, Value};
use std::collections::{BinaryHeap, HashMap};

/// Which bones move a place, and by how much.
pub type Hold = Vec<(usize, f64)>;

#[derive(Clone, Debug)]
pub struct Glide {
    pub name: String,
    pub(crate) source_name: String,
    /// The part it goes over.
    pub on: String,
    /// The limb's first bone.
    pub bone: String,
    /// The extra bone it hangs from, which is what glides.
    pub carrier: String,
    /// How far it may go along the path and across it.
    pub range: [[f64; 2]; 2],
    /// How far from the limb the skin follows.
    pub blend: f64,
    /// Whether the limb's end stays put as the root goes. Not said: a leg's does.
    pub stay: Option<bool>,
    /// Where the rows and columns of the patch are, in distance from the root's own place.
    pub at: [Vec<f64>; 2],
    /// The patch in the recipe's space, row by row along the path.
    pub places: Vec<V3>,
    /// The bones that hold each place, by name.
    pub holds: Vec<Vec<(String, f64)>>,
    /// Where each of the asset's shapes moves each place. Filled in once there is skin.
    pub shapes: Vec<Vec<V3>>,
    /// The skin near each place, and how much each of it counts there.
    pub near: Vec<Vec<(usize, f64)>>,
}

/// What a place on the patch is like: where, along, out and across.
pub struct Frame { pub at: V3, pub axes: [V3; 3] }

impl Glide {
    /// The furthest it can be from where it was built.
    pub fn reach(&self) -> f64 { self.range.iter().map(|r| r[1].max(-r[0])).fold(0.0f64, |a, b| a.hypot(b)) }
    /// The patch at (u, v), for the places as they are posed. It is smooth across the
    /// joins of the patch, and so are its axes. None where it is squeezed to next to nothing, and
    /// which way it faces is only rounding.
    pub fn frame(&self, places: &[V3], u: f64, v: f64) -> Option<Frame> {
        let (a, b) = (shares(&self.at[0], u), shares(&self.at[1], v));
        let n = self.at[1].len();
        let (mut at, mut du, mut dv) = ([0.0; 3], [0.0; 3], [0.0; 3]);
        for (i, wi, si) in &a { for (j, wj, sj) in &b {
            let p = places[i * n + j];
            at = add(at, scale(p, wi * wj));
            du = add(du, scale(p, si * wj));
            dv = add(dv, scale(p, wi * sj));
        } }
        let out = cross(du, dv);
        if len(out) < 1e-2 { return None; }
        let (x, y) = (norm(du), norm(out));
        Some(Frame { at, axes: [x, y, cross(x, y)] })
    }
}

/// How much each row counts at `x`, and in the slope there: a curve through all of
/// them, by four at a time.
fn shares(at: &[f64], x: f64) -> Vec<(usize, f64, f64)> {
    let k = at.partition_point(|a| *a <= x).clamp(2, at.len() - 2) - 1;
    let h = at[k + 1] - at[k];
    let t = ((x - at[k]) / h).clamp(0.0, 1.0);
    let mut out = [(k - 1, 0.0, 0.0), (k, 0.0, 0.0), (k + 1, 0.0, 0.0), (k + 2, 0.0, 0.0)];
    let mut put = |i: usize, w: f64, s: f64, by: f64| { out[i].1 += w * by; out[i].2 += s * by; };
    put(1, (1.0 + 2.0 * t) * (1.0 - t).powi(2), -6.0 * t * (1.0 - t) / h, 1.0);
    put(2, t * t * (3.0 - 2.0 * t), 6.0 * t * (1.0 - t) / h, 1.0);
    // The slope at a row is that of the line between its neighbours.
    for (lo, hi, w, s) in [(0, 2, t * (1.0 - t).powi(2) * h, (1.0 - t) * (1.0 - 3.0 * t)), (1, 3, t * t * (t - 1.0) * h, t * (3.0 * t - 2.0))] {
        let d = at[k - 1 + hi] - at[k - 1 + lo];
        put(hi, w, s, 1.0 / d);
        put(lo, w, s, -1.0 / d);
    }
    out.to_vec()
}

/// The host's surface, from its clay alone.
struct Host { prims: Vec<Prim>, step: f64 }

impl Host {
    fn out(&self, p: V3) -> V3 {
        let h = 0.25 * self.step;
        norm([0, 1, 2].map(|k| { let mut d = [0.0; 3]; d[k] = h; gb_clay::field::value(&self.prims, add(p, d)) - gb_clay::field::value(&self.prims, sub(p, d)) }))
    }
    /// The surface straight out or in from a place beside it.
    fn onto(&self, mut p: V3) -> Option<V3> {
        for _ in 0..8 {
            let d = gb_clay::field::value(&self.prims, p);
            if d.abs() < 1e-4 * self.step { return Some(p); }
            if d.abs() > 4.0 * self.step { return None; }
            p = sub(p, scale(self.out(p), d));
        }
        (gb_clay::field::value(&self.prims, p).abs() < 0.05 * self.step).then_some(p)
    }
    /// Straight on over the surface for `far`. If it can't, how far it got and why.
    fn walk(&self, from: V3, way: V3, far: f64) -> std::result::Result<(V3, V3), (f64, &'static str)> {
        let (mut p, mut out, mut gone) = (from, self.out(from), 0.0);
        let mut way = norm(sub(way, scale(out, dot(way, out))));
        while far - gone > 1e-9 {
            let h = self.step.min(far - gone);
            let q = self.onto(add(p, scale(way, h))).ok_or((gone, "the surface ends there"))?;
            let n = self.out(q);
            // Tighter than this is an edge, or the crease beside another part.
            if dot(n, out) < 0.87 { return Err((gone, "there is an edge or a crease there")); }
            let d = sub(q, p);
            gone += len(d).max(0.2 * h);
            way = norm(sub(way, scale(n, dot(way, n))));
            (p, out) = (q, n);
        }
        Ok((p, way))
    }
}

/// What `glides` needs of a layout that is otherwise done.
pub struct Scene<'a> { pub bones: &'a mut Vec<BoneSpec>, pub prims: &'a [Prim], pub prim_region: &'a [u32], pub regions: &'a [String], pub voxel: f64, pub falloff: f64 }

use gb_core::field_fact::{FieldFact,FieldGroup,keys};
const GLIDES: &[FieldFact] = &[FieldFact::new("NAME","Named clay surface glide; adds carrier bone, requires supported axial motion and valid patch; not a direct translation. Incompatible with cages.")];
const GLIDE_FIELDS: [FieldFact;8] = [
    FieldFact::new("bone","Required exact first bone of limb/part attached to body, not scene root; only one glide per bone."),
    FieldFact::new("on","Clay region hosting root, default body; cannot move with the gliding chain or an ancestor moved by a rig link."),
    FieldFact::with_example("along","Required direction and recipe-unit range along surface.",r#"{"way":[0,0,1],"range":[-0.1,0.1]}"#),
    FieldFact::new("across","Optional transverse direction/range; omitted across range zero."),
    FieldFact::new("blend","Positive recipe-unit skin blend distance, default 3*far; minimum 1.6*far (far is hypot of max absolute coordinate ranges)."),
    FieldFact::new("end","stay keeps authored end in place, free follows carrier. Default stay on leg, otherwise free."),
    FieldFact::new("pair","Boolean default false; true resolves both sides and reflects direction in actual pair plane."),
    FieldFact::new("note","Optional annotation; not evaluated."),
];
const LANE: [FieldFact;2] = [
    FieldFact::new("way","Required nonzero recipe-space [x,y,z], normalized; along projection tangent length >=0.2, across needs transverse component abs>=0.2."),
    FieldFact::new("range","Required finite ordered [least,most] recipe-unit distance, includes zero, span >1e-9; actual patch must permit travel."),
];
pub(crate) fn field_groups() -> Vec<FieldGroup> { vec![
    FieldGroup::new("rig.glides",GLIDES),FieldGroup::new("rig.glides.NAME",&GLIDE_FIELDS),
    FieldGroup::new("rig.glides.NAME.along",&LANE),FieldGroup::new("rig.glides.NAME.across",&LANE),
] }
/// `rig.glides`, in the order they are solved. Gives each its extra bone.
pub fn glides(recipe: &Value, s: &mut Scene) -> Result<Vec<Glide>> {
    let Some(all) = recipe["rig"].get("glides") else { return Ok(vec![]) };
    let rid = j::s(recipe, "name").unwrap_or("recipe");
    let bad = |path: String, message: String, received: Option<Value>, allowed: Value| err("rig.invalidGlide", rid, path, message, received, allowed);
    let all = all.as_object().ok_or_else(|| bad("/rig/glides".into(), "glides is an object".into(), Some(all.clone()), serde_json::json!({"type":"object"})))?;
    // The bones as they are before any glide is put in.
    let bones = s.bones.clone();
    let place = |name: &str| bones.iter().position(|b| b.name == name);
    let above = |b: usize| std::iter::successors(Some(b), |&b| bones[b].parent.as_deref().and_then(place));
    let index: HashMap<String, usize> = bones.iter().enumerate().map(|(i, b)| (b.name.clone(), i)).collect();
    let mut out: Vec<(Glide, usize)> = vec![];
    for (name, v) in all {
        let root = format!("/rig/glides/{}", gb_core::diagnostic::pointer(name));
        if !v.is_object() { return Err(bad(root, "a glide is an object".into(), Some(v.clone()), serde_json::json!({"type":"object"}))); }
        unknown(v, &keys(&GLIDE_FIELDS), &root, rid, "a glide")?;
        let lane = |key: &str| -> Result<Option<(V3, [f64; 2])>> {
            let Some(l) = v.get(key) else { return Ok(None) };
            let path = format!("{root}/{key}");
            unknown(l, &keys(&LANE), &path, rid, key)?;
            let way = j::v3(&l["way"]).filter(|a| len(*a) > 1e-9).map(norm).ok_or_else(|| bad(format!("{path}/way"), "way is the direction it goes, [x, y, z]".into(), l.get("way").cloned(), serde_json::json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"},"description":"nonzero direction"})))?;
            let r: Vec<f64> = j::nums(&l["range"]);
            if r.len() != 2 || !(r[0] <= 0.0 && r[1] >= 0.0 && r[1] - r[0] > 1e-9 && r.iter().all(|x| x.is_finite())) {
                return Err(bad(format!("{path}/range"), "range is [least, most], with 0 in it for where the root is built".into(), l.get("range").cloned(), serde_json::json!({"type":"array","minItems":2,"maxItems":2,"prefixItems":[{"type":"number","maximum":0},{"type":"number","minimum":0}],"description":"range span greater than 1e-9"})));
            }
            Ok(Some((way, [r[0], r[1]])))
        };
        let along = lane("along")?.ok_or_else(|| bad(format!("{root}/along"), "a glide needs a way to go".into(), None, serde_json::json!({"type":"object"})))?;
        let across = lane("across")?;
        let stay = match v.get("end").map(|e| e.as_str()) {
            None => None, Some(Some("stay")) => Some(true), Some(Some("free")) => Some(false),
            _ => return Err(bad(format!("{root}/end"), "end is \"stay\" or \"free\"".into(), v.get("end").cloned(), serde_json::json!({"enum":["stay","free"]}))),
        };
        for suffix in if v["pair"] == true { vec!["_L", "_R"] } else { vec![""] } {
            let n = v["bone"].as_str().unwrap_or("");
            let b = [format!("{n}{suffix}"), n.to_string()].iter().find_map(|n| place(n)).ok_or_else(|| bad(format!("{root}/bone"), format!("no bone {}", v["bone"]), v.get("bone").cloned(), serde_json::json!({"enum":bones.iter().map(|b|b.name.as_str()).collect::<Vec<_>>()})))?;
            let me = &bones[b];
            // The other side is a mirror image across the plane between the two.
            let across_body = me.name.strip_suffix("_R").and_then(|n| place(&format!("{n}_L"))).map(|l| sub(bones[l].position, me.position)).filter(|d| len(*d) > 1e-9).map_or([1.0, 0.0, 0.0], norm);
            let flip = |w: V3| if suffix == "_R" { sub(w, scale(across_body, 2.0 * dot(w, across_body))) } else { w };
            if me.parent.as_deref().and_then(place).and_then(|p| bones[p].parent.as_ref()).is_none() { return Err(bad(format!("{root}/bone"), format!("{} hangs from no part of the body", me.name), v.get("bone").cloned(), serde_json::json!({"description":"bone with parent and grandparent"}))); }
            if out.iter().any(|o| o.1 == b) { return Err(bad(format!("{root}/bone"), format!("{} already glides", me.name), v.get("bone").cloned(), serde_json::json!({"description":"one glide per bone"}))); }
            let on = v["on"].as_str().unwrap_or("body");
            let region = [format!("{on}{suffix}"), on.to_string()].iter().find_map(|n| s.regions.iter().position(|r| r == n)).ok_or_else(|| bad(format!("{root}/on"), format!("no part {on:?}"), v.get("on").cloned(), serde_json::json!({"enum":s.regions})))? as u32;
            let prims: Vec<Prim> = s.prims.iter().zip(s.prim_region).filter(|(_, r)| **r == region).map(|(p, _)| p.clone()).collect();
            let host = Host { prims, step: 0.5 * s.voxel };
            // From the root out to the skin, on the side the limb is.
            let tip = bones.iter().find(|c| c.parent.as_deref() == Some(&me.name)).map(|c| c.position);
            let start = start(&host, me.position, tip.map(|t| sub(t, me.position))).ok_or_else(|| bad(format!("{root}/on"), format!("{} is not in or on {}", me.name, s.regions[region as usize]), v.get("on").cloned(), serde_json::json!({"description":"host surface contains or intersects root"})))?;
            let normal = host.out(start);
            let way = { let w = flip(along.0); sub(w, scale(normal, dot(w, normal))) };
            if len(way) < 0.2 { return Err(bad(format!("{root}/along/way"), "it points straight in or out of the skin there".into(), Some(serde_json::json!(len(way))), serde_json::json!({"type":"number","minimum":0.2}))); }
            let way = norm(way);
            let mut side = cross(way, normal);
            if let Some((w, _)) = across {
                let d = dot(flip(w), side);
                if d.abs() < 0.2 { return Err(bad(format!("{root}/across/way"), "it runs the same way as `along`, or straight out of the skin".into(), Some(serde_json::json!(d.abs())), serde_json::json!({"type":"number","minimum":0.2}))); }
                side = scale(side, d.signum());
            } else if suffix == "_R" { side = scale(side, -1.0); }
            let ranges = [along.1, across.map_or([0.0; 2], |a| a.1)];
            let span = ranges.iter().map(|r| r[1] - r[0]).fold(0.0, f64::max);
            let step = (span / 12.0).max(2.0 * s.voxel);
            // One row more at each end, which the curve needs.
            let rows = |[lo, hi]: [f64; 2]| -> Vec<f64> { let n = ((hi - lo) / step).ceil().max(1.0); let h = if hi > lo { (hi - lo) / n } else { step }; (-1..=n as i32 + 1).map(|k| lo + h * k as f64).collect() };
            let at = [rows(ranges[0]), rows(ranges[1])];
            let (places, _) = patch(&host, start, way, side, &at, ranges).map_err(|(key, got, sign, why)| bad(format!("{root}/{}/range", ["along", "across"][key]),
                format!("{} can go {:.3} that way over {}, not as far as asked: {why}", me.name, got, s.regions[region as usize]), Some(serde_json::json!(ranges[key])), if sign > 0.0 { serde_json::json!({"maximum":got,"description":"positive endpoint travel reaches this distance on host surface"}) } else { serde_json::json!({"minimum":-got,"description":"negative endpoint travel reaches this distance on host surface"}) }))?;
            let skin = crate::skin::skin_clay(&places.iter().flatten().map(|x| *x as f32).collect::<Vec<_>>(), &host.prims, &[], &index, s.falloff, s.voxel, 0.2 * s.voxel, None)?;
            let holds: Vec<Vec<(String, f64)>> = (0..places.len()).map(|i| (4 * i..4 * i + 4).filter(|k| skin.weight[*k] > 0.0).map(|k| (bones[skin.index[k] as usize].name.clone(), skin.weight[k] as f64)).collect()).collect();
            if let Some(own) = holds.iter().flatten().find(|h| above(place(&h.0).unwrap()).any(|x| x == b)) {
                return Err(bad(format!("{root}/on"), format!("{} moves with {}, so it can't be what that glides over", s.regions[region as usize], own.0), v.get("on").cloned(), serde_json::json!({"description":"host skin is not carried by gliding bone"})));
            }
            let far = ranges.iter().map(|r| r[1].max(-r[0])).fold(0.0f64, |a, b| a.hypot(b));
            let blend = match v.get("blend") { None => 3.0 * far, Some(b) => b.as_f64().filter(|b| b.is_finite() && *b > 0.0).ok_or_else(|| bad(format!("{root}/blend"), "blend is a distance above 0".into(), Some(b.clone()), serde_json::json!({"type":"number","exclusiveMinimum":0})))? };
            // The skin eases over the blend. Past this it would run over itself.
            if blend < 1.6 * far { return Err(bad(format!("{root}/blend"), format!("{blend} is too short for skin to follow {far:.3} without folding over"), Some(serde_json::json!(blend)), serde_json::json!({"type":"number","minimum":1.6*far}))); }
            let carrier = match me.name.strip_suffix("_L").map(|n| (n, "_L")).or_else(|| me.name.strip_suffix("_R").map(|n| (n, "_R"))) { Some((n, side)) => format!("{n}_glide{side}"), None => format!("{}_glide", me.name) };
            if place(&carrier).is_some() { return Err(bad(format!("{root}/bone"), format!("there is already a bone {carrier}"), Some(serde_json::json!(carrier)), serde_json::json!({"description":"unique generated carrier name"}))); }
            let g = Glide { name: format!("{name}{suffix}"), source_name:name.clone(), on: s.regions[region as usize].clone(), bone: me.name.clone(), carrier, range: ranges, blend, stay, at, places, holds, shapes: vec![], near: vec![] };
            check(&g, me.position).map_err(|m| bad(root.clone(), m, Some(v.clone()), serde_json::json!({"description":"resolved glide passes surface geometry constraints"})))?;
            out.push((g, b));
        }
    }
    // One that carries what another glides over goes first.
    let waits = |a: &(Glide, usize), b: &(Glide, usize)| a.0.holds.iter().flatten().any(|h| above(place(&h.0).unwrap()).any(|x| x == b.1)) || above(a.1).skip(1).any(|x| x == b.1);
    let mut order: Vec<Glide> = vec![];
    while !out.is_empty() {
        let Some(i) = (0..out.len()).find(|&i| (0..out.len()).all(|k| k == i || !waits(&out[i], &out[k]))) else {
            return Err(bad(format!("/rig/glides/{}", gb_core::diagnostic::pointer(&out[0].0.source_name)), "these glide over each other".into(), Some(serde_json::json!(out.iter().map(|o|&o.0.name).collect::<Vec<_>>())), serde_json::json!({"description":"acyclic glide dependencies"})));
        };
        order.push(out.remove(i).0);
    }
    for g in &order {
        let i = s.bones.iter().position(|b| b.name == g.bone).unwrap();
        let carrier = BoneSpec { name: g.carrier.clone(), parent: s.bones[i].parent.replace(g.carrier.clone()), position: s.bones[i].position, leaf: false };
        s.bones.insert(i, carrier);
    }
    Ok(order)
}

/// The skin nearest the root, on the side the limb goes.
fn start(host: &Host, root: V3, limb: Option<V3>) -> Option<V3> {
    let value = |p: V3| gb_clay::field::value(&host.prims, p);
    let deep = value(root);
    if !deep.is_finite() || deep >= gb_clay::field::OUTSIDE as f64 { return None; }
    if deep > 0.0 { return if deep < 8.0 * host.step { let mut p = root; for _ in 0..20 { p = sub(p, scale(host.out(p), value(p))); } host.onto(p) } else { None }; }
    // Straight out if that is where the limb goes, or else along the limb.
    let mut ways = vec![];
    for k in 0..200 { let a = (1.0 - 2.0 * (k as f64 + 0.5) / 200.0).acos(); let b = 2.399963 * k as f64; ways.push([a.sin() * b.cos(), a.cos(), a.sin() * b.sin()]); }
    let limb = limb.filter(|l| len(*l) > 1e-9).map(norm);
    let hit = |w: V3| { let mut t = 0.0; for _ in 0..400 { let d = value(add(root, scale(w, t))); if d > -0.05 * host.step { return Some(t); } t += (-d).max(0.05 * host.step); } None };
    let best = ways.into_iter().filter(|w| limb.is_none_or(|l| dot(l, *w) > 0.3)).filter_map(|w| hit(w).map(|t| (t, w))).min_by(|a, b| a.0.total_cmp(&b.0))?;
    host.onto(add(root, scale(best.1, best.0)))
}

/// Every place of the patch: along the path first, then across from each.
#[allow(clippy::type_complexity)]
fn patch(host: &Host, start: V3, way: V3, side: V3, at: &[Vec<f64>; 2], ranges: [[f64; 2]; 2]) -> std::result::Result<(Vec<V3>, usize), (usize, f64, f64, &'static str)> {
    // From 0 to each row in turn. The one outside the range may be a guess.
    let line = |from: V3, way: V3, at: &[f64], range: [f64; 2], keep: V3| -> std::result::Result<Vec<(V3, V3, V3)>, (f64, f64, &'static str)> {
        let mut out = vec![([0.0; 3], [0.0; 3], [0.0; 3]); at.len()];
        for sign in [1.0, -1.0] {
            let (mut p, mut w, mut k, mut gone) = (from, scale(way, sign), keep, 0.0);
            let mut order: Vec<usize> = (0..at.len()).filter(|i| at[*i] * sign > 0.0 || (at[*i] == 0.0 && sign > 0.0)).collect();
            order.sort_by(|a, b| at[*a].abs().total_cmp(&at[*b].abs()));
            for i in order {
                let far = at[i].abs() - gone;
                match host.walk(p, w, far) {
                    Ok((q, next)) => { let n = host.out(q); (p, w) = (q, next); k = norm(sub(k, scale(n, dot(k, n)))); }
                    Err(_) if at[i] < range[0] - 1e-9 || at[i] > range[1] + 1e-9 => p = add(p, scale(w, far)),
                    Err((got, why)) => return Err((gone + got, sign, why)),
                }
                gone = at[i].abs();
                out[i] = (p, scale(w, sign), k);
            }
        }
        Ok(out)
    };
    let spine = line(start, way, &at[0], ranges[0], side).map_err(|(d, sign, why)| (0, d, sign, why))?;
    let mut rows: Vec<Option<Vec<V3>>> = vec![];
    for (i, (p, _, k)) in spine.iter().enumerate() {
        let outside = i == 0 || i + 1 == spine.len();
        rows.push(match line(*p, *k, &at[1], ranges[1], [0.0, 1.0, 0.0]) { Ok(r) => Some(r.into_iter().map(|x| x.0).collect()), Err(_) if outside => None, Err((d, sign, why)) => return Err((1, d, sign, why)) });
    }
    let n = rows.len();
    for (i, a, b) in [(0, 1, 2), (n - 1, n - 2, n - 3)] {
        if rows[i].is_none() { let (Some(a), Some(b)) = (rows[a].clone(), rows[b].clone().or_else(|| rows[a].clone())) else { continue }; rows[i] = Some(a.iter().zip(&b).map(|(x, y)| add(*x, sub(*x, *y))).collect()); }
    }
    Ok((rows.into_iter().flatten().flatten().collect(), n))
}

/// The patch must not fold, and the root under it must go the same way as the skin.
fn check(g: &Glide, root: V3) -> std::result::Result<(), String> {
    let f0 = g.frame(&g.places, 0.0, 0.0).ok_or("the path has no width")?;
    let arm = f0.axes.map(|a| dot(a, sub(root, f0.at)));
    let [ru, rv] = g.range;
    let along = |r: [f64; 2], k: usize| r[0] + (r[1] - r[0]) * k as f64 / 16.0;
    let at = |u: f64, v: f64| g.frame(&g.places, u, v).map(|f| (add(f.at, add(add(scale(f.axes[0], arm[0]), scale(f.axes[1], arm[1])), scale(f.axes[2], arm[2]))), f));
    for i in 0..=16 { for j in 0..=16 {
        let (u, v) = (along(ru, i), along(rv, j));
        let here = at(u, v).ok_or_else(|| format!("the surface folds {u:.3} along"))?;
        for (r, x, y, name) in [(ru, along(ru, i + 1), v, "along"), (rv, u, along(rv, j + 1), "across")] {
            let d = x - u + y - v;
            if d <= 0.0 || x > ru[1] + 1e-9 || y > rv[1] + 1e-9 { continue; }
            let next = at(x, y).ok_or_else(|| format!("the surface folds {x:.3} along"))?;
            let (skin, bone) = (sub(next.1.at, here.1.at), sub(next.0, here.0));
            let _ = r;
            let normal_dot = dot(next.1.axes[1], here.1.axes[1]);
            if normal_dot < 0.7 { return Err(format!("the surface turns too sharply {u:.3} along and {v:.3} across for a root to follow: adjacent normal dot {normal_dot:.6}, minimum 0.7")); }
            let projection = dot(bone, skin);
            let minimum = 0.1 * dot(skin, skin);
            if projection < minimum { return Err(format!("root movement projection onto skin movement is {projection:.6}, minimum {minimum:.6}, {name} the path at {u:.3} and {v:.3}")); }
        }
    } }
    Ok(())
}

/// The bones that hold the part a limb glides over.
fn hosted(lay: &crate::Layout, index: &HashMap<String, usize>, parents: &[Option<usize>], home: &[Option<usize>], g: &Glide) -> Vec<bool> {
    let mut host: Vec<bool> = home.iter().map(|h| h.is_some_and(|h| lay.regions[h] == g.on)).collect();
    for b in g.holds.iter().flatten().map(|h| index[&h.0]).chain(parents[index[&g.carrier]]) { host[b] = true; }
    host
}

/// Skin that a bone of the body held, and that a glide's extra bone holds in its place.
#[derive(Clone, Debug)]
pub struct Lent { pub vertex: u32, pub from: u16, pub to: u16, pub part: f32 }

/// Let the skin round each limb follow its glide: all of it at the limb, less with each
/// step over the surface, and none past the blend. Only what the host's own bones hold is
/// given over, and it runs out before it gets to another limb, so that one keeps its own skin.
/// Gives a row for each: how far the blend goes, and what is too near for it. Gives also what each
/// bone lent, as who holds the skin once a glide does says nothing of what it is grown to.
pub fn blend(lay: &crate::Layout, index: &HashMap<String, usize>, positions: &[f32], indices: &[u32], region: &[u32], skin_index: &mut [u16], skin_weight: &mut [f32], rim: f64) -> (Value, Vec<Lent>) {
    let glides = &lay.glides;
    if glides.is_empty() || positions.is_empty() { return (Value::Null, vec![]); }
    let parents: Vec<Option<usize>> = lay.bones.iter().map(|b| b.parent.as_ref().map(|p| index[p])).collect();
    let under = |b: usize, top: usize| std::iter::successors(Some(b), |&b| parents[b]).any(|b| b == top);
    let round = crate::skin::neighbours(positions.len() / 3, indices);
    let at = |v: usize| [0, 1, 2].map(|k| positions[3 * v + k] as f64);
    let n = round.len();
    // A bone belongs to the part of the body that most of its skin is on.
    let mut hold = vec![vec![0.0f64; lay.regions.len()]; parents.len()];
    for v in 0..n { for k in 4 * v..4 * v + 4 { hold[skin_index[k] as usize][region[v] as usize] += skin_weight[k] as f64; } }
    let home: Vec<Option<usize>> = hold.iter().map(|h| h.iter().position(|w| *w > 0.5 * h.iter().sum::<f64>())).collect();
    let gliding: Vec<bool> = (0..parents.len()).map(|b| glides.iter().any(|g| under(b, index[&g.bone]))).collect();
    let leads = |v: usize, skin_index: &[u16], skin_weight: &[f32]| (4 * v..4 * v + 4).max_by(|a, b| skin_weight[*a].total_cmp(&skin_weight[*b])).map(|k| skin_index[k] as usize).unwrap();
    // How far each vertex is from any of these, over the surface.
    let spread = |from: &dyn Fn(usize) -> bool, most: f64| {
        let mut far = vec![(f64::INFINITY, usize::MAX); n];
        let mut next = BinaryHeap::new();
        for v in (0..n).filter(|v| from(*v)) { far[v] = (0.0, v); next.push((std::cmp::Reverse(0u64), v)); }
        // Distances in millionths, which can be ordered.
        while let Some((std::cmp::Reverse(d), v)) = next.pop() {
            if d as f64 * 1e-6 > far[v].0 + 1e-6 { continue; }
            for &w in &round[v] {
                let to = far[v].0 + len(sub(at(w), at(v)));
                if to < most && to < far[w].0 - 1e-6 { far[w] = (to, far[v].1); next.push((std::cmp::Reverse((to * 1e6) as u64), w)); }
            }
        }
        far
    };
    let foreign: Vec<bool> = { let hosts: Vec<Vec<bool>> = glides.iter().map(|g| hosted(lay, index, &parents, &home, g)).collect(); (0..n * glides.len()).map(|i| { let b = leads(i % n, skin_index, skin_weight); !hosts[i / n][b] && !gliding[b] }).collect() };
    let far: Vec<Vec<(f64, usize)>> = glides.iter().map(|g| { let own = index[&g.bone]; spread(&|v| (4 * v..4 * v + 4).filter(|k| under(skin_index[*k] as usize, own)).map(|k| skin_weight[k]).sum::<f32>() >= 0.5, 2.0 * g.blend) }).collect();
    let mut rows = serde_json::Map::new();
    // How much of the host's hold on each vertex goes to each glide: all at the limb, none at
    // whatever else holds the skin, and in between by how near each of the two is. The skin
    // then gives as evenly as it can: an ease would be half as steep again in the middle.
    // Between two limbs that glide it is all theirs.
    let all: Vec<(usize, Vec<bool>, Vec<f64>)> = glides.iter().enumerate().map(|(i, g)| {
        let mut row = json!({"blend": round_dp(g.blend, 4)});
        let foreign = &foreign[i * n..(i + 1) * n];
        if let Some(v) = (0..n).filter(|v| foreign[*v]).min_by(|a, b| far[i][*a].0.total_cmp(&far[i][*b].0)).filter(|v| far[i][*v].0 < g.blend) {
            let gap = far[i][v].0;
            (row["blend"], row["gap"], row["stopsAt"]) = (json!(round_dp(gap, 4)), json!(round_dp(gap, 4)), json!(lay.bones[leads(v, skin_index, skin_weight)].name));
            // Skin that has to ease off in less than this runs over itself.
            if gap < 1.6 * g.reach() { row["needs"] = json!(round_dp(1.6 * g.reach(), 4)); }
        }
        // Two that nearly meet share all of the skin between them, so that it goes along whole
        // when both go the same way, and the rim over which their own weights run out gives too.
        // With more room each has done by half way, and leaves the far side of the body alone.
        let mut others: Vec<(usize, f64)> = vec![];
        for (o, other) in far.iter().enumerate().filter(|o| o.0 != i) {
            let gap = (0..n).filter(|v| other[*v].0 == 0.0).map(|v| far[i][v].0).fold(f64::INFINITY, f64::min);
            if gap < 2.0 * g.blend { row["beside"][&glides[o].bone] = json!(round_dp(gap, 4)); }
            others.push((o, clamp(2.0 - 2.0 * gap / g.blend.max(glides[o].blend).max(1e-12), 0.0, 1.0)));
        }
        rows.insert(g.bone.clone(), row);
        let still = |v: usize| foreign[v] || far.iter().enumerate().all(|(o, f)| f[v].0 >= glides[o].blend || (o != i && others.iter().any(|x| x.0 == o && x.1 == 0.0)));
        let near = spread(&still, 2.0 * g.blend);
        let share: Vec<f64> = (0..n).map(|v| { 
            let d = far[i][v].0;
            if !d.is_finite() || near[v].0 == 0.0 { return 0.0; }
            let alone = if near[v].0.is_finite() { near[v].0 / (d + near[v].0) } else { 1.0 };
            others.iter().filter(|(o, _)| far[*o][v].0.is_finite()).map(|(o, close)| {
                let (to, rim) = (far[*o][v].0, close * rim);
                close * (to + rim) / (d + to + 2.0 * rim).max(1e-12) + (1.0 - close) * (1.0 - 2.0 * d / (d + to).max(1e-12)).max(0.0)
            }).fold(alone, f64::min)
        }).collect();
        (index[&g.carrier], hosted(lay, index, &parents, &home, g), share)
    }).collect();
    let mut lent = vec![];
    for v in 0..n {
        if all.iter().all(|g| g.2[v] == 0.0) { continue; }
        let mut held: Vec<(usize, f64)> = vec![];
        let mut put = |b: usize, w: f64| if w > 0.0 { match held.iter_mut().find(|h| h.0 == b) { Some(h) => h.1 += w, None => held.push((b, w)) } };
        for k in 4 * v..4 * v + 4 {
            let (b, w) = (skin_index[k] as usize, skin_weight[k] as f64);
            let shares: Vec<(usize, f64)> = all.iter().filter(|g| g.1[b] && g.2[v] > 0.0).map(|g| (g.0, g.2[v])).collect();
            // Where two meet, neither comes first.
            let total: f64 = shares.iter().map(|s| s.1).sum();
            let left = 1.0 - total.min(1.0);
            put(b, w * left);
            for (c, s) in shares {
                let part = w * (1.0 - left) * s / total;
                if part > 0.0 { lent.push(Lent { vertex: v as u32, from: b as u16, to: c as u16, part: part as f32 }); }
                put(c, part);
            }
        }
        held.sort_by(|a, b| b.1.total_cmp(&a.1));
        held.truncate(crate::MAX_INFLUENCES);
        let total: f64 = held.iter().map(|h| h.1).sum();
        for k in 0..4 { let (b, w) = held.get(k).copied().unwrap_or((0, 0.0)); skin_index[4 * v + k] = b as u16; skin_weight[4 * v + k] = (w / total) as f32; }
    }
    (Value::Object(rows), lent)
}

/// Where the shapes move each place: as the skin of the part it goes over near it, on the
/// same side. No other part's skin counts, however near. The report says when there is none,
/// and when loose skin there will swing away from the root.
pub fn shapes(asset: &mut crate::Asset) {
    if (asset.shapes.is_empty() && asset.layout.loose.is_empty() && asset.layout.soft.is_empty()) || asset.layout.glides.is_empty() || asset.positions.is_empty() { return; }
    let v3 = |a: &[f32], v: usize| [0, 1, 2].map(|k| a[3 * v + k] as f64);
    let mut done = vec![];
    for g in &asset.layout.glides {
        let host = asset.regions.iter().position(|r| *r == g.on).map(|r| r as u32);
        let clay = asset.mesh_start.first().copied().unwrap_or(asset.vertex_count());
        let skin: Vec<usize> = (0..clay).filter(|v| Some(asset.region[*v]) == host).collect();
        let n = g.at[1].len();
        let near: Vec<Vec<(usize, f64)>> = (0..g.places.len()).map(|i| {
            let p = add(g.places[i], [0.0, asset.ground, 0.0]);
            let out = g.frame(&g.places, g.at[0][i / n].clamp(g.range[0][0], g.range[0][1]), g.at[1][i % n].clamp(g.range[1][0], g.range[1][1])).map(|f| f.axes[1]);
            // Which of the two sides the axes call out.
            let up = out.map(|o| { let q = v3(&asset.normals, *skin.iter().min_by(|a, b| len(sub(v3(&asset.positions, **a), p)).total_cmp(&len(sub(v3(&asset.positions, **b), p)))).unwrap_or(&0)); if dot(o, q) < 0.0 { scale(o, -1.0) } else { o } });
            let mut all: Vec<(usize, f64)> = skin.iter().filter(|v| up.is_none_or(|o| dot(o, v3(&asset.normals, **v)) > 0.3)).map(|&v| (v, len(sub(v3(&asset.positions, v), p)))).collect();
            all.sort_by(|a, b| a.1.total_cmp(&b.1));
            all.truncate(12);
            // Nearest first, evening out to nothing at the last.
            let last = all.last().map_or(1.0, |x| x.1).max(1e-9);
            let w: Vec<f64> = all.iter().map(|x| ((last - x.1) / (last * x.1.max(1e-6))).powi(2)).collect();
            let total: f64 = w.iter().sum();
            all.iter().zip(w).filter(|x| x.1 > 0.0).map(|(x, w)| (x.0, w / total)).collect()
        }).collect();
        if near.iter().any(Vec::is_empty) { asset.report["glides"][&g.bone]["noSkinUnder"] = json!(true); }
        let swings = |v: usize| (4 * v..4 * v + 4).filter(|k| asset.skin_weight[*k] > 0.1).find_map(|k| { let b = &asset.bones[asset.skin_index[k] as usize].name; asset.layout.loose.iter().find(|l| *b == l.bone).map(|l| l.name.clone()) });
        if let Some(l) = near.iter().flatten().find_map(|(v, _)| swings(*v)) { asset.report["glides"][&g.bone]["overLoose"] = json!(l); }
        // A mend puts skin right round a bent joint, so the joint itself doesn't go with it.
        let still = |name: &str| asset.layout.shapes.iter().any(|s| s.name == name && s.mends.as_ref() == Some(&g.bone));
        done.push((asset.shapes.iter().map(|s| if still(&s.name) { vec![[0.0; 3]; near.len()] } else { moved(&near, s) }).collect(), near));
    }
    for (g, s) in asset.layout.glides.iter_mut().zip(done) { (g.shapes, g.near) = s; }
}

/// Where a shape moves places that go by the skin near them.
pub fn moved(near: &[Vec<(usize, f64)>], s: &crate::asset::Shape) -> Vec<V3> { near.iter().map(|n| n.iter().fold([0.0; 3], |m, (v, w)| add(m, scale(s.moves[*v].map(|x| x as f64), *w)))).collect() }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_curve_through_the_rows_meets_each_and_is_exact_on_a_line() {
        let at = [-0.5, 0.0, 0.5, 1.0, 1.5];
        for x in [0.0, 0.2, 0.5, 0.77, 1.0] {
            let s = shares(&at, x);
            let f = |g: &dyn Fn(f64) -> f64| (s.iter().map(|(i, w, _)| g(at[*i]) * w).sum::<f64>(), s.iter().map(|(i, _, d)| g(at[*i]) * d).sum::<f64>());
            let (a, b) = f(&|x| 3.0 * x - 1.0);
            assert!((a - (3.0 * x - 1.0)).abs() < 1e-12 && (b - 3.0).abs() < 1e-12, "{x} {a} {b}");
            let (one, none) = f(&|_| 1.0);
            assert!((one - 1.0).abs() < 1e-12 && none.abs() < 1e-12);
        }
    }

    #[test]
    fn it_walks_over_a_ball_as_far_as_asked_and_stops_at_an_edge() {
        let round = Host { prims: vec![Prim::ellipsoid([0.0; 3], [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], [0.5; 3])], step: 0.01 };
        let (p, _) = round.walk([0.5, 0.0, 0.0], [0.0, 0.0, 1.0], 0.5).unwrap();
        // One radius of the way round is one radian.
        assert!(len(sub(p, [0.5 * 1f64.cos(), 0.0, 0.5 * 1f64.sin()])) < 1e-3, "{p:?}");
        let thin = Host { prims: vec![Prim::ellipsoid([0.0; 3], [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], [0.02, 0.5, 0.5])], step: 0.01 };
        let (got, _) = thin.walk([0.02, 0.0, 0.0], [0.0, 0.0, 1.0], 1.0).unwrap_err();
        assert!((0.35..0.52).contains(&got), "{got}");
    }
}
