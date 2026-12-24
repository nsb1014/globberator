//! Recipe model and the spine frame every part mounts to.
//!
//! A spine station is `{id, y, z, w, h}` on the midline, with w and h the
//! half-width and half-height of the trunk cross-section. A mount is
//! `{bind: [stationA, stationB, t], theta, depth}`: the point at t between two
//! stations pushed out toward angle theta (0 = left side, 90 = top, -90 =
//! belly) by `depth` of the local radius.
//!
//! A version 2 recipe also reads station `x` (lateral position), `roll`
//! (degrees about the trunk tangent), independent `left`/`right` and
//! `dorsal`/`ventral` extents and a superellipse `exponent`, and evaluates
//! frames on a transported 3D curve (see `curve.rs`). A version 1 recipe
//! keeps the original midline evaluator unchanged.
use crate::curve::{Curve, Section};
use crate::diagnostic::Diagnostic;
use crate::json;
use crate::math::*;
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub const FORMAT: &str = "globberator3js.recipe";

/// Newest recipe `version` this engine reads. Version 2 honours station `x`,
/// `roll` and section extents and rejects unknown fields; version 1 ignores them.
pub const SUPPORTED_VERSION: u64 = 2;

/// The recipe version that honours 3D stations.
pub const STRICT_VERSION: u64 = 2;

/// Top-level recipe keys some engine stage reads, and `presets`, which says
/// where copied pieces came from.
pub const TOP_LEVEL_KEYS: [&str; 17] = ["format", "version", "name", "notes", "clay", "scale", "spine",
    "rig", "body", "limbs", "parts", "motion", "skin", "anatomy", "expectations", "sockets", "presets"];

/// Top-level fields of a version 2 recipe: the version 1 set plus the
/// authored `skeleton`, the `sculpt` stack, the `shapes` clips can play,
/// the `loose` areas that swing, the `pads` that carry weight, the `soft` skin that gives way, the `material` baked into the textures and
/// the `cages` that reshape the finished build.
pub const TOP_LEVEL_KEYS_V2: [&str; 25] = ["format", "version", "name", "notes", "clay", "scale", "spine",
    "rig", "body", "limbs", "parts", "motion", "skin", "anatomy", "expectations", "sockets", "presets", "skeleton", "sculpt", "shapes", "loose", "material", "cages", "pads", "soft"];

/// Fields a version 2 limb may carry.
pub const LIMB_KEYS: [&str; 32] = ["uid", "generator", "role", "mount", "mirror", "segments", "radii", "sections", "sectionsFront", "skinSpread", "joints",
    "terminal", "tip", "scale", "rootOffset", "rootBlend", "rootReach", "girdle", "girdleFollow", "girdleWidth",
    "shapes", "shapeBlend", "tone", "blend", "dynamics", "motion", "motionCap", "bendLimits", "stance", "surface", "connect", "articulation"];
/// Fields a version 2 part may carry.
pub const PART_KEYS: [&str; 18] = ["uid", "part", "mount", "on", "onLimb", "at", "theta", "offset", "bone", "inset",
    "mirror", "normal", "orient", "params", "surface", "connect", "row", "layer"];
/// Fields of a limb or part `connect`.
pub const CONNECT_KEYS: [&str; 3] = ["mode", "to", "gap"];
/// Fields of a spine or core mount.
pub const MOUNT_KEYS: [&str; 5] = ["bind", "theta", "depth", "frame", "socket"];
/// Fields of a limb tip.
pub const TIP_KEYS: [&str; 5] = ["part", "params", "forward", "up", "contactMode"];
/// `params` of a `blob` part.
pub const BLOB_PARAM_KEYS: [&str; 9] = ["offset", "radii", "pitch", "yaw", "roll", "bone", "tag", "blend", "tone"];

/// Spine station keys the version 1 frame evaluator reads.
pub const STATION_KEYS: [&str; 5] = ["id", "y", "z", "w", "h"];

