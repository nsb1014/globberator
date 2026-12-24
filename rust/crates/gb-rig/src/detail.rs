//! `clay.detail`: places with finer clay than the rest.
//!
//! ```json
//! "clay": {"voxel": 0.01, "detail": {"face": {"on": "head", "voxel": 0.0025}}}
//! ```
//!
//! A face or a hand needs far smaller cells than a back. One size for all of it
//! would take eight times the clay for each halving, and spend it on the back.
use crate::sculpt::{err, frame, mask, number, unknown, Scene};
use anyhow::Result;
use gb_clay::{nest::{Detail, MOST_LEVELS}, Bounds, Prim};
use gb_core::json;
use serde_json::Value;

pub const KEYS: [&str; 8] = ["on", "voxel", "mask", "frame", "radius", "margin", "pair", "note"];

#[derive(Clone, Debug)]
pub struct Place {
    pub name: String,
    /// The regions it was asked for on. Empty for a mask, which is wherever the clay is.
    pub regions: Vec<u32>,
    /// A box for each region or each side.
    pub boxes: Vec<Bounds>,
    /// How many times the recipe's own cell is halved, so a coarse preview stays quick.
    pub levels: u32,
}

pub fn resolve(recipe: &Value, scene: &Scene) -> Result<Vec<Place>> {
    let Some(all) = recipe["clay"].get("detail") else { return Ok(vec![]) };
    let rid = json::s(recipe, "name").unwrap_or("recipe");
    let bad = |path: String, message: String, fix: &str| err("recipe.invalidField", rid, path, message, fix);
    let mut out = vec![];
    for (name, v) in all.as_object().ok_or_else(|| bad("/clay/detail".into(), "clay.detail is an object".into(), "Write {\"NAME\": {\"on\": \"head\", \"voxel\": 0.003}}"))? {
        let root = format!("/clay/detail/{}", gb_core::diagnostic::pointer(name));
        if !v.is_object() { return Err(bad(root, "a place with finer clay is an object".into(), "Write {\"on\": \"head\", \"voxel\": 0.003}")); }
        unknown(v, &KEYS, &root, rid, "a place with finer clay")?;
        if v.get("voxel").is_none() { return Err(bad(format!("{root}/voxel"), "finer clay needs a voxel".into(), &format!("Give a size below clay.voxel, {}", scene.voxel))); }
        let voxel = number(v, "voxel", &root, name, 0.0, 1e-6, 10.0)?;
        let least = scene.voxel / (1u32 << MOST_LEVELS) as f64;
        if voxel >= scene.voxel { return Err(bad(format!("{root}/voxel"), format!("{voxel} is no finer than clay.voxel, {}", scene.voxel), "Give a smaller one, or make clay.voxel larger")); }
        if voxel < 0.999 * least { return Err(bad(format!("{root}/voxel"), format!("{voxel} is more than {} times as fine as clay.voxel, {}", 1 << MOST_LEVELS, scene.voxel), &format!("Give at least {least}, or make clay.voxel smaller"))); }
        let levels = ((scene.voxel / voxel).log2() - 1e-3).ceil().max(1.0) as u32;
        let margin = number(v, "margin", &root, name, 2.0 * scene.voxel, 0.0, 10.0)?;
        let (mut regions, mut boxes) = (vec![], vec![]);
        match (v.get("on"), v.get("mask")) {
            (Some(on), None) => {
                if let Some(k) = ["frame", "radius", "pair"].iter().find(|k| v.get(**k).is_some()) {
                    return Err(bad(format!("{root}/{k}"), format!("{k} does nothing without a mask"), "Remove it. `on` takes both sides unless the name ends in _L or _R"));
                }
                for (i, w) in on.as_array().cloned().unwrap_or_else(|| vec![on.clone()]).iter().enumerate() {
                    let w = w.as_str().unwrap_or("");
                    let at = if on.is_array() { format!("{root}/on/{i}") } else { format!("{root}/on") };
                    let found: Vec<u32> = (0..scene.regions.len()).filter(|&r| { let r = &scene.regions[r]; r == w || r.strip_suffix("_L").or_else(|| r.strip_suffix("_R")) == Some(w) }).map(|r| r as u32).collect();
                    if found.is_empty() { return Err(bad(at, format!("no region {w:?}"), &format!("Name one or more of: {}", scene.regions.join(", ")))); }
                    let had = boxes.len();
                    for r in found {
                        let shapes = scene.primitives.iter().zip(scene.prim_region).filter(|(q, x)| **x == r && !q.subtract).map(|(q, _)| Bounds::padded(q.bounds.min, q.bounds.max, margin));
                        if let Some(b) = shapes.reduce(around) { regions.push(r); boxes.push(b); }
                    }
                    if boxes.len() == had { return Err(bad(at, format!("{w} has no clay"), "Name a region made of clay. Plates and kept meshes have the detail they came with")); }
                }
            }
            (None, Some(m)) => {
                let radius = number(v, "radius", &root, name, 2.0 * scene.voxel, 1e-6, 10.0)?;
                for suffix in if v["pair"] == true { vec!["_L", "_R"] } else { vec![""] } {
                    let (f, _) = frame(scene, v.get("frame"), &format!("{root}/frame"), name, suffix)?;
                    let m = mask(scene, m, &f, radius, margin, &format!("{root}/mask"), name, suffix)?;
                    let b = m.bounds().ok_or_else(|| bad(format!("{root}/mask"), "this mask goes on without end".into(), "Intersect it with a sphere, a capsule or a region"))?;
                    boxes.push(Bounds::padded(b.min, b.max, margin));
                }
            }
            (Some(_), Some(_)) => return Err(bad(format!("{root}/mask"), "a place is given by on or by mask, not both".into(), "Remove one of them")),
            (None, None) => return Err(bad(root, "this doesn't say where the finer clay is".into(), &format!("Add \"on\" with a region ({}), or a mask", scene.regions.join(", ")))),
        }
        out.push(Place { name: name.clone(), regions, boxes, levels });
    }
    Ok(out)
}

