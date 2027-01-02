//! `prims`: a part built from primitives listed in the recipe, with an
//! optional bone chain.
//!
//! ```json
//! {"uid": "ear", "part": "prims", "on": "head", "params": {
//!   "offset": [0.06, 0.12, 0], "pitch": -10, "yaw": 10, "roll": -12,
//!   "blend": 0.03,
//!   "chain": [[0, 0, 0], [0, 0.06, 0], [0, 0.13, 0]],
//!   "shapes": [
//!     {"type": "loft", "rings": [[0, 0, 0, 0.05, 0.015], [0, 0.07, 0, 0.035, 0.01], [0, 0.13, 0, 0.004, 0.004]]},
//!     {"type": "cone", "a": [0, 0, 0], "b": [0, 0.1, 0], "r": [0.02, 0.004]},
//!     {"type": "sweep", "path": [[0, 0, 0], [0, 0.1, 0], [0, 0.13, 0.06]], "r": [0.02, 0.004]},
//!     {"type": "ellipsoid", "center": [0, 0, 0], "radii": [0.02, 0.03, 0.01], "pitch": 0, "yaw": 0, "roll": 0},
//!     {"type": "mesh", "mesh": {"vertices": "...", "triangles": "..."}, "center": [0, 0, 0], "size": 1, "keep": false},
//!     {"type": "plate", "length": 0.1, "width": 0.05, "thickness": 0.003, "bend": 10, "cup": 20}
//!   ],
//!   "dynamics": {"freq": 3.5, "damping": 0.35}
//! }}
//! ```
//! Coordinates are in the part frame (x outward on the left side, y up,
//! z forward), rotated by pitch/yaw/roll and mirrored for the right side.
//! With a chain, bones are `uid`, `uid_1`, ... and a leaf `uid_end`; shapes
//! without a `bone` index are weighted smoothly along the chain.
//!
//! `"joint": true` gives a part without a chain one bone of its own, at its root.
//!
//! `slide` lets the whole part move along a line in the part frame, between two
//! distances from where it was built, and gives it a bone of its own:
//! `"slide": {"axis": [0, 0, 1], "range": [0, 0.12]}`.
//!
//! `hinges` adds moving pieces the built-in clips drive by role (a jaw, a
//! grip, a fin, a gill), and gives the part a bone of its own to hang them on:
//!
//! ```json
//! "hinges": {"jaw": {"pivot": [0, 0, 0.02], "axis": [1, 0, 0], "angle": 28, "role": "jaw"}},
//! "shapes": [{"type": "cone", "hinge": "jaw", "a": [0, 0, 0], "b": [0, -0.01, 0.1], "r": [0.02, 0.01]}]
//! ```
use crate::{mesh_shape::MeshShape, BoneSpec, PartOut};
use gb_clay::{Prim, Ring};
use gb_core::{json, math::*};
use serde_json::Value;
use std::sync::Arc;

fn rot_xyz(p: f64, y: f64, r: f64) -> impl Fn(V3) -> V3 {
    // Same convention as the blob part: pitch about x, then yaw about y; roll about z first.
    let (cp, sp, cy, sy, cr, sr) = (p.cos(), p.sin(), y.cos(), y.sin(), r.cos(), r.sin());
    move |v: V3| {
        let v = [v[0] * cr - v[1] * sr, v[0] * sr + v[1] * cr, v[2]];
        let a = [v[0], v[1] * cp + v[2] * sp, -v[1] * sp + v[2] * cp];
        [a[0] * cy + a[2] * sy, a[1], -a[0] * sy + a[2] * cy]
    }
}

/// Bone names for a chain of `n` joints (the last is the leaf).
pub fn chain_bone_names(uid: &str, suffix: &str, n: usize) -> Vec<String> {
    (0..n).map(|k| if k == 0 { format!("{uid}{suffix}") } else if k + 1 == n { format!("{uid}_end{suffix}") } else { format!("{uid}_{k}{suffix}") }).collect()
}