/// Spine station keys a version 2 recipe reads.
pub const STATION_KEYS_V2: [&str; 13] = ["id", "x", "y", "z", "w", "h", "roll", "left", "right", "dorsal", "ventral", "exponent", "contour"];

/// Station fields that a version 1 recipe ignores and migration to version 2 applies.
pub const MIGRATED_STATION_KEYS: [&str; 8] = ["x", "roll", "left", "right", "dorsal", "ventral", "exponent", "contour"];

/// The recipe's declared version (1 when absent).
pub fn version_of(v: &Value) -> u64 { v.get("version").and_then(Value::as_u64).unwrap_or(1) }

/// Reject a station coordinate or radius that an edit sets to an unusable
/// value. Loading never applies this check: a version 1 recipe keeps every
/// value the earlier reader accepted, including an explicit zero radius.
/// Only values the edit changed or added are checked, so an unrelated edit to
/// such a recipe still succeeds.
pub fn check_station_edit(before: &Value, after: &Value) -> Result<()> {
    let old: HashMap<&str, &Value> = json::arr(before, "spine").iter()
        .filter_map(|s| Some((json::s(s, "id")?, s))).collect();
    for (i, s) in json::arr(after, "spine").iter().enumerate() {
        let id = json::s(s, "id").unwrap_or("");
        for key in ["y", "z", "w", "h"] {
            let Some(v) = s.get(key) else { continue };
            if old.get(id).and_then(|o| o.get(key)) == Some(v) { continue; }
            let radius = matches!(key, "w" | "h");
            if v.as_f64().is_some_and(|x| x.is_finite() && (!radius || x > 0.0)) { continue; }
            let need = if radius { "a finite number greater than 0" } else { "a finite number" };
            return Err(Diagnostic::error("recipe.invalidField", id, format!("/spine/{i}/{key}"),
                format!("this edit sets station {id} {key} to {v}, expected {need}"),
                format!("Set /spine/{i}/{key} to {need}, for example {}", if radius { "0.15" } else { "0.5" })).into());
        }
    }
    Ok(())
}

/// An unknown field inside a limb, part, mount, tip or fixed params block.
struct Unknown { id: String, path: String, what: &'static str, key: String, allowed: &'static [&'static str] }

/// Unknown fields inside limbs, parts, mounts, tips and the params of parts
/// whose fields are fixed here, in recipe order. The rest are checked in layout.
fn nested_unknown(v: &Value) -> Vec<Unknown> {
    let mut out = vec![];
    let mut check = |item: &Value, allowed: &'static [&'static str], path: String, id: &str, what: &'static str| {
        for key in item.as_object().into_iter().flat_map(|o| o.keys()) {
            if !allowed.contains(&key.as_str()) {
                out.push(Unknown { id: id.into(), path: format!("{path}/{}", crate::diagnostic::pointer(key)), what, key: key.clone(), allowed });
            }
        }
    };
    for (i, l) in json::arr(v, "limbs").iter().enumerate() {
        let id = json::s(l, "uid").unwrap_or("");
        check(l, &LIMB_KEYS, format!("/limbs/{i}"), id, "limb");
        check(&l["mount"], &MOUNT_KEYS, format!("/limbs/{i}/mount"), id, "mount");
        check(&l["tip"], &TIP_KEYS, format!("/limbs/{i}/tip"), id, "tip");
        check(&l["connect"], &CONNECT_KEYS, format!("/limbs/{i}/connect"), id, "connect");
    }
    for (i, p) in json::arr(v, "parts").iter().enumerate() {
        let id = json::s(p, "uid").unwrap_or("");
        check(p, &PART_KEYS, format!("/parts/{i}"), id, "part");
        check(&p["mount"], &MOUNT_KEYS, format!("/parts/{i}/mount"), id, "mount");
        check(&p["connect"], &CONNECT_KEYS, format!("/parts/{i}/connect"), id, "connect");
        if p["part"] == "blob" { check(&p["params"], &BLOB_PARAM_KEYS, format!("/parts/{i}/params"), id, "blob param"); }
    }
    out
}

