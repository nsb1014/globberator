//! Reusable local components: an authored joint subtree with the parts that
//! depend on it (membranes and volumes anchored to its joints, parts on its
//! joint sockets and parts mounted on those), carried as recipe data.
//!
//! A component preset adds named numeric `inputs` (JSON Pointers into the
//! value, with units, a supported range and, once sampled, the range it was
//! tested over), the `requires` list of everything outside the component it
//! names (bones, stations, parts, limbs), and remappable joint IDs. Applying
//! one never runs project code: it edits the
//! destination recipe and validates it with the ordinary layout.
use anyhow::{bail, ensure, Context, Result};
use gb_core::{diagnostic::Diagnostic, json as j, Recipe};
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashSet};

/// Input units a component may declare.
pub const UNITS: &[&str] = &["recipe", "ratio", "deg", "count"];

/// Joint IDs in the subtree rooted at `root`, parents first.
fn subtree(joints: &[Value], root: &str) -> Vec<String> {
    let mut out = vec![root.to_string()];
    let mut k = 0;
    while k < out.len() {
        let parent = out[k].clone();
        for jn in joints {
            if j::s(jn, "parent") == Some(parent.as_str()) {
                if let Some(id) = j::s(jn, "id") { if !out.iter().any(|o| o == id) { out.push(id.to_string()); } }
            }
        }
        k += 1;
    }
    out
}

/// Every string under `v` stored at one of `keys`, with its pointer.
fn strings_at(v: &Value, keys: &[&str], path: &str, out: &mut Vec<(String, String, String)>) {
    match v {
        Value::Object(o) => for (k, x) in o {
            let p = format!("{path}/{}", gb_core::diagnostic::pointer(k));
            if let (true, Some(s)) = (keys.contains(&k.as_str()), x.as_str()) { out.push((k.clone(), s.to_string(), p.clone())); }
            strings_at(x, keys, &p, out);
        },
        Value::Array(a) => for (i, x) in a.iter().enumerate() { strings_at(x, keys, &format!("{path}/{i}"), out); },
        _ => {}
    }
}

/// The references a part makes: (kind, id, pointer within the part).
fn part_refs(p: &Value) -> Vec<(&'static str, String, String)> {
    let mut out = vec![];
    let mut anchors = vec![];
    strings_at(&p["params"], &["joint", "station", "socket", "surface"], "/params", &mut anchors);
    for (k, s, path) in anchors {
        let kind = match k.as_str() { "joint" => "bone", "station" => "station", "socket" => "socket", _ => "part" };
        out.push((kind, s, path));
    }
    if let Some(s) = j::s(p, "on") { out.push(("part", s.into(), "/on".into())); }
    if let Some(s) = j::s(p, "onLimb") { out.push(("limb", s.into(), "/onLimb".into())); }
    if let Some(s) = j::s(&p["mount"], "socket") { out.push(("socket", s.into(), "/mount/socket".into())); }
    for k in 0..2 { if let Some(s) = p["mount"]["bind"].get(k).and_then(Value::as_str) { out.push(("station", s.into(), format!("/mount/bind/{k}"))); } }
    let connects: Vec<(String, &Value)> = match &p["connect"] {
        Value::Array(a) => a.iter().enumerate().map(|(k, c)| (format!("/connect/{k}"), c)).collect(),
        c @ Value::Object(_) => vec![("/connect".into(), c)],
        _ => vec![],
    };
    for (at, c) in connects {
        match &c["to"] {
            Value::String(s) => out.push(("part", s.clone(), format!("{at}/to"))),
            Value::Array(a) => for (k, t) in a.iter().enumerate() { if let Some(s) = t.as_str() { out.push(("part", s.into(), format!("{at}/to/{k}"))); } },
            _ => {}
        }
    }
    out
}

