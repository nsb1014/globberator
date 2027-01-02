//! Features laid out after every bone and joint: membranes spanned between
//! anchor rails, and volumes swept along an anchor path. They resolve their anchors against the finished skeleton,
//! in dependency order: a feature anchored on another's surface comes after
//! it, and a loop is refused.
use crate::anchor::{self, Anchor, Ctx};
use anyhow::Result;
use gb_core::diagnostic::{pointer, Diagnostic};
use gb_core::{json, math::*};
use gb_parts::membrane::{self as mem, RailPoint, Spec};
use gb_parts::DirectMesh;
use serde::Serialize;
use serde_json::Value;

/// Part ids laid out in this late pass.
pub const LATE: [&str; 2] = ["membrane", "volume"];

/// Params a volume takes.
use gb_core::field_fact::{keys as fact_keys, FieldFact, FieldGroup};
const VOLUME_FIELDS: [FieldFact; 13] = [
    FieldFact::new("anchors", "At least two ordered anchors from end to end; consecutive resolved positions distinct. Exactly one of joint, station, socket, surface per anchor."),
    FieldFact::new("shape", "swept (default), or fusiform (spindle)."),
    FieldFact::with_example("width", "Positive half-width, number or increasing [[t,radius],...] with t in 0..1, recipe units; default 0.03.", r#"[[0,0.03],[1,0.02]]"#),
    FieldFact::new("depth", "Positive half-depth, same scalar/profile format as width; defaults to width."),
    FieldFact::new("taper", "Far-end radius multiplier 0..4; default 1."),
    FieldFact::new("bulge", "Array of local volume swelling entries at/spread/amount/toward."),
    FieldFact::new("blend", "Fillet radius 0..1 recipe units; default 0."),
    FieldFact::new("order", "Late feature operation order, lower first where dependencies allow; default 0."),
    FieldFact::new("region", "Optional nonempty export region name; defaults to UID; side suffix appended for mirrored part."),
    FieldFact::new("tone", "Optional albedo tone 0..1."),
    FieldFact::new("subtract", "Boolean default false; true carves a volume out."),
    FieldFact::new("samples", "Path subdivisions, 4..256 rounded; default 24. Raised to at least twice anchor count; includes endpoint rings."),
    FieldFact::new("caps", "End caps in path order, same format as spine_body.caps."),
];
pub const VOLUME_KEYS: [&str; 13] = fact_keys(&VOLUME_FIELDS);
const BULGE_FIELDS: [FieldFact; 4] = [
    FieldFact::new("at", "Path fraction 0..1; default 0.5."),
    FieldFact::new("spread", "Path-fraction width 0.01..1; default 0.25."),
    FieldFact::new("amount", "Signed radius change, -1..1 recipe units; default 0."),
    FieldFact::new("toward", "up (default), down, out or in."),
];
const BULGE_KEYS: [&str; 4] = fact_keys(&BULGE_FIELDS);

/// Params a membrane takes.
const MEMBRANE_FIELDS: [FieldFact; 10] = [
    FieldFact::new("closed", "Boolean default false; true closes each rail back to first anchor, requires >=3 anchors per rail."),
    FieldFact::new("folds", "Boolean default false; declares a sheet that closes in motion. Does not waive detached-rail faults."),
    FieldFact::new("rails", "Exactly two arrays of >=2 root-to-tip anchors each (>=3 if closed). Consecutive resolved anchors must be distinct."),
    FieldFact::new("thickness", "Thickness 1e-5..1 recipe units; default 0.004."),
    FieldFact::new("edge", "Free-edge thickness between thickness and 1 recipe units; default thickness."),
    FieldFact::new("columns", "Grid columns 1..96, rounded; default 12. Increased to retain rail anchors, up to 96."),
    FieldFact::new("rows", "Grid rows 1..48, rounded; default 6."),
    FieldFact::new("billow", "Signed middle bow as fraction of span, -0.5..0.5; default 0."),
    FieldFact::new("tone", "Optional albedo tone 0..1."),
    FieldFact::new("support", "Common-ancestor skin weight share at middle, fading to rails, 0..1; default 0.75, or 0 with folds."),
];
pub const MEMBRANE_KEYS: [&str; 10] = fact_keys(&MEMBRANE_FIELDS);
pub fn field_groups() -> Vec<FieldGroup> {
    vec![FieldGroup::new("parts.params.volume", &VOLUME_FIELDS),
         FieldGroup::new("parts.params.volume.bulge", &BULGE_FIELDS).rows(),
         FieldGroup::new("parts.params.membrane", &MEMBRANE_FIELDS)]
}

/// A membrane as built: its rails' anchors, its grid and where its mesh sits
/// in the layout's direct meshes.
#[derive(Clone, Debug, Serialize)]
pub struct MembraneEntry {
    /// Uid with side suffix.
    pub name: String,
    pub uid: String,
    /// Index of the part in `parts`.
    pub source: usize,
    /// Index into the layout's direct meshes.
    pub mesh: usize,
    pub columns: usize,
    pub rows: usize,
    pub thickness: f64,
    /// The author expects it to close up in clips.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub folds: bool,
    /// A ring: its last column lies on its first.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
    /// Rail A and rail B anchors.
    pub rails: [Vec<Anchor>; 2],
    /// Grid point of each rail anchor (row 0 for rail A, the last row for B).
    pub roots: Vec<usize>,
}

fn err(code: &'static str, id: &str, path: String, message: String, received: Option<Value>, allowed: Value) -> anyhow::Error {
    Diagnostic::error(code, id, path, message, received, allowed).into()
}

fn number(params: &Value, key: &str, default: f64, lo: f64, hi: f64, path: &str, id: &str) -> Result<f64> {
    match params.get(key) {
        None => Ok(default),
        Some(v) => v.as_f64().filter(|x| x.is_finite() && *x >= lo && *x <= hi).ok_or_else(|| err("recipe.invalidField", id,
            format!("{path}/{key}"), format!("{key} must be a number from {lo} to {hi}"), Some(v.clone()), serde_json::json!({"type":"number","minimum":lo,"maximum":hi}))),
    }
}

/// Indices of the parts laid out late, in dependency order.
pub fn order(parts: &[Value]) -> Result<Vec<usize>> {
    let late: Vec<usize> = (0..parts.len()).filter(|&i| json::s(&parts[i], "part").is_some_and(|p| LATE.contains(&p))).collect();
    let uid = |i: usize| json::s(&parts[i], "uid").unwrap_or("").to_string();
    // Dependencies: surfaces named by any anchor that are themselves late.
    let deps: Vec<Vec<(usize, String)>> = late.iter().map(|&i| {
        let mut d = vec![];
        for (path, a) in anchors_of(&parts[i], i) {
            for s in anchor::surfaces(a) {
                if let Some(&j) = late.iter().find(|&&j| uid(j) == s) { d.push((j, path.clone())); }
            }
        }
        d
    }).collect();
    let mut out = vec![];
    let mut state = vec![0u8; parts.len()];
    fn visit(i: usize, late: &[usize], deps: &[Vec<(usize, String)>], state: &mut [u8], out: &mut Vec<usize>, parts: &[Value]) -> Result<()> {
        match state[i] { 2 => return Ok(()), 1 => {
            let k = late.iter().position(|&x| x == i).unwrap();
            let path = deps[k].first().map(|d| d.1.clone()).unwrap_or_default();
            return Err(err("rig.cycle", json::s(&parts[i], "uid").unwrap_or(""), path,
                "anchors loop: each feature hangs from another's surface".into(), Some(serde_json::json!(anchors_of(&parts[i],i).iter().map(|(p,a)| (p, *a)).collect::<Vec<_>>())), serde_json::json!({"description":"acyclic feature dependencies"})));
        } _ => {} }
        state[i] = 1;
        let k = late.iter().position(|&x| x == i).unwrap();
        for (j, _) in &deps[k] { visit(*j, late, deps, state, out, parts)?; }
        state[i] = 2;
        out.push(i);
        Ok(())
    }
    // Operation order: lower `order` first where dependencies allow.
    let mut visiting = late.clone();
    visiting.sort_by(|&a, &b| json::f(&parts[a]["params"], "order", 0.0).total_cmp(&json::f(&parts[b]["params"], "order", 0.0)).then(a.cmp(&b)));
    for &i in &visiting { visit(i, &late, &deps, &mut state, &mut out, parts)?; }
    Ok(out)
}

/// Every anchor a late part names, with its pointer.
pub fn anchors_of(part: &Value, i: usize) -> Vec<(String, &Value)> {
    let mut out = vec![];
    for (r, rail) in part["params"]["rails"].as_array().into_iter().flatten().enumerate() {
        for (k, a) in rail.as_array().into_iter().flatten().enumerate() { out.push((format!("/parts/{i}/params/rails/{r}/{k}"), a)); }
    }
    for (k, a) in part["params"]["anchors"].as_array().into_iter().flatten().enumerate() { out.push((format!("/parts/{i}/params/anchors/{k}"), a)); }
    out
}

/// The nearest bone every named bone descends from (or is).
fn common_ancestor<'a>(bones: &[gb_parts::BoneSpec], names: impl Iterator<Item = &'a str>) -> Option<String> {
    let chain = |n: &str| {
        let mut out = vec![n.to_string()];
        while let Some(p) = bones.iter().find(|b| b.name == *out.last().unwrap()).and_then(|b| b.parent.clone()) { out.push(p); }
        out
    };
    let mut common: Option<Vec<String>> = None;
    for n in names {
        let c = chain(n);
        common = Some(match common { None => c, Some(prev) => prev.into_iter().filter(|b| c.contains(b)).collect() });
    }
    common.and_then(|c| c.into_iter().next())
}