/// Input the engine accepts but does not use, as warnings with JSON Pointer
/// paths. Reporting never changes how the recipe builds.
pub fn ignored_fields(v: &Value) -> Vec<Diagnostic> {
    let mut out = vec![];
    // A version 2 recipe rejects unknown fields instead of ignoring them.
    if version_of(v) >= STRICT_VERSION { return out; }
    let name = json::s(v, "name").unwrap_or("recipe").to_string();
    for key in v.as_object().into_iter().flat_map(|o| o.keys()) {
        if !TOP_LEVEL_KEYS.contains(&key.as_str()) {
            out.push(Diagnostic::warning("recipe.ignoredField", name.clone(), format!("/{}", crate::diagnostic::pointer(key)),
                format!("top-level field {key:?} is not read by this engine"),
                format!("Remove it, or check the spelling against: {}", TOP_LEVEL_KEYS.join(", "))));
        }
    }
    for (i, s) in json::arr(v, "spine").iter().enumerate() {
        let id = json::s(s, "id").unwrap_or("").to_string();
        for key in s.as_object().into_iter().flat_map(|o| o.keys()) {
            if STATION_KEYS.contains(&key.as_str()) { continue; }
            let fix = match key.as_str() {
                k if MIGRATED_STATION_KEYS.contains(&k) => format!("Station {key} is ignored in a version 1 recipe and is not applied. \
                    To apply it, run `migrate RECIPE --to 2 --out NEW.json`; otherwise move the trunk with y and z, or remove the field"),
                _ => format!("Remove it; stations read only {}", STATION_KEYS.join(", ")),
            };
            out.push(Diagnostic::warning("recipe.ignoredField", id.clone(), format!("/spine/{i}/{}", crate::diagnostic::pointer(key)),
                format!("station {id} field {key:?} is ignored"), fix));
        }
    }
    // Nested fields a version 2 recipe would reject; version 1 keeps loading them.
    for u in nested_unknown(v) {
        out.push(Diagnostic::warning("recipe.ignoredField", u.id, u.path,
            format!("{} field {:?} is not read by this engine", u.what, u.key),
            format!("Remove it, or check the spelling against: {}", u.allowed.join(", "))));
    }
    out
}

/// Warnings for a recipe: ignored input in version 1, mild foldovers of a
/// version 2 trunk. Reporting never changes how the recipe builds.
pub fn recipe_warnings(v: &Value) -> Vec<Diagnostic> {
    let mut out = ignored_fields(v);
    if version_of(v) >= STRICT_VERSION {
        let lofted = v["body"]["part"] == "spine_body";
        if let (true, Ok(Some(c))) = (lofted, Recipe(v.clone()).spine().map(|s| s.curve)) {
            out.extend(c.foldover().filter(|d| d.severity == "warning"));
        }
    }
    out
}

/// A recipe is kept as JSON so tools can edit any field; typed views are
/// built on demand.
#[derive(Clone, Debug)]
pub struct Recipe(pub Value);

