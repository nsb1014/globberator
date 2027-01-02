//! Recipe tools for the agent loop. Pure and deterministic: JSON in, JSON out.
use crate::jsfmt::to_precision;
use anyhow::{anyhow, bail, ensure, Context, Result};
use gb_core::{diagnostic::{pointer as json_pointer_seg, Diagnostic}, json as j, math::*, Recipe, Spine};
use gb_parts::{BODY_IDS, LIMB_IDS, PART_IDS};
use gb_rig::layout;
use serde_json::{json, Value};

fn sorted(ids: &[&str]) -> Vec<String> { let mut v: Vec<String> = ids.iter().map(|s| s.to_string()).collect(); v.sort(); v }

pub fn generator_list() -> Value {
    json!({"body": sorted(BODY_IDS), "limb": sorted(LIMB_IDS), "tip": ["prims"], "part": sorted(PART_IDS)})
}

/// Short generator cards; the parser-owned field lookup describes arguments.
fn generator_card(id: &str) -> Option<Value> {
    Some(match id {
        "spine_body" => json!({
            "id":"spine_body", "generator":"built-in",
            "summary":"Continuous trunk loft through the authored spine; each section follows its transported frame.",
            "fields":"describe --field body.params.spine_body",
            "stations":"describe --field spine",
            "source":"crates/gb-parts/src/body.rs"
        }),
        "profile_body" => json!({
            "id":"profile_body", "generator":"built-in",
            "summary":"A trunk loft through traced side-profile rows and symmetric breadth, skinned to the authored spine. Profile rows shape the clay, not the joints.",
            "fields":"describe --field body.params.profile_body",
            "source":"crates/gb-parts/src/body.rs"
        }),
        "prims" => json!({
            "id":"prims", "generator":"built-in",
            "summary":"Authored primitive solids and direct surfaces, optional bone chain and hinged pieces.",
            "frame":"The local frame axes turn with the trunk by default. On a straight upright trunk local Y points back and Z up; mount.frame world retains world axes for offsets and native shape orientation.",
            "fields":"describe --field parts.params.prims",
            "placement":"describe --field parts; describe --field parts.mount",
            "shapes":"describe --field parts.params.prims.shapes",
            "errors":"Unknown keys and malformed vectors are errors.",
            "source":"crates/gb-parts/src/prims.rs"
        }),
        "volume" => json!({
            "id":"volume", "generator":"built-in",
            "summary":"Swept clay along a path through two or more resolved anchors, no bones. The first anchor frame sets out (X) and up (Y).",
            "fields":"describe --field parts.params.volume",
            "placement":"describe --field parts.mirror; describe --field parts.params.volume.anchors",
            "skin":"Each point takes weights from its two nearest anchors along the path, blended by position.",
            "errors":"Fewer than two anchors, unknown keys or malformed shape/profile/bulge fail at their pointer (recipe.invalidField, recipe.unknownField). Coincident consecutive anchors fail at the second (volume.collapsedPath); anchor failures are rig.unknownAnchor or rig.ambiguousAnchor. A width or depth under the clay voxel warns (volume.belowResolution). Export vertices have the region in _REGION.",
            "source":"crates/gb-rig/src/features.rs, crates/gb-rig/src/anchor.rs"
        }),
        "membrane" => json!({
            "id":"membrane", "generator":"built-in",
            "summary":"A thin skin between two ordered anchor rails; its direct mesh is not voxel-fused.",
            "fields":"describe --field parts.params.membrane",
            "placement":"describe --field parts.mirror; describe --field parts.params.membrane.rails",
            "skin":"Each grid point blends the two rail weights across the patch, sharing up to support with their nearest common bone mid-span. Each rail point blends neighbouring anchor bones along its rail.",
            "errors":"Crossed rails, inverted faces or spans shorter than twice thickness at rest fail at /parts/N/params/rails (membrane.crossedRails, membrane.invertedFace, membrane.collapsedSpan). Unknown or ambiguous anchors fail at their pointers (rig.unknownAnchor, rig.ambiguousAnchor). Folds do not waive detached rails. Export vertices have the region in _REGION.",
            "source":"crates/gb-parts/src/membrane.rs, crates/gb-rig/src/anchor.rs"
        }),
        "blob" => json!({
            "id":"blob", "generator":"built-in", "summary":"One ellipsoid on a mount or host.",
            "fields":"describe --field parts.params.blob",
            "placement":"describe --field parts; describe --field parts.mount",
            "source":"crates/gb-parts/src/blob.rs"
        }),
        "profile_head" => json!({
            "id":"profile_head", "generator":"built-in", "summary":"Side profile loft with breadth function and inset ellipsoid surface features.",
            "fields":"describe --field parts.params.profile_head",
            "placement":"describe --field parts; describe --field parts.mount",
            "source":"crates/gb-parts/src/head.rs"
        }),
        "drop_ear" => json!({
            "id":"drop_ear", "generator":"built-in", "summary":"Folded flap on a pivot in a profile_head host's trace frame.",
            "fields":"describe --field parts.params.drop_ear",
            "placement":"describe --field parts.on",
            "source":"crates/gb-parts/src/ear.rs"
        }),
        "chain" => json!({
            "id":"chain", "generator":"built-in",
            "summary":"One bone per limb segment plus terminal and optional tip; default round cones or authored sections/shapes.",
            "frame":"The local axes turn with the trunk; on a straight upright trunk local Y points back and Z up. mount.frame world retains world-axis segment and offset directions.",
            "fields":"describe --field limbs",
            "sections":"describe --field limbs.sections",
            "shapes":"describe --part prims; describe --field limbs.shapes; describe --field limbs.tip.params.prims",
            "source":"crates/gb-parts/src/limb.rs"
        }),
        "radial_body" => json!({
            "id":"radial_body", "generator":"built-in",
            "summary":"A spineless body surrounding the origin with evenly spaced sockets; X left, Y up, Z forward.",
            "fields":"describe --field body.params.radial_body",
            "placement":"describe --field limbs.mount.socket; describe --field parts.mount.socket",
            "source":"crates/gb-rig/src/core_body.rs"
        }),
        _ => return None,
    })
}

/// Technical lookup paths for weight painting and related geometry controls.
pub fn describe_skin() -> Value {
    json!({
        "summary":"Ordered weight operations in bone-local regions; this does not change geometry.",
        "skin.paint":"describe --field skin.paint",
        "ops":"describe --field skin.paint.op",
        "region":"describe --field skin.paint.region",
        "skin.diffusion":"describe --field skin.diffusion",
        "skin.rings":"describe --field skin.rings",
        "skin.transfer":"describe --field skin.transfer",
        "surface":"describe --field limbs.surface; describe --field parts.surface",
        "clay.detail":"describe --field clay.detail",
        "clay.joinFloor":"describe --field clay.joinFloor",
        "rig.pivots":"describe --field rig.pivots",
        "physics":"describe --field physics",
        "errors":"Unknown keys, operations, sides and bones are errors.",
        "review":"help render; help rom",
        "source":"crates/gb-rig/src/paint.rs"
    })
}

pub fn describe_part(id: &str) -> Result<Value> {
    if let Some(mut card) = generator_card(id) {
        let roots: &[(&str, bool)] = match id {
            "prims" => &[("parts", false), ("parts.mount", true), ("parts.params.prims", false), ("parts.params.prims.hinges", true),
                ("parts.params.prims.slide", true), ("parts.params.prims.shapes", false), ("parts.params.prims.shapes.ellipsoid", true),
                ("parts.params.prims.shapes.cone", true), ("parts.params.prims.shapes.loft", true), ("parts.params.prims.shapes.sweep", true),
                ("parts.params.prims.shapes.plate", true)],
            "chain" => &[("limbs", false), ("limbs.mount", true), ("limbs.sections", true),
                ("limbs.articulation", false), ("limbs.articulation.each", true), ("limbs.tip", false),
                ("limbs.tip.params.prims", false)],
            _ => &[],
        };
        if !roots.is_empty() { card["fieldFacts"] = crate::fields::generator_facts(roots)?; }
        return Ok(card);
    }
    bail!("no generator \"{id}\"; describe one of: {}. Exact shape fields: describe --field parts.params.prims.shapes; import syntax: help import",
        LIMB_IDS.iter().chain(BODY_IDS).chain(PART_IDS).copied().collect::<Vec<_>>().join(", "))
}

