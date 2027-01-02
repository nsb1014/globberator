//! Anchors: points that features hang from, in joint, station, socket or
//! surface coordinates, with a local offset and an explicit side.
//!
//! ```json
//! {"joint": "fin_a", "at": [0, 0, 0.01]}
//! {"station": "mid", "at": [0.1, 0.05, 0]}
//! {"socket": "keel_tip"}
//! {"surface": "sail", "from": {"joint": "crest"}}
//! ```
//!
//! - `joint` names an authored joint (by id) or any bone. `at` is in the
//!   joint's local axes: an authored joint's own frame, a trunk bone's
//!   transported frame, world axes otherwise. In every frame a right copy
//!   mirrors x, so the right anchor is the left's local mirror.
//! - `station` names a trunk station; `at` is (lateral, up, forward) in its
//!   transported frame, the lateral mirrored on the right. The anchor skins
//!   to the trunk's weights there.
//! - `socket` names a core or authored-joint socket; `at` is in a frame whose
//!   z is the socket normal, x mirrored on the right.
//! - `surface` names a part, limb or authored tree (or `body`) laid out
//!   before this feature, and projects the `from` anchor onto that surface.
//!   It skins to the clay that owns the surface point.
//! - `side` (`L`, `R` or `center`) picks a side explicitly. Without it a
//!   name takes the feature's own side suffix where one exists, and a centred
//!   feature naming a paired joint is ambiguous.
//!
//! Anchors resolve against bones before any mesh is built, and the
//! structural support (`bone`, the transform parent) stays separate from the
//! skin influences (`weights`).
use crate::core_body::Socket;
use crate::layout::Trunk;
use crate::skeleton::Skeleton;
use anyhow::Result;
use gb_clay::{Owner, Prim};
use gb_core::diagnostic::Diagnostic;
use gb_core::{json, math::*, recipe::Spine};
use gb_parts::BoneSpec;
use serde::Serialize;
use serde_json::Value;

/// The keys an anchor object may carry.
use gb_core::field_fact::{keys as fact_keys, FieldAlias, FieldFact, FieldGroup};
pub const JOINT_FIELD: FieldFact = FieldFact::new("joint", "Authored joint ID or bone name. Authored tree uses joint axes; trunk uses transported axes; other bones use world axes.");
pub const STATION_FIELD: FieldFact = FieldFact::new("station", "Axial spine station name; transported local axes.");
pub const SOCKET_FIELD: FieldFact = FieldFact::new("socket", "Resolved socket name; Z follows socket normal, Y follows joint up (projected world up where possible for a core socket).");
const SURFACE_FIELD: FieldFact = FieldFact::new("surface", "Earlier resolved clay region UID or body; projects from another anchor onto the region and inherits its clay weights. Requires from; start nearer the surface if projection fails.");
pub const AT_FIELD: FieldFact = FieldFact::new("at", "Finite local [x,y,z] offset in recipe units; default zero. Right copy mirrors local X.");
pub const SIDE_FIELD: FieldFact = FieldFact::new("side", "L, R or center; omitted uses context side where applicable. Ambiguous unsided pairs are refused.");
const FROM_FIELD: FieldFact = FieldFact::new("from", "Source anchor for surface projection; required for surface and refused otherwise.");
const ANCHOR_FIELDS: [FieldFact; 7] = [JOINT_FIELD, STATION_FIELD, SOCKET_FIELD, SURFACE_FIELD, AT_FIELD, SIDE_FIELD, FROM_FIELD];
pub const FRAME_FIELDS: [FieldFact; 5] = [
    FieldFact::new("joint", "Authored joint ID or bone name. Authored tree uses joint axes; trunk uses transported axes; other bones use world axes. A paired frame resolves each side or uses a centered name."),
    STATION_FIELD,
    FieldFact::new("socket", "Resolved socket name; Z follows socket normal, Y follows joint up (projected world up where possible for a core socket). A paired frame resolves each side or uses a centered name."),
    AT_FIELD,
    FieldFact::new("side", "L, R or center; omitted uses context side where applicable. Ambiguous unsided pairs are refused. Explicit side is incompatible with a paired frame."),
];
pub const KEYS: &[&str] = &fact_keys(&ANCHOR_FIELDS);
const KINDS: [&str; 4] = [JOINT_FIELD.key, STATION_FIELD.key, SOCKET_FIELD.key, SURFACE_FIELD.key];
pub fn field_groups() -> Vec<FieldGroup> {
    vec![FieldGroup::new("parts.params.volume.anchors", &ANCHOR_FIELDS).rows()]
}
pub fn field_aliases() -> Vec<FieldAlias> {
    vec![FieldAlias::new("parts.params.membrane.rails", "parts.params.volume.anchors").row_depth(2),
         FieldAlias::new("parts.params.volume.anchors.from", "parts.params.volume.anchors")]
}

