//! Inventory of the params blocks nested in limbs, tips and parts, checked
//! before layout so an unknown key fails at its full JSON Pointer and writes
//! nothing.
//!
//! Covered: limb tip params (`prims` tips and stock presets against the prims
//! keys and each shape's keys; `paw_digitigrade` against `size` and
//! `dewclaw`), and part params (`prims` parts as prims tips plus `joints`;
//! `membrane` parts against the membrane keys and each anchor's). `blob`
//! params and the structural keys around these blocks are checked in
//! `gb_core::recipe`. Additional nested blocks (`clay`, `scale`, `sockets`, `body`, `body.params`,
//! `motion`, `skin`, `anatomy`, `expectations`, `rig`) are checked in `strict`.
//!
//! Every unknown key is refused.
mod strict;
pub use strict::{ANATOMY_KEYS, EXPECTATION_KEYS, DEFORMATION_KEYS, DEFORMATION_REGION_KEYS};

/// Parser-owned field facts for the motion and clip objects.
pub fn motion_field_groups() -> Vec<gb_core::field_fact::FieldGroup> { strict::motion_field_groups() }
pub(crate) fn structural_field_groups() -> Vec<gb_core::field_fact::FieldGroup> { strict::structural_field_groups() }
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
}

impl Unknown {
    pub fn diagnostic(&self) -> Diagnostic {
        Diagnostic::error("recipe.unknownField", &self.id, self.path.clone(), format!("{} has no parameter {:?}", self.owner, self.key),
            format!("Remove it, or check the spelling against: {}", self.known.join(", ")))
    }
}

use gb_parts::paw::PAW_KEYS;

fn check(out: &mut Vec<Unknown>, params: &Value, known: &[String], path: &str, id: &str, owner: &str) {
    for key in params.as_object().into_iter().flat_map(|o| o.keys()) {
        if !known.iter().any(|k| k == key) {
            out.push(Unknown { id: id.into(), path: format!("{path}/{}", pointer(key)), owner: owner.into(), key: key.clone(), known: known.to_vec() });
        }
    }
}

fn strings(keys: &[&str]) -> Vec<String> { keys.iter().map(|s| s.to_string()).collect() }

/// A prims params block and each of its shapes.
fn prims(out: &mut Vec<Unknown>, params: &Value, extra: &[&str], path: &str, id: &str, owner: &str) {
    let mut known = strings(parts::prims::PARAM_KEYS);
    known.extend(strings(extra));
    check(out, params, &known, path, id, owner);
    for (k, shape) in params["shapes"].as_array().into_iter().flatten().enumerate() {
        check(out, shape, &strings(parts::prims::SHAPE_KEYS), &format!("{path}/shapes/{k}"), id, &format!("{owner} shape {k}"));
    }
}

/// Every unknown key in the nested params blocks, in recipe order.
pub fn unknown(recipe: &Value) -> Vec<Unknown> {
    let mut out = vec![];
    for (i, limb) in json::arr(recipe, "limbs").iter().enumerate() {
        let uid = json::s(limb, "uid").unwrap_or("");
        let tip = &limb["tip"];
        let Some(id) = json::s(tip, "part") else { continue };
        let path = format!("/limbs/{i}/tip/params");
        if id == "prims" || parts::prims::TIP_PRESETS.contains(&id) {
            prims(&mut out, &tip["params"], &[], &path, uid, id);
        } else if id == "paw_digitigrade" {
            check(&mut out, &tip["params"], &strings(&PAW_KEYS), &path, uid, id);
        }
    }
    for (i, part) in json::arr(recipe, "parts").iter().enumerate() {
        let uid = json::s(part, "uid").unwrap_or("");
        let Some(id) = json::s(part, "part") else { continue };
        let path = format!("/parts/{i}/params");
        if id == "prims" {
            prims(&mut out, &part["params"], &gb_core::recipe::PRIMS_PART_EXTRA_KEYS, &path, uid, "prims");
        } else if id == "membrane" {
            check(&mut out, &part["params"], &strings(&crate::features::MEMBRANE_KEYS), &path, uid, "membrane");
            for (r, rail) in part["params"]["rails"].as_array().into_iter().flatten().enumerate() {
                for (k, a) in rail.as_array().into_iter().flatten().enumerate() {
                    let mut at = format!("{path}/rails/{r}/{k}");
                    let mut cur = Some(a);
                    while let Some(x) = cur.filter(|x| x.is_object()) {
                        check(&mut out, x, &strings(crate::anchor::KEYS), &at, uid, "anchor");
                        at.push_str("/from");
                        cur = x.get("from");
                    }
                }
            }
        } else if id == "volume" {
            check(&mut out, &part["params"], &strings(&crate::features::VOLUME_KEYS), &path, uid, "volume");
            for (k, a) in part["params"]["anchors"].as_array().into_iter().flatten().enumerate() {
                let mut at = format!("{path}/anchors/{k}");
                let mut cur = Some(a);
                while let Some(x) = cur.filter(|x| x.is_object()) {
                    check(&mut out, x, &strings(crate::anchor::KEYS), &at, uid, "anchor");
                    at.push_str("/from");
                    cur = x.get("from");
                }
            }
        }
    }
    out
}

/// The first key the recipe refuses, as an error.
pub fn refuse(recipe: &gb_core::Recipe) -> anyhow::Result<()> {
    match unknown(&recipe.0).into_iter().next() {
        Some(u) => Err(u.diagnostic().into()),
        None => strict::refuse(&recipe.0),
    }
}