fn seg_dist(p: V3, a: V3, b: V3) -> f64 {
    let ab = sub(b, a);
    let t = clamp(dot(sub(p, a), ab) / dot(ab, ab).max(1e-12), 0.0, 1.0);
    len(sub(p, add(a, scale(ab, t))))
}

pub use gb_core::{PRIMS_PARAM_KEYS as PARAM_KEYS, PRIMS_SHAPE_KEYS as SHAPE_KEYS};

use gb_core::field_fact::{keys as fact_keys, FieldAlias, FieldFact, FieldGroup};
const HINGE_FIELDS: [FieldFact; 4] = [
    FieldFact::new("pivot", "Local [x,y,z] pivot, recipe units."),
    FieldFact::new("axis", "Nonzero local rotation axis [x,y,z], normalized."),
    FieldFact::new("angle", "Signed open angle in degrees, absolute value up to 180."),
    FieldFact::new("role", "jaw, grip, digit, fin, gill, spine, lure or eye; identifies function, does not animate by itself."),
];
pub const HINGE_KEYS: &[&str] = &fact_keys(&HINGE_FIELDS);
const SLIDE_FIELDS: [FieldFact; 2] = [
    FieldFact::new("axis", "Nonzero local [x,y,z] translation direction, normalized."),
    FieldFact::with_example("range", "[least,most] recipe-unit distances, least < most, containing 0 (bind).", r#"[-0.01,0.12]"#),
];
const SLIDE_KEYS: [&str; 2] = fact_keys(&SLIDE_FIELDS);
pub fn field_groups() -> Vec<FieldGroup> {
    vec![FieldGroup::new("parts.params.prims.hinges", &HINGE_FIELDS).named(),
         FieldGroup::new("parts.params.prims.slide", &SLIDE_FIELDS)]
}
pub fn field_aliases() -> Vec<FieldAlias> {
    vec![FieldAlias::new("limbs.tip.params.prims.hinges", "parts.params.prims.hinges").named(),
         FieldAlias::new("limbs.tip.params.prims.slide", "parts.params.prims.slide")]
}
/// What drives a hinge: the clips' mouth (jaw), hand (grip, digit), stroke
/// (fin), breathing (gill), run (spine) and idle (lure, eye) signals.
pub const HINGE_ROLES: &[&str] = &["jaw", "grip", "digit", "fin", "gill", "spine", "lure", "eye"];

/// Whether a chainless part has a bone of its own: it asks for a `joint`, has
/// moving pieces or a motion capability that turns the whole part, or a caller
/// needs one (`_own`, internal).
pub fn owns_bone(params: &Value) -> bool {
    json::rows(params.get("chain").unwrap_or(&Value::Null)).is_empty()
        && (params["hinges"].as_object().is_some_and(|h| !h.is_empty()) || json::s(params, "cap").is_some() || params["joint"] == true || params["slide"].is_object() || params["_own"] == true)
}

/// Reject misspelt keys and malformed vectors instead of silently using defaults.
fn validate(uid: &str, params: &Value) -> Result<(), anyhow::Error> {
    let o = params.as_object().ok_or_else(|| anyhow::anyhow!("part {uid}: params must be an object"))?;
    for k in o.keys() {
        if !PARAM_KEYS.contains(&k.as_str()) { anyhow::bail!("part {uid}: unknown param \"{k}\" (valid: {})", PARAM_KEYS.join(", ")); }
    }
    let vec3 = |v: &Value, what: &str| -> Result<(), anyhow::Error> {
        if json::nums(v).len() != 3 || v.as_array().map_or(true, |a| a.len() != 3) { anyhow::bail!("part {uid}: {what} must be a 3-vector [x, y, z], got {v}"); }
        Ok(())
    };
    if let Some(v) = o.get("offset") { vec3(v, "offset")?; }
    if let Some(v) = o.get("joint") {
        if !v.is_boolean() { anyhow::bail!("part {uid}: joint must be true or false"); }
        if v == true && !json::rows(o.get("chain").unwrap_or(&Value::Null)).is_empty() { anyhow::bail!("part {uid}: a chain already gives the part joints; joint=true and a nonempty chain are incompatible"); }
    }
    if let Some(s) = o.get("slide") {
        let fields = s.as_object().ok_or_else(|| anyhow::anyhow!("part {uid}: slide must be {{axis, range}}"))?;
        for k in fields.keys() { if !SLIDE_KEYS.contains(&k.as_str()) { anyhow::bail!("part {uid}: slide has unknown key \"{k}\" (valid: axis, range)"); } }
        vec3(&s["axis"], "slide.axis")?;
        if len(json::v3k(s, "axis").unwrap()) < 1e-9 { anyhow::bail!("part {uid}: slide.axis has no direction"); }
        let r = json::nums(&s["range"]);
        if !(r.len() == 2 && r[0] < r[1] && r[0] <= 0.0 && r[1] >= 0.0) { return Err(gb_core::diagnostic::Diagnostic::error("prims.slideRange",uid,"/params/slide/range","slide travel endpoints must be ordered with zero in the interval",s.get("range").cloned(),serde_json::json!({"type":"array","minItems":2,"maxItems":2,"prefixItems":[{"type":"number","maximum":0},{"type":"number","minimum":0}],"relation":"first < second"})).into()); }
    }
    if let Some(c) = o.get("contacts") {
        let c = c.as_object().ok_or_else(|| anyhow::anyhow!("part {uid}: contacts must be {{name: [x, y, z]}}"))?;
        for (k, v) in c { vec3(v, &format!("contacts.{k}"))?; }
    }
    if let Some(h) = o.get("hinges") {
        let h = h.as_object().ok_or_else(|| anyhow::anyhow!("part {uid}: hinges must be {{name: {{pivot, axis, angle, role}}}}"))?;
        for (name, v) in h {
            let fields = v.as_object().ok_or_else(|| anyhow::anyhow!("part {uid}: hinges.{name} must be {{pivot, axis, angle, role}}"))?;
            if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric()) { anyhow::bail!("part {uid}: hinge name \"{name}\" must be letters and digits"); }
            for k in fields.keys() { if !HINGE_KEYS.contains(&k.as_str()) { anyhow::bail!("part {uid}: hinges.{name} has unknown key \"{k}\" (valid: {})", HINGE_KEYS.join(", ")); } }
            vec3(&v["pivot"], &format!("hinges.{name}.pivot"))?;
            vec3(&v["axis"], &format!("hinges.{name}.axis"))?;
            if len(json::v3k(v, "axis").unwrap()) < 1e-9 { anyhow::bail!("part {uid}: hinges.{name}.axis has no direction"); }
            if !v["angle"].as_f64().is_some_and(|a| a.is_finite() && a.abs() <= 180.0) { anyhow::bail!("part {uid}: hinges.{name}.angle must be the open angle in degrees, up to 180"); }
            if !json::s(v, "role").is_some_and(|r| HINGE_ROLES.contains(&r)) { anyhow::bail!("part {uid}: hinges.{name}.role must be one of {}", HINGE_ROLES.join(", ")); }
        }
    }
    for (si, sh) in o.get("shapes").and_then(Value::as_array).into_iter().flatten().enumerate() {
        let so = sh.as_object().ok_or_else(|| anyhow::anyhow!("part {uid} shape {si}: must be an object"))?;
        if let Some(name) = so.get("hinge") {
            if !name.as_str().is_some_and(|n| o.get("hinges").is_some_and(|h| h.get(n).is_some())) { anyhow::bail!("part {uid} shape {si}: hinge {name} is not in params.hinges"); }
            if so.contains_key("bone") { anyhow::bail!("part {uid} shape {si}: give either hinge or bone"); }
        }
        let plate = json::s(sh, "type") == Some("plate");
        for (k, v) in so {
            if !plate && crate::plate::PLATE_KEYS.contains(&k.as_str()) { anyhow::bail!("part {uid} shape {si}: only a plate has {k}"); }
            if json::s(sh, "type") != Some("sweep") && crate::sweep::SWEEP_KEYS.contains(&k.as_str()) { return Err(shape_diagnostic("prims.sweepOnlyField",uid,si,k,format!("only a sweep has {k}"),Some(v.clone()),serde_json::json!({"requiresType":"sweep"}))); }
            if plate && ["subtract", "intersect", "blend", "keep", "size"].contains(&k.as_str()) {return Err(shape_diagnostic("prims.plateField",uid,si,k,format!("a plate keeps its own surface; field {k} is unsupported"),Some(v.clone()),serde_json::json!({"not":{}})));}
            if !SHAPE_KEYS.contains(&k.as_str()) { anyhow::bail!("part {uid} shape {si}: unknown key \"{k}\" (valid: {})", SHAPE_KEYS.join(", ")); }
            if ["subtract", "intersect"].contains(&k.as_str()) && !v.is_boolean() {return Err(shape_diagnostic("prims.booleanField",uid,si,k,format!("{k} is true or false; received {v}"),Some(v.clone()),serde_json::json!({"type":"boolean"})));}
            if k == "intersect" && v == true {
                if si==0 {return Err(shape_diagnostic("prims.intersectPredecessor",uid,si,k,"an intersect shape needs a solid shape before it; no preceding shape".into(),Some(v.clone()),serde_json::json!({"const":false})));}
                let excluded:Vec<_>=["subtract","keep","bone","hinge","tone"].into_iter().filter(|field|so.contains_key(*field)).collect();
                if !excluded.is_empty(){return Err(shape_diagnostic("prims.intersectFields",uid,si,k,format!("an intersect shape excludes these present fields: {}",excluded.join(", ")),Some(serde_json::json!(excluded)),serde_json::json!({"type":"array","maxItems":0})));}
            }
            if ["center", "radii", "a", "b", "across"].contains(&k.as_str()) { vec3(v, &format!("shape {si} {k}"))?; }
        }
    }
    Ok(())
}

