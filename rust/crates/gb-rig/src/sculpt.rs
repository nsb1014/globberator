//! The sculpt stack: ordered, reviewable local edits to the clay field.
//!
//! ```json
//! "sculpt": {
//!   "protect": [{"membrane": "web"}],
//!   "ops": [{"id": "ridge", "op": "inflate", "frame": {"station": "mid"},
//!            "mask": {"curve": [[0.12, 0.05, -0.06], [0.12, 0.08, 0.06]]},
//!            "radius": 0.012, "falloff": 0.02, "strength": 0.008}]
//! }
//! ```
//!
//! Operations resolve in rest space once the layout is complete, against the
//! same anchors as volumes and membranes. Mask points, directions and offsets
//! are in the op's `frame`. A `pair` op is built on each side: its right copy
//! resolves the frame for the right side and mirrors local x the way an
//! anchor's `at` does, so it is the local mirror on a bent trunk.
//!
//! Field operations never read skin weights: those are computed after the
//! mesh. A `bone` or `region` filter selects the clay whose primitives that
//! bone or region owns at rest.
use crate::anchor::{self, Anchor, Ctx};
use anyhow::Result;
use gb_clay::sculpt::{Kind, Mask, Op};
use gb_clay::{Bounds, Owner, Prim};
use gb_core::diagnostic::{pointer, Diagnostic};
use gb_core::{json, math::*};
use serde::Serialize;
use serde_json::Value;

pub const KEYS: [&str; 2] = ["protect", "ops"];
pub const OP_KEYS: [&str; 19] = ["id", "op", "stage", "target", "frame", "mask", "falloff", "radius", "strength", "mirror",
    "seed", "enabled", "vector", "normal", "length", "iterations", "size", "note", "group"];
pub const OPS: [&str; 10] = ["inflate", "deflate", "smooth", "grab", "flatten", "bend", "twist", "taper", "noise", "envelope"];
const MASK_KINDS: [&str; 9] = ["sphere", "capsule", "curve", "plane", "region", "bone", "union", "intersect", "invert"];
const PROTECT_KEYS: [&str; 6] = ["membrane", "region", "mask", "frame", "radius", "band"];

/// A resolved operation, by side.
#[derive(Clone)]
pub struct SculptOp {
    /// Operation id with the side suffix of a pair.
    pub name: String,
    pub id: String,
    /// Index in `sculpt.ops`.
    pub index: usize,
    /// The region the op is confined to, if it names one.
    pub target: Option<u32>,
    /// An envelope's group: regions it may join into one surface.
    pub group: Vec<u32>,
    pub op: Op,
}

/// What the report lists per operation.
#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    pub name: String,
    pub op: String,
    pub path: String,
    pub frame: Option<V3>,
    /// The frame's axes as the op uses them (x reflected on a right copy).
    pub axes: [V3; 3],
    pub enabled: bool,
    pub bounds: [V3; 2],
}

pub(crate) fn err(code: &'static str, id: &str, path: String, message: String, fix: &str) -> anyhow::Error {
    Diagnostic::error(code, id, path, message, fix).into()
}

pub(crate) fn unknown(v: &Value, allowed: &[&str], path: &str, id: &str, what: &str) -> Result<()> {
    for k in v.as_object().into_iter().flat_map(|o| o.keys()) {
        if !allowed.contains(&k.as_str()) {
            return Err(err("recipe.unknownField", id, format!("{path}/{}", pointer(k)), format!("{what} has no field {k:?}"),
                &format!("Remove it, or check the spelling against: {}", allowed.join(", "))));
        }
    }
    Ok(())
}

pub(crate) fn number(v: &Value, key: &str, path: &str, id: &str, default: f64, lo: f64, hi: f64) -> Result<f64> {
    match v.get(key) {
        None => Ok(default),
        Some(x) => x.as_f64().filter(|n| n.is_finite() && *n >= lo && *n <= hi).ok_or_else(|| err("recipe.invalidField", id,
            format!("{path}/{key}"), format!("{key} must be a number from {lo} to {hi}, got {x}"), "Supply a number in range")),
    }
}