#[derive(Clone, Debug, Serialize)]
pub struct Anchor {
    pub kind: &'static str,
    /// What it names, resolved to its side (bone, station, socket or surface uid).
    pub target: String,
    pub point: V3,
    /// The local frame `at` is measured in: x, y, z in world space.
    pub axes: [V3; 3],
    /// Structural support: the bone the anchor rides on.
    pub bone: String,
    /// Skin influences at the anchor.
    pub weights: Vec<(String, f64)>,
    /// JSON Pointer of the anchor object.
    pub path: String,
}

pub struct Ctx<'a> {
    pub bones: &'a [BoneSpec],
    pub skeleton: &'a Skeleton,
    pub spine: Option<&'a Spine>,
    pub trunk: &'a Trunk,
    pub sockets: &'a [Socket],
    /// The clay of a surface laid out earlier (uid, side suffix).
    pub surface: &'a dyn Fn(&str, &str) -> Option<Vec<Prim>>,
}

const IDENTITY: [V3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn err(code: &'static str, id: &str, path: String, message: String, received: Option<Value>, allowed: Value) -> anyhow::Error {
    Diagnostic::error(code, id, path, message, received, allowed).into()
}

fn apply(axes: &[V3; 3], v: V3) -> V3 { add(add(scale(axes[0], v[0]), scale(axes[1], v[1])), scale(axes[2], v[2])) }

/// The surface uids an anchor depends on, through nested `from` anchors.
pub fn surfaces(v: &Value) -> Vec<String> {
    let mut out = vec![];
    let mut cur = Some(v);
    while let Some(a) = cur {
        if let Some(s) = json::s(a, "surface") { out.push(s.to_string()); }
        cur = a.get("from");
    }
    out
}

/// Every key, kind and value problem of an anchor object, before resolving it.
pub fn validate(v: &Value, path: &str, id: &str) -> Result<()> {
    let Some(o) = v.as_object() else {
        return Err(err("recipe.invalidField", id, path.into(), "an anchor is an object".into(), Some(v.clone()), serde_json::json!({"type":"object"})));
    };
    for k in o.keys() {
        if !KEYS.contains(&k.as_str()) {
            return Err(err("recipe.unknownField", id, format!("{path}/{}", gb_core::diagnostic::pointer(k)), format!("an anchor has no field {k:?}"),
                Some(serde_json::json!(k)), serde_json::json!({"enum":KEYS})));
        }
    }
    let kinds: Vec<&str> = KINDS.iter().copied().filter(|k| o.contains_key(*k)).collect();
    if kinds.len() != 1 {
        return Err(err("rig.invalidAnchor", id, path.into(), format!("an anchor names exactly one of joint, station, socket or surface (found {})", if kinds.is_empty() { "none".into() } else { kinds.join(", ") }),
            Some(v.clone()), crate::sculpt::one_of_fields(&KINDS)));
    }
    if let Some(at) = v.get("at") {
        if json::v3(at).filter(|p| at.as_array().is_some_and(|a| a.len() == 3) && p.iter().all(|x| x.is_finite())).is_none() {
            return Err(err("recipe.invalidField", id, format!("{path}/at"), "at must be [x, y, z]".into(), Some(at.clone()), crate::sculpt::vector_schema(3)));
        }
    }
    if let Some(side) = v.get("side") {
        if !matches!(side.as_str(), Some("L" | "R" | "center")) {
            return Err(err("recipe.invalidField", id, format!("{path}/side"), "side is L, R or center".into(), Some(side.clone()), serde_json::json!({"enum":["L","R","center"]})));
        }
    }
    if kinds[0] == "surface" {
        let from = v.get("from").ok_or_else(|| err("rig.invalidAnchor", id, format!("{path}/from"), "a surface anchor needs from: the anchor it projects".into(), None, serde_json::json!({"type":"object"})))?;
        validate(from, &format!("{path}/from"), id)?;
    } else if v.get("from").is_some() {
        return Err(err("rig.invalidAnchor", id, format!("{path}/from"), "only a surface anchor takes from".into(), v.get("from").cloned(), serde_json::json!({"not":{}})));
    }
    Ok(())
}

/// The name a feature on side `suffix` means by `name`.
fn sided(name: &str, suffix: &str, side: Option<&str>, exists: &dyn Fn(&str) -> bool) -> std::result::Result<String, &'static str> {
    if let Some(s) = side {
        let n = match s { "L" => format!("{name}_L"), "R" => format!("{name}_R"), _ => name.to_string() };
        return if exists(&n) { Ok(n) } else if exists(name) && s != "center" { Err("unknown") } else if exists(name) { Ok(name.into()) } else { Err("unknown") };
    }
    if !suffix.is_empty() && exists(&format!("{name}{suffix}")) { return Ok(format!("{name}{suffix}")); }
    if exists(name) { return Ok(name.into()); }
    if suffix.is_empty() && exists(&format!("{name}_L")) && exists(&format!("{name}_R")) { return Err("ambiguous"); }
    Err("unknown")
}

