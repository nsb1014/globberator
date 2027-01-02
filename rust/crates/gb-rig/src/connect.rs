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

pub const KEYS: &[&str] = &gb_core::recipe::CONNECT_KEYS;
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
            let mode = if item["surface"] == "independent" || item["surface"] == "separate" { "overlap" } else { "weld" };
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
    if let Some(t) = recipe.get("skin").get("transfer") {
        if !matches!(t.as_str(), Some("proximity" | "connected")) {
            return Err(Diagnostic::error("recipe.invalidField", "", "/skin/transfer".to_string(),
                format!("skin.transfer must be \"proximity\" or \"connected\", not {t}"),
                Some(t.clone()), serde_json::json!({"enum":["proximity","connected"]})).into());
        }
    }
    let groups: [(&str, &[Value]); 2] = [("limbs", limbs), ("parts", parts)];
    for (group, items) in groups {
        for (i, item) in items.iter().enumerate() {
            let Some(c) = item.get("connect") else { continue };
            let uid = json::s(item, "uid").unwrap_or("");
            let fail = |code: &'static str, path: String, message: String, received: Option<Value>, allowed: Value| -> anyhow::Error {
                Diagnostic::error(code, uid, path, message, received, allowed).into()
            };
            let base = format!("/{group}/{i}/connect");
            if matches!(json::s(item, "part"), Some("membrane")) {
                return Err(fail("recipe.invalidField", base, "a membrane connects through its rails".into(), Some(c.clone()), serde_json::json!({"not":{}})));
            }
            let list: Vec<(String, &Value)> = match c {
                Value::Object(_) => vec![(base.clone(), c)],
                Value::Array(a) if !a.is_empty() => a.iter().enumerate().map(|(k, c)| (format!("{base}/{k}"), c)).collect(),
                _ => return Err(fail("recipe.invalidField", base, "connect must be a connection or a non-empty list of them".into(),
                    Some(c.clone()), serde_json::json!({"oneOf":[{"type":"object"},{"type":"array","minItems":1,"items":{"type":"object"}}]}))),
            };
            for (at, c) in list {
                if !c.is_object() { return Err(fail("recipe.invalidField", at, "a connection must be an object".into(), Some(c.clone()), serde_json::json!({"type":"object"}))); }
                if !MODES.iter().any(|m| c["mode"] == **m) {
                    return Err(fail("recipe.invalidField", format!("{at}/mode"), format!("connect mode must be one of {}", MODES.join(", ")), c.get("mode").cloned(), serde_json::json!({"enum":MODES})));
                }
                if let Some(g) = c.get("gap") {
                    if !g.as_f64().is_some_and(|g| g.is_finite() && g >= 0.0) {
                        return Err(fail("recipe.invalidField", format!("{at}/gap"), "gap must be a distance of zero or more".into(), Some(g.clone()), serde_json::json!({"type":"number","minimum":0})));
                    }
                    if c["mode"] != "clear" { return Err(fail("recipe.invalidField", format!("{at}/gap"), "gap applies to a clear connection".into(), Some(g.clone()), serde_json::json!({"not":{}}))); }
                }
                for key in c.as_object().unwrap().keys() {
                    if !KEYS.contains(&key.as_str()) {
                        return Err(fail("recipe.unknownField", format!("{at}/{}", gb_core::diagnostic::pointer(key)), format!("connect has no field {key:?}"), Some(serde_json::json!(key)), serde_json::json!({"enum":KEYS})));
                    }
                }
                let targets: Vec<(String, &Value)> = match &c["to"] {
                    Value::Null => vec![],
                    Value::String(_) => vec![(format!("{at}/to"), &c["to"])],
                    Value::Array(a) if !a.is_empty() => a.iter().enumerate().map(|(k, v)| (format!("{at}/to/{k}"), v)).collect(),
                    _ => return Err(fail("recipe.invalidField", format!("{at}/to"), "to must be an instance UID or a list of them".into(), c.get("to").cloned(), serde_json::json!({"oneOf":[{"type":"string"},{"type":"array","minItems":1,"items":{"type":"string"}}]}))),
                };
                for (path, t) in targets {
                    let Some(t) = t.as_str() else { return Err(fail("recipe.invalidField", path, "each target must be a UID".into(), Some(t.clone()), serde_json::json!({"type":"string"}))) };
                    if t == uid { return Err(fail("connect.unknownTarget", path, "an instance cannot connect to itself".into(), Some(serde_json::json!(t)), serde_json::json!({"type":"string","not":{"const":uid}}))); }
                    if !known(t) {
                        return Err(fail("connect.unknownTarget", path, format!("no limb, part or joint {t}"), Some(serde_json::json!(t)), serde_json::json!({"description":"existing limb, part, joint tree or body"})));
                    }
                }
            }
        }
    }
    Ok(())
}

