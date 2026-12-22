//! Inventory of the params blocks nested in limbs, tips and parts, checked
//! before layout so an unknown key fails at its full JSON Pointer and writes
//! nothing.
//!
//! Covered: native limb generator params (against the generator's catalog
//! card), limb tip params (library tips against their card plus `size`,
//! `blend` and `tone`; `prims` tips and stock presets against the prims keys
//! and each shape's keys; `paw_digitigrade` against `size` and `dewclaw`), and
//! part params (library parts as library tips; `prims` parts as prims tips plus
//! `joints`; `membrane` parts against the membrane keys and each anchor's). `blob` params and the structural keys around these blocks are
//! checked in `gb_core::recipe`. Additional nested blocks (`body`, `body.params`,
//! `motion`, `skin`, `anatomy`, `expectations`, `rig`) and numeric catalog
//! control values are checked in `strict`.
//!
//! Version 2 rejects every unknown key and non-numeric catalog control.
//! Version 1 keeps the outcome it always had: library and prims params already
//! refused unknown keys (now with this code and pointer), while native limb,
//! paw, and the nested blocks in `strict` warn via `warnings()`.
mod strict;
use gb_core::diagnostic::{pointer, Diagnostic};
use gb_core::json;
use gb_parts as parts;
use serde_json::Value;

/// One unknown key in a nested params block.
pub struct Unknown {
    pub id: String,
    pub path: String,
    pub owner: String,
    pub key: String,
    pub known: Vec<String>,
    /// Version 1 already refused this block's unknown keys.
    pub v1_rejects: bool,
}

impl Unknown {
    pub fn diagnostic(&self, error: bool) -> Diagnostic {
        let (msg, fix) = (format!("{} has no parameter {:?}", self.owner, self.key),
            format!("Remove it, or check the spelling against: {}", self.known.join(", ")));
        if error { Diagnostic::error("recipe.unknownField", &self.id, self.path.clone(), msg, fix) }
        else { Diagnostic::warning("recipe.ignoredField", self.id.clone(), self.path.clone(), msg, fix) }
    }
}

const LIBRARY_EXTRA: [&str; 3] = ["size", "blend", "tone"];
const PAW_KEYS: [&str; 2] = ["size", "dewclaw"];

fn catalog(id: &str) -> Option<Vec<String>> {
    parts::library::load(id).ok().and_then(|d| d["params"].as_object().map(|o| o.keys().cloned().collect()))
}

fn check(out: &mut Vec<Unknown>, params: &Value, known: &[String], path: &str, id: &str, owner: &str, v1_rejects: bool) {
    for key in params.as_object().into_iter().flat_map(|o| o.keys()) {
        if !known.iter().any(|k| k == key) {
            out.push(Unknown { id: id.into(), path: format!("{path}/{}", pointer(key)), owner: owner.into(), key: key.clone(), known: known.to_vec(), v1_rejects });
        }
    }
}

fn strings(keys: &[&str]) -> Vec<String> { keys.iter().map(|s| s.to_string()).collect() }

/// A prims params block and each of its shapes.
fn prims(out: &mut Vec<Unknown>, params: &Value, extra: &[&str], path: &str, id: &str, owner: &str) {
    let mut known = strings(parts::prims::PARAM_KEYS);
    known.extend(strings(extra));
    check(out, params, &known, path, id, owner, true);
    for (k, shape) in params["shapes"].as_array().into_iter().flatten().enumerate() {
        check(out, shape, &strings(parts::prims::SHAPE_KEYS), &format!("{path}/shapes/{k}"), id, &format!("{owner} shape {k}"), true);
    }
}

/// A library part's params: its catalog controls plus size, blend and tone.
fn library(out: &mut Vec<Unknown>, params: &Value, part: &str, path: &str, id: &str) {
    let Some(mut known) = catalog(part) else { return };
    known.extend(strings(&LIBRARY_EXTRA));
    check(out, params, &known, path, id, part, true);
}