fn shape_diagnostic(code:&'static str,uid:&str,si:usize,key:&str,message:String,received:Option<Value>,allowed:Value)->anyhow::Error{
    // The part compiler receives one part's params and its uid, not the
    // containing recipe array index. The path is relative to that part.
    gb_core::diagnostic::Diagnostic::error(code,uid,format!("/params/shapes/{si}/{}",gb_core::diagnostic::pointer(key)),message,received,allowed).into()
}
pub fn prims(uid: &str, side: f64, suffix: &str, origin: V3, host_bone: &str, params: &Value, cell: f64) -> Result<PartOut, anyhow::Error> {
    validate(uid, params)?;
    let o = json::v3k(params, "offset").unwrap_or([0.0; 3]);
    let own_turn = rot_xyz(json::f_or(params, "pitch", 0.0) * D2R, json::f_or(params, "yaw", 0.0) * D2R, json::f_or(params, "roll", 0.0) * D2R);
    // `_frame` (internal): a tip's x, y and z, which carry everything the part places.
    let frame = params.get("_frame").map(|f| [0, 1, 2].map(|k| json::v3(&f[k]).unwrap_or([0.0; 3])));
    let turn = |v: V3| frame.map_or(v, |[x, y, z]| add(add(scale(x, v[0]), scale(y, v[1])), scale(z, v[2])));
    let (o, rot) = (turn(o), |v: V3| turn(own_turn(v)));
    // Left-side world point, then mirror x for the right side.
    let world = |p: V3| { let w = add(o, rot(p)); add(origin, [w[0] * side, w[1], w[2]]) };
    let wdir = |d: V3| { let w = rot(d); norm([w[0] * side, w[1], w[2]]) };
    let blend = json::f(params, "blend", 0.03);
    let tone = json::fo(params, "tone");
    let tag = json::s(params, "tag").map(str::to_string).unwrap_or_else(|| uid.to_string());

    let chain: Vec<V3> = json::rows(params.get("chain").unwrap_or(&Value::Null)).iter().map(|r| world([r[0], r[1], r[2]])).collect();
    if chain.len() == 1 { anyhow::bail!("part {uid}: a chain needs at least two joints (the last is the leaf)"); }
    // `_bones` (internal): weight along an existing chain (a limb's own bones) and add none.
    let given: Option<Vec<String>> = params.get("_bones").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect());
    let names = given.clone().unwrap_or_else(|| chain_bone_names(uid, suffix, chain.len()));
    let mut out = PartOut::default();
    for (k, p) in chain.iter().enumerate().filter(|_| given.is_none()) {
        let parent = if k == 0 { host_bone.to_string() } else { names[k - 1].clone() };
        let mut b = BoneSpec::new(&names[k], Some(&parent), *p);
        b.leaf = k + 1 == chain.len();
        out.bones.push(b);
    }
    // The part's own bone: the chain's root, or one made for its moving pieces.
    let own = if !chain.is_empty() { None } else if owns_bone(params) && given.is_none() {
        let name = format!("{uid}{suffix}");
        out.bones.push(BoneSpec::new(&name, Some(host_bone), world([0.0; 3])));
        Some(name)
    } else { None };
    let base = own.clone().or_else(|| names.first().filter(|_| !chain.is_empty()).cloned()).unwrap_or_else(|| host_bone.to_string());
    let mut hinges = vec![];
    for (name, h) in params["hinges"].as_object().into_iter().flatten() {
        if given.is_some() { anyhow::bail!("part {uid}: hinges belong to a part or a tip, not to a limb's own shapes"); }
        let bone = format!("{uid}_{name}{suffix}");
        if out.bones.iter().any(|b| b.name == bone) { anyhow::bail!("part {uid}: hinge {name} would repeat bone {bone}; rename it"); }
        out.bones.push(BoneSpec::new(&bone, Some(&base), world(json::v3k(h, "pivot").unwrap())));
        hinges.push(serde_json::json!({"bone": bone, "axis": norm(json::v3k(h, "axis").unwrap()), "angle": h["angle"], "role": h["role"]}));
    }
    if given.is_some() && params["slide"].is_object() { anyhow::bail!("part {uid}: slide belongs to a part, not to a limb's own shapes"); }
    if own.is_some() || !hinges.is_empty() || params["slide"].is_object() {
        // The part frame's columns, mirrored on the right, in which hinge axes are read.
        let frame = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|e| { let v = rot(e); [v[0] * side, v[1], v[2]] });
        out.anim = Some(serde_json::json!({"cap": params["cap"], "frame": frame, "mirrored": side < 0.0, "hinges": hinges, "part": "prims"}));
        if let Some(s) = params.get("slide") { out.anim.as_mut().unwrap()["slide"] = serde_json::json!({"axis": norm(json::v3k(s, "axis").unwrap()), "range": s["range"]}); }
    }
    // Smooth weights along the chain: each segment belongs to its start bone.
    let segs: Vec<(V3, V3, String, f64)> = chain.windows(2).enumerate().map(|(k, w)| (w[0], w[1], names[k].clone(), len(sub(w[1], w[0])))).collect();
    let chain_weights: Option<gb_clay::BoneWeights> = if segs.is_empty() { None } else {
        let segs = segs.clone();
        Some(Arc::new(move |p: V3| {
            let ds: Vec<f64> = segs.iter().map(|(a, b, _, _)| seg_dist(p, *a, *b)).collect();
            let dmin = ds.iter().cloned().fold(f64::INFINITY, f64::min);
            let mut w: Vec<(String, f64)> = segs.iter().zip(&ds).map(|((_, _, n, l), d)| (n.clone(), (-(d - dmin) / (0.25 * l).max(1e-4)).exp())).filter(|(_, w)| *w > 1e-3).collect();
            let t: f64 = w.iter().map(|x| x.1).sum();
            for x in &mut w { x.1 /= t; }
            w
        }))
    };

    let shapes = params.get("shapes").and_then(Value::as_array).cloned().unwrap_or_default();
    if shapes.is_empty() { anyhow::bail!("part {uid}: params.shapes is empty"); }
    for (si, s) in shapes.iter().enumerate() {
        let v3 = |k: &str| json::v3k(s, k).ok_or_else(|| anyhow::anyhow!("part {uid} shape {si}: needs {k}"));
        let mut prim = match json::s(s, "type").unwrap_or("") {
            "ellipsoid" => {
                let r2 = rot_xyz(json::f_or(s, "pitch", 0.0) * D2R, json::f_or(s, "yaw", 0.0) * D2R, json::f_or(s, "roll", 0.0) * D2R);
                let axes = [wdir(r2([1.0, 0.0, 0.0])), wdir(r2([0.0, 1.0, 0.0])), wdir(r2([0.0, 0.0, 1.0]))];
                Prim::ellipsoid(world(v3("center")?), axes, v3("radii")?)
            }
            "cone" => {
                let r = json::nums(s.get("r").unwrap_or(&Value::Null));
                if r.len() != 2 { anyhow::bail!("part {uid} shape {si}: cone needs r: [r1, r2]"); }
                Prim::round_cone(world(v3("a")?), world(v3("b")?), r[0], r[1])
            }
            "loft" => {
                // rings: [x, y, z, width, thickness]; width along `across` (default x).
                let rows = json::rows(s.get("rings").unwrap_or(&Value::Null));
                if rows.len() < 2 { anyhow::bail!("part {uid} shape {si}: loft needs two or more rings"); }
                let across = json::v3k(s, "across").unwrap_or([1.0, 0.0, 0.0]);
                let cs: Vec<V3> = rows.iter().map(|r| world([r[0], r[1], r[2]])).collect();
                let a0 = wdir(across);
                let local_across = norm(across);
                let mut rings = Vec::with_capacity(rows.len());
                for i in 0..rows.len() {
                    let lo = i.saturating_sub(1);
                    let hi = (i + 1).min(rows.len() - 1);
                    // Refuse a frame that cannot have width. Check the authored
                    // direction as well as the placed one (which may round to zero).
                    let local = sub([rows[hi][0], rows[hi][1], rows[hi][2]], [rows[lo][0], rows[lo][1], rows[lo][2]]);
                    let tangent = sub(cs[hi], cs[lo]);
                    let valid = |v: V3| { let l = len(v); l.is_finite() && l > 0.0 };
                    if !valid(local) || !valid(tangent) {
                        return Err(gb_core::diagnostic::Diagnostic::error("prims.loftTangent",uid,format!("/params/shapes/{si}/rings/{i}"),"loft tangent lengths must be finite and positive",Some(serde_json::json!({"authoredLength":len(local),"placedLength":len(tangent)})),serde_json::json!({"type":"object","properties":{"authoredLength":{"type":"number","exclusiveMinimum":0},"placedLength":{"type":"number","exclusiveMinimum":0}}})).into());
                    }
                    let n = norm(tangent);
                    let ln = norm(local);
                    let local_projected = sub(local_across, scale(ln, dot(local_across, ln)));
                    let projected = sub(a0, scale(n, dot(a0, n)));
                    let has_width = |v: V3| { let l = len(v); l.is_finite() && l > 1e-9 };
                    if !has_width(local_projected) || !has_width(projected) {
                        return Err(gb_core::diagnostic::Diagnostic::error("prims.loftAcross",uid,format!("/params/shapes/{si}/rings/{i}"),"loft projected across lengths must be finite and greater than 1e-9",Some(serde_json::json!({"authoredProjectedLength":len(local_projected),"placedProjectedLength":len(projected)})),serde_json::json!({"type":"object","properties":{"authoredProjectedLength":{"type":"number","exclusiveMinimum":1e-9},"placedProjectedLength":{"type":"number","exclusiveMinimum":1e-9}}})).into());
                    }
                    let a = norm(projected);
                    rings.push(Ring { c: cs[i], n, a, ra: rows[i][3].max(1e-4), b: cross(n, a), rb: rows[i][4].max(1e-4) });
                }
                Prim::loft(rings)
            }
            "sweep" => {
                let at = crate::sweep::stations_at(s,uid,&format!("/params/shapes/{si}"))?;
                let c = json::v3k(s, "center").unwrap_or([0.0; 3]);
                let r2 = rot_xyz(json::f_or(s, "pitch", 0.0) * D2R, json::f_or(s, "yaw", 0.0) * D2R, json::f_or(s, "roll", 0.0) * D2R);
                crate::sweep::solid(&at.into_iter().map(|(p, r)| (world(add(c, r2(p))), r)).collect::<Vec<_>>())
            }
            // A plate is stiff: it follows one bone, even beside a chain.
            "plate" => {
                let m = crate::plate::plate(s).map_err(|e| anyhow::anyhow!("part {uid} shape {si}: {e}"))?;
                let c = json::v3k(s, "center").unwrap_or([0.0; 3]);
                let r2 = rot_xyz(json::f_or(s, "pitch", 0.0) * D2R, json::f_or(s, "yaw", 0.0) * D2R, json::f_or(s, "roll", 0.0) * D2R);
                let bone = match (s.get("hinge"), s.get("bone").and_then(Value::as_u64)) {
                    (Some(_), _) => format!("{uid}_{}{suffix}", json::s(s, "hinge").unwrap()),
                    (None, Some(k)) => names.get(k as usize).ok_or_else(|| anyhow::anyhow!("part {uid} shape {si}: bone {k} is outside the chain"))?.clone(),
                    (None, None) => base.clone(),
                };
                out.meshes.push(crate::DirectMesh { positions: m.verts.iter().flat_map(|v| world(add(c, r2(*v)))).map(|x| x as f32).collect(),
                    indices: m.tris.iter().flat_map(|&[a, b, c]| if side < 0.0 { [a, c, b] } else { [a, b, c] }).collect(),
                    weights: vec![vec![(bone, 1.0)]; m.verts.len()], tone: json::fo(s, "tone").or(tone), tag: String::new(), up: Some(wdir(r2([0.0, 0.0, 1.0]))) });
                continue;
            }
            "mesh" => {
                let at = |e: anyhow::Error| anyhow::anyhow!("part {uid} shape {si}: {e}");
                let m = MeshShape::from_json(s.get("mesh").unwrap_or(&Value::Null)).map_err(at)?;
                let size = json::f(s, "size", 1.0);
                if !(size.is_finite() && size > 0.0) { anyhow::bail!("part {uid} shape {si}: size must be positive"); }
                let c = json::v3k(s, "center").unwrap_or([0.0; 3]);
                let r2 = rot_xyz(json::f_or(s, "pitch", 0.0) * D2R, json::f_or(s, "yaw", 0.0) * D2R, json::f_or(s, "roll", 0.0) * D2R);
                let verts: Vec<V3> = m.verts.iter().map(|v| world(add(c, r2(scale(*v, size))))).collect();
                if json::b(s, "keep") == Some(true) {
                    if json::b(s, "subtract") == Some(true) { anyhow::bail!("part {uid} shape {si}: a kept mesh cannot subtract (keep=true and subtract=true are incompatible)"); }
                    let weight = |p: V3| -> Result<Vec<(String, f64)>, anyhow::Error> { Ok(match (s.get("bone").and_then(Value::as_u64), &chain_weights) {
                        _ if s.get("hinge").is_some() => vec![(format!("{uid}_{}{suffix}", json::s(s, "hinge").unwrap()), 1.0)],
                        (Some(k), _) => vec![(names.get(k as usize).ok_or_else(|| anyhow::anyhow!("part {uid} shape {si}: bone {k} is outside the chain"))?.clone(), 1.0)],
                        (None, Some(w)) => w(p),
                        (None, None) => vec![(base.clone(), 1.0)],
                    }) };
                    let weights = verts.iter().map(|p| weight(*p)).collect::<Result<Vec<_>, _>>()?;
                    // Mirroring reverses the winding; keep the author's facing otherwise.
                    let indices = m.tris.iter().flat_map(|&[a, b, c]| if side < 0.0 { [a, c, b] } else { [a, b, c] }).collect();
                    out.meshes.push(crate::DirectMesh { positions: verts.iter().flatten().map(|&x| x as f32).collect(), indices, weights,
                        tone: json::fo(s, "tone").or(tone), tag: String::new(), up: Some(wdir(r2([0.0, 0.0, 1.0]))) });
                    continue;
                }
                let open = m.open_edges();
                if open > 0 { return Err(shape_diagnostic("prims.openMesh",uid,si,"mesh",format!("the mesh is not closed ({open} open edges); clay conversion requires a closed surface"),Some(serde_json::json!(open)),serde_json::json!({"const":0}))); }
                gb_clay::mesh_sdf::mesh_union(&verts, &m.bodies(), cell, json::f(s, "blend", blend))
                    .ok_or_else(|| anyhow::anyhow!("part {uid} shape {si}: the mesh is too large for this voxel size; reduce size or raise clay.voxel"))?
            }
            other => anyhow::bail!("part {uid} shape {si}: unknown type \"{other}\" (ellipsoid, cone, loft, sweep, mesh, plate)"),
        };
        if json::b(s, "intersect") == Some(true) {
            if !out.meshes.is_empty() {return Err(shape_diagnostic("prims.intersectSurface",uid,si,"intersect","a plate or kept mesh has its own surface, which an intersect shape cannot cut".into(),Some(serde_json::json!(true)),serde_json::json!({"const":false})));}
            if !out.primitives.iter().any(|p| !p.subtract) {return Err(shape_diagnostic("prims.intersectPredecessor",uid,si,"intersect","an intersect shape needs a solid shape before it; no preceding non-subtractive solid".into(),Some(serde_json::json!(true)),serde_json::json!({"const":false})));}
            out.primitives = Prim::within(std::mem::take(&mut out.primitives), &prim, json::f(s, "blend", 0.0));
            if out.primitives.last().unwrap().is_empty(cell) {return Err(shape_diagnostic("prims.emptyIntersection",uid,si,"intersect",format!("none of the shapes before it is inside it, so nothing is left at cell size {cell}"),Some(serde_json::json!({"cellSize":cell,"insideCount":0})),serde_json::json!({"type":"object","properties":{"insideCount":{"type":"integer","minimum":1}}})));}
            continue;
        }
        prim = prim.blend(json::f(s, "blend", blend)).tone(json::fo(s, "tone").or(tone)).tag(&tag);
        prim.subtract = json::b(s, "subtract") == Some(true);
        prim = match (s.get("bone").and_then(Value::as_u64), &chain_weights) {
            _ if s.get("hinge").is_some() => prim.bone(&format!("{uid}_{}{suffix}", json::s(s, "hinge").unwrap())),
            (Some(k), _) if (k as usize) < names.len() => prim.bone(&names[k as usize]),
            (Some(k), _) => anyhow::bail!("part {uid} shape {si}: bone {k} is outside the chain"),
            (None, Some(w)) => prim.weights(w.clone()),
            (None, None) => prim.bone(&base),
        };
        out.primitives.push(prim);
    }
    if let Some(c) = params.get("contacts").and_then(Value::as_object) {
        for (k, v) in c { if let Some(p) = json::v3(v) { out.contacts.push((k.clone(), world(p))); } }
    }
    Ok(out)
}
