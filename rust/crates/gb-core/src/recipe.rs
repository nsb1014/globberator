//! Recipe model and the spine frame every part mounts to.
//!
//! A spine station is `{id, y, z, w, h}` on the midline, with w and h the
//! half-width and half-height of the trunk cross-section. A mount is
//! `{bind: [stationA, stationB, t], theta, depth}`: the point at t between two
//! stations pushed out toward angle theta (0 = left side, 90 = top, -90 =
//! belly) by `depth` of the local radius.
use crate::diagnostic::Diagnostic;
use crate::json;
use crate::math::*;
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub const FORMAT: &str = "globberator3js.recipe";

/// Newest recipe `version` this engine reads. Version 2, which honours
/// station `x` and `roll` and rejects unknown fields, arrives in phase 2 of
/// docs/construction-roadmap.md.
pub const SUPPORTED_VERSION: u64 = 1;

/// Top-level recipe keys some engine stage reads.
pub const TOP_LEVEL_KEYS: [&str; 16] = ["format", "version", "name", "notes", "clay", "scale", "spine",
    "rig", "body", "limbs", "parts", "motion", "skin", "anatomy", "expectations", "sockets"];

/// Spine station keys the frame evaluator reads.
pub const STATION_KEYS: [&str; 5] = ["id", "y", "z", "w", "h"];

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

/// Input the engine accepts but does not use, as warnings with JSON Pointer
/// paths. Reporting never changes how the recipe builds.
pub fn ignored_fields(v: &Value) -> Vec<Diagnostic> {
    let mut out = vec![];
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
                "x" | "roll" => format!("Station {key} is ignored in a version {SUPPORTED_VERSION} recipe and is not applied; \
                    the version 2 recipe format will honour it. Move the trunk with y and z, or remove the field"),
                _ => format!("Remove it; stations read only {}", STATION_KEYS.join(", ")),
            };
            out.push(Diagnostic::warning("recipe.ignoredField", id.clone(), format!("/spine/{i}/{}", crate::diagnostic::pointer(key)),
                format!("station {id} field {key:?} is ignored"), fix));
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

    pub fn validate(&self) -> Result<()> {
        if json::s(&self.0, "format") != Some(FORMAT) { bail!("expected a {FORMAT} recipe"); }
        if let Some(v) = self.0.get("version") {
            if !v.as_u64().is_some_and(|n| (1..=SUPPORTED_VERSION).contains(&n)) {
                return Err(Diagnostic::error("recipe.unsupportedVersion", self.name(), "/version",
                    format!("recipe version {v} is not supported; this engine reads version {SUPPORTED_VERSION}"),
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
        Ok(())
    }

    pub fn spine(&self) -> Result<Spine> {
        if self.get("spine").is_null() { bail!("operation requires axial spine"); }
        let st = json::arr(&self.0, "spine").iter().map(|s| Station {
            id: json::s(s, "id").unwrap_or("").to_string(),
            y: json::f(s, "y", 0.0), z: json::f(s, "z", 0.0),
            w: json::f(s, "w", 0.0), h: json::f(s, "h", 0.0),
        }).collect();
        Ok(Spine::new(st))
    }
}

#[derive(Clone, Debug)]
pub struct Station { pub id: String, pub y: f64, pub z: f64, pub w: f64, pub h: f64 }
impl Station { pub fn p(&self) -> V3 { [0.0, self.y, self.z] } }

#[derive(Clone, Debug)]
pub struct Frame { pub center: V3, pub tangent: V3, pub lateral: V3, pub up: V3, pub w: f64, pub h: f64 }

#[derive(Clone, Debug)]
pub struct MountPoint { pub point: V3, pub frame: Frame }

#[derive(Clone, Debug)]
pub struct Spine {
    pub stations: Vec<Station>,
    index: HashMap<String, usize>,
    pub arc: Vec<f64>,
}

impl Spine {
    pub fn new(stations: Vec<Station>) -> Self {
        let index = stations.iter().enumerate().map(|(i, s)| (s.id.clone(), i)).collect();
        let mut arc = vec![0.0];
        for i in 1..stations.len() {
            let d = len(sub(stations[i].p(), stations[i - 1].p()));
            arc.push(arc[i - 1] + d);
        }
        Spine { stations, index, arc }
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
        Ok(Frame { center, tangent, lateral, up, w: lerp(a.w, bb.w, t), h: lerp(a.h, bb.h, t) })
    }
    pub fn mount_point(&self, mount: &Value, side: f64) -> Result<MountPoint> {
        let f = self.frame_at(mount.get("bind").unwrap_or(&Value::Null))?;
        let theta = json::f(mount, "theta", 0.0) * std::f64::consts::PI / 180.0;
        let depth = json::f(mount, "depth", 0.0);
        let off = add(scale(f.lateral, theta.cos() * f.w * depth * side), scale(f.up, theta.sin() * f.h * depth));
        Ok(MountPoint { point: add(f.center, off), frame: f })
    }
    /// Arc-length parameter of the closest point on the spine polyline.
    pub fn project(&self, p: V3) -> f64 {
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