fn r4(v: f64) -> f64 { round_dp(v, 4) }

pub fn describe_recipe(recipe: &Recipe) -> Result<Value> {
    let lay = layout(recipe)?;
    let Some(spine) = &lay.spine else {
        return Ok(json!({"name":recipe.name(),"body":recipe.get("body"),"sockets":lay.sockets.iter().map(|s|json!({"id":s.name,"owner":s.owner,"point":s.point,"normal":s.normal})).collect::<Vec<_>>(),"items":[recipe.limbs(),recipe.parts()]}))
    };
    let u_for = |bind: &Value| -> Result<f64> {
        let a = spine.arc_of(bind[0].as_str().unwrap_or(""))?;
        let b = spine.arc_of(bind[1].as_str().unwrap_or(""))?;
        Ok(r4((a + (b - a) * bind[2].as_f64().unwrap_or(0.0)) / spine.length()))
    };
    let mut items = vec![];
    for l in recipe.limbs() {
        let uid = j::s(l, "uid").unwrap();
        items.push(json!({
            "uid": uid, "kind": "limb", "role": l.get("role").cloned().unwrap_or(Value::Null), "mirror": l.get("mirror") != Some(&Value::Bool(false)),
            "mount": l["mount"], "u": if l["mount"]["bind"].is_array() { json!(u_for(&l["mount"]["bind"])?) } else { Value::Null }, "tip": l.get("tip").and_then(|t| t.get("part")).cloned().unwrap_or(Value::Null),
            "bones": lay.limbs.iter().filter(|(_, e)| e.uid == uid).flat_map(|(_, e)| e.bones.clone()).collect::<Vec<_>>(),
        }));
    }
    for p in recipe.parts() {
        let uid = j::s(p, "uid").unwrap();
        // A row is one entry here, as in the recipe, shown at its first piece.
        let row = gb_core::row::count(p).map(|n| (n, gb_core::row::piece(uid, 0), gb_core::row::piece(uid, n - 1)));
        let first = row.as_ref().map_or(uid, |(_, first, _)| first);
        let pe = lay.parts.iter().find(|e| e.uid == first);
        let mut item = json!({
            "uid": uid, "kind": "part", "part": p["part"], "on": p.get("on").cloned().unwrap_or(Value::Null),
            "mount": p.get("mount").cloned().unwrap_or(Value::Null), "u": match p.get("mount").filter(|m| m["bind"].is_array()) { Some(m) => json!(u_for(&m["bind"])?), None => Value::Null },
            "origin": pe.map(|e| json!(e.origin.map(r4))).unwrap_or(Value::Null), "bone": pe.map(|e| json!(e.bone)).unwrap_or(Value::Null),
        });
        if let Some(pe) = pe.filter(|e| e.origins.len() > 1) { item["origins"] = json!(pe.origins.iter().map(|(key,origin)|(key,origin.map(r4))).collect::<std::collections::BTreeMap<_,_>>()); }
        if let Some((n, first, last)) = &row { item["row"] = json!({"count": n, "first": first, "last": last}); }
        items.push(item);
    }
    let mut stations = vec![];
    for s in j::arr(&recipe.0, "spine") {
        let mut o = s.as_object().cloned().unwrap_or_default();
        o.insert("u".into(), json!(r4(spine.arc_of(j::s(s, "id").unwrap_or(""))? / spine.length())));
        stations.push(Value::Object(o));
    }
    Ok(json!({
        "name": recipe.get("name"), "scale": recipe.0.get("scale").cloned().unwrap_or(Value::Null),
        "spine": stations, "frames": crate::spine_report::frames(recipe, spine)?, "rig": recipe.get("rig").get("spine").cloned().unwrap_or(json!([])),
        "body": recipe.get("body").get("part").cloned().unwrap_or(Value::Null),
        "items": items, "bones": lay.bones.iter().map(|b| b.name.clone()).collect::<Vec<_>>(),
        "primitives": lay.primitives.len(),
        "clips": recipe.get("expectations").get("clips").cloned().unwrap_or(json!([])),
        "generators": generator_list(),
    }))
}

/// Template `new` writes when none is named. The blank template selects no
/// clips. As names are authored, they are selected unless an include list is supplied.
pub const DEFAULT_TEMPLATE: &str = "blank";

pub fn new_recipe(name: &str, template: &str) -> Result<Value> {
    let text = match template {
        "blank" => include_str!("../templates/blank.json"),
        "quadruped" => bail!(
            Diagnostic::error("recipe.removedTemplate",template,"--template","template removed",Some(json!(template)),json!({"enum":["blank"]}))
        ),
        other => bail!(Diagnostic::error("recipe.unknownTemplate",other,"--template","unknown template",Some(json!(other)),json!({"enum":["blank"]}))),
    };
    let mut v: Value = serde_json::from_str(text)?;
    v["name"] = json!(name);
    Ok(v)
}

fn find_item<'a>(r: &'a mut Value, uid: &str) -> Result<(&'static str, usize)> {
    for key in ["limbs", "parts"] {
        if let Some(i) = r.get(key).and_then(Value::as_array).and_then(|a| a.iter().position(|x| j::s(x, "uid") == Some(uid))) { return Ok((key, i)); }
    }
    if let Some(i) = r.get("spine").and_then(Value::as_array).and_then(|a| a.iter().position(|x| j::s(x, "id") == Some(uid))) { return Ok(("spine", i)); }
    bail!("no limb, part or spine station with uid \"{uid}\"")
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Seg {
    /// Literal object key from a segment array; never coerced to an array index.
    Field(String),
    /// Explicit array index from an integer in a segment array.
    Index(usize),
    /// String token from a JSON Pointer or dot-path; resolved against the container
    /// (object key when traversing an Object, canonical RFC 6901 index when traversing an Array).
    Token(String),
}

impl Seg {
    fn as_str(&self) -> Option<&str> {
        match self {
            Seg::Field(s) | Seg::Token(s) => Some(s.as_str()),
            Seg::Index(_) => None,
        }
    }
}

/// RFC 6901 array index: `"0"` or `[1-9][0-9]*` (rejects leading zeroes like `"01"`).
fn canonical_index(s: &str) -> Option<usize> {
    if s == "0" { return Some(0); }
    let b = s.as_bytes();
    if b.is_empty() || !(b'1'..=b'9').contains(&b[0]) || !b.iter().all(u8::is_ascii_digit) {
        return None;
    }
    s.parse().ok()
}

/// Single-pass RFC 6901 token unescaping (`~1` -> `/`, `~0` -> `~`, rejects invalid `~` escapes).
fn unescape_pointer_token(raw: &str) -> Result<String> {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '~' {
            match chars.next() {
                Some('0') => out.push('~'),
                Some('1') => out.push('/'),
                Some(_other) => bail!(Diagnostic::error("edit.invalidPath","apply","/path","invalid JSON pointer escape",Some(json!(raw)),json!({"escapeEnum":["~0","~1"]}))),
                None => bail!(Diagnostic::error("edit.invalidPath","apply","/path","trailing JSON pointer escape",Some(json!(raw)),json!({"escapeEnum":["~0","~1"]}))),
            }
        } else {
            out.push(c);
        }
    }
    Ok(out)
}