/// One connection resolved against the layout's export regions.
#[derive(Clone, Debug)]
pub struct Planned {
    /// Instance name (UID with side suffix).
    pub name: String,
    pub uid: String,
    /// Pointer of the authored connection, or of the item when implied.
    pub path: String,
    /// `limb`, `mount`, `socket` or `seam`.
    pub kind: &'static str,
    pub spec: Spec,
    pub region: u32,
    /// Target region names and indices.
    pub targets: Vec<(String, u32)>,
}

fn region_index(lay: &crate::layout::Layout, name: &str) -> Option<u32> { lay.regions.iter().position(|r| r == name).map(|i| i as u32) }

/// The regions a target UID names for an instance on `suffix`'s side: that
/// side's copy, or for an unpaired instance every copy.
fn target_regions(lay: &crate::layout::Layout, t: &str, suffix: &str) -> Vec<String> {
    if t == "body" { return vec!["body".into()]; }
    let mut names: Vec<String> = lay.skeleton.joints.iter().filter(|j| j.id == t).map(|j| j.root.clone()).collect();
    names.extend([t.to_string(), format!("{t}_L"), format!("{t}_R")]);
    names.retain(|n| region_index(lay, n).is_some());
    names.sort();
    names.dedup();
    let own: Vec<String> = names.iter().filter(|n| !suffix.is_empty() && n.ends_with(suffix)).cloned().collect();
    if !own.is_empty() { own } else { names }
}

/// The export region of an anatomy instance, if it has one.
fn instance_region(lay: &crate::layout::Layout, inst: &crate::graph::Instance) -> Option<(String, u32)> {
    let name = if inst.id.uid == "@body" { "body".to_string() } else { format!("{}{}", inst.id.uid, inst.id.side.suffix()) };
    let region = lay.volumes.iter().find(|v| v.name == name).map(|v| v.region.clone()).unwrap_or(name);
    region_index(lay, &region).map(|i| (region, i))
}

/// The region an instance hangs from: its recorded host, else (a socket on
/// an authored joint, a joint tree) the instance whose bone it hangs from,
/// else the body.
fn host_region(lay: &crate::layout::Layout, inst: &crate::graph::Instance) -> (String, u32) {
    let instances = &lay.anatomy.instances;
    inst.host.as_ref().filter(|h| h.uid != "@body")
        .and_then(|h| instances.iter().find(|o| &o.id == h))
        .or_else(|| {
            let bone = inst.transform_parent.as_deref()?;
            instances.iter().filter(|o| o.id != inst.id && o.kind != "body").find(|o| o.features.iter().any(|f| f.bone == bone))
        })
        .and_then(|o| instance_region(lay, o))
        .unwrap_or(("body".into(), 0))
}

