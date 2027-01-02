//! `row` on a part: many pieces from one entry.
//!
//! ```json
//! {"uid": "plate", "part": "prims", "mount": {"bind": ["hips", "chest", 0], "theta": 90},
//!  "params": {"shapes": [{"type": "plate", "length": 0.1, "width": 0.08}]},
//!  "row": {"count": 9, "to": {"mount": {"bind": ["hips", "chest", 1]}}}}
//! ```
//! The part as written is the first piece. `to` holds the values of the last
//! one, or a list of stops with a `t` from 0 to 1. Each number moves in a
//! straight line between the stops that name it. `vary` then moves numbers by
//! chance, and `clump` draws the pieces together in groups. The pieces are ordinary parts
//! named `plate_1`, `plate_2` and so on. Only the build sees them: the recipe
//! keeps the one entry.
use crate::{diagnostic::Diagnostic, json, math::lerp, Recipe};
use anyhow::Result;
use serde_json::{json, Value};
use std::borrow::Cow;

/// Fields of a part's `row`.
use crate::field_fact::{keys as fact_keys, FieldFact, FieldGroup};
const ROW_FIELDS: [FieldFact; 5] = [
    FieldFact::with_example("count", "Whole number 1..200; generated pieces are UID_1, UID_2, etc. A part mounted on a row must name one actual piece, not the base row UID.", r#"8"#),
    FieldFact::new("to", "Object of edits at final piece or array of {t,...edits}; only existing numeric values may change. Base at t=0; each number interpolates linearly between stops naming it."),
    FieldFact::new("vary", "Map/array matching existing numeric fields, amplitudes varied by deterministic seed; null or 0 leaves array member alone."),
    FieldFact::new("clump", "Group spacing: size and by."),
    FieldFact::new("seed", "Unsigned integer for deterministic variation; default 0."),
];
pub const ROW_KEYS: [&str; 5] = fact_keys(&ROW_FIELDS);
const STOP_TIME: [FieldFact; 1] = [FieldFact::new("t", "Stop fraction strictly increasing above previous stop, from above 0 through 1; base is 0.")];
const CLUMP_FIELDS: [FieldFact; 2] = [
    FieldFact::new("size", "Required integer pieces per group, at least 2."),
    FieldFact::new("by", "Clumping strength 0..0.9; default 0.5. Moves each piece's interpolation fraction toward the group midpoint, affecting every field in to, not just placement."),
];
const CLUMP_KEYS: [&str; 2] = fact_keys(&CLUMP_FIELDS);
pub(crate) fn field_groups() -> Vec<FieldGroup> {
    vec![FieldGroup::new("parts.row", &ROW_FIELDS),
         FieldGroup::new("parts.row.to", &STOP_TIME).rows(),
         FieldGroup::new("parts.row.clump", &CLUMP_FIELDS)]
}
pub const MAX_PIECES: usize = 200;
// Each placed instance participates in multiple anatomy/attachment/skin
// tables; some are pairwise. Bound the aggregate before expanding recipe
// rows (including both sides), rather than each individual row alone.
pub const MAX_EXPANDED_INSTANCES: usize = 8_192;
// Encoded mesh triangles are duplicated by row expansion and then decoded.
// This is a source/working-set bound, not the requested export LOD budget.
pub const MAX_AUTHORED_MESH_TRIANGLES: usize = 2_000_000;
const MAX_EXPANDED_MESH_TEXT_BYTES: usize = 256 * 1024 * 1024;

fn resource_limit(path: &str, count: usize, limit: usize, what: &str) -> anyhow::Error {
    let code = match what {
        "expanded instances" => "recipe.instanceBudget",
        "authored mesh triangles" => "recipe.meshTriangleBudget",
        "expanded mesh payload bytes" => "recipe.meshPayloadBudget",
        _ => unreachable!("unknown row budget"),
    };
    Diagnostic::error(code, "", path, format!("estimated {count} {what}; limit {limit}"), Some(json!(count)),
        json!({"type":"integer","maximum":limit})).into()
}

// Count only. No cloning or generating shapes, and no interpolation of row
// values. Only numeric row fields can vary; mesh payload strings cannot.
pub fn max_instance_sides(recipe: &Recipe, group: &str, item: &Value) -> usize {
    let paired_limb = item["onLimb"].as_str().is_some_and(|uid| recipe.limbs().iter().any(|l| l["uid"].as_str() == Some(uid) && l["mirror"] != false));
    let paired = item["mirror"] != false && (group == "limbs" || item["mirror"] == true ||
        item["on"].is_string() || paired_limb || item["mount"]["socket"].is_string());
    if paired { 2 } else { 1 }
}

fn preflight(recipe: &Recipe, instance_limit: usize, triangle_limit: usize, text_limit: usize) -> Result<(usize, usize)> {
    let mut instances = 0usize;
    let mut triangles = 0usize;
    let mut mesh_text = 0usize;
    for (group, items) in [("limbs", recipe.limbs()), ("parts", recipe.parts())] {
        for (i, item) in items.iter().enumerate() {
            let path = format!("/{group}/{i}");
            let copies = if item.get("row").is_some() {
                count(item).filter(|n| (1..=MAX_PIECES).contains(n))
                    .ok_or_else(|| Diagnostic::error("recipe.invalidRow", json::s(item, "uid").unwrap_or(""),
                        format!("{path}/row/count"), format!("count must be a whole number from 1 to {MAX_PIECES}"), item["row"].get("count").cloned(),json!({"type":"integer","minimum":1,"maximum":MAX_PIECES})))?
            } else { 1 };
            // Socket sides require the resolved rig to know exactly; charge
            // both possible sides before generating it.
            let placed = copies.checked_mul(max_instance_sides(recipe, group, item))
                .ok_or_else(|| resource_limit(&path, usize::MAX, instance_limit, "expanded instances"))?;
            instances = instances.checked_add(placed)
                .ok_or_else(|| resource_limit(&path, usize::MAX, instance_limit, "expanded instances"))?;
            if instances > instance_limit {
                return Err(resource_limit(&path, instances, instance_limit, "expanded instances"));
            }
            // Encoded triangles are 12 bytes each, or 16 base64 characters.
            // All uses count, including meshes sampled into clay, because
            // those payloads must also be decoded during construction.
            for (prefix, list) in [
                ("params/shapes", json::arr(&item["params"], "shapes")),
                ("shapes", json::arr(item, "shapes")),
                ("tip/params/shapes", json::arr(&item["tip"]["params"], "shapes")),
            ] {
                for (j, shape) in list.iter().enumerate().filter(|(_, s)| s["type"] == "mesh") {
                    let path = format!("{path}/{prefix}/{j}/mesh");
                    let encoded_tri = shape["mesh"]["triangles"].as_str().map_or(0, str::len);
                    let encoded_vert = shape["mesh"]["vertices"].as_str().map_or(0, str::len);
                    let n = encoded_tri.div_ceil(16);
                    triangles = n.checked_mul(placed).and_then(|n| triangles.checked_add(n))
                        .ok_or_else(|| resource_limit(&path, usize::MAX, triangle_limit, "authored mesh triangles"))?;
                    if triangles > triangle_limit {
                        return Err(resource_limit(&path, triangles, triangle_limit, "authored mesh triangles"));
                    }
                    mesh_text = encoded_tri.checked_add(encoded_vert).and_then(|n| n.checked_mul(placed))
                        .and_then(|n| mesh_text.checked_add(n))
                        .ok_or_else(|| resource_limit(&path, usize::MAX, text_limit, "expanded mesh payload bytes"))?;
                    if mesh_text > text_limit {
                        return Err(resource_limit(&path, mesh_text, text_limit, "expanded mesh payload bytes"));
                    }
                }
            }
        }
    }
    // Charge maximum surface placements before copying any encoded prototype.
    for (name, cover) in recipe.get("cover").as_object().into_iter().flatten() {
        let path=format!("/cover/{}",crate::diagnostic::pointer(name));
        let n=cover["count"].as_u64().and_then(|n|usize::try_from(n).ok()).filter(|&n|(1..=instance_limit).contains(&n))
            .ok_or_else(||Diagnostic::error("recipe.invalidRow",name,format!("{path}/count"),format!("expected positive count within {instance_limit}"),cover.get("count").cloned(),json!({"type":"integer","minimum":1,"maximum":instance_limit})))?;
        instances=instances.checked_add(n).ok_or_else(||resource_limit(&path,usize::MAX,instance_limit,"expanded instances"))?;
        if instances>instance_limit { return Err(resource_limit(&path,instances,instance_limit,"expanded instances")); }
        for shape in json::arr(&cover["params"],"shapes").iter().filter(|s|s["type"]=="mesh") {
            let t=shape["mesh"]["triangles"].as_str().map_or(0,str::len);
            let v=shape["mesh"]["vertices"].as_str().map_or(0,str::len);
            triangles=t.div_ceil(16).checked_mul(n).and_then(|x|x.checked_add(triangles)).ok_or_else(||resource_limit(&path,usize::MAX,triangle_limit,"authored mesh triangles"))?;
            if triangles>triangle_limit { return Err(resource_limit(&path,triangles,triangle_limit,"authored mesh triangles")); }
            mesh_text=t.checked_add(v).and_then(|x|x.checked_mul(n)).and_then(|x|x.checked_add(mesh_text)).ok_or_else(||resource_limit(&path,usize::MAX,text_limit,"expanded mesh payload bytes"))?;
            if mesh_text>text_limit { return Err(resource_limit(&path,mesh_text,text_limit,"expanded mesh payload bytes")); }
        }
    }
    Ok((instances, triangles))
}


/// The UID of piece `k`, counted from 0.
pub fn piece(uid: &str, k: usize) -> String { format!("{uid}_{}", k + 1) }

/// How many pieces a part stands for, when it is a row.
pub fn count(part: &Value) -> Option<usize> { part["row"]["count"].as_u64().and_then(|n| usize::try_from(n).ok()) }

type RowIssue = (String, String, Option<Value>, Value);

/// `base` at `t`, given the stops that name it, in order.
fn blend(base: &Value, stops: &[(Option<usize>, f64, &Value)], t: f64, path: &str) -> std::result::Result<Value, RowIssue> {
    if stops.is_empty() { return Ok(base.clone()); }
    match base {
        Value::Number(first) => {
            let mut from = (0.0, first.as_f64().unwrap_or(0.0));
            for (i, at, v) in stops {
                let Some(v) = v.as_f64() else { return Err((stop_path(*i,path), format!("the first piece has the number {first} here, not {v}"),Some((*v).clone()),json!({"type":"number"}))) };
                if t <= *at { return Ok(json!(if t == *at { v } else { lerp(from.1, v, (t - from.0) / (at - from.0)) })); }
                from = (*at, v);
            }
            Ok(json!(from.1))
        }
        Value::Object(o) => {
            let mut out = o.clone();
            for (i, _, s) in stops {
                let Some(s) = s.as_object() else { return Err((stop_path(*i,path), "the first piece has an object here".into(),Some((*s).clone()),json!({"type":"object"}))) };
                if let Some(k) = s.keys().find(|k| !o.contains_key(*k)) {
                    return Err((stop_path(*i,&format!("{path}/{}", crate::diagnostic::pointer(k))), format!("the first piece has no {k}, so there is nothing to blend from"),Some(json!(k)),json!({"enum":o.keys().collect::<Vec<_>>()})));
                }
            }
            for (k, v) in out.iter_mut() {
                let named: Vec<(Option<usize>, f64, &Value)> = stops.iter().filter_map(|(i, at, s)| Some((*i,*at, s.get(k)?))).collect();
                *v = blend(v, &named, t, &format!("{path}/{}", crate::diagnostic::pointer(k)))?;
            }
            Ok(Value::Object(out))
        }
        Value::Array(a) => {
            // A list of shapes may name only the first few. A vector is given whole.
            let partial = a.iter().all(Value::is_object);
            for (i, _, s) in stops {
                let n = s.as_array().map(Vec::len);
                if !n.is_some_and(|n| n == a.len() || partial && n < a.len()) { return Err((stop_path(*i,path), format!("the first piece has a list of {} here", a.len()),Some((*s).clone()),json!({"type":"array","minItems":if partial {0} else {a.len()},"maxItems":a.len()}))); }
            }
            a.iter().enumerate().map(|(i, v)| {
                let named: Vec<(Option<usize>, f64, &Value)> = stops.iter().filter_map(|(index, at, s)| Some((*index,*at, s.get(i)?))).collect();
                blend(v, &named, t, &format!("{path}/{i}"))
            }).collect::<std::result::Result<Vec<_>, _>>().map(Value::Array)
        }
        _ => match stops.iter().find(|(_, _, v)| *v != base) {
            Some((i, _, v)) => Err((stop_path(*i,path), format!("only numbers can change along a row, and this goes from {base} to {v}"),Some((*v).clone()),json!({"const":base}))),
            None => Ok(base.clone()),
        },
    }
}

fn stop_path(index: Option<usize>, path: &str) -> String { index.map_or_else(||path.to_string(), |i|format!("/{i}{path}")) }

/// A number from -1 to 1 for each seed and place. A piece keeps its own when
/// the count changes.
fn chance(seed: u64, k: usize, path: &str) -> f64 {
    let mut x = path.bytes().fold(seed ^ (k as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15), |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x >> 11) as f64 / (1u64 << 52) as f64 - 1.0
}

/// Move each number of `v` that `by` names, by up to that much either way.
fn vary(v: &mut Value, by: &Value, path: &str, chance: &dyn Fn(&str) -> f64) -> std::result::Result<(), RowIssue> {
    match by {
        Value::Number(n) => {
            let Some(x) = v.as_f64() else { return Err((path.into(), format!("the piece has {v} here, not a number"),Some(by.clone()),json!({"not":{}}))) };
            *v = json!(x + n.as_f64().unwrap_or(0.0) * chance(path));
        }
        Value::Object(o) => for (k, by) in o {
            let at = format!("{path}/{}", crate::diagnostic::pointer(k));
            let Some(v) = v.get_mut(k) else { return Err((at, format!("the first piece has no {k} to vary"),Some(json!(k)),json!({"not":{}}))) };
            vary(v, by, &at, chance)?;
        },
        Value::Array(a) => for (i, by) in a.iter().enumerate() {
            let at = format!("{path}/{i}");
            // A name in a list stays as it is.
            if by.as_f64() == Some(0.0) || by.is_null() { continue; }
            let Some(v) = v.get_mut(i) else { return Err((at, "the first piece's list is shorter".into(),Some(by.clone()),json!({"not":{}}))) };
            vary(v, by, &at, chance)?;
        },
        _ => return Err((path.into(), format!("variation must be numeric, not {by}"),Some(by.clone()),json!({"type":"number"}))),
    }
    Ok(())
}

// Check the original authored numeric leaves, including a stop no generated
// piece visits, before the existing interpolation/variation logic.
fn authored_numbers(base: &Value, edit: &Value, id: &str, path: &str, varying: bool) -> std::result::Result<(), Diagnostic> {
    let structure = |expected: &str, kind:&str| Diagnostic::error("recipe.invalidField", id, path,
        format!("expected {expected} matching the authored value, got {edit}"), Some(edit.clone()),json!({"type":kind}));
    match base {
        Value::Number(_) => crate::numeric::check(edit, id, path, crate::numeric::Kind::Number)?,
        Value::Object(o) => {
            let e = edit.as_object().ok_or_else(|| structure("an object","object"))?;
            for (key, v) in e {
                if let Some(b) = o.get(key) { authored_numbers(b, v, id, &format!("{path}/{}", crate::diagnostic::pointer(key)), varying)?; }
            }
        }
        Value::Array(a) => {
            let e = edit.as_array().ok_or_else(|| structure("an array","array"))?;
            for (i, v) in e.iter().enumerate() {
                // Vary arrays deliberately use null or zero to leave a member alone.
                if varying && (v.is_null() || v.as_f64() == Some(0.0)) { continue; }
                if let Some(b) = a.get(i) { authored_numbers(b, v, id, &format!("{path}/{i}"), varying)?; }
            }
        }
        _ => {}
    }
    Ok(())
}

/// The pieces of the row `part`, at `parts/index` of its recipe.
fn pieces(part: &Value, index: usize) -> Result<Vec<Value>> {
    pieces_limit(part, index, MAX_PIECES)
}

/// Numeric row variation applied to cover prototypes after roots are chosen.
pub fn cover_variants(part: &Value, index: usize) -> Result<Vec<Value>> {
    pieces_limit(part, index, MAX_EXPANDED_INSTANCES)
}

fn pieces_limit(part: &Value, index: usize, limit: usize) -> Result<Vec<Value>> {
    let uid = json::s(part, "uid").unwrap_or("");
    let fail = |path: String, message: String, received:Option<Value>,allowed:Value| -> anyhow::Error {
        Diagnostic::error("recipe.invalidRow", uid, format!("/parts/{index}/row{path}"), format!("part {uid}: {message}"), received,allowed).into()
    };
    let row = part["row"].as_object().ok_or_else(|| fail(String::new(), "row must be an object".into(), part.get("row").cloned(),json!({"type":"object"})))?;
    if let Some(k) = row.keys().find(|k| !ROW_KEYS.contains(&k.as_str())) {
        return Err(fail(format!("/{}", crate::diagnostic::pointer(k)), format!("row has no field {k:?}"), Some(json!(k)),json!({"enum":ROW_KEYS})));
    }
    let path = format!("/parts/{index}/row");
    crate::numeric::numbers(&part["row"], uid, &path, &["count", "seed"])?;
    crate::numeric::numbers(&part["row"]["clump"], uid, &format!("{path}/clump"), &["size", "by"])?;
    let n = count(part).filter(|n| (1..=limit).contains(n))
        .ok_or_else(|| fail("/count".into(), format!("count must be a whole number from 1 to {limit}"), row.get("count").cloned(),json!({"type":"integer","minimum":1,"maximum":limit})))?;
    if part["part"] != "prims" || part["params"].get("joints").is_some() {
        return Err(fail(String::new(), "only a prims part without joints can be a row".into(), Some(json!({"part":part.get("part"),"joints":part["params"].get("joints")})),json!({"properties":{"part":{"const":"prims"},"joints":{"not":{}}}})));
    }
    let mut base = part.clone();
    base.as_object_mut().unwrap().remove("row");
    if let Some(to) = row.get("to") {
        if let Some(stops) = to.as_array() {
            for (i, stop) in stops.iter().enumerate() {
                let at = format!("{path}/to/{i}");
                crate::numeric::field(stop, uid, &at, STOP_TIME[0].key, crate::numeric::Kind::Number)?;
                authored_numbers(&base, stop, uid, &at, false)?;
            }
        } else { authored_numbers(&base, to, uid, &format!("{path}/to"), false)?; }
    }
    if let Some(by) = row.get("vary") { authored_numbers(&base, by, uid, &format!("{path}/vary"), true)?; }
    let stops: Vec<(f64, Value)> = match row.get("to") {
        None => vec![],
        Some(Value::Array(a)) => a.iter().map(|s| {
            let mut s = s.clone();
            let t = s.as_object_mut().and_then(|o| o.remove("t")).and_then(|t| t.as_f64());
            (t.unwrap_or(f64::NAN), s)
        }).collect(),
        Some(to) => vec![(1.0, to.clone())],
    };
    let mut last = 0.0;
    for (i, (t, _)) in stops.iter().enumerate() {
        if !(*t > last && *t <= 1.0) { return Err(fail(format!("/to/{i}/t"), "each stop needs a t above the one before it, up to 1".into(), row.get("to").and_then(|v|v.get(i)).and_then(|v|v.get("t")).cloned(),json!({"type":"number","exclusiveMinimum":last,"maximum":1}))); }
        last = *t;
    }
    let stops: Vec<(Option<usize>,f64, &Value)> = stops.iter().enumerate().map(|(i,(t,v))| ((row.get("to").is_some_and(Value::is_array)).then_some(i),*t, v)).collect();
    let seed = match row.get("seed") { None => 0, Some(s) => s.as_u64().ok_or_else(|| fail("/seed".into(), "seed must be a whole number".into(), Some(s.clone()),json!({"type":"integer","minimum":0})))? };
    let clump = match row.get("clump") {
        None => None,
        Some(c) => {
            if let Some(k) = c.as_object().and_then(|o| o.keys().find(|k| !CLUMP_KEYS.contains(&k.as_str()))) { return Err(fail(format!("/clump/{}", crate::diagnostic::pointer(k)), format!("clump has no field {k:?}"), Some(json!(k)),json!({"enum":CLUMP_KEYS}))); }
            let (size, by) = (c["size"].as_u64().filter(|s| *s >= 2), c.get("by").map_or(Some(0.5), Value::as_f64).filter(|b| (0.0..=0.9).contains(b)));
            let (Some(size), Some(by)) = (size, by) else { return Err(fail("/clump".into(), "clump needs a size of 2 or more pieces, and by from 0 to 0.9".into(), Some(c.clone()),json!({"type":"object","required":["size"],"properties":{"size":{"type":"integer","minimum":2},"by":{"type":"number","minimum":0,"maximum":0.9}}}))) };
            Some((usize::try_from(size).unwrap_or(usize::MAX).min(n.max(2)), by))
        }
    };
    (0..n).map(|k| {
        let place = |k: f64| if n > 1 { k / (n - 1) as f64 } else { 0.0 };
        let t = clump.map_or(place(k as f64), |(size, by)| {
            // Towards the middle of its own group. The last may be a small one.
            let first = k / size * size;
            let middle = 0.5 * (first + (first + size).min(n) - 1) as f64;
            lerp(place(k as f64), place(middle), by)
        });
        let mut p = blend(&base, &stops, t, "").map_err(|(at, why,received,allowed)| fail(format!("/to{at}"), format!("to{at}: {why}"), received,allowed))?;
        if let Some(by) = row.get("vary") {
            vary(&mut p, by, "", &|at| chance(seed, k, at)).map_err(|(at, why,received,allowed)| fail(format!("/vary{at}"), format!("vary{at}: {why}"), received,allowed))?;
        }
        p["uid"] = json!(piece(uid, k));
        // A piece knows its place, for the order it lies in.
        if p["layer"].is_object() { p["layer"]["_row"] = json!(uid); p["layer"]["_index"] = json!(k); p["layer"]["_count"] = json!(n); }
        Ok(p)
    }).collect()
}

impl Recipe {
    /// This recipe with every row written out as parts. A recipe without rows
    /// is returned as it is.
    pub fn expanded(&self) -> Result<Cow<'_, Recipe>> {
        preflight(self, MAX_EXPANDED_INSTANCES, MAX_AUTHORED_MESH_TRIANGLES, MAX_EXPANDED_MESH_TEXT_BYTES)?;
        if self.parts().iter().all(|p| p.get("row").is_none()) { return Ok(Cow::Borrowed(self)); }
        let mut parts = self.parts().to_vec();
        let mut rows: Vec<(String, Vec<String>)> = vec![];
        for (i, part) in self.parts().iter().enumerate().filter(|(_, p)| p.get("row").is_some()) {
            // The rest go last, so an error still points at the right entry.
            let mut all = pieces(part, i)?.into_iter();
            rows.push((json::s(part, "uid").unwrap_or("").into(), (0..all.len()).map(|k| piece(json::s(part, "uid").unwrap_or(""), k)).collect()));
            parts[i] = all.next().unwrap();
            parts.extend(all);
        }
        let row = |v: &Value| v.as_str().and_then(|s| rows.iter().find(|(uid, _)| uid == s));
        for (i, p) in parts.iter().enumerate() {
            if let Some((uid, names)) = row(&p["on"]) {
                return Err(Diagnostic::error("rig.unknownHost", json::s(p, "uid").unwrap_or(""), format!("/parts/{i}/on"),
                    format!("{uid} is a row of {} pieces", names.len()), Some(json!(uid)),json!({"enum":names})).into());
            }
        }
        let mut v = self.0.clone();
        v["parts"] = json!(parts);
        // Lying over a row is lying over each of its pieces.
        for p in v["parts"].as_array_mut().into_iter().flatten().filter(|p| p["layer"]["over"].is_string() || p["layer"]["over"].is_array()) {
            let to: Vec<Value> = match &p["layer"]["over"] { Value::Array(a) => a.clone(), t => vec![t.clone()] };
            p["layer"]["over"] = to.iter().flat_map(|t| row(t).map_or(vec![t.clone()], |(_, names)| names.iter().map(|n| json!(n)).collect())).collect();
        }
        // A connection to a row is one to each of its pieces.
        for group in ["limbs", "parts"] {
            for item in v[group].as_array_mut().into_iter().flatten() {
                let all = match &mut item["connect"] { Value::Array(a) => a.iter_mut().collect(), Value::Null => { item.as_object_mut().unwrap().remove("connect"); continue } c => vec![c] };
                for c in all.into_iter().filter(|c| c.is_object()) {
                    let to: Vec<Value> = match &c["to"] { Value::Array(a) => a.clone(), Value::Null => { c.as_object_mut().unwrap().remove("to"); continue } t => vec![t.clone()] };
                    if to.iter().any(|t| row(t).is_some()) {
                        c["to"] = to.iter().flat_map(|t| row(t).map_or(vec![t.clone()], |(_, names)| names.iter().map(|n| json!(n)).collect())).collect();
                    }
                }
            }
        }
        // A touch of a row is one of all its pieces together.
        for t in v.pointer_mut("/motion/touches").and_then(Value::as_array_mut).into_iter().flatten() {
            for side in t["between"].as_array_mut().into_iter().flatten() {
                let Some(s) = side.as_str() else { continue };
                *side = json!(s.split('+').map(|p| {
                    let (uid, end) = ["_L", "_R"].iter().find_map(|e| Some((p.strip_suffix(e)?, *e))).unwrap_or((p, ""));
                    row(&json!(p)).map(|r| (r, "")).or_else(|| row(&json!(uid)).map(|r| (r, end))).map_or(p.to_string(), |((_, names), end)| names.iter().map(|n| format!("{n}{end}")).collect::<Vec<_>>().join("+"))
                }).collect::<Vec<_>>().join("+"));
            }
        }
        Ok(Cow::Owned(Recipe(v)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recipe(row: Value) -> Recipe {
        Recipe(json!({"limbs": [{"uid": "arm", "connect": {"mode": "clear", "to": "quill"}}], "parts": [
            {"uid": "quill", "part": "prims", "onLimb": "arm", "at": 0.1, "orient": "face", "params": {"yaw": 10, "shapes": [{"type": "plate", "length": 1.0, "width": 0.2}, {"type": "plate", "length": 0.5}]}, "row": row},
            {"uid": "eye", "part": "prims"}]}))
    }
    fn why(row: Value) -> Diagnostic { recipe(row).expanded().unwrap_err().downcast::<Diagnostic>().unwrap() }

    #[test]
    fn aggregate_row_count_is_checked_before_expansion() {
        let make = |n| Recipe(json!({"parts": (0..n).map(|i| json!({
            "uid":format!("row{i}"),"part":"prims","mirror":false,"row":{"count":200}
        })).collect::<Vec<_>>()}));
        let many = make(100);
        let d=many.expanded().unwrap_err().downcast::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("recipe.instanceBudget","/parts/40"));
        assert_eq!(d.received,Some(json!(8200)));
        assert_eq!(d.allowed["maximum"],json!(8192));
        assert_eq!(preflight(&make(2),400,100,100).unwrap().0,400);
        assert!(preflight(&make(2),399,100,100).is_err());
        let pair = Recipe(json!({"parts":[{"uid":"row","mirror":true,"row":{"count":64}}]}));
        assert_eq!(preflight(&pair,128,100,100).unwrap().0,128);
        assert!(preflight(&pair,127,100,100).is_err());
    }

    #[test]
    fn expanded_mesh_triangle_and_text_counts_do_not_decode_or_clone() {
        let r = Recipe(json!({"parts":[{"uid":"row","mirror":false,"row":{"count":3},
            "params":{"shapes":[{"type":"mesh","mesh":{"triangles":"AAAAAAAAAAAAAAAA","vertices":"AAAAAAAAAAAAAAAA"}}]}}]}));
        assert_eq!(preflight(&r,3,3,96).unwrap(),(3,3));
        for (e,code,count,limit) in [(preflight(&r,3,2,96).unwrap_err(),"recipe.meshTriangleBudget",3,2),(preflight(&r,3,3,95).unwrap_err(),"recipe.meshPayloadBudget",96,95)] {
            let d=e.downcast::<Diagnostic>().unwrap();
            assert_eq!((d.code,d.path.as_str()),(code,"/parts/0/params/shapes/0/mesh"));
            assert_eq!(d.received,Some(json!(count)));
            assert_eq!(d.allowed["maximum"],json!(limit));
        }
    }

    #[test]
    fn numeric_row_errors_use_the_authored_pointer_even_for_unused_stops() {
        let r = recipe(json!({"count":1,"to":[{"t":0.5,"at":0.5},{"t":1.0,"params":{"shapes":[{"length":"2"}]}}]}));
        let d = r.expanded().unwrap_err();
        assert_eq!(d.downcast_ref::<Diagnostic>().unwrap().path, "/parts/0/row/to/1/params/shapes/0/length");
        let r = recipe(json!({"count":1,"to":[{"t":0.5,"at":0.5},{"t":1.0,"params":{"shapes":"not a list"}}]}));
        let d = r.expanded().unwrap_err();
        assert_eq!(d.downcast_ref::<Diagnostic>().unwrap().path, "/parts/0/row/to/1/params/shapes");
        let r = recipe(json!({"count":2,"vary":{"params":{"yaw":true}}}));
        let d = r.expanded().unwrap_err();
        assert_eq!(d.downcast_ref::<Diagnostic>().unwrap().path, "/parts/0/row/vary/params/yaw");
        let r = recipe(json!({"count":2,"to":{"params":{"yaw":null}}}));
        let d = r.expanded().unwrap_err();
        assert_eq!(d.downcast_ref::<Diagnostic>().unwrap().path, "/parts/0/row/to/params/yaw");
    }

    #[test]
    fn numbers_blend_between_the_stops_that_name_them() {
        let r = recipe(json!({"count": 5, "to": [{"t": 0.5, "params": {"shapes": [{"length": 3.0}]}}, {"t": 1.0, "at": 0.9, "params": {"yaw": 50, "shapes": [{"length": 2.0}]}}]}));
        let e = r.expanded().unwrap();
        let find = |u: &str| e.parts().iter().find(|p| p["uid"] == u).unwrap().clone();
        let of = |path: &str| (1..=5).map(|k| find(&format!("quill_{k}")).pointer(path).unwrap().as_f64().unwrap()).map(|x| (x * 1e6).round() / 1e6).collect::<Vec<_>>();
        assert_eq!(of("/at"), [0.1, 0.3, 0.5, 0.7, 0.9], "not held back by the stop that leaves it out");
        assert_eq!(of("/params/shapes/0/length"), [1.0, 2.0, 3.0, 2.5, 2.0]);
        assert_eq!(of("/params/shapes/1/length"), [0.5; 5]);
        assert_eq!(of("/params/yaw"), [10., 20., 30., 40., 50.]);
        // Other entries keep their place, and the row its one.
        assert_eq!((&e.parts()[0]["uid"], &e.parts()[1]["uid"], e.parts().len()), (&json!("quill_1"), &json!("eye"), 6));
        assert!(e.parts().iter().all(|p| p.get("row").is_none()));
        assert_eq!(e.limbs()[0]["connect"]["to"].as_array().unwrap().len(), 5);
        assert_eq!(r.parts().len(), 2, "the recipe itself is unchanged");
        assert!(matches!(e.expanded().unwrap(), Cow::Borrowed(_)));
    }

    #[test]
    fn pieces_vary_by_chance_and_gather_in_clumps() {
        let of = |row: Value, path: &str| -> Vec<f64> { recipe(row).expanded().unwrap().parts().iter().filter(|p| p["uid"].as_str().unwrap().starts_with("quill")).map(|p| (p["uid"].as_str().unwrap()[6..].parse::<usize>().unwrap(), p.pointer(path).unwrap().as_f64().unwrap())).collect::<std::collections::BTreeMap<_, _>>().into_values().collect() };
        let row = |n: usize, seed: u64| json!({"count": n, "seed": seed, "to": {"at": 0.9}, "vary": {"params": {"yaw": 5, "shapes": [{"length": 0.2}]}}});
        let yaw = of(row(9, 1), "/params/yaw");
        assert!(yaw.iter().all(|y| (5.0..=15.0).contains(y)) && yaw.windows(2).all(|w| w[0] != w[1]), "{yaw:?}");
        assert!(yaw.iter().any(|y| *y > 12.0) && yaw.iter().any(|y| *y < 8.0), "{yaw:?}");
        assert_eq!(yaw, of(row(9, 1), "/params/yaw"));
        assert_ne!(yaw, of(row(9, 2), "/params/yaw"));
        // One more piece leaves the others' chance as it was, and what isn't named is even.
        assert_eq!(yaw[..], of(row(10, 1), "/params/yaw")[..9]);
        assert!((of(row(9, 1), "/at")[4] - 0.5).abs() < 1e-9);
        let at = of(json!({"count": 7, "to": {"at": 0.7}, "clump": {"size": 3, "by": 0.5}}), "/at");
        let gaps: Vec<f64> = at.windows(2).map(|w| ((w[1] - w[0]) * 1e6).round() / 1e6).collect();
        assert_eq!(gaps, [0.05, 0.05, 0.2, 0.05, 0.05, 0.15], "{at:?}");
    }

    #[test]
    fn a_row_that_cannot_be_built_says_what_to_change() {
        for (row,path,actual) in [
            (json!({"count":0}),"/count",json!(0)),
            (json!({"count":2,"too":{}}),"/too",json!("too")),
            (json!({"count":2,"to":{"orient":"native"}}),"/to/orient",json!("native")),
            (json!({"count":2,"to":{"theta":9}}),"/to/theta",json!("theta")),
            (json!({"count":2,"to":[{"t":0.5,"at":1},{"t":0.5,"at":2}]}),"/to/1/t",json!(0.5)),
            (json!({"count":2,"vary":{"theta":9}}),"/vary/theta",json!("theta")),
            (json!({"count":2,"vary":{"orient":9}}),"/vary/orient",json!(9)),
            (json!({"count":2,"clump":{"size":1}}),"/clump",json!({"size":1})),
        ] {
            let d=why(row);
            assert_eq!(d.code,"recipe.invalidRow");
            assert_eq!(d.path,format!("/parts/0/row{path}"));
            assert_eq!(d.received,Some(actual));
        }
        let mut r = recipe(json!({"count": 2}));
        r.0["parts"][1]["on"] = json!("quill");
        let d=r.expanded().unwrap_err().downcast::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("rig.unknownHost","/parts/1/on"));
        assert_eq!(d.received,Some(json!("quill")));
        assert_eq!(d.allowed["enum"],json!(["quill_1","quill_2"]));
    }
}