/// The sides a late feature is built on.
pub fn sides(part: &Value) -> Vec<&'static str> {
    if part.get("mirror") == Some(&Value::Bool(true)) { vec!["_L", "_R"] } else { vec![""] }
}

/// Build one side of a membrane part.
pub fn membrane(ctx: &Ctx, part: &Value, index: usize, suffix: &str, mesh_index: usize) -> Result<(DirectMesh, MembraneEntry)> {
    let uid = json::s(part, "uid").unwrap_or("");
    let path = format!("/parts/{index}/params");
    let params = &part["params"];
    for k in params.as_object().into_iter().flat_map(|o| o.keys()) {
        if !MEMBRANE_KEYS.contains(&k.as_str()) {
            return Err(err("recipe.unknownField", uid, format!("{path}/{}", pointer(k)), format!("membrane has no parameter {k:?}"),
                Some(serde_json::json!(k)), serde_json::json!({"enum":MEMBRANE_KEYS})));
        }
    }
    let rails_v = params["rails"].as_array().filter(|r| r.len() == 2)
        .ok_or_else(|| err("recipe.invalidField", uid, format!("{path}/rails"), "rails is two arrays of two or more anchors".into(),
            params.get("rails").cloned(), serde_json::json!({"type":"array","minItems":2,"maxItems":2,"items":serde_json::json!({"type":"array","minItems":2,"items":serde_json::json!({"type":"object"})})})))?;
    if let Some(r) = rails_v.iter().position(|x| !x.as_array().is_some_and(|a| a.len() >= 2)) {
        return Err(err("recipe.invalidField", uid, format!("{path}/rails/{r}"), "a rail is an array of two or more anchors, root first".into(),
            Some(rails_v[r].clone()), serde_json::json!({"type":"array","minItems":2,"items":serde_json::json!({"type":"object"})})));
    }
    let thickness = number(params, "thickness", 0.004, 1e-5, 1.0, &path, uid)?;
    let edge = number(params, "edge", thickness, thickness, 1.0, &path, uid)?;
    let columns = number(params, "columns", 12.0, 1.0, 96.0, &path, uid)?.round() as usize;
    let rows = number(params, "rows", 6.0, 1.0, 48.0, &path, uid)?.round() as usize;
    let billow = number(params, "billow", 0.0, -0.5, 0.5, &path, uid)?;
    let tone = match params.get("tone") { None => None, Some(_) => Some(number(params, "tone", 0.55, 0.0, 1.0, &path, uid)?) };
    let flag = |k: &str| match params.get(k) {
        None => Ok(false),
        Some(v) => v.as_bool().ok_or_else(|| err("recipe.invalidField", uid, format!("{path}/{k}"), format!("{k} is true or false"), Some(v.clone()), serde_json::json!({"type":"boolean"}))),
    };
    let folds = flag("folds")?;
    let closed = flag("closed")?;
    if closed && rails_v.iter().any(|r| r.as_array().unwrap().len() < 3) {
        return Err(err("recipe.invalidField", uid, format!("{path}/closed"), "a ring needs three or more anchors on each rail".into(),
            Some(serde_json::json!(rails_v.iter().map(|r| r.as_array().unwrap().len()).collect::<Vec<_>>())), serde_json::json!({"type":"array","items":{"type":"integer","minimum":3}})));
    }
    // A column for every anchor, or the sheet would cut a corner. The report's
    // `grid` has the number used.
    let columns = columns.max(rails_v.iter().map(|r| r.as_array().unwrap().len() - usize::from(!closed)).max().unwrap_or(0));
    if columns > 96 {
        return Err(err("recipe.invalidField", uid, format!("{path}/rails"), "a rail has more anchors than the 96 columns a sheet can have".into(), Some(serde_json::json!(columns)), serde_json::json!({"type":"integer","maximum":96})));
    }
    let mut rails: [Vec<Anchor>; 2] = [vec![], vec![]];
    for (r, rail) in rails_v.iter().enumerate() {
        for (k, a) in rail.as_array().unwrap().iter().enumerate() {
            rails[r].push(anchor::resolve(ctx, a, &format!("{path}/rails/{r}/{k}"), uid, suffix)?);
        }
        for w in rails[r].windows(2) {
            if len(sub(w[1].point, w[0].point)) < 1e-6 {
                return Err(err("membrane.collapsedRail", uid, w[1].path.clone(), "two consecutive anchors of a rail coincide".into(), Some(serde_json::json!(len(sub(w[1].point,w[0].point)))), serde_json::json!({"type":"number","minimum":1e-6})));
            }
        }
    }
    // A ring comes back to its first anchor.
    let to_rail = |r: &[Anchor]| r.iter().chain(r.first().filter(|_| closed)).map(|a| RailPoint { point: a.point, weights: a.weights.clone() }).collect::<Vec<_>>();
    let (ra, rb) = (to_rail(&rails[0]), to_rail(&rails[1]));
    // Support holds the middle open, so a sheet that closes starts without it.
    let support = number(params, "support", if folds { 0.0 } else { 0.75 }, 0.0, 1.0, &path, uid)?;
    let shared = common_ancestor(ctx.bones, rails.iter().flatten().map(|a| a.bone.as_str()));
    let spec = Spec { thickness, edge, columns, rows, billow, tone, support: shared.filter(|_| support > 0.0).map(|b| (b, support)), closed };
    let grid = mem::grid([&ra, &rb], &spec);
    // At rest: rails must not cross, faces not invert, spans not collapse.
    // Crossing rails also pinch the span where they meet: name the crossing.
    let faults = mem::check(columns, rows, closed, &grid.points, 2.0 * thickness);
    if let Some(f) = faults.iter().find(|f| f.code == "membrane.crossedRails").or(faults.first()) {
        let what = match f.code {
            "membrane.crossedRails" => "the rails cross",
            "membrane.invertedFace" => "a face of the patch turns over",
            _ => "the span between the rails collapses below twice the thickness",
        };
        return Err(err(f.code, &format!("{uid}{suffix}"), format!("{path}/rails"),
            format!("{what} at column {} of {columns}{} (rest pose)", f.column, f.row.map(|r| format!(", row {r}")).unwrap_or_default()),
            Some(serde_json::json!({"column":f.column,"row":f.row})), serde_json::json!({"description":"rails do not cross; faces do not invert; span at least twice thickness"})));
    }
    let mut m = mem::mesh(&grid, tone);
    m.tag = format!("{uid}{suffix}");
    // Rail anchors sit on grid points: rail A on row 0, rail B on the last row,
    // at the column nearest each anchor's arc position.
    let mut roots = vec![];
    for (r, rail) in rails.iter().enumerate() {
        let row = if r == 0 { 0 } else { rows };
        for a in rail {
            let k = (0..=columns).min_by(|&x, &y| {
                let d = |c: usize| len(sub(grid.points[grid.index(c, row)], a.point));
                d(x).partial_cmp(&d(y)).unwrap()
            }).unwrap();
            roots.push(grid.index(k, row));
        }
    }
    Ok((m, MembraneEntry { name: format!("{uid}{suffix}"), uid: uid.into(), source: index, mesh: mesh_index, columns, rows, thickness, folds, closed, rails, roots }))
}