fn vec3(v: &Value, path: &str, id: &str) -> Result<V3> {
    json::v3(v).filter(|p| v.as_array().is_some_and(|a| a.len() == 3) && p.iter().all(|x| x.is_finite()))
        .ok_or_else(|| err("recipe.invalidField", id, path.into(), format!("{path} must be [x, y, z] finite numbers, got {v}"), "Supply three finite numbers"))
}

/// A frame resolved for one side: origin, axes, and whether local x mirrors.
#[derive(Clone, Copy)]
pub(crate) struct Frame { pub(crate) origin: V3, pub(crate) axes: [V3; 3], pub(crate) flip: bool }

impl Frame {
    fn point(&self, q: V3) -> V3 { add(self.origin, self.dir(q)) }
    fn dir(&self, q: V3) -> V3 {
        let x = if self.flip { -q[0] } else { q[0] };
        add(add(scale(self.axes[0], x), scale(self.axes[1], q[1])), scale(self.axes[2], q[2]))
    }
}

/// What resolving needs beyond the anchor context.
pub struct Scene<'a> {
    pub ctx: &'a Ctx<'a>,
    pub primitives: &'a [Prim],
    pub prim_region: &'a [u32],
    pub regions: &'a [String],
    pub membranes: &'a [crate::features::MembraneEntry],
    pub voxel: f64,
}

pub(crate) fn frame(scene: &Scene, v: Option<&Value>, path: &str, id: &str, suffix: &str) -> Result<(Frame, Option<Anchor>)> {
    let Some(v) = v else { return Ok((Frame { origin: [0.0; 3], axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], flip: suffix == "_R" }, None)) };
    if v.get("surface").is_some() {
        return Err(err("sculpt.invalidFrame", id, format!("{path}/surface"), "a sculpt frame is a joint, station or socket".into(),
            "Use a joint, station or socket anchor; put the edit on the surface with its mask"));
    }
    let a = anchor::resolve(scene.ctx, v, path, id, suffix)?;
    let right = match json::s(v, "side") { Some("R") => true, Some(_) => false, None => suffix == "_R" };
    // As an anchor's `at`: local x mirrors on the right in every frame.
    let flip = right;
    Ok((Frame { origin: a.point, axes: a.axes, flip }, Some(a)))
}

/// The region named, or its side's copy.
fn region(scene: &Scene, name: &str, suffix: &str, path: &str, id: &str) -> Result<u32> {
    for n in [name.to_string(), format!("{name}{suffix}")] {
        if let Some(i) = scene.regions.iter().position(|r| *r == n) { return Ok(i as u32); }
    }
    Err(err("sculpt.unknownRegion", id, path.into(), format!("no region {name}"), &format!("Name a region: {}", scene.regions.join(", "))))
}