/// Parse an `apply` path into segments. Accepts:
/// - RFC 6901 JSON Pointer strings starting with `/` (dots stay literal, `~1` -> `/`, `~0` -> `~`)
/// - Explicit segment arrays (`["motion", "clips", "canter", "tracks", "bone:tail_1.rotation"]`)
/// - Legacy dot-paths, where `\.` escapes a literal dot and `\\` escapes a backslash.
/// Returns `(segs, is_dot_path)` where `is_dot_path` stays `true` for all dot-path strings
/// (even when earlier segments contain escapes) so dotted-key splits are always checked.
fn parse_path(v: &Value) -> Result<(Vec<Seg>, bool)> {
    match v {
        Value::Array(items) => {
            ensure!(!items.is_empty(), Diagnostic::error("edit.invalidPath","apply","/path","empty path",Some(v.clone()),json!({"minItems":1})));
            let mut segs = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Value::String(s) => segs.push(Seg::Field(s.clone())),
                    Value::Number(n) => segs.push(Seg::Index(n.as_u64().ok_or_else(|| anyhow!("path array index must be a non-negative integer"))? as usize)),
                    _ => bail!("path array entries must be strings or non-negative integers"),
                }
            }
            Ok((segs, false))
        }
        Value::String(s) if s.starts_with('/') => {
            ensure!(s.len() > 1, Diagnostic::error("edit.invalidPath","apply","/path","empty pointer",Some(v.clone()),json!({"minLength":2})));
            let mut segs = vec![];
            for raw in s[1..].split('/') {
                segs.push(Seg::Token(unescape_pointer_token(raw)?));
            }
            Ok((segs, false))
        }
        Value::String(p) => {
            let mut segs = vec![];
            let mut cur = String::new();
            let mut chars = p.chars();
            while let Some(c) = chars.next() {
                match c {
                    '\\' => match chars.next() {
                        Some('.') => cur.push('.'),
                        Some('\\') => cur.push('\\'),
                        Some(other) => { cur.push('\\'); cur.push(other); }
                        None => cur.push('\\'),
                    },
                    '.' => {
                        if !cur.is_empty() { segs.push(Seg::Token(std::mem::take(&mut cur))); }
                    }
                    _ => cur.push(c),
                }
            }
            if !cur.is_empty() { segs.push(Seg::Token(cur)); }
            ensure!(!segs.is_empty(), Diagnostic::error("edit.invalidPath","apply","/path","empty path",Some(v.clone()),json!({"minLength":1})));
            Ok((segs, true))
        }
        _ => bail!(Diagnostic::error("edit.invalidPath","apply","/path","invalid path type",Some(v.clone()),json!({"anyOf":[{"type":"string","minLength":1},{"type":"array","minItems":1}]}))),
    }
}

fn format_pointer(prefix: Option<(&str, usize)>, segs: &[Seg]) -> String {
    let mut out = String::new();
    if let Some((list, idx)) = prefix {
        out.push('/');
        out.push_str(list);
        out.push('/');
        out.push_str(&idx.to_string());
    }
    for k in segs {
        out.push('/');
        match k {
            Seg::Field(n) | Seg::Token(n) => out.push_str(&json_pointer_seg(n)),
            Seg::Index(i) => out.push_str(&i.to_string()),
        }
    }
    out
}

/// Prevent legacy dot-paths from silently splitting a literal dotted key
/// (such as `bone:tail_1.rotation` inside `tracks`) into a nested sub-object,
/// even if earlier segments used escapes or a stray nested key already exists.
fn guard_dotted_key(target: &Value, prefix: Option<(&str, usize)>, segs: &[Seg]) -> Result<()> {
    let mut cur: Option<&Value> = Some(target);
    for i in 0..segs.len() {
        let k = &segs[i];
        if let (Some(a), Some(b)) = (k.as_str(), segs.get(i + 1).and_then(Seg::as_str)) {
            let joined = format!("{a}.{b}");
            let mut suggested = segs[..i].to_vec();
            suggested.push(Seg::Token(joined.clone()));
            suggested.extend_from_slice(&segs[i + 2..]);
            let ptr = format_pointer(prefix, &suggested);
            let obj = cur.and_then(Value::as_object);
            if obj.is_some_and(|o| o.contains_key(&joined)) {
                bail!(Diagnostic::error("edit.splitKey","apply",&ptr,"dot path splits literal key",Some(json!(joined)),json!({"relation":"one segment for literal dotted key"})));
            }
            let prev = i.checked_sub(1).and_then(|j| segs[j].as_str());
            let in_track_map = matches!(prev, Some("tracks"));
            let looks_like_track = a.starts_with("bone:") || matches!(b, "rotation" | "translation" | "hand" | "weight" | "swivel");
            if in_track_map && looks_like_track {
                bail!(Diagnostic::error("edit.splitKey","apply",&ptr,"dot path splits track key",Some(json!(joined)),json!({"relation":"one segment for literal dotted key"})));
            }
        }
        cur = cur.and_then(|v| match (v, k) {
            (Value::Object(m), Seg::Field(n) | Seg::Token(n)) => m.get(n),
            (Value::Array(a), Seg::Index(ix)) => a.get(*ix),
            (Value::Array(a), Seg::Token(s)) => canonical_index(s).and_then(|ix| a.get(ix)),
            _ => None,
        });
    }
    Ok(())
}

fn get_at<'a>(v: &'a Value, segs: &[Seg]) -> Option<&'a Value> {
    let mut o = v;
    for k in segs {
        o = match (o, k) {
            (Value::Object(m), Seg::Field(n) | Seg::Token(n)) => m.get(n)?,
            (Value::Array(a), Seg::Index(i)) => a.get(*i)?,
            (Value::Array(a), Seg::Token(s)) => a.get(canonical_index(s)?)?,
            _ => return None,
        };
    }
    Some(o)
}

/// Schema-guided container creation for a missing intermediate parent.
/// When `next_seg` is an explicit `Seg::Index` or `Seg::Field`, the container kind is unambiguous.
/// When `next_seg` is a string `Seg::Token` that looks like a canonical array index (e.g. `"0"`),
/// resolve known recipe map vs. array paths and reject ambiguous unknown missing parents instead
/// of silently creating the wrong container shape.
fn fresh_container(prefix: Option<(&str, usize)>, parent_segs: &[Seg], next_seg: Option<&Seg>) -> Result<Value> {
    match next_seg {
        Some(Seg::Index(_)) => Ok(json!([])),
        Some(Seg::Field(_)) => Ok(json!({})),
        Some(Seg::Token(s)) if canonical_index(s).is_some() => {
            let names: Vec<Option<&str>> = prefix.map(|(l, _)| vec![Some(l), None]).unwrap_or_default()
                .into_iter().chain(parent_segs.iter().map(Seg::as_str)).collect();
            let last = names.last().copied().flatten();
            let prev = names.len().checked_sub(2).and_then(|i| names[i]);
            let is_known_map = matches!(
                (prev, last),
                (Some("motion"), Some("clips"))
                    | (_, Some("tracks" | "offsets" | "landmarks" | "ratios"))
                    | (Some("offsets"), Some(_))
            );
            if is_known_map {
                return Ok(json!({}));
            }
            let is_known_array = matches!(
                (prev, last),
                (None, Some("spine" | "limbs" | "parts" | "sockets"))
                    | (Some("rig"), Some("spine"))
                    | (Some("motion"), Some("include"))
                    | (Some("expectations"), Some("clips"))
                    | (Some("sculpt"), Some("ops"))
                    | (Some("skeleton"), Some("joints"))
                    | (_, Some(
                        "radii" | "sections" | "sectionsFront" | "skinSpread" | "offset" | "rot" | "segments" | "joints" | "shapes"
                            | "keys" | "chain" | "ops" | "anchors" | "rails" | "connect"
                            | "bind" | "forward" | "up" | "bendLimits" | "girdleCycle"
                            | "pasternCycle" | "bulges" | "contour" | "paint"
                    ))
            );
            if is_known_array {
                return Ok(json!([]));
            }
            let parent_ptr = format_pointer(prefix, parent_segs);
            bail!(
                Diagnostic::error("edit.ambiguousParent","apply",parent_ptr,"ambiguous missing parent",Some(json!(s)),json!({"relation":"explicit container type required"}))
            );
        }
        _ => Ok(json!({})),
    }
}

fn set_at(v: &mut Value, prefix: Option<(&str, usize)>, segs: &[Seg], value: Value) -> Result<()> {
    let mut o = v;
    for (i, k) in segs.iter().enumerate() {
        let last = i == segs.len() - 1;
        let next_seg = segs.get(i + 1);
        let parent_segs = &segs[..=i];
        match k {
            Seg::Field(n) => {
                let obj = o.as_object_mut().ok_or_else(|| anyhow!("cannot set string key {n:?} on a non-object"))?;
                if last { obj.insert(n.clone(), value); return Ok(()); }
                if !obj.contains_key(n) || obj[n].is_null() {
                    obj.insert(n.clone(), fresh_container(prefix, parent_segs, next_seg)?);
                }
                o = obj.get_mut(n).unwrap();
            }
            Seg::Index(ix) => {
                let arr = o.as_array_mut().ok_or_else(|| anyhow!("cannot index a non-array with {ix}"))?;
                while arr.len() <= *ix { arr.push(Value::Null); }
                if last { arr[*ix] = value; return Ok(()); }
                if arr[*ix].is_null() { arr[*ix] = fresh_container(prefix, parent_segs, next_seg)?; }
                o = &mut arr[*ix];
            }
            Seg::Token(s) => match o {
                Value::Object(obj) => {
                    if last { obj.insert(s.clone(), value); return Ok(()); }
                    if !obj.contains_key(s) || obj[s].is_null() {
                        obj.insert(s.clone(), fresh_container(prefix, parent_segs, next_seg)?);
                    }
                    o = obj.get_mut(s).unwrap();
                }
                Value::Array(arr) => {
                    let ix = canonical_index(s).ok_or_else(|| Diagnostic::error("edit.invalidIndex","apply",format_pointer(prefix,parent_segs),"invalid array index",Some(json!(s)),json!({"pattern":"^(0|[1-9][0-9]*)$"})))?;
                    while arr.len() <= ix { arr.push(Value::Null); }
                    if last { arr[ix] = value; return Ok(()); }
                    if arr[ix].is_null() { arr[ix] = fresh_container(prefix, parent_segs, next_seg)?; }
                    o = &mut arr[ix];
                }
                _ => bail!("cannot traverse {s:?} on a non-container"),
            },
        }
    }
    Ok(())
}

