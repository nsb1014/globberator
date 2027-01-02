//! Topology edits on authored joint trees (`skeleton.joints`): insert,
//! branch, split, reparent, mirror, detach and remove. Each edit names joints
//! by their authored `id`; generated bones belong to their generator and
//! can only be parents. An edit that keeps world rest recomputes `at` and
//! `rotate` from the placed left (or unpaired) copy, so the joint and its
//! whole subtree stay where they were. Live references to a removed or
//! renamed joint are rewritten only through an explicit `remap`; otherwise
//! the preview reports them as orphaned and the edit is not applicable.
use anyhow::{bail, ensure, Context, Result};
use gb_core::diagnostic::Diagnostic;
use gb_core::{json as j, math::*, Recipe};
use gb_rig::skeleton::{euler_between, frame_of, Joint};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Ops handled here.
pub(crate) fn file_help(command: &str) -> Vec<(&'static str, String)> {
    if command != "rig resolve" { return vec![]; }
    vec![("joints",String::from(r#"Joint edit rows for rig resolve --ops: [{op:OP,...op-specific fields},...].
insertJoint: item required skeleton.joints declaration; optional adopt array of authored child ids moved to new parent preserving world rest.
branch: from existing joint/bone, joints array of new skeleton.joints items; omitted parent follows prior item (first follows from). No adopt.
splitJoint: joint authored id, id new unique id, fraction default 0.5 strictly between 0 and 1; insert between parent and joint, preserving world rest of surviving joints.
reparent: joint authored id, parent authored id or generated bone, keep world (default) or local. No parent cycles.
detachJoint: joint authored id, to generated parent default root, keep world(default)|local.
mirrorJoint: joint authored id, value Boolean default true; mirror/unmirror tree root; layout rules apply.
removeJoint: joint authored id, subtree Boolean default false; false moves children to its parent preserving world rest, true deletes entire subtree.
All seven accept optional remap object, mapping old resolved bone names to new. replace:true allows replacing colliding reference entries; default false. Remaps actual recipe bindings, not guessed anatomy. Candidate may require repair if orphaned dependencies remain. Except intentional mirror and keep:local, surviving joints must keep world rest on both sides."#))]
}
#[cfg(test)]
#[test]
fn file_help_topology_lists_actual_ops() {
    let text=&file_help("rig resolve")[0].1;
    assert!(OPS.iter().all(|op|text.contains(op)));
    assert!(text.chars().count()<4000);
}
pub const OPS: [&str; 7] = ["insertJoint", "branch", "splitJoint", "reparent", "mirrorJoint", "detachJoint", "removeJoint"];

fn joints(next: &Value) -> &Vec<Value> {
    static EMPTY: Vec<Value> = Vec::new();
    next["skeleton"]["joints"].as_array().unwrap_or(&EMPTY)
}

fn joints_mut(next: &mut Value) -> &mut Vec<Value> {
    if !next["skeleton"]["joints"].is_array() {
        if !next["skeleton"].is_object() { next["skeleton"] = json!({}); }
        next["skeleton"]["joints"] = json!([]);
    }
    next["skeleton"]["joints"].as_array_mut().unwrap()
}

fn index_of(next: &Value, id: &str) -> Result<usize> {
    joints(next).iter().position(|x| j::s(x, "id") == Some(id)).ok_or_else(|| {
        Diagnostic::error("rig.unknownJoint", id, "/skeleton/joints", format!("no authored joint {id}"),
            Some(json!(id)), json!({"enum":joints(next).iter().filter_map(|x|j::s(x,"id")).collect::<Vec<_>>()})).into()
    })
}

fn layout(next: &Value) -> Result<gb_rig::Layout> {
    gb_rig::layout(&Recipe::from_value(next.clone())?)
}

/// The placed copy an edit measures from: the left copy of a mirrored tree,
/// the first copy of a repeat, else the only one.
fn placed<'a>(lay: &'a gb_rig::Layout, id: &str) -> Option<&'a Joint> {
    lay.skeleton.joints.iter().find(|x| x.id == id && !x.mirrored)
}

/// The export name a parent id or bone resolves to on the measured side.
fn parent_name(lay: &gb_rig::Layout, parent: &str) -> Option<String> {
    if let Some(p) = placed(lay, parent) { return Some(p.name.clone()); }
    lay.bones.iter().any(|b| b.name == parent).then(|| parent.to_string())
}

/// Every authored id below `id`, not including it.
fn descendants(next: &Value, id: &str) -> Vec<String> {
    let mut out = vec![];
    let mut frontier = vec![id.to_string()];
    while let Some(cur) = frontier.pop() {
        for x in joints(next) {
            if j::s(x, "parent") == Some(cur.as_str()) {
                let c = j::s(x, "id").unwrap_or("").to_string();
                if c != id && !out.contains(&c) { out.push(c.clone()); frontier.push(c); }
            }
        }
    }
    out
}

/// Set `at` and `rotate` so joint `k` keeps its placed world frame under
/// `parent`. A station-bound joint is placed by its station, not its parent,
/// so it keeps world rest unchanged.
fn keep_world(next: &mut Value, lay: &gb_rig::Layout, k: usize, parent: &str) -> Result<()> {
    let id = j::s(&joints(next)[k], "id").unwrap_or("").to_string();
    let path = format!("/skeleton/joints/{k}/parent");
    if joints(next)[k].get("station").is_some() { return Ok(()); }
    let own = placed(lay, &id).with_context(|| format!("joint {id} is not placed"))?;
    let pname = parent_name(lay, parent).ok_or_else(|| Diagnostic::error("rig.unknownParent", &id, path.clone(),
        format!("no joint or bone {parent}"), Some(json!(parent)), json!({"relation":"parent resolves to an authored joint or bone"})))?;
    let (o, axes) = frame_of(lay, &pname).with_context(|| format!("no frame for {pname}"))?;
    let d = sub(own.position, o);
    let at = [dot(d, axes[0]), dot(d, axes[1]), dot(d, axes[2])];
    let rotate = euler_between(&axes, &own.axes);
    let x = &mut joints_mut(next)[k];
    x["at"] = json!(at.map(|v| round(v)));
    if rotate.iter().any(|r| r.abs() > 1e-9) || x.get("rotate").is_some() { x["rotate"] = json!(rotate.map(|v| round(v))); }
    Ok(())
}

/// How far a world-preserving edit may move a surviving joint or turn its axes.
const REST_TOL: f64 = 1e-6;

fn round(v: f64) -> f64 { let r = (v * 1e12).round() / 1e12; if r == 0.0 { 0.0 } else { r } }

fn would_cycle(next: &Value, id: &str, parent: &str) -> bool {
    parent == id || descendants(next, id).iter().any(|d| d == parent)
}

fn cycle(id: &str, k: usize, parent: &str) -> anyhow::Error {
    Diagnostic::error("rig.cycle", id, format!("/skeleton/joints/{k}/parent"),
        format!("{parent} is {id} or one of its descendants"), Some(json!(parent)), json!({"relation":"parent cannot be joint itself or a descendant"})).into()
}

/// Rewrite live references to joints: clip tracks and chains, typed ops, pivots, joint intent, skin
/// paint and diffusion, clay join floors, deformation declarations, and the joints a prims
/// part follows. Returns the
/// rewritten pointers.
pub fn remap_references(next: &mut Value, map: &BTreeMap<String, String>, replace: bool) -> Result<Vec<String>> {
    let mut changed = vec![];
    let rename = |s: &str| map.get(s).cloned();
    // Rename the keys of one object in place. Two keys landing on one name
    // is refused; a renamed key landing on an untouched one is refused unless
    // `replace` says the renamed entry wins.
    let rekey = |obj: &mut serde_json::Map<String, Value>, at: &str, key_of: &dyn Fn(&str) -> Option<String>, changed: &mut Vec<String>| -> Result<()> {
        let plan: Vec<(String, String)> = obj.keys().map(|k| (k.clone(), key_of(k).unwrap_or_else(|| k.clone()))).collect();
        let mut landed: BTreeMap<&str, &str> = BTreeMap::new();
        for (from, to) in &plan {
            if from == to { continue; }
            if let Some(other) = landed.insert(to.as_str(), from.as_str()) {
                bail!(Diagnostic::error("rig.remapCollision", to, format!("{at}/{}", gb_core::diagnostic::pointer(from)),
                    format!("{other} and {from} would both become {to}"), Some(json!(to)), json!({"relation":"remap destinations are distinct"})));
            }
        }
        for (from, to) in &plan {
            if from == to { continue; }
            if plan.iter().any(|(f, t)| f == to && t == to) && !replace {
                bail!(Diagnostic::error("rig.remapCollision", to, format!("{at}/{}", gb_core::diagnostic::pointer(from)),
                    format!("{to} already exists; renaming {from} would overwrite it"), Some(json!(to)), json!({"relation":"destination absent or replace is true"})));
            }
        }
        let old = std::mem::take(obj);
        let mut kept = serde_json::Map::new();
        for (k, v) in old {
            let to = plan.iter().find(|(f, _)| *f == k).map(|(_, t)| t.clone()).unwrap();
            if to != k { changed.push(format!("{at}/{}", gb_core::diagnostic::pointer(&k))); kept.insert(to, v); }
            else if !kept.contains_key(&k) { kept.insert(k, v); }
        }
        *obj = kept;
        Ok(())
    };
    if let Some(clips) = next.pointer_mut("/motion/clips").and_then(Value::as_object_mut) {
        for (clip, spec) in clips.iter_mut() {
            for field in ["tracks", "drift"] {
                let Some(tracks) = spec.get_mut(field).and_then(Value::as_object_mut) else { continue };
                let at = format!("/motion/clips/{}/{field}", gb_core::diagnostic::pointer(clip));
                for (key, track) in tracks.iter_mut() {
                    if let Some(chain) = track.get_mut("chain").and_then(Value::as_array_mut) {
                        for (i, c) in chain.iter_mut().enumerate() {
                            if let Some(to) = c.as_str().and_then(rename) {
                                *c = json!(to);
                                changed.push(format!("{at}/{}/chain/{i}", gb_core::diagnostic::pointer(key)));
                            }
                        }
                    }
                }
                let key_of = |k: &str| k.strip_prefix("bone:").and_then(|k| k.rsplit_once('.'))
                    .and_then(|(name, ch)| rename(name).map(|to| format!("bone:{to}.{ch}")));
                rekey(tracks, &at, &key_of, &mut changed)?;
            }
        }
    }
    for (name, d) in next.pointer_mut("/motion/drivers").and_then(Value::as_object_mut).into_iter().flatten() {
        let Some(moves) = d.get_mut("moves").and_then(Value::as_object_mut) else { continue };
        let at = format!("/motion/drivers/{}/moves", gb_core::diagnostic::pointer(name));
        // A paired driver leaves the side off its bone names.
        let driven = |n: &str| rename(n).or_else(|| rename(&format!("{n}_L")).map(|to| to.strip_suffix("_L").map_or(to.clone(), String::from)));
        for (key, track) in moves.iter_mut() {
            for (i, c) in track.get_mut("chain").and_then(Value::as_array_mut).into_iter().flatten().enumerate() {
                if let Some(to) = c.as_str().and_then(driven) {
                    *c = json!(to);
                    changed.push(format!("{at}/{}/chain/{i}", gb_core::diagnostic::pointer(key)));
                }
            }
        }
        let key_of = |k: &str| k.strip_prefix("bone:").and_then(|k| k.rsplit_once('.')).and_then(|(n, ch)| driven(n).map(|to| format!("bone:{to}.{ch}")));
        rekey(moves, &at, &key_of, &mut changed)?;
    }
    for (at, op) in typed_ops(next) {
        for k in ["bone", "to", "chain"] {
            let named = |v: &str| match v.strip_prefix("bone:") { Some(b) => rename(b).map(|to| format!("bone:{to}")), None if k == "bone" => rename(v), None => None };
            if let Some(to) = op[k].as_str().and_then(named) { op[k] = json!(to); changed.push(format!("{at}/{k}")); }
        }
        for (i, c) in op.get_mut("chain").and_then(Value::as_array_mut).into_iter().flatten().enumerate() {
            if let Some(to) = c.as_str().and_then(rename) { *c = json!(to); changed.push(format!("{at}/chain/{i}")); }
        }
    }
    // `bone:arm_0` is both sides of a paired bone.
    for (i, row) in next.pointer_mut("/motion/corrections").and_then(Value::as_array_mut).into_iter().flatten().enumerate() {
        for kind in ["bones", "glides", "moves"] { if let Some(bones) = row.get_mut(kind).and_then(Value::as_object_mut) { rekey(bones, &format!("/motion/corrections/{i}/{kind}"), &|k: &str| rename(k), &mut changed)?; } }
    }
    changed.extend(touched(next, &mut |n| {
        let b = n.strip_prefix("bone:")?;
        rename(b).or_else(|| rename(&format!("{b}_L")).and_then(|to| to.strip_suffix("_L").map(String::from))).map(|to| format!("bone:{to}"))
    }));
    for at in ["/rig/pivots", "/rig/constraints", "/clay/joinFloor"] {
        if let Some(named) = next.pointer_mut(at).and_then(Value::as_object_mut) {
            rekey(named, at, &|k: &str| rename(k), &mut changed)?;
        }
    }
    for (g, group) in next.pointer_mut("/rig/constraintGroups").and_then(Value::as_array_mut).into_iter().flatten().enumerate(){
        for (i, joint) in group.get_mut("joints").and_then(Value::as_array_mut).into_iter().flatten().enumerate(){
            if let Some(to)=joint.as_str().and_then(rename){*joint=json!(to);changed.push(format!("/rig/constraintGroups/{g}/joints/{i}"));}
        }
    }
    for (i, stroke) in next.pointer_mut("/skin/paint").and_then(Value::as_array_mut).into_iter().flatten().enumerate() {
        for (path, ptr) in [("bone", "/bone"), ("to", "/to"), ("region/bone", "/region/bone"), ("region/dominant", "/region/dominant")] {
            if let Some(v) = stroke.pointer_mut(ptr) {
                if let Some(to) = v.as_str().and_then(rename) { *v = json!(to); changed.push(format!("/skin/paint/{i}/{path}")); }
            }
        }
    }
    for (i, region) in next.pointer_mut("/skin/diffusion/regions").and_then(Value::as_array_mut).into_iter().flatten().enumerate() {
        if let Some(to) = region.get("bone").and_then(Value::as_str).and_then(rename) { region["bone"] = json!(to); changed.push(format!("/skin/diffusion/regions/{i}/bone")); }
    }
    for (i, rule) in next.pointer_mut("/expectations/deformations").and_then(Value::as_array_mut).into_iter().flatten().enumerate() {
        if let Some(to) = rule.get("bone").and_then(Value::as_str).and_then(rename) { rule["bone"] = json!(to); changed.push(format!("/expectations/deformations/{i}/bone")); }
    }
    // A link may leave the side off its bone names.
    for (name, l) in next.pointer_mut("/rig/links").and_then(Value::as_object_mut).into_iter().flatten() {
        let at = format!("/rig/links/{}", gb_core::diagnostic::pointer(name));
        let linked = |n: &str| rename(n).or_else(|| rename(&format!("{n}_L")).map(|to| to.strip_suffix("_L").map_or(to.clone(), String::from)));
        let mut names: Vec<(String, &mut Value)> = vec![];
        let l = l.as_object_mut().into_iter().flatten();
        for (k, v) in l {
            for (i, v) in v.as_array_mut().into_iter().flatten().enumerate() {
                if k == "follow" { names.push((format!("{at}/follow/{i}"), v)); continue; }
                for (key, v) in v.as_object_mut().into_iter().flatten() {
                    if v.is_string() { names.push((format!("{at}/{k}/{i}/{key}"), v)); continue; }
                    for (j, v) in v.as_array_mut().into_iter().flatten().enumerate() { names.push((format!("{at}/{k}/{i}/{key}/{j}"), v)); }
                }
            }
        }
        for (at, v) in names { if let Some(to) = v.as_str().and_then(linked) { *v = json!(to); changed.push(at); } }
    }
    for (name, g) in next.pointer_mut("/rig/glides").and_then(Value::as_object_mut).into_iter().flatten() {
        let sided = |n: &str| rename(n).or_else(|| rename(&format!("{n}_L")).map(|to| to.strip_suffix("_L").map_or(to.clone(), String::from)));
        if let Some(to) = g["bone"].as_str().and_then(sided) { g["bone"] = json!(to); changed.push(format!("/rig/glides/{}/bone", gb_core::diagnostic::pointer(name))); }
    }
    // An anchor names a joint by its authored id and is sided by its
    // feature: a paired remap (X_L to Y_L, X_R to Y_R) renames X to Y.
    let anchor_rename = |v: &str| rename(v).or_else(|| {
        let (l, r) = (rename(&format!("{v}_L"))?, rename(&format!("{v}_R"))?);
        let base = l.strip_suffix("_L")?;
        (r.strip_suffix("_R") == Some(base)).then(|| base.to_string())
    });
    // Sculpting, shapes and loose areas name a bone in a mask or as a host,
    // and a joint in a frame.
    sculpts(next, &mut |at, k, v| {
        let to = if ["bone", "joint", "host"].contains(&k) { anchor_rename(v) } else { None };
        if to.is_some() { changed.push(at); }
        to
    });
    for (i, part) in next.get_mut("parts").and_then(Value::as_array_mut).into_iter().flatten().enumerate() {
        for (k, v) in part.pointer_mut("/params/joints").and_then(Value::as_array_mut).into_iter().flatten().enumerate() {
            if let Some(to) = v.as_str().and_then(rename) { *v = json!(to); changed.push(format!("/parts/{i}/params/joints/{k}")); }
        }
        // Membrane rails and volume anchors, in the direct and the
        // projected (`from`) form.
        let mut anchors: Vec<(String, &mut Value)> = vec![];
        for (key, list) in part.get_mut("params").and_then(Value::as_object_mut).into_iter().flatten() {
            let Some(list) = list.as_array_mut() else { continue };
            match key.as_str() {
                "rails" => for (r, rail) in list.iter_mut().enumerate() {
                    for (k, a) in rail.as_array_mut().into_iter().flatten().enumerate() { anchors.push((format!("/parts/{i}/params/rails/{r}/{k}"), a)); }
                },
                "anchors" => for (k, a) in list.iter_mut().enumerate() { anchors.push((format!("/parts/{i}/params/anchors/{k}"), a)); },
                _ => {}
            }
        }
        for (at, a) in anchors {
            for ptr in ["/joint", "/from/joint"] {
                if let Some(v) = a.pointer_mut(ptr) {
                    if let Some(to) = v.as_str().and_then(anchor_rename) { *v = json!(to); changed.push(format!("{at}{ptr}")); }
                }
            }
        }
    }
    Ok(changed)
}

/// Every typed op of every clip.
fn typed_ops(next: &mut Value) -> impl Iterator<Item = (String, &mut Value)> {
    next.pointer_mut("/motion/clips").and_then(Value::as_object_mut).into_iter().flatten().flat_map(|(clip, spec)| {
        let at = format!("/motion/clips/{}/ops", gb_core::diagnostic::pointer(clip));
        spec.get_mut("ops").and_then(Value::as_array_mut).into_iter().flatten().enumerate().map(move |(i, op)| (format!("{at}/{i}"), op))
    })
}

/// Offer every name in the sculpt stack, the shapes, the loose areas and the material for a new one.
fn sculpts(next: &mut Value, to: &mut dyn FnMut(String, &str, &str) -> Option<String>) {
    fn walk(v: &mut Value, at: &str, to: &mut dyn FnMut(String, &str, &str) -> Option<String>) {
        match v {
            Value::Object(o) => for (k, v) in o {
                let at = format!("{at}/{}", gb_core::diagnostic::pointer(k));
                match v.as_str().and_then(|s| to(at.clone(), k, s)) { Some(name) => *v = json!(name), None => walk(v, &at, to) }
            },
            // A layer's and finer clay's `on`, a stretch's or a follow's `bones` a loose area's `along` and soft skin's `by` list names, where the others have one to a key.
            Value::Array(a) => for (i, v) in a.iter_mut().enumerate() {
                let kind = if at.starts_with("/material/") || at.starts_with("/clay/") { "on" } else if at.ends_with("/stretch/bones") || at.ends_with("/follow/bones") || at.starts_with("/loose/") && at.ends_with("/along") { "bone" } else if at.starts_with("/soft/") && at.ends_with("/by") { "region" } else { "" };
                let at = format!("{at}/{i}");
                match v.as_str().filter(|_| !kind.is_empty()).and_then(|s| to(at.clone(), kind, s)) { Some(name) => *v = json!(name), None => walk(v, &at, to) }
            },
            _ => {}
        }
    }
    for k in ["clay", "sculpt", "shapes", "loose", "material", "cages", "pads", "soft", "physics"] { if let Some(v) = next.get_mut(k) { walk(v, &format!("/{k}"), to); } }
}

/// Offer every name in `motion.touches` for a new one. One entry can join several with `+`.
fn touched(next: &mut Value, to: &mut dyn FnMut(&str) -> Option<String>) -> Vec<String> {
    let mut changed = vec![];
    for (i, row) in next.pointer_mut("/motion/touches").and_then(Value::as_array_mut).into_iter().flatten().enumerate() {
        for (k, v) in row.get_mut("between").and_then(Value::as_array_mut).into_iter().flatten().enumerate() {
            let Some(old) = v.as_str() else { continue };
            let new = old.split('+').map(|n| to(n).unwrap_or_else(|| n.to_string())).collect::<Vec<_>>().join("+");
            if new != old { *v = json!(new); changed.push(format!("/motion/touches/{i}/between/{k}")); }
        }
    }
    changed
}

/// Sculpt masks, protected zones and touches name a limb or part, with or without a side.
pub fn rename_region(next: &mut Value, uid: &str, to: &str) {
    touched(next, &mut |n| n.strip_prefix(uid).filter(|s| ["", "_L", "_R"].contains(s)).map(|s| format!("{to}{s}")));
    for (_, g) in next.pointer_mut("/rig/glides").and_then(Value::as_object_mut).into_iter().flatten() {
        if let Some(s) = g["on"].as_str().and_then(|v| v.strip_prefix(uid)).filter(|s| ["", "_L", "_R"].contains(s)) { g["on"] = json!(format!("{to}{s}")); }
    }
    sculpts(next, &mut |_, k, v| ["region", "membrane", "on"].contains(&k).then(|| v.strip_prefix(uid)).flatten().filter(|s| ["", "_L", "_R"].contains(s)).map(|s| format!("{to}{s}")));
}

/// Typed ops name a limb by its uid, with or without a side.
pub fn rename_limb(next: &mut Value, uid: &str, to: &str) {
    for (_, op) in typed_ops(next) {
        for k in ["limb", "to", "chain"] {
            let Some(side) = op[k].as_str().and_then(|v| v.strip_prefix(uid)).filter(|s| ["", "_L", "_R"].contains(s)) else { continue };
            op[k] = json!(format!("{to}{side}"));
        }
    }
}

/// What follows from renaming a limb or part: the bones named after it, and
/// whatever names those. `before` is the layout with the old name.
pub fn rename_bones(next: &mut Value, uid: &str, to: &str, before: Result<gb_rig::Layout>) -> Result<BTreeMap<String, String>> {
    let found = before.and_then(|old| {
        // A part that spans or follows these bones lays out only once it has
        // their new names, so try the likely ones and read back the real ones.
        let others: Vec<String> = ["limbs", "parts"].iter().flat_map(|k| j::arr(next, k)).filter_map(|x| j::s(x, "uid"))
            .filter(|o| o.strip_prefix(uid).is_some_and(|r| r.starts_with('_'))).map(String::from).collect();
        let under = |b: &str, u: &str| b.strip_prefix(u).is_some_and(|r| r.is_empty() || r.starts_with('_'));
        let likely: BTreeMap<String, String> = old.bones.iter().map(|b| &b.name).filter(|b| under(b, uid) && !others.iter().any(|o| under(b, o)))
            .map(|b| (b.clone(), format!("{to}{}", &b[uid.len()..]))).collect();
        let mut guess = next.clone();
        let new = remap_references(&mut guess, &likely, false).and_then(|_| layout(&guess)).or_else(|_| layout(next))?;
        ensure!(old.bones.len() == new.bones.len() && old.bones.iter().zip(&new.bones).all(|(a, b)| len(sub(a.position, b.position)) < REST_TOL), "its bones would move");
        Ok(old.bones.into_iter().zip(new.bones).filter(|(a, b)| a.name != b.name).map(|(a, b)| (a.name, b.name)).collect::<BTreeMap<_, _>>())
    });
    let map = match found {
        Ok(map) => map,
        // An earlier edit in the batch left it unfinished, so the bones are
        // not known. That matters only if something names one.
        Err(why) => {
            let text = next.to_string();
            let floor_named = next.pointer("/clay/joinFloor").and_then(Value::as_object).is_some_and(|m| m.contains_key(uid));
            if !floor_named && !text.contains(&format!("\"{uid}_")) && !text.contains(&format!("bone:{uid}")) { return Ok(BTreeMap::new()); }
            return Err(why.context(format!("renaming {uid} also renames bones that the recipe uses, and here it can't be laid out to find them; rename it before the other edits, or once it builds")));
        }
    };
    remap_references(next, &map, false)?;
    Ok(map)
}

fn remap_arg(op: &Value) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for (k, v) in op["remap"].as_object().into_iter().flatten() {
        out.insert(k.clone(), v.as_str().context("remap values are bone names")?.to_string());
    }
    Ok(out)
}