/// A split between the chosen primitives and the rest of their field, over
/// the chosen ones' boxes grown by `pad`.
fn split(scene: &Scene, pick: &dyn Fn(usize, &Prim) -> bool, pad: f64) -> Option<Mask> {
    type Picked<'a> = Vec<(usize, &'a Prim)>;
    let (inside, outside): (Picked, Picked) = scene.primitives.iter().enumerate().partition(|(i, q)| pick(*i, q));
    if inside.is_empty() { return None; }
    let lo = [0, 1, 2].map(|k| inside.iter().map(|(_, q)| q.bounds.min[k]).fold(f64::INFINITY, f64::min));
    let hi = [0, 1, 2].map(|k| inside.iter().map(|(_, q)| q.bounds.max[k]).fold(f64::NEG_INFINITY, f64::max));
    Some(Mask::Split { inside: inside.into_iter().map(|(_, q)| q.clone()).collect(), outside: outside.into_iter().map(|(_, q)| q.clone()).collect(),
        bounds: Bounds::padded(lo, hi, pad) })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn mask(scene: &Scene, v: &Value, f: &Frame, radius: f64, pad: f64, path: &str, id: &str, suffix: &str) -> Result<Mask> {
    let kinds: Vec<&str> = MASK_KINDS.iter().copied().filter(|k| v.get(*k).is_some()).collect();
    if kinds.len() != 1 {
        return Err(err("sculpt.invalidMask", id, path.into(), format!("a mask names exactly one of {} (found {})", MASK_KINDS.join(", "),
            if kinds.is_empty() { "none".into() } else { kinds.join(", ") }), "Write e.g. {\"sphere\": [x, y, z], \"radius\": r}"));
    }
    let kind = kinds[0];
    let allowed: &[&str] = match kind { "plane" => &["plane", "normal"], "sphere" | "capsule" | "curve" => &[kind, "radius"], _ => &[kind] };
    unknown(v, allowed, path, id, &format!("a {kind} mask"))?;
    let r = number(v, "radius", path, id, radius, 1e-6, 10.0)?;
    let points = |key: &str, min: usize| -> Result<Vec<V3>> {
        let list = v[key].as_array().filter(|a| a.len() >= min).ok_or_else(|| err("sculpt.invalidMask", id, format!("{path}/{key}"),
            format!("{key} needs {min} or more points [x, y, z]"), "List points in the op's frame"))?;
        list.iter().enumerate().map(|(i, p)| vec3(p, &format!("{path}/{key}/{i}"), id).map(|q| f.point(q))).collect()
    };
    let list = |key: &str| -> Result<Vec<Mask>> {
        let list = v[key].as_array().filter(|a| !a.is_empty()).ok_or_else(|| err("sculpt.invalidMask", id, format!("{path}/{key}"),
            format!("{key} needs one or more masks"), "List masks"))?;
        list.iter().enumerate().map(|(i, m)| mask(scene, m, f, radius, pad, &format!("{path}/{key}/{i}"), id, suffix)).collect()
    };
    Ok(match kind {
        "sphere" => Mask::Sphere { c: f.point(vec3(&v["sphere"], &format!("{path}/sphere"), id)?), r },
        "capsule" => { let p = points("capsule", 2)?; if p.len() != 2 { return Err(err("sculpt.invalidMask", id, format!("{path}/capsule"), "a capsule has two points".into(), "Give [from, to]")); } Mask::Capsule { a: p[0], b: p[1], r } }
        "curve" => Mask::Curve { points: points("curve", 2)?, r },
        "plane" => {
            let n = vec3(v.get("normal").unwrap_or(&serde_json::json!([0, 1, 0])), &format!("{path}/normal"), id)?;
            if len(n) < 1e-9 { return Err(err("sculpt.invalidMask", id, format!("{path}/normal"), "the normal is zero".into(), "Give a direction")); }
            Mask::Plane { p: f.point(vec3(&v["plane"], &format!("{path}/plane"), id)?), n: norm(f.dir(n)) }
        }
        "region" => {
            let name = v["region"].as_str().ok_or_else(|| err("sculpt.invalidMask", id, format!("{path}/region"), "region is a name".into(), "Name a region"))?;
            let r = region(scene, name, suffix, &format!("{path}/region"), id)?;
            split(scene, &|i, _| scene.prim_region[i] == r, pad).ok_or_else(|| err("sculpt.unknownRegion", id, format!("{path}/region"),
                format!("region {name} has no clay"), "Name a region with clay"))?
        }
        "bone" => {
            let name = v["bone"].as_str().ok_or_else(|| err("sculpt.invalidMask", id, format!("{path}/bone"), "bone is a name".into(), "Name a bone"))?;
            let sided = format!("{name}{suffix}");
            let exact = split(scene, &|_, q: &Prim| matches!(&q.owner, Owner::Bone(b) if b == name), pad);
            exact.or_else(|| split(scene, &|_, q: &Prim| matches!(&q.owner, Owner::Bone(b) if *b == sided), pad)).ok_or_else(|| err("sculpt.unknownBone", id, format!("{path}/bone"),
                format!("no clay is owned by bone {name}"), "Name a bone that owns clay, or use a region"))?
        }
        "union" => Mask::Union(list("union")?),
        "intersect" => Mask::Intersect(list("intersect")?),
        _ => Mask::Invert(Box::new(mask(scene, &v["invert"], f, radius, pad, &format!("{path}/invert"), id, suffix)?)),
    })
}