/// Every limb's and part's connections (membranes excepted: their rails
/// are checked by the membranes report).
pub fn plan(lay: &crate::layout::Layout, recipe: &Recipe) -> Vec<Planned> {
    let mut out = vec![];
    for inst in lay.anatomy.instances.iter().filter(|i| i.kind == "limb" || i.kind == "part") {
        let uid = inst.id.uid.as_str();
        let suffix = inst.id.side.suffix();
        let (item, path, is_limb) = if let Some(i) = recipe.limbs().iter().position(|l| l["uid"] == uid) {
            (&recipe.limbs()[i], format!("/limbs/{i}"), true)
        } else if let Some(i) = recipe.parts().iter().position(|p| p["uid"] == uid) {
            (&recipe.parts()[i], format!("/parts/{i}"), false)
        } else { continue };
        let part = item["part"].as_str().unwrap_or("");
        if part == "membrane" { continue; }
        let Some((region_name, region)) = instance_region(lay, inst) else { continue };
        let host = host_region(lay, inst).0;
        let kind = if part == "volume" { "seam" } else if item["mount"]["socket"].is_string() && inst.socket.is_some() && !is_limb { "socket" } else if is_limb { "limb" } else { "mount" };
        for spec in specs(item) {
            let mut targets: Vec<String> = if spec.to.is_empty() { vec![host.clone()] } else { spec.to.iter().flat_map(|t| target_regions(lay, t, suffix)).collect() };
            targets.sort();
            targets.dedup();
            // With no clay of its own it can touch its host but never fuse with it.
            let spec = if !spec.declared && !lay.prim_region.contains(&region) { Spec { mode: "overlap", ..spec } } else { spec };
            let targets: Vec<(String, u32)> = targets.into_iter().filter(|t| *t != region_name).filter_map(|t| region_index(lay, &t).map(|i| (t, i))).collect();
            if targets.is_empty() { continue; }
            out.push(Planned { name: format!("{uid}{suffix}"), uid: uid.into(), path: format!("{path}{}", spec.path), kind, spec, region, targets });
        }
    }
    out
}

/// Which export regions may share skin: each with itself, each instance
/// with the one it hangs from, and each with the targets of a weld or
/// overlap; a clear connection separates its pair even from its host.
pub fn region_graph(lay: &crate::layout::Layout, recipe: &Recipe) -> Vec<Vec<bool>> {
    let n = lay.regions.len();
    let mut g = vec![vec![false; n]; n];
    for (i, row) in g.iter_mut().enumerate() { row[i] = true; }
    let link = |g: &mut Vec<Vec<bool>>, a: u32, b: u32, on: bool| { g[a as usize][b as usize] = on; g[b as usize][a as usize] = on; };
    for inst in lay.anatomy.instances.iter().filter(|i| i.kind != "body") {
        if let Some((_, r)) = instance_region(lay, inst) { link(&mut g, r, host_region(lay, inst).1, true); }
    }
    let planned = plan(lay, recipe);
    for c in planned.iter().filter(|c| c.spec.mode != "clear") { for t in &c.targets { link(&mut g, c.region, t.1, true); } }
    for c in planned.iter().filter(|c| c.spec.mode == "clear") { for t in &c.targets { link(&mut g, c.region, t.1, false); } }
    g
}

/// The regions whose own bone each one is, as the anatomy has it. How much skin a bone holds
/// where says nothing: a small limb sunk in a large body can hold more of the body than of
/// itself. A bone added for some other bone's skin belongs where that one does.
pub fn homes(lay: &crate::layout::Layout, bones: &std::collections::HashMap<String, usize>, parent: &[Option<usize>]) -> Vec<Vec<usize>> {
    let mut own: Vec<Vec<usize>> = vec![vec![]; parent.len()];
    for inst in &lay.anatomy.instances {
        let Some((_, r)) = instance_region(lay, inst) else { continue };
        for f in &inst.features { if let Some(o) = bones.get(&f.bone).and_then(|b| own.get_mut(*b)) { if !o.contains(&(r as usize)) { o.push(r as usize); } } }
    }
    (0..parent.len()).map(|b| std::iter::successors(Some(b), |b| parent[*b]).find(|b| !own[*b].is_empty()).map_or_else(Vec::new, |b| own[b].clone())).collect()
}

/// Each region's host region, where an instance owns it.
pub fn hosts(lay: &crate::layout::Layout) -> Vec<Option<u32>> {
    let mut out = vec![None; lay.regions.len()];
    for inst in lay.anatomy.instances.iter().filter(|i| i.kind != "body") {
        if let Some((_, r)) = instance_region(lay, inst) {
            if let Some(o) = out.get_mut(r as usize) { o.get_or_insert(host_region(lay, inst).1); }
        }
    }
    out
}
