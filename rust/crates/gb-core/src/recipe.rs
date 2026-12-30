//! Recipe model and the spine frame every part mounts to.
//!
//! A spine station is `{id, y, z, w, h}` on the midline, with w and h the
//! half-width and half-height of the trunk cross-section. A mount is
//! `{bind: [stationA, stationB, t], theta, depth}`: the point at t between two
//! stations pushed out toward angle theta (0 = left side, 90 = top, -90 =
//! belly) by `depth` of the local radius.
//!
//! A station can also have `x` (lateral position), `roll` (degrees about the
//! trunk tangent), independent `left`/`right` and `dorsal`/`ventral` extents
//! and a superellipse `exponent`. Frames are evaluated on a transported 3D
//! curve (see `curve.rs`).
use crate::curve::{Curve, Section};
use crate::diagnostic::Diagnostic;
use crate::json;
use crate::math::*;
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub const FORMAT: &str = "globberator.recipe";

/// The recipe `version` this engine reads.
pub const VERSION: u64 = 1;

/// The format before this one. Its version 1 ignored fields that are read now, so
/// a recipe in it is refused rather than guessed at.
const OLD_FORMAT: &str = "globberator3js.recipe";

/// Top-level fields of a recipe. `presets` says where copied pieces came from.
pub const TOP_LEVEL_KEYS: [&str; 26] = ["format", "version", "name", "notes", "clay", "scale", "spine",
    "rig", "body", "limbs", "parts", "motion", "skin", "anatomy", "expectations", "sockets", "presets", "skeleton", "sculpt", "shapes", "loose", "material", "cages", "pads", "soft", "physics"];

/// Fields a limb may carry.
pub const LIMB_KEYS: [&str; 32] = ["uid", "generator", "role", "mount", "mirror", "segments", "radii", "sections", "sectionsFront", "skinSpread", "joints",
    "terminal", "tip", "scale", "rootOffset", "rootBlend", "rootReach", "girdle", "girdleFollow", "girdleWidth",
    "shapes", "shapeBlend", "tone", "blend", "dynamics", "motion", "bendLimits", "stance", "surface", "connect", "articulation", "pivot"];
/// Fields a part may carry.
pub const PART_KEYS: [&str; 19] = ["uid", "part", "mount", "on", "onLimb", "at", "theta", "offset", "bone", "inset",
    "mirror", "normal", "orient", "params", "surface", "connect", "row", "layer", "pivot"];
/// Fields of a limb or part `connect`.
pub const CONNECT_KEYS: [&str; 3] = ["mode", "to", "gap"];
/// Fields of a spine or core mount.
pub const MOUNT_KEYS: [&str; 5] = ["bind", "theta", "depth", "frame", "socket"];
/// Fields of a limb tip.
pub const TIP_KEYS: [&str; 5] = ["part", "params", "forward", "up", "contactMode"];
/// `params` of a `blob` part.
pub const BLOB_PARAM_KEYS: [&str; 9] = ["offset", "radii", "pitch", "yaw", "roll", "bone", "tag", "blend", "tone"];

/// Fields of a spine station.
pub const STATION_KEYS: [&str; 13] = ["id", "x", "y", "z", "w", "h", "roll", "left", "right", "dorsal", "ventral", "exponent", "contour"];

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