impl Recipe {
    pub fn from_value(v: Value) -> Result<Self> {
        let r = Recipe(v);
        r.validate()?;
        Ok(r)
    }
    pub fn load(path: &std::path::Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).map_err(|e| anyhow!("{}: {e}", path.display()))?;
        Self::from_value(serde_json::from_str(&text)?)
    }
    pub fn get(&self, key: &str) -> &Value { self.0.get(key).unwrap_or(&Value::Null) }
    pub fn name(&self) -> &str { json::s(&self.0, "name").unwrap_or("creature") }
    pub fn limbs(&self) -> &[Value] { json::arr(&self.0, "limbs") }
    pub fn parts(&self) -> &[Value] { json::arr(&self.0, "parts") }

    pub fn version(&self) -> u64 { version_of(&self.0) }

    pub fn validate(&self) -> Result<()> {
        if json::s(&self.0, "format") != Some(FORMAT) { bail!("expected a {FORMAT} recipe"); }
        if let Some(v) = self.0.get("version") {
            if !v.as_u64().is_some_and(|n| (1..=SUPPORTED_VERSION).contains(&n)) {
                return Err(Diagnostic::error("recipe.unsupportedVersion", self.name(), "/version",
                    format!("recipe version {v} is not supported; this engine reads versions 1 to {SUPPORTED_VERSION}"),
                    format!("Use an engine that supports version {v}, or write \"version\": {SUPPORTED_VERSION} \
                        and remove fields that need a newer version")).into());
            }
        }
        let spine = json::arr(&self.0, "spine");
        if spine.len() < 2 && !(self.get("spine").is_null() && self.get("body")["part"].is_string()) { bail!("recipe needs at least two spine stations"); }
        let mut ids = HashSet::new();
        for s in spine {
            let id = json::s(s, "id").unwrap_or("");
            if !ids.insert(id.to_string()) { bail!("duplicate spine station {id}"); }
        }
        let mut uids = HashSet::new();
        for item in self.limbs().iter().chain(self.parts()) {
            let uid = json::s(item, "uid").ok_or_else(|| anyhow!("every limb and part needs a uid"))?;
            if !uids.insert(uid.to_string()) { bail!("duplicate uid {uid}"); }
        }
        if self.version() >= STRICT_VERSION { self.validate_strict()?; }
        Ok(())
    }

    /// Version 2 rules: no unknown top-level or station fields, finite
    /// coordinates, positive extents, and a curve with a unique frame.
    fn validate_strict(&self) -> Result<()> {
        let name = self.name().to_string();
        for key in self.0.as_object().into_iter().flat_map(|o| o.keys()) {
            if !TOP_LEVEL_KEYS_V2.contains(&key.as_str()) {
                return Err(Diagnostic::error("recipe.unknownField", name, format!("/{}", crate::diagnostic::pointer(key)),
                    format!("top-level field {key:?} is not part of a version 2 recipe"),
                    format!("Remove it, or check the spelling against: {}", TOP_LEVEL_KEYS_V2.join(", "))).into());
            }
        }
        self.validate_nested()?;
        for (i, s) in json::arr(&self.0, "spine").iter().enumerate() {
            let id = json::s(s, "id").unwrap_or("").to_string();
            if id.is_empty() {
                return Err(Diagnostic::error("recipe.invalidField", name, format!("/spine/{i}/id"),
                    format!("spine station {i} has no id"), format!("Set /spine/{i}/id to a unique name such as \"s{i}\"")).into());
            }
            for key in s.as_object().into_iter().flat_map(|o| o.keys()) {
                if !STATION_KEYS_V2.contains(&key.as_str()) {
                    return Err(Diagnostic::error("recipe.unknownField", id.clone(), format!("/spine/{i}/{}", crate::diagnostic::pointer(key)),
                        format!("station {id} field {key:?} is not part of a version 2 station"),
                        format!("Remove it; version 2 stations read only {}", STATION_KEYS_V2.join(", "))).into());
                }
            }
            station_v2(s, i)?;
        }
        if !self.get("spine").is_null() {
            let spine = self.spine()?;
            // Folded sections only matter where the trunk is lofted from them.
            if self.get("body")["part"] == "spine_body" {
                if let Some(d) = spine.curve.as_ref().and_then(Curve::foldover).filter(|d| d.severity == "error") { return Err(d.into()); }
            }
        }
        Ok(())
    }

    /// Reject unknown fields inside limbs, parts, mounts, tips and the
    /// params of parts whose fields are fixed here. The rest are checked in layout.
    fn validate_nested(&self) -> Result<()> {
        if let Some(u) = nested_unknown(&self.0).into_iter().next() {
            return Err(Diagnostic::error("recipe.unknownField", &u.id, u.path,
                format!("{} field {:?} is not part of a version 2 recipe", u.what, u.key),
                format!("Remove it, or check the spelling against: {}", u.allowed.join(", "))).into());
        }
        Ok(())
    }

    pub fn spine(&self) -> Result<Spine> {
        if self.get("spine").is_null() { bail!("operation requires axial spine"); }
        let raw = json::arr(&self.0, "spine");
        if self.version() >= STRICT_VERSION {
            let st = raw.iter().enumerate().map(|(i, s)| station_v2(s, i)).collect::<Result<Vec<_>>>()?;
            return Spine::curved(st);
        }
        let st = raw.iter().map(|s| {
            let (w, h) = (json::f(s, "w", 0.0), json::f(s, "h", 0.0));
            Station {
                id: json::s(s, "id").unwrap_or("").to_string(),
                x: 0.0, y: json::f(s, "y", 0.0), z: json::f(s, "z", 0.0), w, h,
                roll: 0.0, left: w, right: w, dorsal: h, ventral: h, exponent: 2.0, contour: None,
            }
        }).collect();
        Ok(Spine::new(st))
    }
}