/// The zones every operation leaves alone, by side.
pub(crate) fn protect(scene: &Scene, v: &Value, root: &str, id: &str) -> Result<Vec<(Mask, f64)>> {
    let mut out = vec![];
    let list = match v.get("protect") { None => return Ok(out), Some(l) => l.as_array().ok_or_else(|| err("recipe.invalidField", id, format!("{root}/protect"),
        "protect is an array".into(), "Write protect: [{\"membrane\": UID}]"))? };
    for (i, p) in list.iter().enumerate() {
        let path = format!("{root}/protect/{i}");
        unknown(p, &PROTECT_KEYS, &path, id, "a protected zone")?;
        let band = number(p, "band", &path, id, 2.0 * scene.voxel, 0.0, 10.0)?;
        if let Some(uid) = p.get("membrane") {
            let uid = uid.as_str().unwrap_or("");
            let mems: Vec<_> = scene.membranes.iter().filter(|m| m.uid == uid).collect();
            if mems.is_empty() {
                return Err(err("sculpt.unknownMembrane", id, format!("{path}/membrane"), format!("no membrane {uid}"),
                    &format!("Name a membrane part: {}", { let mut u: Vec<&str> = scene.membranes.iter().map(|m| m.uid.as_str()).collect(); u.dedup(); u.join(", ") })));
            }
            for m in mems {
                // Each rail, as built, where the sheet is seated in the clay.
                let r = number(p, "radius", &path, id, 2.0 * m.thickness + scene.voxel, 1e-6, 10.0)?;
                for rail in &m.rails {
                    let points: Vec<V3> = rail.iter().map(|a| a.point).collect();
                    out.push((Mask::Curve { points, r }, band));
                }
            }
        } else if let Some(name) = p.get("region").and_then(Value::as_str) {
            for (k, r) in scene.regions.iter().enumerate() {
                if r == name || r.strip_suffix("_L").or(r.strip_suffix("_R")) == Some(name) {
                    if let Some(m) = split(scene, &|i, _| scene.prim_region[i] == k as u32, band) { out.push((m, band)); }
                }
            }
            if out.is_empty() { return Err(err("sculpt.unknownRegion", id, format!("{path}/region"), format!("no region {name}"), "Name a region")); }
        } else if let Some(m) = p.get("mask") {
            for suffix in ["", "_R"] {
                let (f, _) = frame(scene, p.get("frame"), &format!("{path}/frame"), id, if suffix.is_empty() { "_L" } else { suffix })?;
                let r = number(p, "radius", &path, id, scene.voxel, 1e-6, 10.0)?;
                let mk = mask(scene, m, &f, r, band, &format!("{path}/mask"), id, suffix)?;
                if mk.bounds().is_none() { return Err(err("sculpt.unboundedMask", id, format!("{path}/mask"), "a protected mask must be bounded".into(), "Intersect it with a sphere, capsule or region")); }
                out.push((mk, band));
                if p.get("frame").is_none() { break; }
            }
        } else {
            return Err(err("sculpt.invalidProtect", id, path, "a protected zone names a membrane, a region or a mask".into(), "Write {\"membrane\": UID}"));
        }
    }
    Ok(out)
}

/// Resolve the stack. A version 1 recipe, or one without `sculpt`, has none.
pub fn resolve(recipe: &Value, scene: &Scene) -> Result<(Vec<SculptOp>, Vec<Entry>)> {
    let Some(s) = recipe.get("sculpt") else { return Ok((vec![], vec![])) };
    if gb_core::recipe::version_of(recipe) < gb_core::recipe::STRICT_VERSION { return Ok((vec![], vec![])); }
    stack(scene, s, "/sculpt", json::s(recipe, "name").unwrap_or("recipe"))
}

/// A surface the skin can move to and back while a clip plays.
#[derive(Clone)]
pub struct Shape { pub name: String, pub ops: Vec<Op> }