/// A volume as built: its anchors, the prim index and its sampled radii.
#[derive(Clone, Debug, Serialize)]
pub struct VolumeEntry {
    /// Uid with side suffix.
    pub name: String,
    pub uid: String,
    pub source: usize,
    pub shape: String,
    pub anchors: Vec<Anchor>,
    /// Export region (default: the name).
    pub region: String,
    /// Smallest and largest section radius along the path.
    pub min_radius: f64,
    pub max_radius: f64,
    pub subtract: bool,
}

/// A profile along the path: a number, or `[[t, value], ...]` with t from 0
/// to 1 ascending; linear between samples, held beyond them.
fn profile(params: &Value, key: &str, default: f64, path: &str, id: &str) -> Result<Vec<(f64, f64)>> {
    let bad = |at: String, what: &str, received: Option<Value>, allowed: Value| err("recipe.invalidField", id, at, format!("{key} {what}"),
        received, allowed);
    match params.get(key) {
        None => Ok(vec![(0.0, default)]),
        Some(Value::Number(n)) => n.as_f64().filter(|x| x.is_finite() && *x > 0.0).map(|x| vec![(0.0, x)]).ok_or_else(|| bad(format!("{path}/{key}"), "must be above 0", params.get(key).cloned(), serde_json::json!({"type":"number","exclusiveMinimum":0}))),
        Some(Value::Array(rows)) if !rows.is_empty() => {
            let mut out: Vec<(f64, f64)> = vec![];
            for (k, row) in rows.iter().enumerate() {
                let tv = row.as_array().filter(|r| r.len() == 2).and_then(|r| Some((r[0].as_f64()?, r[1].as_f64()?)))
                    .filter(|(t, v)| t.is_finite() && v.is_finite() && (0.0..=1.0).contains(t) && *v > 0.0)
                    .ok_or_else(|| bad(format!("{path}/{key}/{k}"), "sample must be [t, radius] with t in 0..1 and radius above 0", Some(row.clone()), serde_json::json!({"type":"array","minItems":2,"maxItems":2,"prefixItems":[{"type":"number","minimum":0,"maximum":1},{"type":"number","exclusiveMinimum":0}]})))?;
                if out.last().is_some_and(|l| tv.0 <= l.0) { return Err(bad(format!("{path}/{key}/{k}"), "samples must have ascending t", Some(row.clone()), serde_json::json!({"type":"array","minItems":2,"maxItems":2,"prefixItems":[{"type":"number","exclusiveMinimum":out.last().unwrap().0,"maximum":1},{"type":"number","exclusiveMinimum":0}]}))); }
                out.push(tv);
            }
            Ok(out)
        }
        Some(_) => Err(bad(format!("{path}/{key}"), "must be a number or an array of [t, radius]", params.get(key).cloned(), serde_json::json!({"oneOf":[{"type":"number","exclusiveMinimum":0},{"type":"array","minItems":1,"items":{"type":"array","minItems":2,"maxItems":2,"prefixItems":[{"type":"number","minimum":0,"maximum":1},{"type":"number","exclusiveMinimum":0}]}}]}))),
    }
}