// Field edit operations must not silently ignore a supplied field.
fn edit_fields<'a>(op: &'a Value, allowed: &[&str]) -> Result<Option<&'a str>> {
    let obj = op.as_object().context("op must be an object")?;
    for key in obj.keys() {
        ensure!(allowed.contains(&key.as_str()), Diagnostic::error("edit.unknownField","apply",format!("/{}",gb_core::diagnostic::pointer(key)),"unused edit field",Some(op[key].clone()),json!({"additionalProperties":false,"properties":allowed})));
    }
    op.get("uid").map(|u| u.as_str().filter(|s| !s.is_empty()).ok_or_else(||Diagnostic::error("edit.invalidUid","apply","/uid","UID must be a nonempty string",Some(u.clone()),json!({"type":"string","minLength":1})).into())).transpose()
}

fn edit_path(raw: &Value) -> Result<(Vec<Seg>, bool)> {
    if let Some(p) = raw.as_str() {
        ensure!(p.starts_with('/') || !p.contains('/') || p.contains('.'),
            Diagnostic::error("edit.invalidPath","apply","/path","malformed path",Some(raw.clone()),json!({"relation":"starts with slash or is dot path"})));
        if !p.starts_with('/') {
            // The legacy parser skips empty dot segments. On an edit that
            // could silently address a different field from what was written.
            let (mut present, mut escaped) = (false, false);
            for c in p.chars() {
                if escaped {
                    present = true;
                    escaped = false;
                } else if c == '\\' {
                    present = true;
                    escaped = true;
                } else if c == '.' {
                    ensure!(present, Diagnostic::error("edit.invalidPath","apply","/path","empty dot path segment",Some(raw.clone()),json!({"relation":"nonempty dot path segments"})));
                    present = false;
                } else {
                    present = true;
                }
            }
            ensure!(present, Diagnostic::error("edit.invalidPath","apply","/path","empty dot path segment",Some(raw.clone()),json!({"relation":"nonempty dot path segments"})));
        }
    }
    parse_path(raw)
}

fn unique_edit_item(next: &mut Value, uid: &str) -> Result<(&'static str, usize)> {
    let count = ["limbs", "parts", "spine"].iter().map(|key|
        j::arr(next, key).iter().filter(|item| j::s(item, if *key == "spine" { "id" } else { "uid" }) == Some(uid)).count()).sum::<usize>();
    ensure!(count <= 1, Diagnostic::error("edit.ambiguousUid",uid,"/uid","UID resolves to multiple items",Some(json!({"uid":uid,"matches":count})),json!({"matches":{"maximum":1}})));
    find_item(next, uid)
}

/// Delete an existing value without creating any intermediate containers.
fn remove_at(v: &mut Value, segs: &[Seg], pointer: &str) -> Result<Value> {
    let (last, parents) = segs.split_last().context("remove needs a nonempty path")?;
    let mut target = v;
    for k in parents {
        target = match (target, k) {
            (Value::Object(m), Seg::Field(n) | Seg::Token(n)) => m.get_mut(n),
            (Value::Array(a), Seg::Index(i)) => a.get_mut(*i),
            (Value::Array(a), Seg::Token(s)) => canonical_index(s).and_then(|i| a.get_mut(i)),
            _ => None,
        }.ok_or_else(||Diagnostic::error("edit.missingParent","apply",pointer,"parent path does not exist",None,json!({"relation":"parent path exists"})))?;
    }
    let removed = match (target, last) {
        (Value::Object(m), Seg::Field(n) | Seg::Token(n)) => m.shift_remove(n),
        (Value::Array(a), Seg::Index(i)) if *i < a.len() => Some(a.remove(*i)),
        (Value::Array(a), Seg::Token(s)) => canonical_index(s).filter(|i| *i < a.len()).map(|i| a.remove(i)),
        _ => None,
    };
    removed.ok_or_else(||Diagnostic::error("edit.missingPath","apply",pointer,"path does not exist",None,json!({"relation":"target path exists"})).into())
}

fn scale_value(v: &Value, f: f64) -> Value {
    match v {
        Value::Number(n) => json!(to_precision(n.as_f64().unwrap() * f, 10)),
        Value::Array(a) => Value::Array(a.iter().map(|x| scale_value(x, f)).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), scale_value(x, f))).collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
const EDIT_EXAMPLE: &str = r#"[{"op":"set","path":"/clay/voxel","value":0.01},{"op":"scale","uid":"fore","path":["radii"],"factor":0.9}]"#;
#[cfg(test)]
const SCULPT_EDIT_EXAMPLE: &str = r#"[{"op":"sculptAdd","item":{"id":"soften","op":"inflate","mask":{"sphere":[0,0,0]},"strength":0.01}},{"op":"sculptAdd","item":{"id":"other","op":"inflate","mask":{"sphere":[0,0,0]}}},{"op":"sculptMove","id":"other","index":0},{"op":"sculptToggle","id":"soften","enabled":false},{"op":"sculptSet","id":"soften","field":"strength","value":0.02},{"op":"sculptRemove","id":"other"}]"#;

