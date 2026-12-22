//! Detail material: color, roughness and fine bumps for the finished model,
//! baked into the game textures and nowhere else.
//!
//! ```json
//! "material": {
//!   "hide":  {"color": [0.35, 0.4, 0.2], "roughness": 0.6, "pattern": "scales", "size": 0.03},
//!   "belly": {"color": [0.8, 0.75, 0.6], "frame": {"station": "mid"}, "mask": {"sphere": [0, -0.2, 0]}, "radius": 0.1, "falloff": 0.08}
//! }
//! ```
//!
//! Each entry is a layer over the ones before it. `gb_game::material` bakes them.
use crate::sculpt::{err, frame, mask, number, protect, unknown, Scene};
use anyhow::Result;
use gb_clay::sculpt::{weight, Mask};
use gb_core::{json, math::*};
use serde_json::Value;

pub const KEYS: [&str; 17] = ["on", "frame", "mask", "protect", "radius", "falloff", "pair", "color", "roughness", "vary", "pattern", "size", "length", "depth", "flow", "strength", "note"];
pub const PATTERNS: [&str; 3] = ["plain", "scales", "fur"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    /// Colors what is there, over whatever pattern it has.
    Tint,
    /// Smooth: covers the patterns below.
    Plain, Scales, Fur
}

impl Pattern { pub fn tiled(self) -> bool { matches!(self, Pattern::Scales | Pattern::Fur) } }

#[derive(Clone)]
pub struct Cover {
    pub name: String,
    /// Source regions it lies on. Empty means all of them.
    pub on: Vec<String>,
    /// Where it lies: anywhere in one of these. Empty means everywhere.
    pub masks: Vec<Mask>,
    pub falloff: f64,
    pub protect: Vec<(Mask, f64)>,
    pub strength: f64,
    /// sRGB, 0 to 1.
    pub color: Option<V3>,
    pub roughness: Option<f64>,
    /// How much one tile's brightness differs from the next.
    pub vary: f64,
    pub pattern: Pattern,
    /// A tile's width and length, and how far it stands out, in recipe units.
    pub size: f64,
    pub length: f64,
    pub depth: f64,
    /// Which way tiles lie, instead of tailward along the body and outward along limbs.
    pub flow: Option<V3>,
}

impl Cover {
    /// How much of the layer shows at a point of the recipe's space, 0 to 1.
    pub fn weight(&self, p: V3, region: &str) -> f64 {
        if !self.on.is_empty() && !self.on.iter().any(|n| n == region) { return 0.0; }
        let at = if self.masks.is_empty() { 1.0 } else { self.masks.iter().map(|m| weight(m.distance(p), self.falloff)).fold(0.0, f64::max) };
        self.protect.iter().fold(self.strength * at, |x, (zone, edge)| if x > 0.0 { x * (1.0 - weight(zone.distance(p), *edge)) } else { 0.0 })
    }
}