/// `shapes.NAME {pair, ops, protect}`: the sculpt ops that move a surface
/// point, applied to the finished skin instead of the clay.
pub fn shapes(recipe: &Value, scene: &Scene) -> Result<Vec<Shape>> {
    let Some(all) = recipe.get("shapes") else { return Ok(vec![]) };
    let rid = json::s(recipe, "name").unwrap_or("recipe");
    let all = all.as_object().ok_or_else(|| err("recipe.invalidField", rid, "/shapes".into(), "shapes is an object".into(), "Write {\"NAME\": {\"ops\": [...]}}"))?;
    let mut out: Vec<Shape> = vec![];
    for (name, v) in all {
        let root = format!("/shapes/{name}");
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(err("recipe.invalidField", rid, root, "a shape's name is letters, digits and _".into(), "Rename it"));
        }
        if !v.is_object() { return Err(err("recipe.invalidField", rid, root, "a shape is an object".into(), "Write {\"ops\": [...]}")); }
        unknown(v, &["ops", "protect", "pair", "note"], &root, rid, "a shape")?;
        let pair = v["pair"] == true;
        let mut s = serde_json::json!({"ops": v.get("ops").cloned().unwrap_or(Value::Null)});
        if let Some(p) = v.get("protect") { s["protect"] = p.clone(); }
        for (i, op) in s["ops"].as_array_mut().into_iter().flatten().enumerate() {
            let kind = json::s(op, "op").unwrap_or("");
            if ["smooth", "noise", "envelope"].contains(&kind) {
                return Err(err("shape.unsupportedOp", name, format!("{root}/ops/{i}/op"), format!("{kind} changes the clay, and a shape moves the finished skin"), "Use inflate, deflate, grab, flatten, bend, twist or taper"));
            }
            if !op.is_object() { continue; }
            if op.get("id").is_none() { op["id"] = Value::from(format!("op{i}")); }
            if pair { op["mirror"] = Value::from("pair"); }
        }
        let (ops, _) = stack(scene, &s, &root, rid)?;
        if ops.is_empty() { return Err(err("recipe.invalidField", rid, format!("{root}/ops"), "a shape needs ops".into(), "Add ops: [{\"op\": \"inflate\", ...}]")); }
        for side in if pair { vec!["_L", "_R"] } else { vec![""] } {
            out.push(Shape { name: format!("{name}{side}"), ops: ops.iter().filter(|o| !pair || o.name.ends_with(side)).map(|o| o.op.clone()).collect() });
        }
    }
    for (i, a) in out.iter().enumerate() {
        if out[..i].iter().any(|b| b.name == a.name) { return Err(err("recipe.invalidField", rid, "/shapes".into(), format!("two shapes are named {}", a.name), "Rename one")); }
    }
    Ok(out)
}

