//! Keeps copies of a project preset in step with it.
//!
//! A recipe's `presets` list says which of its pieces came from which preset,
//! and what the preset gave at the time (`base`). When the preset changes, the
//! three are compared: what only the preset changed is offered, what only the
//! model changed stays, and where both changed the model's own value stays and
//! the preset's is listed.
use crate::presets::{placed, FORMAT};
use anyhow::{ensure, Context, Result};
use gb_core::{field_fact::{FieldFact, FieldGroup}, json as j, Recipe};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;

// Tool-managed input provenance consumed by compare/current; not modeling controls.
const PRESET_FIELDS: [FieldFact; 7] = [
    FieldFact::new("preset", "Tool-generated basename of tracked preset file in project's presets folder (one path component, not dot-prefixed); used by preset status/update."),
    FieldFact::new("kind", "Tool-generated tracked kind: part, limb, clip or component. Compared against currently loaded preset kind."),
    FieldFact::new("as", "Tool-generated applied copy name (part/limb UID, clip name or component copy name)."),
    FieldFact::new("base", "Tool-generated applied-value snapshot without placement fields for part/limb. Three-way preset update compares snapshot, current model copy and current preset. Not a free modeling field."),
    FieldFact::new("renamed", "Tool-generated true for component applied with explicit new UID; absent otherwise. Update uses saved name to reproduce renamed component."),
    FieldFact::new("inputs", "Tool-generated map of recorded preset numeric inputs, defaults included; omitted if empty. Update drops keys no longer offered by preset. Not independent recipe parameters."),
    FieldFact::new("remap", "Tool-generated map of source-to-destination names from preset placement, omitted if empty; update restores this mapping when fitting the new preset."),
];
pub(crate) fn field_groups() -> Vec<FieldGroup> {
    vec![FieldGroup::new("presets", &PRESET_FIELDS).rows()]
}

/// Where a piece sits belongs to the model, never to the preset.
pub const PLACEMENT: &[&str] = &["uid", "mount", "on", "onLimb", "bone", "at", "theta"];

/// What names each entry of a list, when every entry has a name.
fn name_of(v: &Value) -> Option<&str> { j::s(v, "uid").or_else(|| j::s(v, "id")) }
fn named(v: &Value) -> bool { v.as_array().is_some_and(|a| !a.is_empty() && a.iter().all(|x| name_of(x).is_some())) }

/// The parts of an object or list, by key, name or place. None when `all` can't be taken apart alike.
fn keys(all: &[&Value]) -> Option<Vec<String>> {
    let mut out: Vec<String> = vec![];
    let mut put = |k: String| if !out.contains(&k) { out.push(k); };
    if all.iter().all(|v| v.is_object()) {
        for v in all { for k in v.as_object().unwrap().keys() { put(k.clone()); } }
    } else if all.iter().all(|v| named(v)) {
        for v in all { for x in v.as_array().unwrap() { put(name_of(x).unwrap().into()); } }
    } else if all.iter().all(|v| v.as_array().is_some_and(|a| Some(a.len()) == all[0].as_array().map(Vec::len))) {
        for i in 0..all[0].as_array().unwrap().len() { put(i.to_string()); }
    } else { return None; }
    Some(out)
}

fn part<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    match v {
        Value::Object(o) => o.get(k),
        Value::Array(a) if named(v) => a.iter().find(|x| name_of(x) == Some(k)),
        Value::Array(a) => k.parse::<usize>().ok().and_then(|i| a.get(i)),
        _ => None,
    }
}

/// Every place `to` differs from `from`.
fn changes(from: Option<&Value>, to: Option<&Value>, at: &str, out: &mut Vec<Value>) {
    if from == to { return; }
    if let (Some(a), Some(b)) = (from, to) {
        if let Some(keys) = keys(&[a, b]) {
            for k in keys { changes(part(a, &k), part(b, &k), &format!("{at}/{}", gb_core::diagnostic::pointer(&k)), out); }
            return;
        }
    }
    out.push(json!({"at": at, "from": from, "to": to}));
}

pub fn between(a: &Value, b: &Value) -> Vec<Value> { let mut out = vec![]; changes(Some(a), Some(b), "", &mut out); out }