/// Export names a set of authored ids place as, in `lay`.
fn names_of(lay: &gb_rig::Layout, ids: &BTreeSet<String>) -> BTreeSet<String> {
    lay.skeleton.joints.iter().filter(|x| ids.contains(&x.id)).map(|x| x.name.clone()).collect()
}

/// Apply one topology op to `next`. Returns the change record, with the
/// authored ids it touched under `"joints"` for the preview.
pub fn apply(next: &mut Value, op: &Value, name: &str) -> Result<Value> {
    let lay = layout(next)?;
    let mut change = json!({"op": name});
    match name {
        "insertJoint" | "branch" => {
            let items: Vec<Value> = if name == "insertJoint" {
                vec![op.get("item").cloned().context("insertJoint needs an item")?]
            } else {
                let from = j::s(op, "from").context("branch needs from: the joint or bone it grows from")?;
                let mut prev = from.to_string();
                op["joints"].as_array().context("branch needs joints: a chain of joint items")?.iter().map(|x| {
                    let mut x = x.clone();
                    if x.get("parent").is_none() { x["parent"] = json!(prev); }
                    prev = j::s(&x, "id").unwrap_or("").to_string();
                    x
                }).collect()
            };
            let mut ids = vec![];
            for item in items {
                ensure!(item.is_object(), "a joint item is an object");
                let id = j::s(&item, "id").context("a joint item needs an id")?.to_string();
                ensure!(!joints(next).iter().any(|x| j::s(x, "id") == Some(&id)),
                    Diagnostic::error("rig.ambiguous", &id, "/skeleton/joints", format!("joint id {id} is used twice"), Some(json!(id)), json!({"unique":true})));
                joints_mut(next).push(item);
                ids.push(id);
            }
            // Adopt existing children under the new joint, keeping their world rest.
            let adopt: Vec<String> = op["adopt"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
            if !adopt.is_empty() {
                ensure!(name == "insertJoint", "only insertJoint adopts children");
                let lay = layout(next)?;
                let new = ids[0].clone();
                for child in &adopt {
                    let k = index_of(next, child)?;
                    if would_cycle(next, child, &new) { return Err(cycle(child, k, &new)); }
                    keep_world(next, &lay, k, &new)?;
                    joints_mut(next)[k]["parent"] = json!(new);
                }
            }
            change["joints"] = json!(ids.iter().chain(&adopt).collect::<Vec<_>>());
            change["adopted"] = json!(adopt);
        }
        "splitJoint" => {
            let id = j::s(op, "joint").context("splitJoint needs joint")?.to_string();
            let new = j::s(op, "id").context("splitJoint needs id for the new joint")?.to_string();
            let f = j::f(op, "fraction", 0.5);
            ensure!(f > 0.0 && f < 1.0, Diagnostic::error("recipe.invalidField", &id, "/fraction", "fraction must be between 0 and 1", Some(json!(f)), json!({"exclusiveMinimum":0,"exclusiveMaximum":1})));
            let k = index_of(next, &id)?;
            let x = joints(next)[k].clone();
            let parent = j::s(&x, "parent").unwrap_or("root").to_string();
            let own = placed(&lay, &id).context("joint not placed")?;
            let pname = parent_name(&lay, &parent).context("parent not placed")?;
            let (o, axes) = frame_of(&lay, &pname).context("no parent frame")?;
            let d = scale(sub(own.position, o), f);
            let at = [dot(d, axes[0]), dot(d, axes[1]), dot(d, axes[2])].map(round);
            let mut item = json!({"id": new, "parent": parent, "at": at});
            let pr = lay.skeleton.get(&pname).and_then(|p| p.radius);
            if let Some(r) = own.radius { item["radius"] = json!(round(pr.map_or(r, |p| p + (r - p) * f))); }
            if x["mirror"] == true {
                // The new joint becomes the tree's top, so it carries the mirror.
                item["mirror"] = json!(true);
                joints_mut(next)[k].as_object_mut().unwrap().remove("mirror");
            }
            if joints(next).iter().any(|y| j::s(y, "id") == Some(new.as_str())) {
                bail!(Diagnostic::error("rig.ambiguous", &new, "/skeleton/joints", format!("joint id {new} is used twice"), Some(json!(new)), json!({"unique":true})));
            }
            joints_mut(next).insert(k, item);
            let lay = layout(next)?;
            keep_world(next, &lay, k + 1, &new)?;
            joints_mut(next)[k + 1]["parent"] = json!(new);
            change["joints"] = json!([new, id]);
            change["split"] = json!({"joint": id, "fraction": f, "id": new});
        }
        "reparent" | "detachJoint" => {
            let id = j::s(op, "joint").context("needs joint")?.to_string();
            let parent = match name {
                "reparent" => j::s(op, "parent").context("reparent needs parent")?.to_string(),
                _ => j::s(op, "to").unwrap_or("root").to_string(),
            };
            let keep = j::s(op, "keep").unwrap_or("world");
            ensure!(matches!(keep, "world" | "local"), "keep is world or local");
            let k = index_of(next, &id)?;
            if would_cycle(next, &id, &parent) { return Err(cycle(&id, k, &parent)); }
            let before = j::s(&joints(next)[k], "parent").unwrap_or("root").to_string();
            if name == "detachJoint" {
                ensure!(joints(next).iter().all(|x| j::s(x, "id") != Some(parent.as_str())),
                    Diagnostic::error("rig.invalidEdit", &id, format!("/skeleton/joints/{k}/parent"),
                        "detachJoint moves a joint onto a generated bone", Some(json!(parent)), json!({"relation":"parent is a generated bone"})));
            }
            if keep == "world" { keep_world(next, &lay, k, &parent)?; }
            joints_mut(next)[k]["parent"] = json!(parent);
            let mut ids = vec![id.clone()];
            ids.extend(descendants(next, &id));
            change["joints"] = json!(ids);
            change["before"] = json!(before);
            change["after"] = json!(parent);
            change["keep"] = json!(keep);
        }
        "mirrorJoint" => {
            let id = j::s(op, "joint").context("mirrorJoint needs joint")?.to_string();
            let value = op.get("value").and_then(Value::as_bool).unwrap_or(true);
            let k = index_of(next, &id)?;
            let x = &mut joints_mut(next)[k];
            if value { x["mirror"] = json!(true); } else { x.as_object_mut().unwrap().remove("mirror"); }
            let mut ids = vec![id.clone()];
            ids.extend(descendants(next, &id));
            change["joints"] = json!(ids);
            change["mirror"] = json!(value);
        }
        "removeJoint" => {
            let id = j::s(op, "joint").context("removeJoint needs joint")?.to_string();
            let subtree = op["subtree"] == true;
            let k = index_of(next, &id)?;
            let parent = j::s(&joints(next)[k], "parent").unwrap_or("root").to_string();
            let mut gone = vec![id.clone()];
            if subtree {
                gone.extend(descendants(next, &id));
            } else {
                // Children move up to the removed joint's parent, keeping world rest.
                let kids: Vec<usize> = joints(next).iter().enumerate().filter(|(_, x)| j::s(x, "parent") == Some(id.as_str())).map(|(i, _)| i).collect();
                for c in kids {
                    keep_world(next, &lay, c, &parent)?;
                    joints_mut(next)[c]["parent"] = json!(parent);
                    if joints(next)[k]["mirror"] == true && !joints(next).iter().any(|x| j::s(x, "id") == Some(parent.as_str())) {
                        joints_mut(next)[c]["mirror"] = json!(true);
                    }
                }
            }
            joints_mut(next).retain(|x| !gone.iter().any(|g| j::s(x, "id") == Some(g.as_str())));
            change["joints"] = json!(gone);
            change["removed"] = json!(names_of(&lay, &gone.iter().cloned().collect()));
        }
        other => bail!("unknown topology op {other}"),
    }
    // Remap before the candidate is laid out again: a part that follows a
    // removed joint only lays out once it names the surviving one. The
    // caller writes nothing when anything below fails.
    let map = remap_arg(op)?;
    if !map.is_empty() {
        change["remapped"] = json!(remap_references(next, &map, op["replace"] == true)?);
        change["remap"] = json!(map);
    }
    // A world-preserving edit keeps every surviving joint where it was, on
    // both sides: preserving the measured copy is not enough when the new
    // parent mirrors the tree across a different plane.
    let local = matches!(name, "reparent" | "detachJoint") && j::s(op, "keep") == Some("local");
    if name != "mirrorJoint" && !local {
        let after = layout(next)?;
        let removed: BTreeSet<String> = change["removed"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
        let mut moved = vec![];
        let mut first: Option<&Joint> = None;
        for x in lay.skeleton.joints.iter().filter(|x| !removed.contains(&x.name)) {
            let (distance, turn) = match after.skeleton.get(&x.name) {
                Some(y) => (len(sub(y.position, x.position)), (0..3).map(|k| len(sub(y.axes[k], x.axes[k]))).fold(0.0, f64::max)),
                None => (f64::INFINITY, f64::INFINITY),
            };
            if distance > REST_TOL || turn > REST_TOL {
                first.get_or_insert(x);
                moved.push(json!({"joint": x.name, "distance": if distance.is_finite() { json!(distance) } else { Value::Null },
                    "axes": if turn.is_finite() { json!(turn) } else { Value::Null }, "exists": distance.is_finite()}));
            }
        }
        if let Some(x) = first {
            if op["allowMove"] != true {
                let names: Vec<&str> = moved.iter().filter_map(|m| m["joint"].as_str()).collect();
                bail!(Diagnostic::error("rig.restMoved", &x.id, format!("/skeleton/joints/{}", x.source),
                    format!("{name} would move {} from its world rest (or drop it): {}", if names.len() == 1 { "a joint" } else { "joints" }, names.join(", ")),
                    Some(json!(moved)), json!({"distance":{"maximum":REST_TOL},"axes":{"maximum":REST_TOL},"exists":true,"unless":{"allowMove":true}})));
            }
            change["moved"] = json!(moved);
        }
    }
    Ok(change)
}

/// What a topology change reaches, for the preview: the placed joints whose
/// subtree it touched, the clip tracks, constraints and skin weights that
/// name them, and the sockets, contacts and joined parts on them. Measured
/// in both the source and the candidate, so removed joints are listed too.
pub fn reach(before: &gb_rig::Layout, after: &gb_rig::Layout, candidate: &Value, change: &Value) -> Value {
    let ids: BTreeSet<String> = change["joints"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
    let mut names = names_of(before, &ids);
    names.extend(names_of(after, &ids));
    // Descendants as placed, so mirrored and repeated copies are listed by name.
    let mut grow = true;
    while grow {
        grow = false;
        for lay in [before, after] {
            for x in &lay.skeleton.joints {
                if names.contains(&x.parent) && names.insert(x.name.clone()) { grow = true; }
            }
        }
    }
    let mut tracks = vec![];
    for (clip, spec) in candidate["motion"]["clips"].as_object().into_iter().flatten() {
        for field in ["tracks", "drift"] {
            for (key, track) in spec[field].as_object().into_iter().flatten() {
                let bone = key.strip_prefix("bone:").and_then(|k| k.rsplit_once('.')).map(|(n, _)| n);
                let chained = track["chain"].as_array().into_iter().flatten().any(|c| c.as_str().is_some_and(|c| names.contains(c)));
                if bone.is_some_and(|b| names.contains(b)) || chained { tracks.push(format!("/motion/clips/{clip}/{field}/{key}")); }
            }
        }
    }
    let constraints: Vec<&String> = names.iter().filter(|n| {
        after.skeleton.get(n).or_else(|| before.skeleton.get(n)).is_some_and(|x| x.constraint.is_some())
        || candidate["rig"]["constraints"].as_object().is_some_and(|c|c.contains_key(n.as_str()))
        || candidate["rig"]["constraintGroups"].as_array().into_iter().flatten()
            .any(|g|g["joints"].as_array().into_iter().flatten().any(|j|j.as_str()==Some(n.as_str())))
    }).collect();
    let mut weights = vec![];
    for (i, stroke) in candidate["skin"]["paint"].as_array().into_iter().flatten().enumerate() {
        for ptr in ["/bone", "/to", "/region/bone", "/region/dominant"] {
            if stroke.pointer(ptr).and_then(Value::as_str).is_some_and(|n| names.contains(n)) { weights.push(format!("/skin/paint/{i}{ptr}")); }
        }
    }
    let deformations: Vec<String> = candidate["expectations"]["deformations"].as_array().into_iter().flatten().enumerate()
        .filter(|(_, r)| r["bone"].as_str().is_some_and(|b| names.contains(b))).map(|(i, _)| format!("/expectations/deformations/{i}/bone")).collect();
    let skinned: Vec<&String> = names.iter().filter(|n| after.primitives.iter().any(|p| p.bone_name() == Some(n.as_str()))).collect();
    let sockets: Vec<&str> = after.sockets.iter().filter(|s| names.contains(&s.owner)).map(|s| s.name.as_str()).collect();
    let contacts: Vec<&str> = after.contacts.iter().filter(|(c, _)| c.split_once('.').is_some_and(|(b, _)| names.contains(b))).map(|(c, _)| c.as_str()).collect();
    // Parts that follow the moved joints: joined prims, parts seated on
    // their sockets (named), and membranes anchored on them.
    let mut parts: Vec<String> = candidate["parts"].as_array().into_iter().flatten().filter(|p| {
        p["params"]["joints"].as_array().into_iter().flatten().any(|x| x.as_str().is_some_and(|x| names.contains(x)))
    }).filter_map(|p| j::s(p, "uid").map(String::from)).collect();
    let mut seated = vec![];
    for i in &after.anatomy.instances {
        if let (Some(socket), Some(parent)) = (&i.socket, &i.transform_parent) {
            if names.contains(parent) && after.sockets.iter().any(|s| &s.name == socket && &s.owner == parent) {
                seated.push(json!({"uid": i.id.uid, "side": i.id.side, "socket": socket, "joint": parent}));
                if !parts.contains(&i.id.uid) { parts.push(i.id.uid.clone()); }
            }
        }
    }
    let mut anchored = vec![];
    let features = after.membranes.iter().map(|m| ("membrane", &m.uid, &m.name, m.rails.iter().flatten().collect::<Vec<_>>()))
        .chain(after.volumes.iter().map(|v| ("volume", &v.uid, &v.name, v.anchors.iter().collect())));
    for (feature, uid, name, anchors) in features {
        for a in &anchors {
            if names.contains(&a.bone) { anchored.push(json!({"uid": uid, "name": name, "feature": feature, "anchor": a.path, "kind": a.kind, "target": a.target})); }
        }
        if anchors.iter().any(|a| names.contains(&a.bone)) && !parts.contains(uid) { parts.push(uid.clone()); }
    }
    json!({"descendants": names, "tracks": tracks, "constraints": constraints, "weights": weights,
        "deformations": deformations, "skinned": skinned,
        "attachments": {"sockets": sockets, "contacts": contacts, "parts": parts, "seated": seated, "anchored": anchored}})
}
