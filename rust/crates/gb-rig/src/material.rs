//! Detail material: color, roughness, AO receiving strength and fine bumps for the finished model,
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

pub const KEYS: [&str; 19] = ["on", "frame", "mask", "protect", "radius", "falloff", "pair", "color", "roughness", "aoStrength", "vary", "pattern", "size", "length", "depth", "flow", "strength", "patches", "note"];
pub const PATTERNS: [&str; 4] = ["plain", "scales", "fur", "wrinkles"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    /// Colors what is there, over whatever pattern it has.
    Tint,
    /// Smooth: covers the patterns below.
    Plain, Scales, Fur,
    /// Irregular plates of skin with creases crossing between them.
    Wrinkles,
}

impl Pattern { pub fn tiled(self) -> bool { matches!(self, Pattern::Scales | Pattern::Fur | Pattern::Wrinkles) } }

/// Breaks a layer up, so that it shows in uneven patches that never repeat.
#[derive(Clone)]
pub struct Patches {
    size: f64,
    /// Which way they are drawn out, and to what length.
    along: V3,
    length: f64,
    /// Where the noise has to be for the layer to show, and how soft the edge is.
    level: f64,
    edge: f64,
    seed: u64,
    share: f64,
}

impl Patches {
    fn noise(q: V3, seed: u64) -> f64 {
        let n = |k: f64, s: u64| gb_clay::sculpt::noise(scale(q, k), seed.wrapping_mul(31).wrapping_add(s));
        0.65 * n(1.0, 1) + 0.25 * n(2.3, 2) + 0.1 * n(5.1, 3)
    }

    /// `share` is how much of the skin they cover. The level is a guess until `fit`.
    fn new(size: f64, along: V3, length: f64, share: f64, edge: f64, seed: u64) -> Self {
        // The level that this share of the noise is above.
        let mut all: Vec<f64> = (0..4096).map(|i| Self::noise([0.37 * (i % 16) as f64, 0.41 * (i / 16 % 16) as f64, 0.43 * (i / 256) as f64], seed)).collect();
        all.sort_by(f64::total_cmp);
        let level = all[((1.0 - share) * 4095.0).round() as usize];
        Patches { size, along, length, level, edge: (0.35 * edge).max(1e-6), seed, share }
    }

    fn place(&self, p: V3) -> V3 {
        let on = dot(p, self.along);
        add(scale(sub(p, scale(self.along, on)), 1.0 / self.size), scale(self.along, on / self.length))
    }

    /// Set the level from the layer's own skin, given as places and their areas.
    /// Otherwise a few large patches could miss a small area or swallow it.
    pub fn fit(&mut self, skin: &[(V3, f64)]) {
        let mut all: Vec<(f64, f64)> = skin.iter().map(|(p, area)| (Self::noise(self.place(*p), self.seed), *area)).collect();
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut left = self.share * all.iter().map(|x| x.1).sum::<f64>();
        for (n, area) in all { left -= area; if left <= 0.0 { self.level = n; return; } }
    }

    /// How much shows at a place, 0 to 1.
    fn at(&self, p: V3) -> f64 {
        let x = ((Self::noise(self.place(p), self.seed) - self.level) / self.edge + 0.5).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    }
}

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
    /// Receiving strength of baked ambient occlusion; None keeps the layer below.
    pub ao_strength: Option<f64>,
    /// How much one tile's brightness differs from the next.
    pub vary: f64,
    pub pattern: Pattern,
    /// A tile's width and length, and how far it stands out, in recipe units.
    pub size: f64,
    pub length: f64,
    pub depth: f64,
    /// Which way tiles lie, instead of tailward along the body and outward along limbs.
    pub flow: Option<V3>,
    pub patches: Option<Patches>,
}