#[derive(Default)]
struct Found { offered: Vec<Value>, own: Vec<Value>, both: Vec<Value> }

fn merge(base: Option<&Value>, mine: Option<&Value>, new: Option<&Value>, at: &str, found: &mut Found) -> Option<Value> {
    if mine == new || new == base {
        if mine != base { changes(base, mine, at, &mut found.own); }
        return mine.cloned();
    }
    if mine == base { changes(mine, new, at, &mut found.offered); return new.cloned(); }
    if let (Some(b), Some(m), Some(n)) = (base, mine, new) {
        if let Some(keys) = keys(&[m, n, b]) {
            let parts = keys.iter().filter_map(|k| merge(part(b, k), part(m, k), part(n, k), &format!("{at}/{}", gb_core::diagnostic::pointer(k)), found).map(|v| (k.clone(), v)));
            return Some(if m.is_object() { Value::Object(parts.collect()) } else { Value::Array(parts.map(|p| p.1).collect()) });
        }
    }
    found.both.push(json!({"at": at, "was": base, "yours": mine, "preset": new}));
    mine.cloned()
}

/// `v` without what places it in one model.
fn unplaced(kind: &str, v: &Value) -> Value {
    let mut v = v.clone();
    if let (true, Some(o)) = (matches!(kind, "part" | "limb"), v.as_object_mut()) { for k in PLACEMENT { o.remove(*k); } }
    v
}

/// The lists of a recipe that hold a piece, each with the names it has there.
fn lists(row: &Value, new: Option<&Value>) -> Vec<(&'static str, BTreeSet<String>)> {
    let names = |k: &str| [Some(&row["base"]), new].into_iter().flatten().flat_map(|v| j::arr(v, k).iter().filter_map(name_of).map(String::from).collect::<Vec<_>>()).collect();
    vec![("/skeleton/joints", names("joints")), ("/parts", names("parts"))]
}

/// The recipe's own copy, as the preset gives it.
fn mine(recipe: &Value, row: &Value) -> Option<Value> {
    let name = j::s(row, "as")?;
    match j::s(row, "kind")? {
        "clip" => recipe["motion"]["clips"].get(name).cloned(),
        "component" => {
            let at = lists(row, None);
            let take = |i: usize| -> Vec<Value> { recipe.pointer(at[i].0).and_then(Value::as_array).into_iter().flatten().filter(|x| name_of(x).is_some_and(|n| at[i].1.contains(n))).cloned().collect() };
            let (joints, parts) = (take(0), take(1));
            (!joints.is_empty()).then(|| json!({"joints": joints, "parts": parts}))
        }
        kind => j::arr(recipe, if kind == "limb" { "limbs" } else { "parts" }).iter().find(|x| x["uid"] == name).map(|v| unplaced(kind, v)),
    }
}

/// Put the merged piece back where the old one is.
fn put(recipe: &mut Value, row: &Value, new: &Value, merged: Value) -> Result<()> {
    let name = j::s(row, "as").context("a presets row needs as")?;
    match j::s(row, "kind").unwrap_or("") {
        "clip" => recipe["motion"]["clips"][name] = merged,
        "component" => for ((at, names), key) in lists(row, Some(new)).into_iter().zip(["joints", "parts"]) {
            let list = recipe.pointer_mut(at).and_then(Value::as_array_mut).with_context(|| format!("{at} is a list"))?;
            let mut left: Vec<Value> = j::arr(&merged, key).to_vec();
            let mut out = vec![];
            for old in std::mem::take(list) {
                let n = name_of(&old).unwrap_or("").to_string();
                if !names.contains(&n) { out.push(old); continue; }
                if let Some(i) = left.iter().position(|x| name_of(x) == Some(&n)) { out.push(left.remove(i)); }
            }
            out.extend(left);
            *list = out;
        },
        kind => {
            let list = recipe[if kind == "limb" { "limbs" } else { "parts" }].as_array_mut().context("the piece is gone")?;
            let old = list.iter_mut().find(|x| x["uid"] == name).context("the piece is gone")?;
            let mut merged = merged;
            for k in PLACEMENT { if let Some(v) = old.get(*k) { merged[*k] = v.clone(); } }
            *old = merged;
        }
    }
    Ok(())
}