pub fn covers(recipe: &Value, scene: &Scene) -> Result<Vec<Cover>> {
    let mut out = vec![];
    let Some(all) = recipe.get("material") else { return Ok(out) };
    let rid = json::s(recipe, "name").unwrap_or("recipe");
    let bad = |path: String, message: String, fix: &str| err("recipe.invalidField", rid, path, message, fix);
    let all = all.as_object().ok_or_else(|| bad("/material".into(), "material is an object".into(), "Write {\"NAME\": {\"color\": [r, g, b]}}"))?;
    for (name, v) in all {
        let root = format!("/material/{name}");
        if !v.is_object() { return Err(bad(root, "a material layer is an object".into(), "Write {\"color\": [r, g, b]}")); }
        unknown(v, &KEYS, &root, rid, "a material layer")?;
        let n = |key: &str, default: f64, lo: f64, hi: f64| number(v, key, &root, name, default, lo, hi);
        let pattern = match v.get("pattern").map(|p| p.as_str().unwrap_or("")) {
            None => Pattern::Tint,
            Some("plain") => Pattern::Plain,
            Some("scales") => Pattern::Scales,
            Some("fur") => Pattern::Fur,
            Some(_) => return Err(bad(format!("{root}/pattern"), format!("no pattern {}", v["pattern"]), &format!("Use one of: {}", PATTERNS.join(", ")))),
        };
        if !pattern.tiled() {
            if let Some(k) = ["size", "length", "depth", "flow", "vary"].iter().find(|k| v.get(**k).is_some()) {
                return Err(bad(format!("{root}/{k}"), format!("{k} does nothing without tiles"), "Add \"pattern\": \"scales\" or \"fur\", or remove it"));
            }
            if pattern == Pattern::Tint && v.get("color").is_none() && v.get("roughness").is_none() { return Err(bad(root, "this layer changes nothing".into(), "Give it a color, a roughness or a pattern")); }
        } else if v.get("size").is_none() {
            return Err(bad(format!("{root}/size"), "a pattern needs a size".into(), "Give the width of one scale or tuft in recipe units"));
        }
        let size = n("size", 0.0, 1e-4, 10.0)?;
        let length = n("length", size * if pattern == Pattern::Fur { 6.0 } else { 1.2 }, 1e-4, 10.0)?;
        if pattern.tiled() && !(0.25..=20.0).contains(&(length / size)) { return Err(bad(format!("{root}/length"), format!("a length of {length} does not suit a size of {size}"), "Keep length between a quarter and 20 times size")); }
        let depth = n("depth", size * if pattern == Pattern::Fur { 0.4 } else { 0.2 }, 0.0, 1.0)?;
        let triple = |key: &str| -> Result<Option<V3>> {
            v.get(key).map(|x| json::v3(x).filter(|p| x.as_array().is_some_and(|a| a.len() == 3) && p.iter().all(|c| c.is_finite()))
                .ok_or_else(|| bad(format!("{root}/{key}"), format!("{key} must be three numbers, got {x}"), "Supply [x, y, z]"))).transpose()
        };
        let color = triple("color")?;
        if color.is_some_and(|c| c.iter().any(|x| !(0.0..=1.0).contains(x))) { return Err(bad(format!("{root}/color"), "a color's red, green and blue go from 0 to 1".into(), "Divide 0 to 255 values by 255")); }
        let flow = triple("flow")?;
        if flow.is_some_and(|f| len(f) < 1e-9) { return Err(bad(format!("{root}/flow"), "flow has no direction".into(), "Give the way the tips point")); }
        let mut on = vec![];
        for (i, w) in v.get("on").map(|o| o.as_array().cloned().unwrap_or_else(|| vec![o.clone()])).unwrap_or_default().iter().enumerate() {
            let w = w.as_str().unwrap_or("");
            let found: Vec<String> = scene.regions.iter().filter(|r| *r == w || r.strip_suffix("_L").or_else(|| r.strip_suffix("_R")) == Some(w)).cloned().collect();
            if found.is_empty() { return Err(bad(format!("{root}/on/{i}"), format!("no region {w:?}"), &format!("Name one or more of: {}", scene.regions.join(", ")))); }
            on.extend(found);
        }
        let radius = n("radius", 2.0 * scene.voxel, 1e-6, 10.0)?;
        let falloff = n("falloff", 4.0 * scene.voxel, 1e-6, 10.0)?;
        let mut masks = vec![];
        if let Some(m) = v.get("mask") {
            for suffix in if v["pair"] == true { vec!["_L", "_R"] } else { vec![""] } {
                let (f, _) = frame(scene, v.get("frame"), &format!("{root}/frame"), name, suffix)?;
                masks.push(mask(scene, m, &f, radius, falloff + 2.0 * scene.voxel, &format!("{root}/mask"), name, suffix)?);
            }
        } else if let Some(k) = ["frame", "radius", "falloff", "pair"].iter().find(|k| v.get(**k).is_some()) {
            return Err(bad(format!("{root}/{k}"), format!("{k} does nothing without a mask"), "Add a mask, or remove it"));
        }
        out.push(Cover { name: name.clone(), on, masks, falloff, protect: protect(scene, v, &root, name)?, strength: n("strength", 1.0, 0.0, 1.0)?, color,
            roughness: v.get("roughness").map(|_| n("roughness", 0.85, 0.0, 1.0)).transpose()?, vary: n("vary", 0.15, 0.0, 1.0)?, pattern, size, length, depth, flow });
    }
    Ok(out)
}