fn stack(scene: &Scene, s: &Value, root: &str, rid: &str) -> Result<(Vec<SculptOp>, Vec<Entry>)> {
    if !s.is_object() { return Err(err("recipe.invalidField", rid, root.into(), "sculpt is an object".into(), "Write {\"ops\": [...]}")); }
    unknown(s, &KEYS, root, rid, "sculpt")?;
    let zones = protect(scene, s, root, rid)?;
    let ops = match s.get("ops") { None => return Ok((vec![], vec![])), Some(o) => o.as_array().ok_or_else(|| err("recipe.invalidField", rid, format!("{root}/ops"),
        "ops is an array".into(), "Write ops: [{...}]"))? };
    let mut out = vec![];
    let mut entries = vec![];
    let mut ids = std::collections::HashSet::new();
    for (i, v) in ops.iter().enumerate() {
        let path = format!("{root}/ops/{i}");
        unknown(v, &OP_KEYS, &path, rid, "a sculpt op")?;
        let id = json::s(v, "id").filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
            .ok_or_else(|| err("recipe.invalidField", rid, format!("{path}/id"), "every op has an id of letters, digits and _".into(), "Give the op an id"))?;
        if !ids.insert(id.to_string()) { return Err(err("sculpt.duplicateId", id, format!("{path}/id"), format!("two ops are named {id}"), "Give each op its own id")); }
        let name = json::s(v, "op").unwrap_or("");
        if !OPS.contains(&name) {
            return Err(err("sculpt.unknownOp", id, format!("{path}/op"), format!("no sculpt op {name:?}"), &format!("Use one of: {}", OPS.join(", "))));
        }
        match json::s(v, "stage").unwrap_or("field") {
            "field" => {}
            "mesh" => return Err(err("sculpt.unsupportedStage", id, format!("{path}/stage"), "mesh-stage detail is not available: fine detail bakes to a normal map or is sculpted after the Blender handoff".into(),
                "Use stage field, or sculpt the detail in Blender after `handoff`")),
            other => return Err(err("recipe.invalidField", id, format!("{path}/stage"), format!("stage is field or mesh, got {other:?}"), "Use field")),
        }
        let enabled = match v.get("enabled") { None => true, Some(Value::Bool(b)) => *b, Some(x) => return Err(err("recipe.invalidField", id, format!("{path}/enabled"), format!("enabled is true or false, got {x}"), "Use true or false")) };
        let pair = match json::s(v, "mirror").unwrap_or("none") { "none" => false, "pair" => true,
            other => return Err(err("recipe.invalidField", id, format!("{path}/mirror"), format!("mirror is none or pair, got {other:?}"), "Use none or pair")) };
        let radius = number(v, "radius", &path, id, 2.0 * scene.voxel, 1e-6, 10.0)?;
        let falloff = number(v, "falloff", &path, id, 2.0 * scene.voxel, 0.0, 10.0)?;
        let seed = match v.get("seed") { None => 0, Some(x) => x.as_u64().ok_or_else(|| err("recipe.invalidField", id, format!("{path}/seed"), "seed is a whole number".into(), "Use e.g. 1"))? };
        let names: Vec<&str> = match v.get("group") {
            None if name == "envelope" => return Err(err("sculpt.invalidGroup", id, format!("{path}/group"), "an envelope needs a group of regions".into(), "Add group: [\"region\", ...]")),
            None => vec![],
            Some(_) if name != "envelope" => return Err(err("recipe.invalidField", id, format!("{path}/group"), format!("group is for envelope, not {name}"), "Remove group, or use a region mask")),
            Some(g) => g.as_array().filter(|a| !a.is_empty() && a.iter().all(Value::is_string)).map(|a| a.iter().filter_map(Value::as_str).collect())
                .ok_or_else(|| err("sculpt.invalidGroup", id, format!("{path}/group"), "group is a list of region names".into(), "Write group: [\"region\", ...]"))?,
        };
        let v_mask = v.get("mask");
        if v_mask.is_none() && name != "envelope" {
            return Err(err("sculpt.invalidMask", id, format!("{path}/mask"), "an op needs a mask".into(), "Add mask: {\"sphere\": [x, y, z]}"));
        }
        for suffix in if pair { vec!["_L", "_R"] } else { vec![""] } {
            let (f, a) = frame(scene, v.get("frame"), &format!("{path}/frame"), id, suffix)?;
            // An envelope's group: each name's region on this side, or both
            // sides' for a one-sided op; its mask is the group's clay.
            let mut group = vec![];
            for (k, g) in names.iter().enumerate() {
                let found: Vec<u32> = if suffix.is_empty() {
                    scene.regions.iter().enumerate().filter(|(_, r)| *r == g || r.strip_suffix("_L").or(r.strip_suffix("_R")) == Some(g)).map(|(i, _)| i as u32).collect()
                } else { vec![region(scene, g, suffix, &format!("{path}/group/{k}"), id)?] };
                if found.is_empty() { return Err(err("sculpt.unknownRegion", id, format!("{path}/group/{k}"), format!("no region {g}"), &format!("Name a region: {}", scene.regions.join(", ")))); }
                group.extend(found);
            }
            let clay = (!group.is_empty()).then(|| split(scene, &|k, _| group.contains(&scene.prim_region[k]), falloff)).flatten();
            if !group.is_empty() && clay.is_none() { return Err(err("sculpt.unknownRegion", id, format!("{path}/group"), "the group has no clay".into(), "Name regions with clay")); }
            let mut m = match (v_mask, clay) {
                (Some(vm), None) => mask(scene, vm, &f, radius, falloff, &format!("{path}/mask"), id, suffix)?,
                (Some(vm), Some(c)) => Mask::Intersect(vec![mask(scene, vm, &f, radius, falloff, &format!("{path}/mask"), id, suffix)?, c]),
                (None, Some(c)) => c,
                (None, None) => unreachable!("checked above"),
            };
            let target = match v.get("target").and_then(Value::as_str) {
                None => None,
                Some(t) => {
                    let r = region(scene, t, suffix, &format!("{path}/target"), id)?;
                    let own = split(scene, &|k, _| scene.prim_region[k] == r, falloff).ok_or_else(|| err("sculpt.unknownRegion", id, format!("{path}/target"), format!("region {t} has no clay"), "Name a region with clay"))?;
                    m = Mask::Intersect(vec![m, own]);
                    Some(r)
                }
            };
            let strength = |default: f64, lo: f64, hi: f64| number(v, "strength", &path, id, default, lo, hi);
            let length = number(v, "length", &path, id, radius, 1e-6, 10.0)?;
            let kind = match name {
                "inflate" => Kind::Inflate(strength(scene.voxel, 0.0, 1.0)?),
                "deflate" => Kind::Inflate(-strength(scene.voxel, 0.0, 1.0)?),
                "smooth" => Kind::Smooth { strength: strength(0.5, 0.0, 1.0)?, iterations: number(v, "iterations", &path, id, 2.0, 1.0, 50.0)? as usize },
                "grab" => {
                    let d = vec3(v.get("vector").ok_or_else(|| err("recipe.invalidField", id, format!("{path}/vector"), "grab needs a vector in the op's frame".into(), "Add vector: [x, y, z]"))?, &format!("{path}/vector"), id)?;
                    Kind::Grab(scale(f.dir(d), strength(1.0, 0.0, 10.0)?))
                }
                "flatten" => {
                    let n = vec3(v.get("normal").unwrap_or(&serde_json::json!([0, 1, 0])), &format!("{path}/normal"), id)?;
                    if len(n) < 1e-9 { return Err(err("recipe.invalidField", id, format!("{path}/normal"), "the normal is zero".into(), "Give a direction")); }
                    Kind::Flatten { strength: strength(1.0, 0.0, 1.0)?, normal: norm(f.dir(n)) }
                }
                "bend" => Kind::Bend { degrees: strength(15.0, -180.0, 180.0)? * if f.flip { -1.0 } else { 1.0 }, length },
                "twist" => Kind::Twist { degrees: strength(15.0, -180.0, 180.0)? * if f.flip { -1.0 } else { 1.0 }, length },
                "taper" => Kind::Taper { scale: strength(0.8, 0.05, 20.0)?, length },
                "envelope" => Kind::Envelope { offset: strength(2.0 * scene.voxel, 0.0, 1.0)?, iterations: number(v, "iterations", &path, id, 2.0, 0.0, 50.0)? as usize },
                _ => Kind::Noise { amount: strength(scene.voxel * 0.5, 0.0, 1.0)?, size: number(v, "size", &path, id, 2.0 * scene.voxel, 1e-6, 10.0)?, seed },
            };
            let mut axes = f.axes;
            if f.flip { axes[0] = scale(axes[0], -1.0); }
            let op = Op { id: format!("{id}{suffix}"), kind, mask: m, falloff, protect: zones.clone(), origin: f.origin, axes };
            let axes = op.axes;
            let b = op.bounds().ok_or_else(|| err("sculpt.unboundedMask", id, format!("{path}/mask"), "the mask is unbounded (a plane or inversion on its own)".into(),
                "Intersect it with a sphere, capsule, curve or region"))?;
            entries.push(Entry { name: op.id.clone(), op: name.into(), path: path.clone(), frame: a.map(|a| a.point), axes, enabled, bounds: [b.min, b.max] });
            if enabled { out.push(SculptOp { name: op.id.clone(), id: id.into(), index: i, target, group, op }); }
        }
    }
    Ok((out, entries))
}