/// OPS.json syntax shared by apply and try; list the fields once, under apply.
pub(crate) fn file_help(command: &str) -> Vec<(&'static str, String)> {
    if command != "apply" { return vec![]; }
    vec![
        ("", format!(r#"OPS.json: array of edit objects or {{"ops":[...]}}. Edits run in order on a copy, then the result is validated and laid out.
set: {{op:"set",path:PATH,value:VALUE,uid?:UID}}; value required (explicit null sets null). uid optionally scopes path to one exact limb/part UID or spine station id, otherwise recipe root. scale: {{op:"scale",path:PATH,factor?:NUMBER,uid?:UID}}; finite factor default 1; requires existing number or array, scales nested numeric values; nonnumeric leaves preserved.
path: nonempty JSON Pointer string (slash-separated escaped keys; ~0=~, ~1=/), segment array (string=object key, integer=array position), or dot path (\. literal dot, \\ literal backslash). JSON strings must escape each backslash. Array indexes zero-based. Literal dotted track keys cannot be split into objects; numeric-looking ambiguous missing parents require explicit segment array or initialize object/array first. Missing parents can be created by set; existing scalars cannot be traversed.
add: {{op:"add",to:"parts"|"limbs"|"spine",item,index?}}; index nonnegative integer, default append, too-large clamped to end.
remove: {{op:"remove",uid?,path?}}; existing field/path only, missing parent/value errors; without path remove whole unique UID/station id. Whole limbs/parts/spine rows must be removed by uid, not root path. uid plus path addresses fields relative to that item. Cannot remove a host with mounted dependants or incoming connect references until changed.
rename: {{op:"rename",uid,to}}; limb/part only. Renames UID, propagates known mounts, connects, layer references, drivers and resolved bones/regions. Result must still validate.
Sculpt stack edits (see help apply sculpt): sculptAdd, sculptRemove, sculptMove, sculptToggle, sculptSet.
Revision-checked topology ops (addPair, swapTip, swapCore and topology-specific operations) are not ordinary apply/try edits; use rig resolve --ops and its commit workflow."#)),
        ("sculpt", format!(r#"Sculpt edit operations refer to unique sculpt.ops[].id, not a mesh vertex or array index. Each is an object:
sculptAdd: {{op:"sculptAdd",item,index?}}; item is full sculpt op object with unique id; optional nonnegative index default append, clamped to end.
sculptRemove: {{op:"sculptRemove",id}} deletes that op.
sculptMove: {{op:"sculptMove",id,index}}; required nonnegative integer, final position after removal, clamped to end.
sculptToggle: {{op:"sculptToggle",id,enabled?}}; true/false explicitly sets, omitted flips effective current state (default enabled=true).
sculptSet: {{op:"sculptSet",id,field,value?}}; sets top-level op field; null or omitted value removes it. id cannot be changed in place; remove/add instead.
Unknown target id is refused; duplicate sculptAdd id refused. Full authored op schema is available via describe --field sculpt.ops and its exact fields."#)),
    ]
}

/// Apply ops in order to a copy; the result is validated and laid out.
pub fn apply_ops(recipe: &Value, ops: &[Value]) -> Result<(Value, Vec<Value>)> {
    let (next, changes) = edit_ops(recipe, ops, false)?;
    layout(&Recipe::from_value(next.clone())?)?;
    Ok((next, changes))
}

/// Resolve-only topology operations join the legacy edits in a single candidate.
pub(crate) fn edit_ops(recipe: &Value, ops: &[Value], revision_checked: bool) -> Result<(Value, Vec<Value>)> {
    let mut next = recipe.clone();
    let mut changes = vec![];
    for (n, op) in ops.iter().enumerate() {
        let name = j::s(op, "op").unwrap_or("");
        let res: Result<()> = (|| {
            match name {
                "set" | "scale" => {
                    let raw_path = op.get("path").ok_or_else(|| anyhow!("needs a path"))?;
                    let (keys, is_dot_path) = edit_path(raw_path)?;
                    let uid = if name == "set" { edit_fields(op, &["op", "uid", "path", "value"])? } else { edit_fields(op, &["op", "uid", "path", "factor"])? };
                    let (prefix, target): (Option<(&str, usize)>, &mut Value) = match uid {
                        Some(u) => { let (k, i) = unique_edit_item(&mut next, u)?; (Some((k, i)), &mut next[k][i]) }
                        None => (None, &mut next),
                    };
                    if is_dot_path {
                        guard_dotted_key(target, prefix, &keys)?;
                    }
                    let pointer = format_pointer(prefix, &keys);
                    let before = get_at(target, &keys).cloned();
                    let value = if name == "scale" {
                        let f = op.get("factor").map(|v| v.as_f64().filter(|f| f.is_finite()).ok_or_else(||Diagnostic::error("edit.invalidFactor","apply","/factor","factor not finite number",Some(v.clone()),json!({"type":"number","finite":true})))).transpose()?.unwrap_or(1.0);
                        match &before {
                            Some(Value::Number(_)) | Some(Value::Array(_)) => scale_value(before.as_ref().unwrap(), f),
                            _ => bail!(Diagnostic::error("edit.notNumeric","apply",&pointer,"scale target not numeric",before.clone(),json!({"type":["number","array"]}))),
                        }
                    } else { op.get("value").cloned().ok_or_else(||Diagnostic::error("edit.missingValue","apply","/value","missing value",None,json!({"required":true})))? };
                    set_at(target, prefix, &keys, value.clone())?;
                    changes.push(json!({"op": name, "uid": uid, "path": raw_path, "pointer": pointer, "before": before.unwrap_or(Value::Null), "after": value}));
                }
                "add" | "addPair" => {
                    let key = if name == "addPair" {
                        ensure!(revision_checked, Diagnostic::error("rig.revisionRequired",name,"--revision","revision required",None,json!({"required":true})));
                        "limbs"
                    } else {
                        j::s(op, "to").unwrap_or("")
                    };
                    if !["parts", "limbs", "spine"].contains(&key) { bail!("add needs \"to\": parts, limbs or spine"); }
                    if next.get(key).map_or(true, |v| !v.is_array()) { next[key] = json!([]); }
                    let arr = next[key].as_array_mut().unwrap();
                    let at = op.get("index").and_then(Value::as_u64).map(|i| i as usize).unwrap_or(arr.len()).min(arr.len());
                    let mut item = op.get("item").cloned().unwrap_or(Value::Null);
                    if name == "addPair" {
                        let limb = item.as_object_mut().context("addPair needs a limb item")?;
                        ensure!(limb.get("mirror").is_none_or(|v| v == true),
                            "addPair requires mirror true");
                        limb.insert("mirror".into(), json!(true));
                    }
                    arr.insert(at, item.clone());
                    changes.push(json!({"op": name, "to": key, "uid": item.get("uid").or(item.get("id")).cloned().unwrap_or(Value::Null), "index": at}));
                }
                "swapTip" => {
                    ensure!(revision_checked, Diagnostic::error("rig.revisionRequired",name,"--revision","revision required",None,json!({"required":true})));
                    let uid = j::s(op, "uid").context("swapTip needs a limb uid")?;
                    let tip = op.get("tip").context("swapTip needs an authored tip object or null")?;
                    let before = swap_tip(&mut next, uid, tip)?;
                    changes.push(json!({"op": name, "uid": uid, "before": before, "after": tip}));
                }
                "swapCore" => {
                    ensure!(revision_checked, Diagnostic::error("rig.revisionRequired",name,"--revision","revision required",None,json!({"required":true})));
                    let body = op.get("body").context("swapCore needs a body object")?;
                    let id = j::s(body, "part").context("swapCore body needs part")?;
                    ensure!(BODY_IDS.contains(&id), "unknown core {id}");
                    let before = next["body"].clone();
                    let axial = id != "radial_body";
                    next["body"] = body.clone();
                    if axial {
                        if let Some(spine) = op.get("spine") {
                            next["spine"] = spine.clone();
                        }
                        if let Some(chain) = op.get("rigSpine") {
                            next["rig"]["spine"] = chain.clone();
                        }
                        ensure!(next["spine"].as_array().is_some_and(|s| s.len() >= 2),
                            "rig.missingSpine: swapCore to {id} needs at least two spine stations");
                    } else {
                        next.as_object_mut().context("recipe must be an object")?.remove("spine");
                        if let Some(rig) = next.get_mut("rig").and_then(Value::as_object_mut) {
                            rig.remove("spine");
                        }
                    }
                    if let Some(mounts) = op.get("mounts") {
                        for (uid, mount) in mounts.as_object().context("mounts must map UIDs to mounts")? {
                            let (key, i) = find_item(&mut next, uid)?;
                            ensure!(key != "spine" && mount.is_object(), "invalid mount for {uid}");
                            let item = &mut next[key][i];
                            ensure!(item["on"].is_null() && item["onLimb"].is_null(),
                                "{uid} is not mounted directly on the core");
                            item["mount"] = mount.clone();
                        }
                    }
                    changes.push(json!({"op": name, "before": before, "after": body, "mounts": op["mounts"]}));
                }
                "remove" => {
                    let uid = edit_fields(op, &["op", "uid", "path"])?;
                    if let Some(raw_path) = op.get("path") {
                        let (keys, is_dot_path) = edit_path(raw_path)?;
                        let root_list = matches!(keys.first().and_then(Seg::as_str), Some("parts" | "limbs" | "spine"));
                        ensure!(!(uid.is_some() && root_list), Diagnostic::error("edit.absoluteUidPath","apply","/path","absolute path with UID",Some(raw_path.clone()),json!({"relation":"relative path when UID provided"})));
                        ensure!(!(uid.is_none() && root_list && keys.len() <= 2), Diagnostic::error("edit.removeWholeItem","apply","/path","whole item removal requires UID",Some(raw_path.clone()),json!({"relation":"whole item identified by UID without path"})));
                        let (prefix, target): (Option<(&str, usize)>, &mut Value) = match uid {
                            Some(u) => { let (k, i) = unique_edit_item(&mut next, u)?; (Some((k, i)), &mut next[k][i]) }
                            None => (None, &mut next),
                        };
                        if is_dot_path { guard_dotted_key(target, prefix, &keys)?; }
                        let pointer = format_pointer(prefix, &keys);
                        let before = remove_at(target, &keys, &pointer)?;
                        changes.push(json!({"op":"remove","uid":uid,"path":raw_path,"pointer":pointer,"before":before}));
                        return Ok(());
                    }
                    let uid = uid.ok_or_else(||Diagnostic::error("edit.missingUid","apply","/uid","missing UID for whole item",None,json!({"required":true})))?;
                    let (key, i) = unique_edit_item(&mut next, uid)?;
                    let deps: Vec<String> = j::arr(&next, "parts").iter().filter(|p| j::s(p, "on") == Some(uid) || j::s(p, "onLimb") == Some(uid)).filter_map(|p| j::s(p, "uid").map(String::from)).collect();
                    if !deps.is_empty() { bail!(Diagnostic::error("edit.dependentMount",uid,"/uid","mounted dependants exist",Some(json!(deps)),json!({"maxItems":0}))); }
                    let linked: Vec<String> = connect_referrers(&next, uid);
                    if !linked.is_empty() { bail!(Diagnostic::error("edit.dependentConnection",uid,"/uid","connections exist",Some(json!(linked)),json!({"maxItems":0}))); }
                    next[key].as_array_mut().unwrap().remove(i);
                    changes.push(json!({"op": "remove", "uid": uid}));
                }
                "rename" => {
                    let uid = j::s(op, "uid").unwrap_or("").to_string();
                    let to = op.get("to").cloned().unwrap_or(Value::Null);
                    let (key, i) = find_item(&mut next, &uid)?;
                    if next[key][i].get("uid").is_none() { bail!("rename applies to limbs and parts"); }
                    let before = layout(&Recipe::from_value(next.clone())?);
                    next[key][i]["uid"] = to.clone();
                    if let Some(parts) = next.get_mut("parts").and_then(Value::as_array_mut) {
                        for p in parts {
                            for field in ["on", "onLimb"] {
                                if j::s(p, field) == Some(uid.as_str()) { p[field] = to.clone(); }
                            }
                        }
                    }
                    // So does the order of overlapping pieces.
                    for p in next.get_mut("parts").and_then(Value::as_array_mut).into_iter().flatten() {
                        match p.pointer_mut("/layer/over") {
                            Some(t @ Value::String(_)) if *t == uid.as_str() => *t = to.clone(),
                            Some(Value::Array(a)) => for t in a.iter_mut().filter(|t| **t == uid.as_str()) { *t = to.clone(); },
                            _ => {}
                        }
                    }
                    // Connections that name it follow the rename.
                    for group in ["limbs", "parts"] {
                        for item in next.get_mut(group).and_then(Value::as_array_mut).into_iter().flatten() {
                            let list: Vec<&mut Value> = match item.get_mut("connect") { Some(Value::Array(a)) => a.iter_mut().collect(), Some(c @ Value::Object(_)) => vec![c], _ => vec![] };
                            for c in list {
                                match c.get_mut("to").unwrap_or(&mut Value::Null) {
                                    t @ Value::String(_) if t == uid.as_str() => *t = to.clone(),
                                    Value::Array(a) => for t in a.iter_mut().filter(|t| *t == uid.as_str()) { *t = to.clone(); },
                                    _ => {}
                                }
                            }
                        }
                    }
                    // So do the drivers that pose a limb or move a row by its uid.
                    if let Some(name) = to.as_str() {
                        for d in next.pointer_mut("/motion/drivers").and_then(Value::as_object_mut).into_iter().flat_map(|d| d.values_mut()) {
                            let Some(moves) = d.get_mut("moves").and_then(Value::as_object_mut) else { continue };
                            *moves = std::mem::take(moves).into_iter().map(|(k, v)| {
                                let row = k.strip_prefix("row:").and_then(|r| r.strip_prefix(uid.as_str())).filter(|r| r.starts_with('.')).map(|ch| format!("row:{name}{ch}"));
                                // A driver for one side names it: pose:UID_L.
                                let pose = ["", "_L", "_R"].iter().find(|s| k == format!("pose:{uid}{s}")).map(|s| format!("pose:{name}{s}"));
                                (row.or(pose).unwrap_or(k), v)
                            }).collect();
                        }
                    }
                    if let Some(name) = to.as_str() {
                        if key == "limbs" { crate::topology::rename_limb(&mut next, &uid, name); }
                        crate::topology::rename_region(&mut next, &uid, name);
                    }
                    let bones = crate::topology::rename_bones(&mut next, &uid, to.as_str().unwrap_or(""), before)?;
                    let mut change = json!({"op": "rename", "uid": uid, "to": to});
                    if !bones.is_empty() { change["bones"] = json!(bones); }
                    changes.push(change);
                }
                n if n.starts_with("sculpt") => changes.push(sculpt_op(&mut next, op, n)?),
                n if crate::topology::OPS.contains(&n) => {
                    ensure!(revision_checked, Diagnostic::error("rig.revisionRequired",n,"--revision","revision required",None,json!({"required":true})));
                    changes.push(crate::topology::apply(&mut next, op, n)?);
                }
                other => bail!("unknown op \"{other}\""),
            }
            Ok(())
        })();
        res.with_context(|| format!("op {n} ({name})"))?;
    }
    Ok((next, changes))
}

/// Edits to the sculpt stack, by operation id: `sculptAdd` (`item`, optional
/// `index`), `sculptRemove`, `sculptMove` (`index`), `sculptToggle`
/// (optional `enabled`, else flipped) and `sculptSet` (`field`, `value`).
/// Undo is replay: remove or disable the op and rebuild.
fn sculpt_op(recipe: &mut Value, op: &Value, name: &str) -> Result<Value> {
    if recipe.get("sculpt").map_or(true, |v| !v.is_object()) { recipe["sculpt"] = json!({}); }
    if recipe["sculpt"].get("ops").map_or(true, |v| !v.is_array()) { recipe["sculpt"]["ops"] = json!([]); }
    let ops = recipe["sculpt"]["ops"].as_array_mut().unwrap();
    let position = |ops: &[Value], id: &str| -> Result<usize> {
        ops.iter().position(|o| j::s(o, "id") == Some(id)).ok_or_else(|| {
            let ids: Vec<&str> = ops.iter().filter_map(|o| j::s(o, "id")).collect();
            Diagnostic::error("sculpt.unknownId", id, "/sculpt/ops", format!("no sculpt op {id:?}"), Some(json!(id)), json!({"enum":ids})).into()
        })
    };
    let id = j::s(op, "id").unwrap_or("");
    Ok(match name {
        "sculptAdd" => {
            let item = op.get("item").filter(|v| v.is_object()).cloned().context("sculptAdd needs an item")?;
            let new = j::s(&item, "id").context("the item needs an id")?.to_string();
            ensure!(position(ops, &new).is_err(), Diagnostic::error("sculpt.duplicateId",&new,"/item/id","sculpt ID already exists",Some(json!(new)),json!({"unique":true})));
            let at = op.get("index").and_then(Value::as_u64).map(|i| i as usize).unwrap_or(ops.len()).min(ops.len());
            ops.insert(at, item);
            json!({"op": name, "id": new, "index": at})
        }
        "sculptRemove" => { let i = position(ops, id)?; let before = ops.remove(i); json!({"op": name, "id": id, "index": i, "before": before}) }
        "sculptMove" => {
            let i = position(ops, id)?;
            let to = op.get("index").and_then(Value::as_u64).context("sculptMove needs an index")? as usize;
            let item = ops.remove(i);
            let to = to.min(ops.len());
            ops.insert(to, item);
            json!({"op": name, "id": id, "from": i, "index": to})
        }
        "sculptToggle" => {
            let i = position(ops, id)?;
            let was = ops[i].get("enabled").and_then(Value::as_bool).unwrap_or(true);
            let now = op.get("enabled").and_then(Value::as_bool).unwrap_or(!was);
            ops[i]["enabled"] = json!(now);
            json!({"op": name, "id": id, "before": was, "after": now})
        }
        "sculptSet" => {
            let i = position(ops, id)?;
            let field = j::s(op, "field").context("sculptSet needs a field")?;
            ensure!(field != "id", Diagnostic::error("sculpt.immutableId",id,"/field","sculpt ID cannot be edited",Some(json!(field)),json!({"not":{"const":"id"}})));
            let before = ops[i].get(field).cloned().unwrap_or(Value::Null);
            let value = op.get("value").cloned().unwrap_or(Value::Null);
            if value.is_null() { ops[i].as_object_mut().unwrap().remove(field); } else { ops[i][field] = value.clone(); }
            json!({"op": name, "id": id, "field": field, "before": before, "after": value})
        }
        other => bail!("unknown op \"{other}\"; sculpt ops are sculptAdd, sculptRemove, sculptMove, sculptToggle and sculptSet"),
    })
}

/// Replace a limb's tip with an authored prims object. `null` removes it.
fn swap_tip(recipe: &mut Value, uid: &str, tip: &Value) -> Result<Value> {
    if !j::arr(recipe, "limbs").iter().any(|l| l["uid"] == uid) {
        if let Some(i) = j::arr(recipe, "parts").iter().position(|p| p["uid"] == uid && p["mount"]["socket"].is_string()) { return swap_seated(recipe, i, uid, tip); }
    }
    let (index, limb) = recipe["limbs"].as_array_mut().context("rig.noLimbs")?
        .iter_mut().enumerate().find(|(_, l)| l["uid"] == uid)
        .ok_or_else(|| Diagnostic::error("rig.unknownLimb", uid, "/limbs",
            format!("No limb named {uid}"), Some(json!(uid)), json!({"relation":"UID resolves to an existing limb"})))?;
    if !tip.is_null() {
        let id = j::s(tip, "part").or(tip.as_str()).unwrap_or("");
        if !tip.is_object() || id != "prims" {
            return Err(Diagnostic::error("rig.unknownTip", uid, format!("/limbs/{index}/tip/part"),
                format!("invalid tip {id:?}: expected an authored prims object"),
                Some(json!(id)), json!({"const":"prims"})).into());
        }
    }
    let before = limb["tip"].clone();
    if tip.is_null() { limb.as_object_mut().unwrap().remove("tip"); } else { limb["tip"] = tip.clone(); }
    Ok(before)
}

/// Replace the shape of a part seated on an authored joint's socket. Its uid,
/// socket and connection stay.
fn swap_seated(recipe: &mut Value, index: usize, uid: &str, tip: &Value) -> Result<Value> {
    let id = j::s(tip, "part").or(tip.as_str()).unwrap_or("");
    if !["prims", "blob"].contains(&id) || !tip.is_object() {
        return Err(Diagnostic::error("rig.unknownTip", uid, format!("/parts/{index}/part"), format!("{uid} is a part on a socket and cannot use tip {tip}"),
            Some(json!(id)), json!({"enum":["prims","blob"]})).into());
    }
    let part = recipe["parts"][index].as_object_mut().context("part must be an object")?;
    let mut before = json!({});
    for key in ["part", "params", "orient", "inset", "offset"] {
        if let Some(v) = part.remove(key) { before[key] = v; }
        if let Some(v) = tip.get(key) { part.insert(key.into(), v.clone()); }
    }
    Ok(before)
}

pub fn bind_for_u(recipe: &Recipe, u: f64) -> Result<Value> {
    Ok(recipe.spine()?.bind_for_u(u))
}

#[derive(Default, Clone, Debug)]
pub struct Where { pub uid: Option<String>, pub u: Option<f64>, pub theta: Option<f64>, pub depth: Option<f64>, pub bind: Option<Value>, pub on: Option<String>, pub on_limb: Option<String>,
    /// A socket label on an authored joint: the part is seated there.
    pub socket: Option<String> }

pub fn attach_item(recipe: &Value, shape: &Value, w: &Where) -> Result<(Value, Value)> {
    let mut item = shape.clone();
    if let Some(u) = &w.uid { item["uid"] = json!(u); }
    if let Some(limb_uid) = &w.on_limb {
        // A shape with an orient stands on the limb's surface; others end it.
        let surface = item.get("orient").is_some();
        if surface {
            item["onLimb"] = json!(limb_uid);
            item.as_object_mut().unwrap().remove("on");
            item.as_object_mut().unwrap().remove("mount");
            if let Some(u) = w.u { item["at"] = json!(u); }
            if let Some(t) = w.theta { item["theta"] = json!(t); }
        } else {
            let mut next = recipe.clone();
            let part = item.get("part").cloned().ok_or_else(|| anyhow!("a limb tip needs a \"part\""))?;
            let limb = next.get_mut("limbs").and_then(Value::as_array_mut).and_then(|a| a.iter_mut().find(|l| j::s(l, "uid") == Some(limb_uid.as_str()))).ok_or_else(|| anyhow!("no limb {limb_uid}"))?;
            let mut tip = json!({"part": part});
            for key in ["params", "forward", "up", "contactMode"] {
                if let Some(value) = item.get(key) { tip[key] = value.clone(); }
            }
            limb["tip"] = tip;
            let r = Recipe::from_value(next.clone())?;
            layout(&r)?;
            return Ok((next, json!({"op": "attach", "tip": part, "on": limb_uid})));
        }
    }
    let uid = j::s(&item, "uid").ok_or_else(|| anyhow!("shape needs a uid (or pass --uid)"))?.to_string();
    let is_limb = item.get("segments").is_some_and(Value::is_array)
        || j::s(&item, "generator").is_some_and(|g| LIMB_IDS.contains(&g));
    let obj = item.as_object_mut().ok_or_else(|| anyhow!("shape must be an object"))?;
    if let Some(socket) = &w.socket {
        if is_limb { bail!("limbs mount on the spine; seat a part on a socket"); }
        obj.insert("mount".into(), json!({"socket": socket}));
        obj.remove("on");
        obj.remove("onLimb");
    } else if let Some(on) = &w.on {
        if is_limb { bail!("limbs mount on the spine, not on parts"); }
        obj.insert("on".into(), json!(on));
        obj.remove("onLimb");
        obj.remove("mount");
    } else if w.on_limb.is_none() && (w.bind.is_some() || w.u.is_some() || w.theta.is_some() || w.depth.is_some()) {
        let prev = obj.get("mount").cloned().unwrap_or(json!({}));
        let r = Recipe(recipe.clone());
        let bind = match (&w.bind, w.u) { (Some(b), _) => b.clone(), (None, Some(u)) => bind_for_u(&r, u)?, _ => prev.get("bind").cloned().unwrap_or(Value::Null) };
        if bind.is_null() { bail!("give --u or --bind"); }
        obj.insert("mount".into(), json!({"bind": bind, "theta": w.theta.or(j::fo(&prev, "theta")).unwrap_or(0.0), "depth": w.depth.or(j::fo(&prev, "depth")).unwrap_or(1.0)}));
        obj.remove("on");
        obj.remove("onLimb");
    }
    let key = if is_limb { "limbs" } else { "parts" };
    let mount = item.get("mount").cloned().unwrap_or(Value::Null);
    let on = item.get("on").cloned().unwrap_or(Value::Null);
    let exists = j::arr(recipe, key).iter().any(|x| j::s(x, "uid") == Some(uid.as_str()));
    if exists {
        let mut next = recipe.clone();
        let arr = next[key].as_array_mut().unwrap();
        let i = arr.iter().position(|x| j::s(x, "uid") == Some(uid.as_str())).unwrap();
        arr[i] = item;
        let r = Recipe::from_value(next.clone())?;
        layout(&r)?;
        return Ok((next, json!({"op": "replace", "uid": uid, "mount": mount, "on": on})));
    }
    let (next, _) = apply_ops(recipe, &[json!({"op": "add", "to": key, "item": item})])?;
    Ok((next, json!({"op": "attach", "uid": uid, "mount": mount, "on": on})))
}

pub fn surface_point(recipe: &Recipe, p: V3) -> Result<Value> {
    let lay = layout(recipe)?;
    let spine: &Spine = lay.spine.as_ref().ok_or_else(||anyhow!("surface query requires axial spine"))?;
    let g = |bind: &Value| -> f64 { let f = spine.frame_at(bind).unwrap(); dot(sub(p, f.center), f.tangent) };
    let st = &spine.stations;
    let mut bind: Option<Value> = None;
    let mut best_d = f64::INFINITY;
    for i in 0..st.len() - 1 {
        let at = |t: f64| json!([st[i].id, st[i + 1].id, t]);
        let n = 24;
        for k in 0..n {
            let (mut lo, mut hi) = (k as f64 / n as f64, (k + 1) as f64 / n as f64);
            let mut glo = g(&at(lo));
            let ghi = g(&at(hi));
            if glo * ghi > 0.0 { continue; }
            for _ in 0..40 {
                let mid = (lo + hi) / 2.0;
                let gm = g(&at(mid));
                if glo * gm <= 0.0 { hi = mid } else { lo = mid; glo = gm; }
            }
            let t = (lo + hi) / 2.0;
            let c = spine.frame_at(&at(t))?.center;
            let d = len(sub(p, c));
            if d < best_d { best_d = d; bind = Some(at(t)); }
        }
    }
    let bind = match bind { Some(b) => b, None => bind_for_u(recipe, spine.project(p) / spine.length())? };
    let f = spine.frame_at(&bind)?;
    let (a0, a1) = (spine.arc_of(bind[0].as_str().unwrap())?, spine.arc_of(bind[1].as_str().unwrap())?);
    let t = bind[2].as_f64().unwrap();
    let u = (a0 + (a1 - a0) * t) / spine.length();
    let bind = json!([bind[0], bind[1], round_dp(t, 6)]);
    let d = sub(p, f.center);
    // Version 1: the side is world X on the midline. Version 2: the side of
    // the transported lateral axis, with that side's extents.
    // The same section model mounts use, inverted, so the answer remounts
    // at the queried point on a superellipse or asymmetric section too.
    // On a custom contour, the contour itself: the same ray mapping that
    // mounts use, so depth 1 is the lofted surface.
    let contour = f.contour_inverse(dot(d, f.lateral), dot(d, f.up));
    let (side, theta, depth) = contour.unwrap_or_else(|| gb_core::curve::section_inverse(&f.section, dot(d, f.lateral), dot(d, f.up)));
    let (mut bd, mut tag, mut bone) = (f64::INFINITY, Value::Null, Value::Null);
    for q in &lay.primitives {
        let v = q.sdf(p);
        if v < bd {
            bd = v;
            tag = if q.tag.is_empty() { Value::Null } else { json!(q.tag) };
            bone = q.bone_name().map(|b| json!(b)).unwrap_or(Value::Null);
        }
    }
    Ok(json!({
        "point": p, "u": r4(u),
        "mount": {"bind": bind, "theta": round_dp(theta, 4), "depth": round_dp(depth, 6)},
        "side": if side > 0.0 { "left (+lateral)" } else { "right (-lateral, mirror of the left mount across the local midplane)" },
        "trunkBone": lay.trunk.bone_at(spine.bind_arc(&bind)?),
        "clay": {"distance": r4(bd), "inside": bd < 0.0, "nearest": tag, "bone": bone},
        "note": "Coordinates are creature units before the ground shift (recipe space).",
    }))
}

/// Limbs and parts whose `connect` names `uid`.
fn connect_referrers(recipe: &Value, uid: &str) -> Vec<String> {
    j::arr(recipe, "limbs").iter().chain(j::arr(recipe, "parts").iter()).filter(|item| {
        let c = &item["connect"];
        let list: Vec<&Value> = match c { Value::Array(a) => a.iter().collect(), Value::Object(_) => vec![c], _ => vec![] };
        list.iter().any(|c| c["to"] == uid || c["to"].as_array().is_some_and(|a| a.iter().any(|t| t == uid)))
    }).filter_map(|item| j::s(item, "uid").map(String::from)).collect()
}


#[cfg(test)]
#[test]
fn remove_is_not_set_null_and_array_remove_shifts_only_the_named_element() {
    let r=json!({"motion":{"include":["walk","run","idle"]},"probe":true});
    let (out,changes)=edit_ops(&r,&[
        json!({"op":"set","path":"probe","value":null}),
        json!({"op":"remove","path":["motion","include",1]})
    ],false).unwrap();
    assert_eq!(out["probe"],Value::Null);
    assert!(out.get("probe").is_some());
    assert_eq!(out["motion"]["include"],json!(["walk","idle"]));
    assert_eq!(changes[1]["before"],"run");
    let (removed,_)=edit_ops(&out,&[json!({"op":"remove","path":"probe"})],false).unwrap();
    assert!(removed.get("probe").is_none());
    assert_eq!(r["probe"],true);
    let ambiguous=json!({"parts":[{"uid":"x","offset":[1,2,3]}],"spine":[{"id":"x","offset":[0,0,0]}]});
    for op in [json!({"op":"remove","uid":"x","path":"offset"}),json!({"op":"remove","uid":"x"})] {
        let error=edit_ops(&ambiguous,&[op],false).unwrap_err();let d=error.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("edit.ambiguousUid","/uid"));assert_eq!(d.received.as_ref(),Some(&json!({"uid":"x","matches":2})));assert_eq!(d.allowed["matches"]["maximum"],1);
    }
    let (field,_)=edit_ops(&ambiguous,&[json!({"op":"remove","path":"/parts/0/offset"})],false).unwrap();
    assert!(field["parts"][0].get("offset").is_none());
    assert_eq!(field["spine"][0]["offset"],json!([0,0,0]));

    let dotted=json!({"map":{"name.with.dot":1,"a/b":2,"":3}});
    let (changed,_)=edit_ops(&dotted,&[
        json!({"op":"remove","path":r"map.name\.with\.dot"}),
        json!({"op":"remove","path":"/map/a~1b"}),
        json!({"op":"remove","path":["map",""]})
    ],false).unwrap();
    assert_eq!(changed["map"],json!({}));
}

#[cfg(test)]
mod edit_file_help_tests {
    use super::*;

    #[test]
    fn documented_examples_use_actual_edit_operations() {
        let recipe=json!({"clay":{"voxel":0.02},"limbs":[{"uid":"fore","radii":[0.1,0.2]}]});
        let edits: Vec<Value>=serde_json::from_str(EDIT_EXAMPLE).unwrap();
        let (next,changes)=edit_ops(&recipe,&edits,false).unwrap();
        assert_eq!(changes.len(),2);
        assert_eq!(next["clay"]["voxel"],0.01);
        assert_eq!(next["limbs"][0]["radii"],json!([0.09,0.18]));
        let edits: Vec<Value>=serde_json::from_str(SCULPT_EDIT_EXAMPLE).unwrap();
        let (next,changes)=edit_ops(&recipe,&edits,false).unwrap();
        assert_eq!(changes.len(),6);
        assert_eq!(next["sculpt"]["ops"].as_array().unwrap().len(),1);
        assert_eq!(next["sculpt"]["ops"][0]["id"],"soften");
        assert_eq!(next["sculpt"]["ops"][0]["enabled"],false);
        assert_eq!(next["sculpt"]["ops"][0]["strength"],0.02);
        assert!(edit_ops(&recipe,&[json!({"op":"sculptMove","id":"missing","index":0})],false).is_err());
        let sections=file_help("apply");
        assert_eq!(sections.len(),2);
        assert!(sections.iter().all(|(_,section)|section.len()<4000));
        assert!(file_help("try").is_empty());
        assert!(file_help("rig resolve").is_empty());
    }
}

#[cfg(test)]
#[test]
fn limb_tip_edits_accept_only_authored_geometry_or_removal() {
    assert_eq!(generator_list()["tip"], json!(["prims"]));
    let authored = json!({"part":"prims","params":{"shapes":[{"type":"ellipsoid","center":[0,0,0],"radii":[0.03,0.02,0.04]}]}});
    let mut r = json!({"limbs":[{"uid":"fore"}]});
    for id in ["cap","hoof","foot","pad","claw","bird_foot","paw_digitigrade"] {
        assert!(describe_part(id).is_err());
        for tip in [json!(id), json!({"part":id})] {
            let before = r.clone();
            let err = swap_tip(&mut r, "fore", &tip).unwrap_err();
            let diag = err.downcast_ref::<Diagnostic>().unwrap();
            assert_eq!(diag.code, "rig.unknownTip");
            assert_eq!(diag.path, "/limbs/0/tip/part");
            assert_eq!(diag.id, "fore");
            assert_eq!(diag.received.as_ref(),Some(&json!(id)));assert_eq!(diag.allowed["const"],"prims");
            assert_eq!(r, before, "invalid tip changed the recipe");
        }
    }
    let before = r.clone();
    let err = swap_tip(&mut r, "fore", &json!("prims")).unwrap_err();
    let diag = err.downcast_ref::<Diagnostic>().unwrap();
    assert_eq!((diag.code, diag.path.as_str(), diag.id.as_str()), ("rig.unknownTip","/limbs/0/tip/part","fore"));
    assert_eq!(diag.received.as_ref(),Some(&json!("prims")));assert_eq!(diag.allowed["const"],"prims");
    assert_eq!(r, before);
    assert_eq!(swap_tip(&mut r, "fore", &authored).unwrap(), Value::Null);
    assert_eq!(r["limbs"][0]["tip"], authored);
    assert_eq!(swap_tip(&mut r, "fore", &Value::Null).unwrap(), authored);
    assert!(r["limbs"][0].get("tip").is_none());
}