fn named(ctx: &Ctx, v: &Value, kind: &str, path: &str, id: &str, suffix: &str, exists: &dyn Fn(&str) -> bool, list: &dyn Fn() -> Vec<String>) -> Result<String> {
    let name = json::s(v, kind).unwrap_or("");
    let _ = ctx;
    sided(name, suffix, json::s(v, "side"), exists).map_err(|why| match why {
        "ambiguous" => err("rig.ambiguousAnchor", id, format!("{path}/{kind}"), format!("{name} is paired ({name}_L, {name}_R) and this feature is centred"),
            v.get(kind).cloned(), serde_json::json!({"description":"explicit side L or R or a mirrored feature context"})),
        _ => {
            let known = list();
            err("rig.unknownAnchor", id, format!("{path}/{kind}"), format!("no {kind} {name}{}", if suffix.is_empty() { String::new() } else { format!(" (side {suffix})") }),
                v.get(kind).cloned(), serde_json::json!({"enum":known}))
        }
    })
}

/// The frame a bone's anchors are measured in.
fn bone_axes(ctx: &Ctx, name: &str) -> [V3; 3] {
    if let Some(j) = ctx.skeleton.get(name) { return j.axes; }
    if let (Some(sp), Some(k)) = (ctx.spine, ctx.trunk.names.iter().position(|n| n == name)) {
        let f = sp.frame_at_arc(ctx.trunk.arcs[k]);
        return [f.lateral, f.up, f.tangent];
    }
    IDENTITY
}

/// A left-authored offset on side `suffix`: world-aligned frames mirror x on
/// the right, while an authored joint's mirrored copy already carries a
/// reflected frame.
fn offset(axes: &[V3; 3], at: V3, mirror_x: bool) -> V3 { apply(axes, [if mirror_x { -at[0] } else { at[0] }, at[1], at[2]]) }

fn dominant(w: &[(String, f64)]) -> String {
    w.iter().max_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).map(|(n, _)| n.clone()).unwrap_or_default()
}