/// Warnings for a recipe: mild foldovers of the trunk. Reporting never changes
/// how the recipe builds.
pub fn recipe_warnings(v: &Value) -> Vec<Diagnostic> {
    if v["body"]["part"] != "spine_body" { return vec![]; }
    Recipe(v.clone()).spine().ok().and_then(|s| s.curve.foldover()).filter(|d| d.severity == "warning").into_iter().collect()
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
        let text = crate::file_access::read_to_string(path).map_err(|e| anyhow!("{}: {e}", path.display()))?;
        Self::from_value(serde_json::from_str(&text)?)
    }
    pub fn get(&self, key: &str) -> &Value { self.0.get(key).unwrap_or(&Value::Null) }
    pub fn name(&self) -> &str { json::s(&self.0, "name").unwrap_or("creature") }
    pub fn limbs(&self) -> &[Value] { json::arr(&self.0, "limbs") }
    pub fn parts(&self) -> &[Value] { json::arr(&self.0, "parts") }

    pub fn validate(&self) -> Result<()> {
        match json::s(&self.0, "format") {
            Some(FORMAT) => {}
            Some(OLD_FORMAT) => return Err(Diagnostic::error("recipe.oldFormat", self.name(), "/format",
                format!("{OLD_FORMAT:?} is an older recipe format that this engine no longer reads"),
                format!("If it says \"version\": 2, only the header changed: set \"format\": {FORMAT:?} and \"version\": {VERSION}. A version 1 recipe \
                    can come out a different shape after the same change: station fields it ignored (x, roll, left, right, dorsal, \
                    ventral, exponent, contour) now apply, and attachments follow the trunk. Remove what the errors name, \
                    give the mount of anything that shouldn't turn \"frame\": \"world\", and look at the shape and rig again")).into()),
            _ => return Err(Diagnostic::error("recipe.format", self.name(), "/format", format!("expected a {FORMAT} recipe"),
                format!("Set \"format\": {FORMAT:?}")).into()),
        }
        if let Some(v) = self.0.get("version").filter(|v| v.as_u64() != Some(VERSION)) {
            return Err(Diagnostic::error("recipe.unsupportedVersion", self.name(), "/version",
                format!("recipe version {v} is not supported; this engine reads version {VERSION}"),
                format!("Use an engine that supports version {v}, or write \"version\": {VERSION} \
                    and remove fields that need a newer version")).into());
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
        self.validate_fields()
    }

    /// No unknown top-level or station fields, finite
    /// coordinates, positive extents, and a curve with a unique frame.
    fn validate_fields(&self) -> Result<()> {
        let name = self.name().to_string();
        for key in self.0.as_object().into_iter().flat_map(|o| o.keys()) {
            if !TOP_LEVEL_KEYS.contains(&key.as_str()) {
                return Err(Diagnostic::error("recipe.unknownField", name, format!("/{}", crate::diagnostic::pointer(key)),
                    format!("top-level field {key:?} is not part of a recipe"),
                    format!("Remove it, or check the spelling against: {}", TOP_LEVEL_KEYS.join(", "))).into());
            }
        }
        if let Some(v) = self.0.get("scale").filter(|v| !v.is_object()) {
            return Err(Diagnostic::error("recipe.invalidField", &name, "/scale",
                format!("scale is {v}, expected an object"),
                r#"Set scale to {"metersPerUnit": 0.103} (using your intended metres per unit), or omit scale to use 1 metre per unit"#).into());
        }
        for key in ["metersPerUnit", "meters"] {
            if let Some(v) = self.get("scale").get(key).filter(|v| !v.as_f64().is_some_and(|x| x.is_finite() && x > 0.0)) {
                return Err(Diagnostic::error("recipe.invalidField", &name, format!("/scale/{key}"),
                    format!("scale {key} is {v}, expected a number above 0"),
                    format!("Set /scale/{key} to a plain number of metres, without quotes, such as 0.103")).into());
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
                if !STATION_KEYS.contains(&key.as_str()) {
                    return Err(Diagnostic::error("recipe.unknownField", id.clone(), format!("/spine/{i}/{}", crate::diagnostic::pointer(key)),
                        format!("station {id} field {key:?} is not part of a station"),
                        format!("Remove it; stations read only {}", STATION_KEYS.join(", "))).into());
                }
            }
            station(s, i)?;
        }
        if !self.get("spine").is_null() {
            let spine = self.spine()?;
            // Folded sections only matter where the trunk is lofted from them.
            if self.get("body")["part"] == "spine_body" {
                if let Some(d) = spine.curve.foldover().filter(|d| d.severity == "error") { return Err(d.into()); }
            }
        }
        Ok(())
    }

    /// Reject unknown fields inside limbs, parts, mounts, tips and the
    /// params of parts whose fields are fixed here. The rest are checked in layout.
    fn validate_nested(&self) -> Result<()> {
        if let Some(u) = nested_unknown(&self.0).into_iter().next() {
            return Err(Diagnostic::error("recipe.unknownField", &u.id, u.path,
                format!("{} field {:?} is not part of a recipe", u.what, u.key),
                format!("Remove it, or check the spelling against: {}", u.allowed.join(", "))).into());
        }
        for (kind, items) in [("limbs", self.limbs()), ("parts", self.parts())] {
            for (i, item) in items.iter().enumerate() {
                if let Some(v) = item.get("pivot").filter(|v| v.as_str() != Some("mount")) {
                    return Err(Diagnostic::error("recipe.invalidField", json::s(item, "uid").unwrap_or(""),
                        format!("/{kind}/{i}/pivot"), format!("pivot is {v}, expected \"mount\""),
                        "Set pivot to \"mount\" to keep the authored root, or remove it for automatic centering").into());
                }
            }
        }
        Ok(())
    }

    pub fn spine(&self) -> Result<Spine> {
        if self.get("spine").is_null() { bail!("operation requires axial spine"); }
        let raw = json::arr(&self.0, "spine");
        Spine::new(raw.iter().enumerate().map(|(i, s)| station(s, i)).collect::<Result<Vec<_>>>()?)
    }
}

/// Read one station, rejecting unusable values with a JSON Pointer.
pub fn station(s: &Value, i: usize) -> Result<Station> {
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

/// A spine station.
#[derive(Clone, Debug)]
pub struct Station {
    pub id: String, pub x: f64, pub y: f64, pub z: f64, pub w: f64, pub h: f64,
    pub roll: f64, pub left: f64, pub right: f64, pub dorsal: f64, pub ventral: f64, pub exponent: f64,
    /// A closed custom contour in the section plane, as authored
    /// and checked; the trunk lofts through its canonical form.
    pub contour: Option<Vec<[f64; 2]>>,
}
impl Station { pub fn p(&self) -> V3 { [self.x, self.y, self.z] } }

#[derive(Clone, Debug)]
pub struct Frame {
    pub center: V3, pub tangent: V3, pub lateral: V3, pub up: V3, pub w: f64, pub h: f64,
    /// The section, with independent extents.
    pub section: Section,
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
        let (a, b) = crate::curve::section_normal(&self.section, s, c, side);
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
        let (s, (sn, cs)) = (&self.section, theta_deg.to_radians().sin_cos());
        (if cs * side >= 0.0 { s.left } else { s.right }, if sn >= 0.0 { s.dorsal } else { s.ventral })
    }
}

#[derive(Clone, Debug)]
pub struct MountPoint { pub point: V3, pub frame: Frame }

#[derive(Clone, Debug)]
pub struct Spine {
    pub stations: Vec<Station>,
    index: HashMap<String, usize>,
    pub arc: Vec<f64>,
    /// The transported 3D curve that frames come from.
    pub curve: Curve,
}

impl Spine {
    pub fn new(stations: Vec<Station>) -> Result<Self> {
        let index = stations.iter().enumerate().map(|(i, s)| (s.id.clone(), i)).collect();
        let mut arc = vec![0.0];
        for i in 1..stations.len() {
            let d = len(sub(stations[i].p(), stations[i - 1].p()));
            arc.push(arc[i - 1] + d);
        }
        let curve = Curve::new(&stations, &arc)?;
        Ok(Spine { stations, index, arc, curve })
    }
    /// Arc position of a bind `[a, b, t]`.
    pub fn bind_arc(&self, bind: &Value) -> Result<f64> {
        let b = bind.as_array().ok_or_else(|| anyhow!("mount.bind must be [a, b, t]"))?;
        let ia = self.station(b.first().and_then(Value::as_str).unwrap_or(""))?;
        let ib = self.station(b.get(1).and_then(Value::as_str).unwrap_or(""))?;
        let t = b.get(2).and_then(Value::as_f64).unwrap_or(0.0);
        Ok(lerp(self.arc[ia], self.arc[ib], t))
    }
    /// The frame at arc position `s`.
    pub fn frame_at_arc(&self, s: f64) -> Frame {
        let c = &self.curve;
        let (center, tangent, lateral, up) = c.frame(s);
        let sec = c.section(s);
        Frame { center, tangent, lateral, up, w: 0.5 * (sec.left + sec.right), h: 0.5 * (sec.dorsal + sec.ventral), section: sec, contour: c.contour(s) }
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
    pub fn frame_at(&self, bind: &Value) -> Result<Frame> { Ok(self.frame_at_arc(self.bind_arc(bind)?)) }
    pub fn mount_point(&self, mount: &Value, side: f64) -> Result<MountPoint> {
        let f = self.frame_at(mount.get("bind").unwrap_or(&Value::Null))?;
        let (theta, depth) = (json::f(mount, "theta", 0.0), json::f(mount, "depth", 0.0));
        // The side sign mirrors the transported lateral axis, never world X.
        let (lat, up) = f.contour_point(theta, depth, side).unwrap_or_else(|| crate::curve::section_point(&f.section, theta, depth, side));
        let off = add(scale(f.lateral, lat), scale(f.up, up));
        Ok(MountPoint { point: add(f.center, off), frame: f })
    }
    /// Arc-length parameter of the closest point on the curve.
    pub fn project(&self, p: V3) -> f64 { self.curve.project(p) }
    pub fn arc_of(&self, id: &str) -> Result<f64> { Ok(self.arc[self.station(id)?]) }
}