/// Read one version 2 station, rejecting unusable values with a JSON Pointer.
pub fn station_v2(s: &Value, i: usize) -> Result<Station> {
    let id = json::s(s, "id").unwrap_or("").to_string();
    let num = |key: &str| -> Result<Option<f64>> {
        match s.get(key) {
            None => Ok(None),
            Some(v) => match v.as_f64().filter(|x| x.is_finite()) {
                Some(x) => Ok(Some(x)),
                None => Err(Diagnostic::error("recipe.invalidField", id.clone(), format!("/spine/{i}/{key}"),
                    format!("station {id} {key} is {v}, expected a finite number"),
                    format!("Set /spine/{i}/{key} to a finite number")).into()),
            },
        }
    };
    let extent = |key: &str, fallback: Option<f64>, base: &str| -> Result<f64> {
        let v = num(key)?.or(fallback).ok_or_else(|| Diagnostic::error("recipe.invalidField", id.clone(), format!("/spine/{i}/{base}"),
            format!("station {id} has no {base} and no {key}"), format!("Set /spine/{i}/{base}, for example 0.15")))?;
        if v <= 0.0 {
            let k = if s.get(key).is_some() { key } else { base };
            return Err(Diagnostic::error("recipe.invalidField", id.clone(), format!("/spine/{i}/{k}"),
                format!("station {id} {k} is {v}, expected a finite number greater than 0"),
                format!("Set /spine/{i}/{k} to a finite number greater than 0, for example 0.15")).into());
        }
        Ok(v)
    };
    // A supplied base radius is checked at its own pointer, even when both
    // side extents override it.
    let base = |key: &str| -> Result<Option<f64>> {
        match num(key)? {
            Some(v) if v <= 0.0 => Err(Diagnostic::error("recipe.invalidField", id.clone(), format!("/spine/{i}/{key}"),
                format!("station {id} {key} is {v}, expected a finite number greater than 0"),
                format!("Set /spine/{i}/{key} to a finite number greater than 0, for example 0.15")).into()),
            v => Ok(v),
        }
    };
    let (w, h) = (base("w")?, base("h")?);
    // A contour supplies the extents it reaches, for mounts and frames,
    // unless they are given.
    let contour = s.get("contour").map(|c| crate::contour::read(c, &id, i)).transpose()?;
    let reach = |f: &dyn Fn(&[f64; 2]) -> f64| contour.as_ref().map(|c| c.iter().map(f).fold(0.0f64, f64::max));
    let (cl, cr, cd, cv) = (reach(&|q| q[0]), reach(&|q| -q[0]), reach(&|q| q[1]), reach(&|q| -q[1]));
    let (left, right) = (extent("left", cl.or(w), "w")?, extent("right", cr.or(w), "w")?);
    let (dorsal, ventral) = (extent("dorsal", cd.or(h), "h")?, extent("ventral", cv.or(h), "h")?);
    let exponent = num("exponent")?.unwrap_or(2.0);
    if !(1.0..=16.0).contains(&exponent) {
        return Err(Diagnostic::error("recipe.invalidField", id, format!("/spine/{i}/exponent"),
            format!("station {} exponent is {exponent}, expected 1 to 16", json::s(s, "id").unwrap_or("")),
            format!("Set /spine/{i}/exponent to 2 for an ellipse, higher for a squarer section")).into());
    }
    Ok(Station {
        x: num("x")?.unwrap_or(0.0), y: num("y")?.unwrap_or(0.0), z: num("z")?.unwrap_or(0.0),
        w: w.unwrap_or(0.5 * (left + right)), h: h.unwrap_or(0.5 * (dorsal + ventral)),
        roll: num("roll")?.unwrap_or(0.0), left, right, dorsal, ventral, exponent, id, contour,
    })
}