impl Cover {
    /// How much of the layer shows at a point of the recipe's space, 0 to 1.
    pub fn weight(&self, p: V3, region: &str) -> f64 {
        if !self.on.is_empty() && !self.on.iter().any(|n| n == region) { return 0.0; }
        let at = if self.masks.is_empty() { 1.0 } else { self.masks.iter().map(|m| weight(m.distance(p), self.falloff)).fold(0.0, f64::max) };
        let at = if at > 0.0 { at * self.patches.as_ref().map_or(1.0, |b| b.at(p)) } else { at };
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
            Some("wrinkles") => Pattern::Wrinkles,
            Some(_) => return Err(bad(format!("{root}/pattern"), format!("no pattern {}", v["pattern"]), &format!("Use one of: {}", PATTERNS.join(", ")))),
        };
        if !pattern.tiled() {
            if let Some(k) = ["size", "length", "depth", "flow", "vary"].iter().find(|k| v.get(**k).is_some()) {
                return Err(bad(format!("{root}/{k}"), format!("{k} does nothing without tiles"), "Add \"pattern\": \"scales\", \"fur\" or \"wrinkles\", or remove it"));
            }
            if pattern == Pattern::Tint && v.get("color").is_none() && v.get("roughness").is_none() && v.get("aoStrength").is_none() { return Err(bad(root, "this layer changes nothing".into(), "Give it a color, roughness, aoStrength or a pattern")); }
        } else if v.get("size").is_none() {
            return Err(bad(format!("{root}/size"), "a pattern needs a size".into(), "Give the width of one scale, tuft or plate of skin in recipe units"));
        }
        let size = n("size", 0.0, 1e-4, 10.0)?;
        let length = n("length", size * match pattern { Pattern::Fur => 6.0, Pattern::Wrinkles => 1.0, _ => 1.2 }, 1e-4, 10.0)?;
        if pattern.tiled() && !(0.25..=20.0).contains(&(length / size)) { return Err(bad(format!("{root}/length"), format!("a length of {length} does not suit a size of {size}"), "Keep length between a quarter and 20 times size")); }
        let depth = n("depth", size * match pattern { Pattern::Fur => 0.4, Pattern::Wrinkles => 0.12, _ => 0.2 }, 0.0, 1.0)?;
        let triple = |key: &str| -> Result<Option<V3>> {
            v.get(key).map(|x| json::v3(x).filter(|p| x.as_array().is_some_and(|a| a.len() == 3) && p.iter().all(|c| c.is_finite()))
                .ok_or_else(|| bad(format!("{root}/{key}"), format!("{key} must be three numbers, got {x}"), "Supply [x, y, z]"))).transpose()
        };
        let color = triple("color")?;
        if color.is_some_and(|c| c.iter().any(|x| !(0.0..=1.0).contains(x))) { return Err(bad(format!("{root}/color"), "a color's red, green and blue go from 0 to 1".into(), "Divide 0 to 255 values by 255")); }
        let flow = triple("flow")?;
        if flow.is_some_and(|f| len(f) < 1e-9) { return Err(bad(format!("{root}/flow"), "flow has no direction".into(), "Give the way the tips point")); }
        let patches = match v.get("patches") {
            None => None,
            Some(b) => {
                let at = format!("{root}/patches");
                if !b.is_object() { return Err(bad(at, "patches is an object".into(), "Write {\"size\": 0.2, \"share\": 0.4}")); }
                unknown(b, &["size", "share", "edge", "along", "length", "seed"], &at, rid, "a layer's patches")?;
                if b.get("size").is_none() { return Err(bad(format!("{at}/size"), "patches need a size".into(), "Give about how wide one is, in recipe units")); }
                let n = |key: &str, default: f64, lo: f64, hi: f64| number(b, key, &at, name, default, lo, hi);
                let size = n("size", 0.0, 1e-4, 100.0)?;
                let along = match b.get("along") { None => [0.0, -1.0, 0.0], Some(x) => json::v3(x).filter(|d| x.as_array().is_some_and(|a| a.len() == 3) && d.iter().all(|c| c.is_finite()) && len(*d) > 1e-9)
                    .ok_or_else(|| bad(format!("{at}/along"), format!("along is a direction, got {x}"), "Supply [x, y, z]"))? };
                let seed = b.get("seed").map_or(Ok(0), |s| s.as_u64().ok_or_else(|| bad(format!("{at}/seed"), "seed is a whole number".into(), "Use e.g. 1")))?;
                Some(Patches::new(size, norm(along), n("length", size, 1e-4, 100.0)?, n("share", 0.5, 0.02, 0.98)?, n("edge", 0.4, 0.0, 1.0)?, seed))
            }
        };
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
            roughness: v.get("roughness").map(|_| n("roughness", 0.85, 0.0, 1.0)).transpose()?,
            ao_strength: v.get("aoStrength").map(|_| n("aoStrength", 1.0, 0.0, 1.0)).transpose()?, vary: n("vary", if pattern == Pattern::Wrinkles { 0.05 } else { 0.15 }, 0.0, 1.0)?, pattern, size, length, depth, flow, patches });
    }
    Ok(out)
}