/// Every unknown key in the nested params blocks, in recipe order.
pub fn unknown(recipe: &Value) -> Vec<Unknown> {
    let mut out = vec![];
    for (i, limb) in json::arr(recipe, "limbs").iter().enumerate() {
        let uid = json::s(limb, "uid").unwrap_or("");
        let generator = json::s(limb, "generator").unwrap_or("chain");
        if generator != "chain" && parts::LIMB_IDS.contains(&generator) {
            if let Some(known) = catalog(generator) {
                check(&mut out, &limb["params"], &known, &format!("/limbs/{i}/params"), uid, generator, false);
            }
        }
        let tip = &limb["tip"];
        let Some(id) = json::s(tip, "part") else { continue };
        let path = format!("/limbs/{i}/tip/params");
        if id == "prims" || parts::prims::TIP_PRESETS.contains(&id) {
            prims(&mut out, &tip["params"], &[], &path, uid, id);
        } else if id == "paw_digitigrade" {
            check(&mut out, &tip["params"], &strings(&PAW_KEYS), &path, uid, id, false);
        } else if parts::library::exists(id) {
            library(&mut out, &tip["params"], id, &path, uid);
        }
    }
    for (i, part) in json::arr(recipe, "parts").iter().enumerate() {
        let uid = json::s(part, "uid").unwrap_or("");
        let Some(id) = json::s(part, "part") else { continue };
        let path = format!("/parts/{i}/params");
        if id == "prims" {
            prims(&mut out, &part["params"], &["joints"], &path, uid, "prims");
        } else if id == "membrane" {
            check(&mut out, &part["params"], &strings(&crate::features::MEMBRANE_KEYS), &path, uid, "membrane", true);
            for (r, rail) in part["params"]["rails"].as_array().into_iter().flatten().enumerate() {
                for (k, a) in rail.as_array().into_iter().flatten().enumerate() {
                    let mut at = format!("{path}/rails/{r}/{k}");
                    let mut cur = Some(a);
                    while let Some(x) = cur.filter(|x| x.is_object()) {
                        check(&mut out, x, &strings(crate::anchor::KEYS), &at, uid, "anchor", true);
                        at.push_str("/from");
                        cur = x.get("from");
                    }
                }
            }
        } else if id == "volume" {
            check(&mut out, &part["params"], &strings(&crate::features::VOLUME_KEYS), &path, uid, "volume", true);
            for (k, a) in part["params"]["anchors"].as_array().into_iter().flatten().enumerate() {
                let mut at = format!("{path}/anchors/{k}");
                let mut cur = Some(a);
                while let Some(x) = cur.filter(|x| x.is_object()) {
                    check(&mut out, x, &strings(crate::anchor::KEYS), &at, uid, "anchor", true);
                    at.push_str("/from");
                    cur = x.get("from");
                }
            }
        } else if id != "blob" && parts::library::exists(id) {
            library(&mut out, &part["params"], id, &path, uid);
        }
    }
    out
}

/// The first key the recipe's version refuses, as an error.
pub fn refuse(recipe: &gb_core::Recipe) -> anyhow::Result<()> {
    let strict = recipe.version() >= gb_core::recipe::STRICT_VERSION;
    match unknown(&recipe.0).into_iter().find(|u| strict || u.v1_rejects) {
        Some(u) => Err(u.diagnostic(true).into()),
        None if strict => strict::refuse(&recipe.0),
        None => Ok(()),
    }
}

/// Version 1 warnings for keys it ignores; none for version 2, which refuses them.
pub fn warnings(recipe: &Value) -> Vec<Diagnostic> {
    if gb_core::recipe::version_of(recipe) >= gb_core::recipe::STRICT_VERSION { return vec![]; }
    let mut out: Vec<Diagnostic> = unknown(recipe).iter().filter(|u| !u.v1_rejects).map(|u| u.diagnostic(false)).collect();
    out.extend(strict::warnings(recipe));
    out
}