/// Names that a new version would add to a component but that something else
/// in the model already has.
fn taken(recipe: &Value, row: &Value, new: &Value) -> Vec<String> {
    if row["kind"] != "component" { return vec![]; }
    let of = |v: &Value, k: &str| -> Vec<String> { j::arr(v, k).iter().filter_map(name_of).map(String::from).collect() };
    let has = |paths: &[&str], n: &str| paths.iter().any(|p| recipe.pointer(p).and_then(Value::as_array).into_iter().flatten().any(|x| name_of(x) == Some(n)));
    [("joints", &["/skeleton/joints"][..]), ("parts", &["/parts", "/limbs"][..])].into_iter().flat_map(|(k, paths)| {
        let owned = of(&row["base"], k);
        of(new, k).into_iter().filter(|n| !owned.contains(n) && has(paths, n)).collect::<Vec<_>>()
    }).collect()
}

/// The preset as this copy would take it now, and the inputs it no longer has.
fn current(preset: &Value, r: &Value) -> Result<(Value, Value, Vec<String>)> {
    let mut preset = preset.clone();
    // The names this copy was fitted to its model with.
    preset["remap"] = r.get("remap").cloned().unwrap_or(json!({}));
    let kind = j::s(r, "kind").unwrap_or("");
    let uid = if kind != "component" || r["renamed"] == true { j::s(r, "as") } else { None };
    let mut inputs = r.get("inputs").cloned().unwrap_or(json!({}));
    let mut dropped = vec![];
    if let Some(o) = inputs.as_object_mut() { o.retain(|k, _| { let has = preset["inputs"].get(k).is_some(); if !has { dropped.push(k.clone()); } has }); }
    Ok((unplaced(kind, &placed(&preset, uid, &inputs)?.0), inputs, dropped))
}

/// Whether a model's copy may become the preset's new version: it has to hold
/// everything the preset has now, or a better version would be lost.
pub fn may_replace(recipe: &Value, file: &str, id: &str, preset: &Value) -> Result<()> {
    let (index, row) = j::arr(recipe, "presets").iter().enumerate().find(|(_,r)| r["preset"] == file && r["as"] == id && r["kind"] == preset["kind"])
        .ok_or_else(||gb_core::diagnostic::Diagnostic::error("preset.untrackedCopy",id,"/presets","not a tracked copy",Some(json!({"preset":file,"as":id,"kind":preset["kind"]})),json!({"relation":"matching tracked copy exists"})))?;
    ensure!(row.get("remap").is_none(), "{id} uses remapped names; replacement requires a tracked copy with the preset's original names");
    if current(preset, row)?.0 != row["base"] {
        return Err(gb_core::diagnostic::Diagnostic::error("preset.staleTrackedBase", id, format!("/presets/{index}/base"),
            format!("{file} has changed since {id} took it"), Some(row["base"].clone()), json!({"const":current(preset,row)?.0})).into());
    }
    Ok(())
}

/// The name a copy goes by in its model.
pub fn copy_name<'a>(preset: &'a Value, uid: Option<&'a str>) -> Option<&'a str> {
    uid.or_else(|| j::s(preset, "name")).or_else(|| j::s(&preset["value"], "uid"))
}

/// The `presets` row for a copy just applied.
pub fn row(file: &str, preset: &Value, uid: Option<&str>, inputs: &Value) -> Result<Option<Value>> {
    let kind = j::s(preset, "kind").unwrap_or("");
    if !matches!(kind, "part" | "limb" | "clip" | "component") { return Ok(None); }
    let name = copy_name(preset, uid).context("the preset has no name")?;
    // What it was built with, defaults included, so a new default changes no model.
    let mut inputs = if inputs.is_object() { inputs.clone() } else { json!({}) };
    for (k, i) in preset["inputs"].as_object().into_iter().flatten() {
        if inputs.get(k).is_none() && i["value"].is_number() { inputs[k] = i["value"].clone(); }
    }
    let inputs = &inputs;
    let base = unplaced(kind, &placed(preset, uid, inputs)?.0);
    let mut row = json!({"preset": file, "kind": kind, "as": name, "base": base});
    // Under its own name a component keeps its other names too.
    if kind == "component" && uid.is_some() { row["renamed"] = json!(true); }
    for (k, v) in [("inputs", inputs), ("remap", &preset["remap"])] { if v.as_object().is_some_and(|o| !o.is_empty()) { row[k] = v.clone(); } }
    Ok(Some(row))
}