fn sample(p: &[(f64, f64)], t: f64) -> f64 {
    if t <= p[0].0 { return p[0].1; }
    for w in p.windows(2) {
        if t <= w[1].0 { return w[0].1 + (w[1].1 - w[0].1) * (t - w[0].0) / (w[1].0 - w[0].0); }
    }
    p[p.len() - 1].1
}

/// Build one side of a volume: a section loft along a smooth path through
/// its anchors, skinned by the anchors' weights blended along the path.
pub fn volume(ctx: &Ctx, part: &Value, index: usize, suffix: &str) -> Result<(gb_clay::Prim, VolumeEntry)> {
    use gb_clay::{Prim, Ring, SectionRing};
    let uid = json::s(part, "uid").unwrap_or("");
    let path = format!("/parts/{index}/params");
    let params = &part["params"];
    for k in params.as_object().into_iter().flat_map(|o| o.keys()) {
        if !VOLUME_KEYS.contains(&k.as_str()) {
            return Err(err("recipe.unknownField", uid, format!("{path}/{}", pointer(k)), format!("volume has no parameter {k:?}"),
                Some(serde_json::json!(k)), serde_json::json!({"enum":VOLUME_KEYS})));
        }
    }
    let raw = params["anchors"].as_array().filter(|a| a.len() >= 2)
        .ok_or_else(|| err("recipe.invalidField", uid, format!("{path}/anchors"), "anchors is an array of two or more anchors".into(),
            params.get("anchors").cloned(), serde_json::json!({"type":"array","minItems":2,"items":serde_json::json!({"type":"object"})})))?;
    let shape = match params.get("shape").map(|v| v.as_str()) {
        None => "swept", Some(Some(s @ ("swept" | "fusiform"))) => s,
        _ => return Err(err("recipe.invalidField", uid, format!("{path}/shape"), "shape is swept or fusiform".into(), params.get("shape").cloned(), serde_json::json!({"enum":["swept","fusiform"]}))),
    };
    let width = profile(params, "width", 0.03, &path, uid)?;
    let depth = match params.get("depth") { None => width.clone(), Some(_) => profile(params, "depth", 0.03, &path, uid)? };
    let taper = number(params, "taper", 1.0, 0.0, 4.0, &path, uid)?;
    let blend = number(params, "blend", 0.0, 0.0, 1.0, &path, uid)?;
    let samples = number(params, "samples", 24.0, 4.0, 256.0, &path, uid)?.round() as usize;
    let tone = match params.get("tone") { None => None, Some(_) => Some(number(params, "tone", 0.55, 0.0, 1.0, &path, uid)?) };
    let subtract = match params.get("subtract") { None => false, Some(Value::Bool(b)) => *b,
        Some(_) => return Err(err("recipe.invalidField", uid, format!("{path}/subtract"), "subtract is true or false".into(), params.get("subtract").cloned(), serde_json::json!({"type":"boolean"}))) };
    let caps = gb_parts::body::caps(params.get("caps"), uid, &format!("{path}/caps"))?;
    let region = match params.get("region") { None => format!("{uid}{suffix}"), Some(Value::String(r)) if !r.is_empty() => format!("{r}{suffix}"),
        Some(_) => return Err(err("recipe.invalidField", uid, format!("{path}/region"), "region is a name".into(), params.get("region").cloned(), serde_json::json!({"type":"string","minLength":1}))) };
    // Bulges: a smooth bump on one quadrant of the section.
    let mut bulges = vec![];
    for (k, b) in params["bulge"].as_array().into_iter().flatten().enumerate() {
        let at = format!("{path}/bulge/{k}");
        for key in b.as_object().into_iter().flat_map(|o| o.keys()) {
            if !BULGE_KEYS.contains(&key.as_str()) {
                return Err(err("recipe.unknownField", uid, format!("{at}/{}", pointer(key)), format!("a bulge has no field {key:?}"), Some(serde_json::json!(key)), serde_json::json!({"enum":BULGE_KEYS})));
            }
        }
        let t = number(b, "at", 0.5, 0.0, 1.0, &at, uid)?;
        let spread = number(b, "spread", 0.25, 0.01, 1.0, &at, uid)?;
        let amount = number(b, "amount", 0.0, -1.0, 1.0, &at, uid)?;
        let toward = match b.get("toward").and_then(Value::as_str) { Some(d @ ("up" | "down" | "out" | "in")) => d, None => "up",
            _ => return Err(err("recipe.invalidField", uid, format!("{at}/toward"), "toward is up, down, out or in".into(), b.get("toward").cloned(), serde_json::json!({"enum":["up","down","out","in"]}))) };
        bulges.push((t, spread, amount, toward));
    }
    if params.get("bulge").is_some_and(|b| !b.is_array()) {
        return Err(err("recipe.invalidField", uid, format!("{path}/bulge"), "bulge is an array of {at, spread, amount, toward}".into(), params.get("bulge").cloned(), serde_json::json!({"type":"array","minItems":0,"items":serde_json::json!({"type":"object"})})));
    }
    let mut anchors = vec![];
    for (k, a) in raw.iter().enumerate() { anchors.push(anchor::resolve(ctx, a, &format!("{path}/anchors/{k}"), uid, suffix)?); }
    for w in anchors.windows(2) {
        if len(sub(w[1].point, w[0].point)) < 1e-6 {
            return Err(err("volume.collapsedPath", uid, w[1].path.clone(), "two consecutive anchors coincide".into(), Some(serde_json::json!(len(sub(w[1].point,w[0].point)))), serde_json::json!({"type":"number","minimum":1e-6})));
        }
    }
    // Smooth path through the anchors: a cubic Hermite on chord length with
    // finite-difference tangents (Catmull-Rom). It is linear in the anchor
    // points, so the path moves rigidly with them (a per-axis limiter like
    // PCHIP would not).
    let mut chord = vec![0.0];
    for w in anchors.windows(2) { chord.push(chord.last().unwrap() + len(sub(w[1].point, w[0].point))); }
    let total = *chord.last().unwrap();
    let knots: Vec<f64> = chord.iter().map(|c| c / total).collect();
    let pts: Vec<V3> = anchors.iter().map(|a| a.point).collect();
    let m = pts.len();
    let slopes: Vec<V3> = (0..m).map(|k| {
        let (a, b) = (k.saturating_sub(1), (k + 1).min(m - 1));
        scale(sub(pts[b], pts[a]), 1.0 / (knots[b] - knots[a]))
    }).collect();
    let at = |t: f64| -> V3 {
        let t = t.clamp(0.0, 1.0);
        let k = knots.windows(2).position(|w| t <= w[1]).unwrap_or(m - 2);
        let h = knots[k + 1] - knots[k];
        let u = (t - knots[k]) / h;
        let (h00, h10, h01, h11) = (2.0 * u * u * u - 3.0 * u * u + 1.0, u * u * u - 2.0 * u * u + u, -2.0 * u * u * u + 3.0 * u * u, u * u * u - u * u);
        add(add(scale(pts[k], h00), scale(slopes[k], h10 * h)), add(scale(pts[k + 1], h01), scale(slopes[k + 1], h11 * h)))
    };
    let tangent = |t: f64| { let (a, b) = (at((t - 1e-4).max(0.0)), at((t + 1e-4).min(1.0))); norm(sub(b, a)) };
    // The first anchor's frame, transported along the path: x is "out", y "up".
    let mut lateral = anchors[0].axes[0];
    let n = samples.max(2 * anchors.len());
    let mut rings = vec![];
    let (mut rmin, mut rmax) = (f64::INFINITY, 0.0f64);
    for i in 0..=n {
        let t = i as f64 / n as f64;
        let tn = tangent(t);
        lateral = norm(sub(lateral, scale(tn, dot(lateral, tn))));
        if !lateral.iter().all(|x| x.is_finite()) || len(lateral) < 0.5 { lateral = norm(cross(anchors[0].axes[1], tn)); }
        let up = cross(tn, lateral);
        let spindle = if shape == "fusiform" { (std::f64::consts::PI * t).sin().max(0.0).powf(0.6).max(0.08) } else { 1.0 };
        let k = spindle * (1.0 + (taper - 1.0) * t);
        let (w, d) = (sample(&width, t) * k, sample(&depth, t) * k);
        let mut r = [w, w, d, d]; // out, in, up, down
        for &(bt, spread, amount, toward) in &bulges {
            let x = ((t - bt) / spread).abs();
            if x < 1.0 {
                let bump = amount * 0.5 * (1.0 + (std::f64::consts::PI * x).cos());
                let q = match toward { "out" => 0, "in" => 1, "up" => 2, _ => 3 };
                r[q] = (r[q] + bump).max(1e-4);
            }
        }
        rmin = rmin.min(r.iter().copied().fold(f64::INFINITY, f64::min));
        rmax = rmax.max(r.iter().copied().fold(0.0, f64::max));
        rings.push(SectionRing { ring: Ring { c: at(t), n: tn, a: lateral, ra: r[0], b: up, rb: r[2] }, ra_neg: r[1], rb_neg: r[3], exponent: 2.0 });
    }
    let rings = gb_clay::round_section_ends(rings, caps);
    // Skin: the anchors' weights blended by path position.
    let path_pts: Vec<(f64, V3)> = (0..=n).map(|i| { let t = i as f64 / n as f64; (t, at(t)) }).collect();
    let anchor_w: Vec<Vec<(String, f64)>> = anchors.iter().map(|a| a.weights.clone()).collect();
    let knots_w = knots.clone();
    let weights = std::sync::Arc::new(move |p: V3| -> Vec<(String, f64)> {
        let t = path_pts.iter().min_by(|a, b| len(sub(a.1, p)).total_cmp(&len(sub(b.1, p)))).map(|x| x.0).unwrap_or(0.0);
        let k = knots_w.windows(2).position(|w| t <= w[1]).unwrap_or(knots_w.len() - 2);
        let f = ((t - knots_w[k]) / (knots_w[k + 1] - knots_w[k]).max(1e-12)).clamp(0.0, 1.0);
        let mut out: Vec<(String, f64)> = vec![];
        for (w, s) in [(&anchor_w[k], 1.0 - f), (&anchor_w[k + 1], f)] {
            for (b, x) in w { match out.iter_mut().find(|(n, _)| n == b) { Some(e) => e.1 += s * x, None => out.push((b.clone(), s * x)) } }
        }
        out.retain(|(_, x)| *x > 1e-9);
        out
    });
    let mut prim = Prim::section_loft(rings).tag(&format!("{uid}{suffix}")).blend(blend).tone(tone).weights(weights);
    prim.subtract = subtract;
    Ok((prim, VolumeEntry { name: format!("{uid}{suffix}"), uid: uid.into(), source: index, shape: shape.into(), anchors, region,
        min_radius: rmin, max_radius: rmax, subtract }))
}

