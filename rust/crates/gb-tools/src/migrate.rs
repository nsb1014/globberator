//! `migrate RECIPE --to 2 --out NEW.json`: move a recipe to version 2.
//!
//! Version 2 honours station fields that version 1 ignores (x, roll and the
//! section extents) and evaluates the trunk on a transported curve. The
//! migration writes a new file, lists each previously ignored field it now
//! applies, and reports every bone whose layout position the new evaluator
//! moves, so nothing changes silently. Migrating a version 2 recipe returns
//! it unchanged.
use anyhow::{bail, Result};
use gb_core::diagnostic::{pointer, Diagnostic};
use gb_core::json;
use gb_core::math::*;
use gb_core::recipe::{version_of, MIGRATED_STATION_KEYS, STATION_KEYS_V2, STRICT_VERSION, TOP_LEVEL_KEYS};
use gb_core::Recipe;
use serde_json::{json, Value};

/// Positions closer than this are reported as unchanged.
const MOVED: f64 = 1e-6;

pub fn migrate(src: &Value, to: u64) -> Result<(Value, Value)> {
    if to != STRICT_VERSION {
        return Err(Diagnostic::error("recipe.unsupportedVersion", json::s(src, "name").unwrap_or("recipe"), "/version",
            format!("cannot migrate to version {to}"), format!("Use --to {STRICT_VERSION}")).into());
    }
    let from = version_of(src);
    Recipe::from_value(src.clone())?;
    if from == to {
        return Ok((src.clone(), json!({"from": from, "to": to, "unchanged": true, "applied": [], "moved": []})));
    }
    if from != 1 { bail!("cannot migrate version {from} to {to}"); }

    let name = json::s(src, "name").unwrap_or("recipe").to_string();
    for key in src.as_object().into_iter().flat_map(|o| o.keys()) {
        if !TOP_LEVEL_KEYS.contains(&key.as_str()) {
            return Err(Diagnostic::error("recipe.unknownField", name, format!("/{}", pointer(key)),
                format!("top-level field {key:?} is ignored in version 1 and rejected in version 2"),
                "Remove it or rename it to a field the engine reads, then migrate again").into());
        }
    }
    let mut applied = vec![];
    for (i, s) in json::arr(src, "spine").iter().enumerate() {
        let id = json::s(s, "id").unwrap_or("").to_string();
        for (key, value) in s.as_object().into_iter().flatten() {
            if MIGRATED_STATION_KEYS.contains(&key.as_str()) {
                applied.push(json!({"path": format!("/spine/{i}/{}", pointer(key)), "station": id, "field": key, "value": value}));
            } else if !STATION_KEYS_V2.contains(&key.as_str()) {
                return Err(Diagnostic::error("recipe.unknownField", id, format!("/spine/{i}/{}", pointer(key)),
                    format!("station field {key:?} is ignored in version 1 and rejected in version 2"),
                    format!("Remove it; version 2 stations read only {}", STATION_KEYS_V2.join(", "))).into());
            }
        }
    }
    let mut next = src.clone();
    next["version"] = json!(to);
    let pinned = pin_world_frames(&mut next, &mut applied)?;
    let after = Recipe::from_value(next.clone())?;
    let moved = moved_bones(&Recipe::from_value(src.clone())?, &after)?;
    Ok((next, json!({"from": from, "to": to, "unchanged": false, "applied": applied, "pinned": pinned, "moved": moved})))
}

/// Procedural parts this engine turns into a version 2 mount frame.
const TURNED_PARTS: [&str; 3] = ["prims", "blob", "profile_head"];

/// A version 2 spine-mounted limb or procedural part follows its mount frame.
/// Where that frame is not the world axes, a version 1 recipe built the
/// attachment along world axes, so pin `mount.frame: "world"` to keep it.
fn pin_world_frames(next: &mut Value, applied: &mut Vec<Value>) -> Result<Vec<Value>> {
    let recipe = Recipe::from_value(next.clone())?;
    if recipe.get("spine").is_null() { return Ok(vec![]); }
    let spine = recipe.spine()?;
    let mut pinned = vec![];
    for list in ["limbs", "parts"] {
        let Some(items) = next.get_mut(list).and_then(Value::as_array_mut) else { continue };
        for (i, item) in items.iter_mut().enumerate() {
            if list == "parts" && (!TURNED_PARTS.contains(&json::s(item, "part").unwrap_or(""))
                || item.get("on").is_some() || item.get("onLimb").is_some()) { continue; }
            let uid = json::s(item, "uid").unwrap_or("").to_string();
            let Some(mount) = item.get_mut("mount").filter(|m| m.get("bind").is_some()) else { continue };
            if let Some(v) = mount.get("frame") {
                applied.push(json!({"path": format!("/{list}/{i}/mount/frame"), "uid": uid, "field": "frame", "value": v}));
                continue;
            }
            let f = spine.frame_at(&mount["bind"])?;
            let turn = [f.lateral, f.up, f.tangent].iter().zip([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])
                .map(|(a, b)| dot(*a, b).clamp(-1.0, 1.0).acos()).fold(0.0, f64::max);
            if gb_clay::prim::is_identity([f.lateral, f.up, f.tangent]) { continue; }
            mount["frame"] = json!("world");
            pinned.push(json!({"path": format!("/{list}/{i}/mount/frame"), "uid": uid,
                "degrees": round_dp(turn.to_degrees(), 3),
                "why": "the trunk frame here is turned from the world axes; version 1 built this attachment along world axes. \
                    Remove mount.frame to let it follow the trunk"}));
        }
    }
    Ok(pinned)
}

/// Bones whose layout position differs between the two evaluations.
fn moved_bones(before: &Recipe, after: &Recipe) -> Result<Vec<Value>> {
    let (a, b) = (gb_rig::layout(before)?, gb_rig::layout(after)?);
    let old: std::collections::HashMap<&str, V3> = a.bones.iter().map(|s| (s.name.as_str(), s.position)).collect();
    let mut out = vec![];
    for s in &b.bones {
        match old.get(s.name.as_str()) {
            Some(p) if len(sub(s.position, *p)) <= MOVED => {}
            Some(p) => {
                let d = sub(s.position, *p);
                out.push(json!({"bone": s.name, "delta": d.map(|x| round_dp(x, 6)), "distance": round_dp(len(d), 6)}));
            }
            None => out.push(json!({"bone": s.name, "added": true})),
        }
    }
    for s in &a.bones {
        if !b.bones.iter().any(|q| q.name == s.name) { out.push(json!({"bone": s.name, "removed": true})); }
    }
    Ok(out)
}
