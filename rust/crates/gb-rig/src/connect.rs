//! How each limb or part must meet what it connects to on the exported mesh.
//!
//! `connect` is one connection or a list of them. Each names a mode and,
//! optionally, the instances it applies to (default: the host): `weld` (the
//! surfaces share mesh: the field union joins them), `overlap` (a separate
//! shell sinks into or touches its target) or `clear` (the two never share
//! mesh and stay at least `gap` apart). Without `connect` the mode follows
//! `surface`: an independent shell overlaps its host, anything else welds.
//! Only an authored connection blocks the build gate; the implied one is
//! still measured and reported.
use anyhow::Result;
use gb_core::{diagnostic::Diagnostic, json, recipe::Recipe};
use serde_json::Value;

pub const KEYS: &[&str] = &["mode", "to", "gap"];
pub const MODES: &[&str] = &["weld", "overlap", "clear"];

/// A connection as authored, or as implied by `surface`.
#[derive(Clone, Debug)]
pub struct Spec {
    pub mode: &'static str,
    /// Target UIDs; empty for the host.
    pub to: Vec<String>,
    pub gap: Option<f64>,
    pub declared: bool,
    /// Pointer suffix of the authored connection (`/connect` or `/connect/k`).
    pub path: String,
}

fn one(c: &Value, path: String) -> Spec {
    let mode = MODES.iter().find(|m| c["mode"] == **m).copied().unwrap_or("weld");
    let to = match &c["to"] {
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
        _ => vec![],
    };
    Spec { mode, to, gap: c["gap"].as_f64(), declared: true, path }
}

/// The connections of a limb or part.
pub fn specs(item: &Value) -> Vec<Spec> {
    match &item["connect"] {
        Value::Object(_) => vec![one(&item["connect"], "/connect".into())],
        Value::Array(a) => a.iter().enumerate().map(|(k, c)| one(c, format!("/connect/{k}"))).collect(),
        _ => {
            let mode = if item["surface"] == "independent" { "overlap" } else { "weld" };
            vec![Spec { mode, to: vec![], gap: None, declared: false, path: String::new() }]
        }
    }
}

/// Reject a malformed `connect` at its pointer.
pub fn validate(recipe: &Recipe) -> Result<()> {
    let limbs = recipe.limbs();
    let parts = recipe.parts();
    let joints: Vec<&str> = json::arr(recipe.get("skeleton"), "joints").iter().filter_map(|j| json::s(j, "id")).collect();
    let known = |t: &str| t == "body"
        || limbs.iter().chain(parts.iter()).any(|i| json::s(i, "uid") == Some(t))
        || joints.contains(&t);
    let groups: [(&str, &[Value]); 2] = [("limbs", limbs), ("parts", parts)];
    for (group, items) in groups {
        for (i, item) in items.iter().enumerate() {
            let Some(c) = item.get("connect") else { continue };
            let uid = json::s(item, "uid").unwrap_or("");
            let fail = |code: &'static str, path: String, message: String, fix: &str| -> anyhow::Error {
                Diagnostic::error(code, uid, path, message, fix).into()
            };
            let base = format!("/{group}/{i}/connect");
            if matches!(json::s(item, "part"), Some("membrane")) {
                return Err(fail("recipe.invalidField", base, "a membrane connects through its rails".into(), "Remove connect; the membranes report checks each rail's seating"));
            }
            let list: Vec<(String, &Value)> = match c {
                Value::Object(_) => vec![(base.clone(), c)],
                Value::Array(a) if !a.is_empty() => a.iter().enumerate().map(|(k, c)| (format!("{base}/{k}"), c)).collect(),
                _ => return Err(fail("recipe.invalidField", base, "connect must be a connection or a non-empty list of them".into(),
                    "Give {\"mode\": \"weld\" | \"overlap\" | \"clear\"}, optionally with to and gap")),
            };
            for (at, c) in list {
                if !c.is_object() { return Err(fail("recipe.invalidField", at, "a connection must be an object".into(), "Give {\"mode\": ...}")); }
                if !MODES.iter().any(|m| c["mode"] == **m) {
                    return Err(fail("recipe.invalidField", format!("{at}/mode"), format!("connect mode must be one of {}", MODES.join(", ")), "Choose weld, overlap or clear"));
                }
                if let Some(g) = c.get("gap") {
                    if !g.as_f64().is_some_and(|g| g.is_finite() && g >= 0.0) {
                        return Err(fail("recipe.invalidField", format!("{at}/gap"), "gap must be a distance of zero or more".into(), "Give the clearance in recipe units"));
                    }
                    if c["mode"] != "clear" { return Err(fail("recipe.invalidField", format!("{at}/gap"), "gap applies to a clear connection".into(), "Remove gap, or use mode clear")); }
                }
                for key in c.as_object().unwrap().keys() {
                    if !KEYS.contains(&key.as_str()) {
                        return Err(fail("recipe.unknownField", format!("{at}/{}", gb_core::diagnostic::pointer(key)), format!("connect has no field {key:?}"), "Use mode, to and gap"));
                    }
                }
                let targets: Vec<(String, &Value)> = match &c["to"] {
                    Value::Null => vec![],
                    Value::String(_) => vec![(format!("{at}/to"), &c["to"])],
                    Value::Array(a) if !a.is_empty() => a.iter().enumerate().map(|(k, v)| (format!("{at}/to/{k}"), v)).collect(),
                    _ => return Err(fail("recipe.invalidField", format!("{at}/to"), "to must be an instance UID or a list of them".into(), "Name the limbs, parts or joint trees this connection is to")),
                };
                for (path, t) in targets {
                    let Some(t) = t.as_str() else { return Err(fail("recipe.invalidField", path, "each target must be a UID".into(), "Name a limb, part, joint tree or body")) };
                    if t == uid { return Err(fail("connect.unknownTarget", path, "an instance cannot connect to itself".into(), "Name another instance")); }
                    if !known(t) {
                        return Err(fail("connect.unknownTarget", path, format!("no limb, part or joint {t}"), "Name an existing UID, a skeleton joint or body"));
                    }
                }
            }
        }
    }
    Ok(())
}