/// Drop the row of a piece that something else has replaced.
pub fn forget(recipe: &mut Value, preset: &Value, uid: Option<&str>) {
    let name = copy_name(preset, uid).map(String::from);
    let Some(rows) = recipe.get_mut("presets").and_then(Value::as_array_mut) else { return };
    rows.retain(|r| j::s(r, "as") != name.as_deref() || r["kind"] != preset["kind"]);
    if rows.is_empty() { recipe.as_object_mut().unwrap().remove("presets"); }
}

pub fn record(recipe: &mut Value, row: Value) {
    if !recipe["presets"].is_array() { recipe["presets"] = json!([]); }
    recipe["presets"].as_array_mut().unwrap().push(row);
}

/// Compare every tracked copy in a recipe with its preset as it is now. With
/// `write`, returns the recipe with the offered changes in it.
pub fn compare(recipe: &Value, dir: &Path, only: Option<&str>, write: bool) -> Result<(Vec<Value>, Option<Value>)> {
    let mut next = recipe.clone();
    let mut out = vec![];
    let mut changed = false;
    let rows = j::arr(recipe, "presets").to_vec();
    ensure!(only.is_none_or(|o| rows.iter().any(|r| r["as"] == o)), "no copy of a preset named {}; the recipe has {}", only.unwrap_or(""),
        if rows.is_empty() { "none".into() } else { rows.iter().filter_map(|r| j::s(r, "as")).collect::<Vec<_>>().join(", ") });
    for (i, r) in rows.iter().enumerate() {
        let (file, name) = (j::s(r, "preset").context("a presets row needs preset")?, j::s(r, "as").context("a presets row needs as")?);
        if only.is_some_and(|o| o != name) { continue; }
        let mut report = json!({"as": name, "kind": r["kind"], "preset": file});
        ensure!(Path::new(file).components().count() == 1 && !file.starts_with('.'), "presets/{i}/preset is a file name in the project's presets folder");
        let Some(own) = mine(recipe, r) else { report["state"] = json!("gone"); out.push(report); continue };
        let Ok(bytes) = gb_core::file_access::read_data(dir.join(file)) else { report["state"] = json!("no preset"); out.push(report); continue };
        let preset: Value = serde_json::from_slice(&bytes).with_context(|| format!("preset {file}"))?;
        ensure!(preset["format"] == FORMAT && preset["kind"] == r["kind"], "preset {file} is not a {} any more", r["kind"]);
        let (new, inputs, dropped) = current(&preset, r).with_context(|| format!("preset {file}"))?;
        // Against the model as updated so far: two copies may want the same name.
        let taken = taken(&next, r, &new);
        if !taken.is_empty() {
            report["state"] = json!("blocked");
            report["taken"] = json!(taken);
            report["reason"] = json!("the new version adds names already used elsewhere in the model");
            out.push(report);
            continue;
        }
        let mut found = Found::default();
        let merged = merge(Some(&r["base"]), Some(&own), Some(&new), "", &mut found);
        report["state"] = json!(if found.offered.is_empty() && found.both.is_empty() { "current" } else { "behind" });
        for (k, v) in [("offered", found.offered), ("both", found.both), ("own", found.own)] { if !v.is_empty() { report[k] = json!(v); } }
        if !dropped.is_empty() { report["droppedInputs"] = json!(dropped); }
        if write && new != r["base"] {
            put(&mut next, r, &new, merged.unwrap())?;
            next["presets"][i]["base"] = new;
            if !dropped.is_empty() { next["presets"][i]["inputs"] = inputs; }
            changed = true;
        }
        out.push(report);
    }
    if !changed { return Ok((out, None)); }
    let checked = Recipe::from_value(next.clone())?;
    let asset = gb_rig::assemble(&checked, &Default::default())?;
    let clips: Vec<String> = out.iter().filter(|r| r["kind"] == "clip" && r["state"] == "behind").filter_map(|r| j::s(r, "as").map(String::from)).collect();
    if !clips.is_empty() { gb_motion::build_clips(&asset, &checked, Some(&clips))?; }
    Ok((out, Some(next)))
}