/// Derive a component from the joint subtree rooted at `root`.
pub fn derive(recipe: &Recipe, root: &str) -> Result<Value> {
    ensure!(gb_core::recipe::version_of(&recipe.0) >= 2, "a component needs a version 2 recipe with a skeleton");
    let all = j::arr(recipe.get("skeleton"), "joints");
    ensure!(all.iter().any(|jn| j::s(jn, "id") == Some(root)), "no authored joint {root}");
    let ids = subtree(all, root);
    let joints: Vec<Value> = ids.iter().map(|id| all.iter().find(|jn| j::s(jn, "id") == Some(id.as_str())).unwrap().clone()).collect();
    let labels: HashSet<String> = joints.iter().filter_map(|jn| j::s(jn, "socket").map(String::from)).collect();
    // Parts that depend on the subtree, then parts mounted on those.
    let mut taken: Vec<String> = vec![];
    loop {
        let before = taken.len();
        for p in recipe.parts() {
            let uid = j::s(p, "uid").unwrap_or("").to_string();
            if taken.contains(&uid) { continue; }
            let depends = part_refs(p).iter().any(|(kind, id, path)| match *kind {
                "bone" => ids.contains(id),
                "socket" => labels.contains(id),
                "part" => taken.contains(id) && !path.starts_with("/connect"),
                _ => false,
            });
            if depends { taken.push(uid); }
        }
        if taken.len() == before { break; }
    }
    let parts: Vec<Value> = recipe.parts().iter().filter(|p| taken.iter().any(|t| p["uid"] == t.as_str())).cloned().collect();
    let value = json!({"joints": joints, "parts": parts});
    let requires = requires_of(&value);
    Ok(json!({
        "kind": "component", "name": root, "value": value,
        "summary": "", "function": "",
        "inputs": {},
        "requires": requires,
        "note": "Declare inputs as {\"NAME\": {\"targets\": [POINTER], \"units\": \"recipe\"|\"ratio\"|\"deg\"|\"count\", \"range\": [LO, HI], \"value\": X}}, with pointers into value. preset sample tests the ranges on a destination; apply --uid renames the root and every ID that starts with it.",
    }))
}

/// What a component names outside itself, each with the pointer that names it.
fn requires_of(value: &Value) -> Vec<Value> {
    let joints = j::arr(value, "joints");
    let ids: HashSet<&str> = joints.iter().filter_map(|jn| j::s(jn, "id")).collect();
    let labels: HashSet<&str> = joints.iter().filter_map(|jn| j::s(jn, "socket")).collect();
    let uids: HashSet<&str> = j::arr(value, "parts").iter().filter_map(|p| j::s(p, "uid")).collect();
    let mut seen = BTreeSet::new();
    let mut out = vec![];
    let mut need = |kind: &str, id: &str, path: String| {
        if seen.insert((kind.to_string(), id.to_string())) { out.push(json!({"kind": kind, "id": id, "path": path})); }
    };
    for (k, jn) in joints.iter().enumerate() {
        if let Some(p) = j::s(jn, "parent").filter(|p| !ids.contains(p)) { need("bone", p, format!("/value/joints/{k}/parent")); }
        if let Some(s) = j::s(jn, "station") { need("station", s, format!("/value/joints/{k}/station")); }
    }
    for (i, p) in j::arr(value, "parts").iter().enumerate() {
        for (kind, id, path) in part_refs(p) {
            let inside = match kind { "bone" => ids.contains(id.as_str()), "socket" => labels.contains(id.as_str()), "part" => uids.contains(id.as_str()) || id == "body", _ => false };
            if !inside { need(kind, &id, format!("/value/parts/{i}{path}")); }
        }
    }
    out
}

/// The destination name of a component ID: the explicit remap, else (with
/// a new root) the root prefix replaced, else unchanged.
struct Names<'a> { remap: &'a Value, root: &'a str, to: Option<&'a str> }

impl Names<'_> {
    fn of(&self, id: &str) -> String {
        if let Some(n) = j::s(self.remap, id) { return n.to_string(); }
        match self.to {
            Some(to) if id == self.root => to.to_string(),
            Some(to) if id.starts_with(&format!("{}_", self.root)) => format!("{to}{}", &id[self.root.len()..]),
            _ => id.to_string(),
        }
    }
    /// Part UIDs and socket labels: as `of`, prefixed with the new root
    /// when the prefix rule does not apply, so a second copy never clashes.
    fn owned(&self, id: &str) -> String {
        let n = self.of(id);
        match self.to { Some(to) if n == id && j::s(self.remap, id).is_none() => format!("{to}_{id}"), _ => n }
    }
}