/// Resolve one anchor for a feature on side `suffix` ("", "_L" or "_R").
pub fn resolve(ctx: &Ctx, v: &Value, path: &str, id: &str, suffix: &str) -> Result<Anchor> {
    validate(v, path, id)?;
    let at = json::v3k(v, "at").unwrap_or([0.0; 3]);
    let right = match json::s(v, "side") { Some("R") => true, Some(_) => false, None => suffix == "_R" };
    if v.get("joint").is_some() {
        let name = named(ctx, v, "joint", path, id, suffix, &|n| ctx.bones.iter().any(|b| b.name == n),
            &|| ctx.bones.iter().map(|b| b.name.clone()).collect())?;
        let b = ctx.bones.iter().find(|b| b.name == name).unwrap();
        let axes = bone_axes(ctx, &name);
        // A right copy mirrors local x in every frame: an authored joint's
        // right axes are its left's reflected with x negated, as a shared
        // frame's are.
        let point = add(b.position, offset(&axes, at, right));
        return Ok(Anchor { kind: "joint", target: name.clone(), point, axes, bone: name.clone(), weights: vec![(name, 1.0)], path: path.into() });
    }
    if let Some(st) = json::s(v, "station") {
        let sp = ctx.spine.ok_or_else(|| err("rig.unknownAnchor", id, format!("{path}/station"), "this recipe has no trunk stations".into(), Some(serde_json::json!(st)), serde_json::json!({"not":{}})))?;
        let arc = sp.arc_of(st).map_err(|_| err("rig.unknownAnchor", id, format!("{path}/station"), format!("no station {st}"),
            Some(serde_json::json!(st)), serde_json::json!({"description":"existing spine station id"})))?;
        let f = sp.frame_at_arc(arc);
        let axes = [f.lateral, f.up, f.tangent];
        let point = add(f.center, offset(&axes, at, right));
        let weights = (ctx.trunk.weights)(point);
        let bone = ctx.trunk.bone_at(arc).to_string();
        return Ok(Anchor { kind: "station", target: st.into(), point, axes, bone, weights, path: path.into() });
    }
    if v.get("socket").is_some() {
        let name = named(ctx, v, "socket", path, id, suffix, &|n| ctx.sockets.iter().any(|s| s.name == n),
            &|| ctx.sockets.iter().map(|s| s.name.clone()).collect())?;
        let s = ctx.sockets.iter().find(|s| s.name == name).unwrap();
        let z = norm(s.normal);
        // On an authored joint the frame is the socket's own resolved basis
        // (the joint's up, or its z when it faces along its up), so a right
        // socket's frame is its left's local mirror (x negated). A core
        // socket keeps world up.
        let up = s.up.filter(|u| len(*u) > 1e-6);
        let axes = match up {
            Some(u) => { let y = norm(u); [cross(y, z), y, z] }
            None => {
                let x0 = if cross([0.0, 1.0, 0.0], z).iter().all(|c| c.abs() < 1e-9) { [1.0, 0.0, 0.0] } else { norm(cross([0.0, 1.0, 0.0], z)) };
                [x0, cross(z, x0), z]
            }
        };
        let point = add(s.point, offset(&axes, at, right));
        return Ok(Anchor { kind: "socket", target: name, point, axes, bone: s.owner.clone(), weights: vec![(s.owner.clone(), 1.0)], path: path.into() });
    }
    // A surface: project the nested anchor onto the named clay.
    let host = json::s(v, "surface").unwrap();
    let from = resolve(ctx, &v["from"], &format!("{path}/from"), id, suffix)?;
    let side_suffix = match json::s(v, "side") { Some("L") => "_L", Some("R") => "_R", Some(_) => "", None => suffix };
    let prims = (ctx.surface)(host, side_suffix).or_else(|| (ctx.surface)(host, "")).filter(|p| !p.is_empty())
        .ok_or_else(|| err("rig.unknownAnchor", id, format!("{path}/surface"), format!("no surface {host} laid out before this feature"),
            Some(serde_json::json!(host)), serde_json::json!({"description":"surface with previously laid out clay"})))?;
    let sdf = |p: V3| prims.iter().filter(|q| !q.subtract).map(|q| q.sdf(p)).fold(f64::INFINITY, f64::min);
    let mut p = from.point;
    let h = 1e-5;
    for _ in 0..32 {
        let d = sdf(p);
        if d.abs() < 1e-7 { break; }
        let g = [0, 1, 2].map(|k| { let mut a = p; let mut b = p; a[k] += h; b[k] -= h; (sdf(a) - sdf(b)) / (2.0 * h) });
        let gl = len(g);
        if gl < 1e-12 { break; }
        p = sub(p, scale(g, d / (gl * gl)));
    }
    if sdf(p).abs() > 1e-4 || !p.iter().all(|c| c.is_finite()) {
        return Err(err("rig.unknownAnchor", id, format!("{path}/surface"), format!("could not project onto {host}'s surface"), Some(serde_json::json!({"surface":host,"from":from.point})), serde_json::json!({"description":"surface projection residual at most 1e-4 and finite position"})));
    }
    let owner = prims.iter().filter(|q| !q.subtract).min_by(|a, b| a.sdf(p).partial_cmp(&b.sdf(p)).unwrap()).unwrap();
    let weights = match &owner.owner { Owner::Bone(b) => vec![(b.clone(), 1.0)], Owner::Weights(f) => f(p), Owner::None => from.weights.clone() };
    let bone = dominant(&weights);
    Ok(Anchor { kind: "surface", target: host.into(), point: p, axes: from.axes, bone, weights, path: path.into() })
}