/// A spine station. In a version 1 recipe x and roll are 0, left = right = w,
/// dorsal = ventral = h and exponent = 2, whatever the JSON holds.
#[derive(Clone, Debug)]
pub struct Station {
    pub id: String, pub x: f64, pub y: f64, pub z: f64, pub w: f64, pub h: f64,
    pub roll: f64, pub left: f64, pub right: f64, pub dorsal: f64, pub ventral: f64, pub exponent: f64,
    /// A closed custom contour in the section plane (version 2), as authored
    /// and checked; the trunk lofts through its canonical form.
    pub contour: Option<Vec<[f64; 2]>>,
}
impl Station { pub fn p(&self) -> V3 { [self.x, self.y, self.z] } }

#[derive(Clone, Debug)]
pub struct Frame {
    pub center: V3, pub tangent: V3, pub lateral: V3, pub up: V3, pub w: f64, pub h: f64,
    /// The version 2 section, with independent extents. None in version 1.
    pub section: Option<Section>,
    /// The canonical contour here, in (lateral, up), when the trunk lofts
    /// through custom contours. Mounts and surface queries then follow it
    /// rather than the section's bounding extents.
    pub contour: Option<Vec<crate::contour::P2>>,
}
impl Frame {
    /// Outward unit normal of the section at `theta` radians on `side`.
    pub fn normal(&self, theta: f64, side: f64) -> V3 {
        let (s, c) = (theta.sin(), theta.cos());
        if let Some((_, n)) = self.contour.as_ref().and_then(|p| crate::contour::ray(p, [c * side, s])) {
            return norm(add(scale(self.lateral, n[0]), scale(self.up, n[1])));
        }
        let (a, b) = match &self.section {
            Some(sec) => crate::curve::section_normal(sec, s, c, side),
            None => (side * c / self.w.max(1e-9), s / self.h.max(1e-9)),
        };
        norm(add(scale(self.lateral, a), scale(self.up, b)))
    }
    /// On a contour: the point at `depth` along the ray at `theta_deg`
    /// (polar, from +lateral toward +up, lateral mirrored by `side`), as
    /// (lateral, up). Depth 1 is on the contour.
    pub fn contour_point(&self, theta_deg: f64, depth: f64, side: f64) -> Option<(f64, f64)> {
        let (s, c) = theta_deg.to_radians().sin_cos();
        let dir = [c * side, s];
        let (r, _) = crate::contour::ray(self.contour.as_ref()?, dir)?;
        Some((dir[0] * r * depth, dir[1] * r * depth))
    }
    /// The inverse of [`Frame::contour_point`]: side, theta (degrees, -90 to
    /// 90) and depth of a point at (`lat`, `up`), on a contour.
    pub fn contour_inverse(&self, lat: f64, up: f64) -> Option<(f64, f64, f64)> {
        let p = self.contour.as_ref()?;
        let side = if lat < 0.0 { -1.0 } else { 1.0 };
        let d = lat.hypot(up);
        if d < 1e-12 { return Some((side, 0.0, 0.0)); }
        let (r, _) = crate::contour::ray(p, [lat, up])?;
        Some((side, up.atan2(lat.abs()).to_degrees(), d / r))
    }
    /// Half-width and half-height on the side a mount at `theta` degrees faces.
    pub fn radii(&self, theta_deg: f64, side: f64) -> (f64, f64) {
        match &self.section {
            None => (self.w, self.h),
            Some(s) => {
                let (sn, cs) = theta_deg.to_radians().sin_cos();
                (if cs * side >= 0.0 { s.left } else { s.right }, if sn >= 0.0 { s.dorsal } else { s.ventral })
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct MountPoint { pub point: V3, pub frame: Frame }

#[derive(Clone, Debug)]
pub struct Spine {
    pub stations: Vec<Station>,
    index: HashMap<String, usize>,
    pub arc: Vec<f64>,
    /// The transported 3D curve of a version 2 recipe.
    pub curve: Option<Curve>,
}

impl Spine {
    pub fn new(stations: Vec<Station>) -> Self {
        let index = stations.iter().enumerate().map(|(i, s)| (s.id.clone(), i)).collect();
        let mut arc = vec![0.0];
        for i in 1..stations.len() {
            let d = len(sub(stations[i].p(), stations[i - 1].p()));
            arc.push(arc[i - 1] + d);
        }
        Spine { stations, index, arc, curve: None }
    }
    /// A version 2 spine: frames come from the transported curve.
    pub fn curved(stations: Vec<Station>) -> Result<Self> {
        let mut sp = Spine::new(stations);
        sp.curve = Some(Curve::new(&sp.stations, &sp.arc)?);
        Ok(sp)
    }
    pub fn is_curved(&self) -> bool { self.curve.is_some() }
    /// Arc position of a bind `[a, b, t]`.
    pub fn bind_arc(&self, bind: &Value) -> Result<f64> {
        let b = bind.as_array().ok_or_else(|| anyhow!("mount.bind must be [a, b, t]"))?;
        let ia = self.station(b.first().and_then(Value::as_str).unwrap_or(""))?;
        let ib = self.station(b.get(1).and_then(Value::as_str).unwrap_or(""))?;
        let t = b.get(2).and_then(Value::as_f64).unwrap_or(0.0);
        Ok(lerp(self.arc[ia], self.arc[ib], t))
    }
    /// The frame at arc position `s` (version 2 only; version 1 binds by station pair).
    pub fn frame_at_arc(&self, s: f64) -> Option<Frame> {
        let c = self.curve.as_ref()?;
        let (center, tangent, lateral, up) = c.frame(s);
        let sec = c.section(s);
        Some(Frame { center, tangent, lateral, up, w: 0.5 * (sec.left + sec.right), h: 0.5 * (sec.dorsal + sec.ventral), section: Some(sec), contour: c.contour(s) })
    }
    pub fn length(&self) -> f64 { *self.arc.last().unwrap() }

    /// Station pair and interpolation fraction at a normalized arc length.
    pub fn bind_for_u(&self, u: f64) -> Value {
        let s = clamp(u, 0.0, 1.0) * self.length();
        let mut i = 0;
        while i < self.arc.len() - 2 && self.arc[i + 1] < s { i += 1; }
        let (a, b) = (self.arc[i], self.arc[i + 1]);
        serde_json::json!([self.stations[i].id, self.stations[i+1].id,
            round_dp(if b > a { (s-a)/(b-a) } else { 0.0 }, 4)])
    }
    pub fn station(&self, id: &str) -> Result<usize> {
        match id {
            "@front" => Ok(self.stations.len() - 1),
            "@rear" => Ok(0),
            _ => self.index.get(id).copied().ok_or_else(|| anyhow!("unknown spine station {id}")),
        }
    }
    pub fn tangent(&self, i: usize) -> V3 {
        let n = self.stations.len();
        let a = self.stations[i.saturating_sub(1)].p();
        let b = self.stations[(i + 1).min(n - 1)].p();
        norm(sub(b, a))
    }
    pub fn frame_at(&self, bind: &Value) -> Result<Frame> {
        if self.is_curved() { return Ok(self.frame_at_arc(self.bind_arc(bind)?).unwrap()); }
        let b = bind.as_array().ok_or_else(|| anyhow!("mount.bind must be [a, b, t]"))?;
        let ia = self.station(b.first().and_then(Value::as_str).unwrap_or(""))?;
        let ib = self.station(b.get(1).and_then(Value::as_str).unwrap_or(""))?;
        let t = b.get(2).and_then(Value::as_f64).unwrap_or(0.0);
        let (a, bb) = (&self.stations[ia], &self.stations[ib]);
        let center = [0.0, lerp(a.y, bb.y, t), lerp(a.z, bb.z, t)];
        let (ta, tb) = (self.tangent(ia), self.tangent(ib));
        let tangent = norm([0.0, lerp(ta[1], tb[1], t), lerp(ta[2], tb[2], t)]);
        let lateral = [1.0, 0.0, 0.0];
        let up = norm(cross(tangent, lateral));
        Ok(Frame { center, tangent, lateral, up, w: lerp(a.w, bb.w, t), h: lerp(a.h, bb.h, t), section: None, contour: None })
    }
    pub fn mount_point(&self, mount: &Value, side: f64) -> Result<MountPoint> {
        let f = self.frame_at(mount.get("bind").unwrap_or(&Value::Null))?;
        let theta = json::f(mount, "theta", 0.0) * std::f64::consts::PI / 180.0;
        let depth = json::f(mount, "depth", 0.0);
        if let Some(lat_up) = f.contour_point(json::f(mount, "theta", 0.0), depth, side) {
            let off = add(scale(f.lateral, lat_up.0), scale(f.up, lat_up.1));
            return Ok(MountPoint { point: add(f.center, off), frame: f });
        }
        if let Some(sec) = &f.section {
            // The side sign mirrors the transported lateral axis, never world X.
            let (lat, up) = crate::curve::section_point(sec, json::f(mount, "theta", 0.0), depth, side);
            let off = add(scale(f.lateral, lat), scale(f.up, up));
            return Ok(MountPoint { point: add(f.center, off), frame: f });
        }
        let off = add(scale(f.lateral, theta.cos() * f.w * depth * side), scale(f.up, theta.sin() * f.h * depth));
        Ok(MountPoint { point: add(f.center, off), frame: f })
    }
    /// Arc-length parameter of the closest point on the spine polyline.
    pub fn project(&self, p: V3) -> f64 {
        if let Some(c) = &self.curve { return c.project(p); }
        let mut best = f64::INFINITY;
        let mut best_s = 0.0;
        let s = &self.stations;
        for i in 0..s.len() - 1 {
            let a = s[i].p();
            let ab = sub(s[i + 1].p(), a);
            let l2 = dot(ab, ab);
            let mut t = if l2 > 0.0 { dot(sub(p, a), ab) / l2 } else { 0.0 };
            t = clamp(t, 0.0, 1.0);
            let q = add(a, scale(ab, t));
            let d = len(sub(p, q));
            if d < best {
                best = d;
                best_s = self.arc[i] + t * (self.arc[i + 1] - self.arc[i]);
            }
        }
        best_s
    }
    pub fn arc_of(&self, id: &str) -> Result<f64> { Ok(self.arc[self.station(id)?]) }
}
