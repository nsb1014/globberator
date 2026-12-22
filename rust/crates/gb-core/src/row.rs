//! `row` on a part: many pieces from one entry.
//!
//! ```json
//! {"uid": "plate", "part": "prims", "mount": {"bind": ["hips", "chest", 0], "theta": 90},
//!  "params": {"shapes": [{"type": "plate", "length": 0.1, "width": 0.08}]},
//!  "row": {"count": 9, "to": {"mount": {"bind": ["hips", "chest", 1]}}}}
//! ```
//! The part as written is the first piece. `to` holds the values of the last
//! one, or a list of stops with a `t` from 0 to 1. Each number moves in a
//! straight line between the stops that name it. The pieces are ordinary parts
//! named `plate_1`, `plate_2` and so on. Only the build sees them: the recipe
//! keeps the one entry.
use crate::{diagnostic::Diagnostic, json, math::lerp, Recipe};
use anyhow::Result;
use serde_json::{json, Value};
use std::borrow::Cow;

/// Fields of a part's `row`.
pub const ROW_KEYS: [&str; 2] = ["count", "to"];
pub const MAX_PIECES: usize = 200;

/// The UID of piece `k`, counted from 0.
pub fn piece(uid: &str, k: usize) -> String { format!("{uid}_{}", k + 1) }

/// How many pieces a part stands for, when it is a row.
pub fn count(part: &Value) -> Option<usize> { part["row"]["count"].as_u64().map(|n| n as usize) }

/// `base` at `t`, given the stops that name it, in order.
fn blend(base: &Value, stops: &[(f64, &Value)], t: f64, path: &str) -> std::result::Result<Value, (String, String)> {
    if stops.is_empty() { return Ok(base.clone()); }
    match base {
        Value::Number(first) => {
            let mut from = (0.0, first.as_f64().unwrap_or(0.0));
            for (at, v) in stops {
                let Some(v) = v.as_f64() else { return Err((path.into(), format!("the first piece has the number {first} here, not {v}"))) };
                if t <= *at { return Ok(json!(if t == *at { v } else { lerp(from.1, v, (t - from.0) / (at - from.0)) })); }
                from = (*at, v);
            }
            Ok(json!(from.1))
        }
        Value::Object(o) => {
            let mut out = o.clone();
            for (_, s) in stops {
                let Some(s) = s.as_object() else { return Err((path.into(), "the first piece has an object here".into())) };
                if let Some(k) = s.keys().find(|k| !o.contains_key(*k)) {
                    return Err((format!("{path}/{}", crate::diagnostic::pointer(k)), format!("the first piece has no {k}, so there is nothing to blend from. Give it one")));
                }
            }
            for (k, v) in out.iter_mut() {
                let named: Vec<(f64, &Value)> = stops.iter().filter_map(|(at, s)| Some((*at, s.get(k)?))).collect();
                *v = blend(v, &named, t, &format!("{path}/{}", crate::diagnostic::pointer(k)))?;
            }
            Ok(Value::Object(out))
        }
        Value::Array(a) => {
            // A list of shapes may name only the first few. A vector is given whole.
            let partial = a.iter().all(Value::is_object);
            for (_, s) in stops {
                let n = s.as_array().map(Vec::len);
                if !n.is_some_and(|n| n == a.len() || partial && n < a.len()) { return Err((path.into(), format!("the first piece has a list of {} here", a.len()))); }
            }
            a.iter().enumerate().map(|(i, v)| {
                let named: Vec<(f64, &Value)> = stops.iter().filter_map(|(at, s)| Some((*at, s.get(i)?))).collect();
                blend(v, &named, t, &format!("{path}/{i}"))
            }).collect::<std::result::Result<Vec<_>, _>>().map(Value::Array)
        }
        _ => match stops.iter().find(|(_, v)| *v != base) {
            Some((_, v)) => Err((path.into(), format!("only numbers can change along a row, and this goes from {base} to {v}"))),
            None => Ok(base.clone()),
        },
    }
}

/// The pieces of the row `part`, at `parts/index` of its recipe.
fn pieces(part: &Value, index: usize) -> Result<Vec<Value>> {
    let uid = json::s(part, "uid").unwrap_or("");
    let fail = |path: String, message: String, fix: &str| -> anyhow::Error {
        Diagnostic::error("recipe.invalidRow", uid, format!("/parts/{index}/row{path}"), format!("part {uid}: {message}"), fix).into()
    };
    let row = part["row"].as_object().ok_or_else(|| fail(String::new(), "row must be an object".into(), "Give {\"count\": 9, \"to\": {...}}"))?;
    if let Some(k) = row.keys().find(|k| !ROW_KEYS.contains(&k.as_str())) {
        return Err(fail(format!("/{}", crate::diagnostic::pointer(k)), format!("row has no field {k:?}"), "Use count and to"));
    }
    let n = count(part).filter(|n| (1..=MAX_PIECES).contains(n))
        .ok_or_else(|| fail("/count".into(), format!("count must be a whole number from 1 to {MAX_PIECES}"), "Use several rows for more"))?;
    if part["part"] != "prims" || part["params"].get("joints").is_some() {
        return Err(fail(String::new(), "only a prims part without joints can be a row".into(), "Build the piece from prims shapes"));
    }
    let mut base = part.clone();
    base.as_object_mut().unwrap().remove("row");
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
        if !(*t > last && *t <= 1.0) { return Err(fail(format!("/to/{i}/t"), "each stop needs a t above the one before it, up to 1".into(), "The part as written is the stop at 0")); }
        last = *t;
    }
    let stops: Vec<(f64, &Value)> = stops.iter().map(|(t, v)| (*t, v)).collect();
    (0..n).map(|k| {
        let t = if n > 1 { k as f64 / (n - 1) as f64 } else { 0.0 };
        let mut p = blend(&base, &stops, t, "").map_err(|(at, why)| fail(format!("/to{at}"), format!("to{at}: {why}"), "Name only numbers that the first piece has"))?;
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
                    format!("{uid} is a row of {} pieces", names.len()), format!("Name one piece, such as {}", names[0])).into());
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
    fn why(row: Value) -> String { format!("{:#}", recipe(row).expanded().unwrap_err()) }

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
    fn a_row_that_cannot_be_built_says_what_to_change() {
        assert!(why(json!({"count": 0})).contains("count must be"));
        assert!(why(json!({"count": 2, "too": {}})).contains("no field"));
        assert!(why(json!({"count": 2, "to": {"orient": "native"}})).contains("only numbers"));
        assert!(why(json!({"count": 2, "to": {"theta": 9}})).contains("has no theta"));
        assert!(why(json!({"count": 2, "to": [{"t": 0.5, "at": 1}, {"t": 0.5, "at": 2}]})).contains("needs a t above"));
        let mut r = recipe(json!({"count": 2}));
        r.0["parts"][1]["on"] = json!("quill");
        assert!(format!("{:#}", r.expanded().unwrap_err()).contains("quill_1"));
    }
}