fn around(a: Bounds, b: Bounds) -> Bounds { Bounds { min: [0, 1, 2].map(|k| a.min[k].min(b.min[k])), max: [0, 1, 2].map(|k| a.max[k].max(b.max[k])) } }

/// What to make finer in a field of these shapes. A place is cut to where it has clay.
pub fn within(places: &[Place], prims: &[Prim], regions: &[u32]) -> Vec<Detail> {
    places.iter().flat_map(|p| p.boxes.iter().enumerate().filter_map(|(i, b)| {
        if p.regions.get(i).is_some_and(|r| !regions.contains(r)) { return None; }
        let clay = prims.iter().filter(|q| !q.subtract).filter_map(|q| {
            let c = Bounds { min: [0, 1, 2].map(|k| b.min[k].max(q.bounds.min[k] - q.blend)), max: [0, 1, 2].map(|k| b.max[k].min(q.bounds.max[k] + q.blend)) };
            (!c.is_empty()).then_some(c)
        }).reduce(around)?;
        Some(Detail { name: p.name.clone(), bounds: clay, levels: p.levels })
    })).collect()
}

/// The size of the clay that a shape is made in, where `voxel` is the rest's.
pub fn size(places: &[Place], q: &Prim, region: u32, voxel: f64) -> f64 {
    let holds = |b: &Bounds| (0..3).all(|k| b.min[k] <= q.bounds.min[k] && q.bounds.max[k] <= b.max[k]);
    let levels = places.iter().filter(|p| if p.regions.is_empty() { p.boxes.iter().any(holds) } else { p.regions.contains(&region) }).map(|p| p.levels).max().unwrap_or(0);
    voxel / (1u32 << levels) as f64
}