/// Volumes thinner than the clay resolution: a section radius under one
/// voxel does not survive meshing (it breaks up or vanishes). One warning
/// per profile, at the profile's pointer, from the authored radii times the
/// taper (fusiform ends always thin and are not counted).
pub fn resolution_warnings(recipe: &Value) -> Vec<Diagnostic> {
    let voxel = json::f(recipe.get("clay").unwrap_or(&Value::Null), "voxel", 0.008);
    let mut out = vec![];
    for (i, part) in json::arr(recipe, "parts").iter().enumerate() {
        if json::s(part, "part") != Some("volume") { continue; }
        let params = &part["params"];
        let uid = json::s(part, "uid").unwrap_or("");
        // Finer clay that names this volume.
        let named = |d: &Value| d["on"] == uid || json::arr(d, "on").iter().any(|n| n == uid);
        let voxel = recipe["clay"]["detail"].as_object().into_iter().flatten().filter(|(_, d)| named(d)).filter_map(|(_, d)| d["voxel"].as_f64()).fold(voxel, f64::min);
        let taper = json::f(params, "taper", 1.0).min(1.0);
        for key in ["width", "depth"] {
            let radii: Vec<f64> = match params.get(key) {
                Some(Value::Number(n)) => n.as_f64().into_iter().collect(),
                Some(Value::Array(rows)) => rows.iter().filter_map(|r| r.get(1).and_then(Value::as_f64)).collect(),
                _ => continue,
            };
            let least = radii.iter().copied().fold(f64::INFINITY, f64::min) * taper;
            if least.is_finite() && least < voxel {
                out.push(Diagnostic::warning("volume.belowResolution", uid, format!("/parts/{i}/params/{key}"),
                    format!("volume {uid} {key} falls to {least:.4}, below the clay voxel {voxel}"),
                    Some(serde_json::json!(least)), serde_json::json!({"type":"number","minimum":voxel})));
            }
        }
    }
    out
}