/// Values of the component's inputs, set into the value: (warnings).
pub fn set_inputs(preset: &Value, value: &mut Value, given: &Value) -> Result<Vec<Diagnostic>> {
    let inputs = preset["inputs"].as_object().cloned().unwrap_or_default();
    let name = j::s(preset, "name").unwrap_or("component").to_string();
    let mut warnings = vec![];
    for (k, _) in given.as_object().into_iter().flatten() {
        if !inputs.contains_key(k) {
            return Err(Diagnostic::error("preset.unknownInput", &name, format!("/inputs/{}", gb_core::diagnostic::pointer(k)),
                format!("the component has no input {k}"), format!("Choose one of: {}", inputs.keys().cloned().collect::<Vec<_>>().join(", "))).into());
        }
    }
    for (k, input) in &inputs {
        let at = format!("/inputs/{}", gb_core::diagnostic::pointer(k));
        let units = j::s(input, "units").unwrap_or("recipe");
        if !UNITS.contains(&units) {
            return Err(Diagnostic::error("preset.invalidInput", &name, format!("{at}/units"), format!("units must be one of {}", UNITS.join(", ")), "Pick the input's units").into());
        }
        let range = j::nums(&input["range"]);
        if range.len() != 2 || range[0] > range[1] {
            return Err(Diagnostic::error("preset.invalidInput", &name, format!("{at}/range"), "range must be [low, high]", "Give the supported range").into());
        }
        let v = match given.get(k) {
            Some(x) => x.as_f64().ok_or_else(|| Diagnostic::error("preset.invalidInput", &name, at.clone(), format!("input {k} needs a number"), "Give a number in the input's units"))?,
            None => match input["value"].as_f64() { Some(v) => v, None => continue },
        };
        if units == "count" && v.fract() != 0.0 {
            return Err(Diagnostic::error("preset.invalidInput", &name, at, format!("input {k} counts, so it must be whole"), "Give a whole number").into());
        }
        // The range the component was sampled over, else the declared one.
        let tested = j::nums(&input["tested"]["range"]);
        let (lo, hi, what) = if tested.len() == 2 { (tested[0], tested[1], "tested") } else { (range[0], range[1], "supported") };
        if v < lo || v > hi {
            warnings.push(Diagnostic::warning("preset.outsideTested", &name, at.clone(),
                format!("input {k} = {v} {units} is outside the {what} range [{lo}, {hi}]"),
                if what == "tested" { "Inspect the result, or sample the component over the new range" } else { "Sample the component with preset sample before relying on it" }));
        }
        let targets: Vec<&str> = input["targets"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        if targets.is_empty() {
            return Err(Diagnostic::error("preset.invalidInput", &name, format!("{at}/targets"), format!("input {k} has no targets"), "List JSON Pointers into value").into());
        }
        for (t, ptr) in targets.iter().enumerate() {
            let slot = value.pointer_mut(ptr).ok_or_else(|| Diagnostic::error("preset.invalidInput", &name, format!("{at}/targets/{t}"),
                format!("{ptr} is not in the component's value"), "Point at an existing number in value"))?;
            ensure!(slot.is_number(), "{name}: input {k} target {ptr} is not a number");
            *slot = json!(v);
        }
    }
    Ok(warnings)
}

/// The component's joints and parts under the names they take in a recipe.
pub fn placed(preset: &Value, uid: Option<&str>, given: &Value) -> Result<(Value, Vec<Diagnostic>)> {
    let name = j::s(preset, "name").context("a component names its root joint")?.to_string();
    let mut value = preset["value"].clone();
    let warnings = set_inputs(preset, &mut value, given)?;
    let remap = preset.get("remap").cloned().unwrap_or(json!({}));
    let names = Names { remap: &remap, root: &name, to: uid };
    let ids: HashSet<String> = j::arr(&value, "joints").iter().filter_map(|jn| j::s(jn, "id").map(String::from)).collect();
    let labels: HashSet<String> = j::arr(&value, "joints").iter().filter_map(|jn| j::s(jn, "socket").map(String::from)).collect();
    let uids: HashSet<String> = j::arr(&value, "parts").iter().filter_map(|p| j::s(p, "uid").map(String::from)).collect();
    let rename = |kind: &str, id: &str| -> String {
        match kind {
            "bone" if ids.contains(id) => names.of(id),
            "socket" if labels.contains(id) => names.owned(id),
            "part" if uids.contains(id) => names.owned(id),
            _ => j::s(&remap, id).unwrap_or(id).to_string(),
        }
    };
    // Joints: IDs, parents, export names and socket labels.
    for jn in value["joints"].as_array_mut().into_iter().flatten() {
        let id = j::s(jn, "id").unwrap_or("").to_string();
        jn["id"] = json!(names.of(&id));
        if let Some(p) = j::s(jn, "parent").map(String::from) { jn["parent"] = json!(rename("bone", &p)); }
        if let Some(s) = j::s(jn, "station").map(String::from) { jn["station"] = json!(j::s(&remap, &s).unwrap_or(&s)); }
        if let Some(n) = j::s(jn, "name").map(String::from) { jn["name"] = json!(names.of(&n)); }
        if let Some(s) = j::s(jn, "socket").map(String::from) { jn["socket"] = json!(names.owned(&s)); }
    }
    // Parts: UIDs and every reference.
    for p in value["parts"].as_array_mut().into_iter().flatten() {
        for (kind, id, path) in part_refs(p) {
            let to = rename(kind, &id);
            if let Some(slot) = p.pointer_mut(&path) { *slot = json!(to); }
        }
        let uid = j::s(p, "uid").unwrap_or("").to_string();
        p["uid"] = json!(names.owned(&uid));
    }
    Ok((value, warnings))
}

/// Apply a component to `recipe`: (next recipe, warnings).
pub fn apply(recipe: &Recipe, preset: &Value, uid: Option<&str>, given: &Value) -> Result<(Value, Vec<Diagnostic>)> {
    let name = j::s(preset, "name").context("a component names its root joint")?.to_string();
    ensure!(gb_core::recipe::version_of(&recipe.0) >= 2 && !recipe.get("spine").is_null(), "a component needs a version 2 destination with a spine");
    let (value, warnings) = placed(preset, uid, given)?;
    let remap = preset.get("remap").cloned().unwrap_or(json!({}));
    let mut next = recipe.0.clone();
    // Everything the component names outside itself must exist here.
    let lay = gb_rig::layout(recipe)?;
    let bones: HashSet<&str> = lay.bones.iter().map(|b| b.name.as_str()).collect();
    let authored: HashSet<&str> = j::arr(recipe.get("skeleton"), "joints").iter().filter_map(|jn| j::s(jn, "id")).collect();
    let stations: HashSet<&str> = j::arr(&recipe.0, "spine").iter().filter_map(|s| j::s(s, "id")).collect();
    let items: HashSet<&str> = recipe.parts().iter().chain(recipe.limbs().iter()).filter_map(|p| j::s(p, "uid")).collect();
    let mut dest_labels: HashSet<&str> = j::arr(recipe.get("skeleton"), "joints").iter().filter_map(|jn| j::s(jn, "socket")).collect();
    dest_labels.extend(lay.sockets.iter().map(|s| s.name.as_str()));
    for (k, req) in j::arr(preset, "requires").iter().enumerate() {
        let (kind, id) = (j::s(req, "kind").unwrap_or(""), j::s(req, "id").unwrap_or(""));
        let id = j::s(&remap, id).unwrap_or(id);
        let found = match kind {
            "bone" => bones.contains(id) || authored.contains(id),
            "station" => stations.contains(id),
            "part" | "limb" => items.contains(id) || id == "body",
            "socket" => dest_labels.contains(id),
            _ => true,
        };
        if !found {
            return Err(Diagnostic::error("preset.missingDependency", &name, format!("/requires/{k}"),
                format!("the destination has no {kind} {id}"), "Add it, or map it to an existing one in the preset's remap").into());
        }
    }
    // No clash with what the destination already has.
    for jn in j::arr(&value, "joints") {
        let id = j::s(jn, "id").unwrap_or("");
        if authored.contains(id) || bones.contains(id) {
            bail!("preset.duplicateJoint: the destination already has joint {id}; pass --uid for a new root or remap it");
        }
    }
    for p in j::arr(&value, "parts") {
        let id = j::s(p, "uid").unwrap_or("");
        if items.contains(id) { bail!("preset.duplicateUid: the destination already has {id}; pass --uid or remap it"); }
    }
    if next["skeleton"].is_null() { next["skeleton"] = json!({"joints": []}); }
    let joints = next["skeleton"]["joints"].as_array_mut().context("skeleton.joints must be an array")?;
    joints.extend(value["joints"].as_array().cloned().unwrap_or_default());
    if next["parts"].is_null() { next["parts"] = json!([]); }
    next["parts"].as_array_mut().context("parts must be an array")?.extend(value["parts"].as_array().cloned().unwrap_or_default());
    let checked = Recipe::from_value(next.clone())?;
    gb_rig::layout(&checked)?;
    Ok((next, warnings))
}

/// Sample each input over its range (low, middle, high) on `recipe`, with
/// the other inputs at their values: build each sample (no clips) and keep
/// whether its membranes and authored connections pass. Returns the preset
/// with `tested` written into each input, and the samples.
pub fn sample(recipe: &Recipe, preset: &Value, uid: Option<&str>, triangles: &[usize]) -> Result<(Value, Vec<Value>)> {
    let mut out = preset.clone();
    let mut rows = vec![];
    let inputs: Map<String, Value> = preset["inputs"].as_object().cloned().unwrap_or_default();
    for (k, input) in &inputs {
        let range = j::nums(&input["range"]);
        ensure!(range.len() == 2, "input {k} needs a range to sample");
        let mut values: Vec<f64> = [range[0], 0.5 * (range[0] + range[1]), range[1]].map(|v| gb_core::math::round_dp(v, 9)).to_vec();
        if j::s(input, "units") == Some("count") { for v in &mut values { *v = v.round(); } values.dedup(); }
        let mut results: Vec<(f64, bool)> = vec![];
        for v in values {
            let given = json!({k: v});
            let row = match apply(recipe, preset, uid, &given) {
                Err(e) => json!({"input": k, "value": v, "pass": false, "error": format!("{e:#}")}),
                Ok((next, _)) => {
                    let r = Recipe::from_value(next)?;
                    let opts = crate::pipeline::BuildOptions { anim: false, triangles: triangles.to_vec(), ..Default::default() };
                    match crate::pipeline::build_asset(&r, &opts) {
                        Err(e) => json!({"input": k, "value": v, "pass": false, "error": format!("{e:#}")}),
                        Ok(res) => {
                            let c = &res.report["connections"];
                            let m_pass = res.report["membranes"].as_array().is_none_or(|m| m.iter().all(|m| m["pass"] == true));
                            let c_pass = c["gated"].as_array().is_none_or(|g| g.is_empty());
                            json!({"input": k, "value": v, "pass": m_pass && c_pass, "membranes": m_pass, "connections": c_pass,
                                "failed": c["failed"].clone()})
                        }
                    }
                }
            };
            results.push((v, row["pass"] == true));
            rows.push(row);
        }
        // The tested range is the run of passing samples around the
        // input's own value: a failing sample bounds it.
        let own = input["value"].as_f64().unwrap_or(0.5 * (range[0] + range[1]));
        let at = (0..results.len()).min_by(|&a, &b| (results[a].0 - own).abs().total_cmp(&(results[b].0 - own).abs())).unwrap();
        let tested = if !results[at].1 { Value::Null } else {
            let (mut lo, mut hi) = (at, at);
            while lo > 0 && results[lo - 1].1 { lo -= 1; }
            while hi + 1 < results.len() && results[hi + 1].1 { hi += 1; }
            json!([results[lo].0, results[hi].0])
        };
        out["inputs"][k]["tested"] = json!({"range": tested, "on": recipe.name(),
            "samples": results.iter().map(|(v, p)| json!({"value": v, "pass": p})).collect::<Vec<_>>()});
    }
    Ok((out, rows))
}

/// Project presets matching a term, a provided socket label and inputs whose
/// tested range covers a value.
pub fn search(dir: &std::path::Path, term: &str, socket: Option<&str>, fits: Option<(&str, f64)>) -> Result<Value> {
    let mut rows = vec![];
    let words: Vec<String> = term.to_lowercase().split_whitespace().map(String::from).collect();
    let mut files: Vec<_> = std::fs::read_dir(dir).map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).collect()).unwrap_or_default();
    files.sort();
    for path in files.into_iter().filter(|p| p.extension().is_some_and(|e| e == "json")) {
        let Ok(p) = serde_json::from_slice::<Value>(&std::fs::read(&path)?) else { continue };
        if p["format"] != "globberator.preset.v1" { continue; }
        let sockets: Vec<String> = j::arr(&p["value"], "joints").iter().filter_map(|jn| j::s(jn, "socket").map(String::from)).collect();
        if socket.is_some_and(|s| !sockets.iter().any(|x| x == s)) { continue; }
        if let Some((k, v)) = fits {
            let t = j::nums(&p["inputs"][k]["tested"]["range"]);
            if t.len() != 2 || v < t[0] || v > t[1] { continue; }
        }
        let text = [&p["name"], &p["kind"], &p["summary"], &p["function"], &p["source"]["id"]].iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(" ").to_lowercase()
            + " " + &p["inputs"].as_object().map(|o| o.keys().cloned().collect::<Vec<_>>().join(" ")).unwrap_or_default();
        if !words.iter().all(|w| text.contains(w.as_str())) { continue; }
        rows.push(json!({"preset": path, "kind": p["kind"], "name": p["name"], "summary": p["summary"], "function": p["function"],
            "sockets": sockets, "requires": p["requires"], "inputs": p["inputs"]}));
    }
    Ok(json!({"term": term, "count": rows.len(), "results": rows}))
}
