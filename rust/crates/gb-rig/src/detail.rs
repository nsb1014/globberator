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

use gb_core::field_fact::{keys as fact_keys, FieldFact, FieldGroup};
const DETAIL_FIELDS: [FieldFact; 8] = [
    FieldFact::new("on", "Clay region name or array; unsuffixed selects both sides. Region bounds follow sculpted clay; exclusive with mask, whose bounds stay fixed."),
    FieldFact::with_example("voxel", "Required smaller cell size, 1e-6..10 recipe units. At most eight times finer than base (within 0.1% tolerance); base halves until the requested size is reached or smaller.", r#"0.002"#),
    FieldFact::new("mask", "Finite bounded sculpt mask, exclusive with on."),
    FieldFact::new("frame", "Mask-only local frame; see shared sculpt frame fields."),
    FieldFact::new("radius", "Mask-only radius fallback, default two base cells; 1e-6..10 recipe units."),
    FieldFact::new("margin", "Extra bounds margin, 0..10 recipe units; default two base cells."),
    FieldFact::new("pair", "Mask-only boolean; true mirrors both sides."),
    FieldFact::new("note", "Optional metadata; does not change clay."),
];
pub const KEYS: [&str; 8] = fact_keys(&DETAIL_FIELDS);
pub fn field_groups() -> Vec<FieldGroup> { vec![FieldGroup::new("clay.detail", &DETAIL_FIELDS).named()] }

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
    let bad = |path: String, message: String, received: Option<Value>, allowed: Value| err("recipe.invalidField", rid, path, message, received, allowed);
    let mut out = vec![];
    for (name, v) in all.as_object().ok_or_else(|| bad("/clay/detail".into(), "clay.detail is an object".into(), Some(all.clone()), serde_json::json!({"type":"object"})))? {
        let root = format!("/clay/detail/{}", gb_core::diagnostic::pointer(name));
        if !v.is_object() { return Err(bad(root, "a place with finer clay is an object".into(), Some(v.clone()), serde_json::json!({"type":"object"}))); }
        unknown(v, &KEYS, &root, rid, "a place with finer clay")?;
        if v.get("voxel").is_none() { return Err(bad(format!("{root}/voxel"), "finer clay needs a voxel".into(), None, serde_json::json!({"type":"number","exclusiveMaximum":scene.voxel}))); }
        let voxel = number(v, "voxel", &root, name, 0.0, 1e-6, 10.0)?;
        let least = scene.voxel / (1u32 << MOST_LEVELS) as f64;
        if voxel >= scene.voxel { return Err(bad(format!("{root}/voxel"), format!("{voxel} is no finer than clay.voxel, {}", scene.voxel), Some(serde_json::json!(voxel)), serde_json::json!({"type":"number","exclusiveMaximum":scene.voxel}))); }
        if voxel < 0.999 * least { return Err(bad(format!("{root}/voxel"), format!("{voxel} is more than {} times as fine as clay.voxel, {}", 1 << MOST_LEVELS, scene.voxel), Some(serde_json::json!(voxel)), serde_json::json!({"type":"number","minimum":0.999*least}))); }
        let levels = ((scene.voxel / voxel).log2() - 1e-3).ceil().max(1.0) as u32;
        let margin = number(v, "margin", &root, name, 2.0 * scene.voxel, 0.0, 10.0)?;
        let (mut regions, mut boxes) = (vec![], vec![]);
        match (v.get("on"), v.get("mask")) {
            (Some(on), None) => {
                if let Some(k) = ["frame", "radius", "pair"].iter().find(|k| v.get(**k).is_some()) {
                    return Err(bad(format!("{root}/{k}"), format!("{k} does nothing without a mask"), v.get(*k).cloned(), serde_json::json!({"not":{}})));
                }
                for (i, w) in on.as_array().cloned().unwrap_or_else(|| vec![on.clone()]).iter().enumerate() {
                    let raw=w;
                    let w = w.as_str().unwrap_or("");
                    let at = if on.is_array() { format!("{root}/on/{i}") } else { format!("{root}/on") };
                    let found: Vec<u32> = (0..scene.regions.len()).filter(|&r| { let r = &scene.regions[r]; r == w || r.strip_suffix("_L").or_else(|| r.strip_suffix("_R")) == Some(w) }).map(|r| r as u32).collect();
                    if found.is_empty() { return Err(bad(at, format!("no region {w:?}"), Some(raw.clone()), serde_json::json!({"enum":scene.regions}))); }
                    let had = boxes.len();
                    for r in found {
                        let shapes = scene.primitives.iter().zip(scene.prim_region).filter(|(q, x)| **x == r && !q.subtract).map(|(q, _)| Bounds::padded(q.bounds.min, q.bounds.max, margin));
                        if let Some(b) = shapes.reduce(around) { regions.push(r); boxes.push(b); }
                    }
                    if boxes.len() == had { return Err(bad(at, format!("{w} has no clay"), Some(serde_json::json!(w)), serde_json::json!({"description":"region has clay"}))); }
                }
            }
            (None, Some(m)) => {
                let radius = number(v, "radius", &root, name, 2.0 * scene.voxel, 1e-6, 10.0)?;
                for suffix in if v["pair"] == true { vec!["_L", "_R"] } else { vec![""] } {
                    crate::sculpt::paired_frame(v.get("frame"), &format!("{root}/frame"), name, suffix)?;
                    let (f, _) = frame(scene, v.get("frame"), &format!("{root}/frame"), name, suffix)?;
                    let m = mask(scene, m, &f, radius, margin, &format!("{root}/mask"), name, suffix)?;
                    let b = m.bounds().ok_or_else(|| bad(format!("{root}/mask"), "this mask goes on without end".into(), v.get("mask").cloned(), serde_json::json!({"description":"bounded mask"})))?;
                    boxes.push(Bounds::padded(b.min, b.max, margin));
                }
            }
            (Some(_), Some(_)) => return Err(bad(format!("{root}/mask"), "a place is given by on or by mask, not both".into(), v.get("mask").cloned(), serde_json::json!({"not":{}}))),
            (None, None) => return Err(bad(root, "this doesn't say where the finer clay is".into(), Some(v.clone()), crate::sculpt::one_of_fields(&["on","mask"]))),
        }
        out.push(Place { name: name.clone(), regions, boxes, levels });
    }
    Ok(out)
}

fn around(a: Bounds, b: Bounds) -> Bounds { Bounds { min: [0, 1, 2].map(|k| a.min[k].min(b.min[k])), max: [0, 1, 2].map(|k| a.max[k].max(b.max[k])) } }

fn both(a: &Bounds, b: &Bounds) -> Bounds { Bounds { min: [0, 1, 2].map(|k| a.min[k].max(b.min[k])), max: [0, 1, 2].map(|k| a.max[k].min(b.max[k])) } }

/// Where the clay in `b` can be once it is sculpted.
fn carried(b: Bounds, ops: &[&gb_clay::sculpt::Op]) -> Bounds {
    ops.iter().fold(b, |b, op| {
        let (Some(own), reach) = (op.bounds(), op.reach(&b)) else { return b };
        let to = both(&own, &Bounds::padded(b.min, b.max, reach));
        if reach > 0.0 && !to.is_empty() { around(b, to) } else { b }
    })
}

/// What to make finer in a field of these shapes. A place is cut to where it has clay. A
/// part's place goes with its clay when sculpting moves that out; a mask's stays where it is.
pub fn within(places: &[Place], prims: &[Prim], regions: &[u32], ops: &[&gb_clay::sculpt::Op]) -> Vec<Detail> {
    places.iter().flat_map(|p| p.boxes.iter().enumerate().filter_map(|(i, b)| {
        if p.regions.get(i).is_some_and(|r| !regions.contains(r)) { return None; }
        let shapes = prims.iter().filter(|q| !q.subtract).map(|q| Bounds::padded(q.bounds.min, q.bounds.max, q.blend));
        // A mask can lie where there is no clay until sculpting brings some.
        let bounds = if p.regions.is_empty() { shapes.map(|c| both(&carried(c, ops), b)).filter(|c| !c.is_empty()).reduce(around)? }
            else { carried(shapes.map(|c| both(&c, b)).filter(|c| !c.is_empty()).reduce(around)?, ops) };
        Some(Detail { name: p.name.clone(), bounds, levels: p.levels })
    })).collect()
}

/// The size of the clay that a shape is made in, where `voxel` is the rest's.
pub fn size(places: &[Place], q: &Prim, region: u32, voxel: f64) -> f64 {
    let holds = |b: &Bounds| (0..3).all(|k| b.min[k] <= q.bounds.min[k] && q.bounds.max[k] <= b.max[k]);
    let levels = places.iter().filter(|p| if p.regions.is_empty() { p.boxes.iter().any(holds) } else { p.regions.contains(&region) }).map(|p| p.levels).max().unwrap_or(0);
    voxel / (1u32 << levels) as f64
}

/// One pass of blending each vertex with its neighbours, which reaches as far over finer
/// clay as over the rest. A blend spreads as the square of its step, so skin whose cells were
/// halved once takes 4 steps for each one elsewhere, and the skin round it waits. `step` gives
/// a vertex's next value from everyone's now, and is told how many steps make up its pass.
pub(crate) fn pass<T: Clone + Send + Sync>(levels: &[u8], now: &mut [T], step: impl Fn(usize, &[T], u32) -> T + Sync) {
    use rayon::prelude::*;
    let most = levels.iter().copied().max().unwrap_or(0);
    let on = |level: u8| -> Vec<usize> { (0..now.len()).filter(|&v| levels.get(v).copied().unwrap_or(0) == level).collect() };
    let groups: Vec<Vec<usize>> = (0..=most).map(on).collect();
    let next = |group: &[usize], level: usize, now: &[T]| -> Vec<T> { group.par_iter().map(|&v| step(v, now, 1 << (2 * level))).collect() };
    let coarse = next(&groups[0], 0, now);
    for turn in 0..1usize << (2 * most) {
        let due: Vec<(usize, Vec<T>)> = (1..groups.len()).filter(|l| turn % (1 << (2 * (most as usize - l))) == 0).map(|l| (l, next(&groups[l], l, now))).collect();
        for (l, new) in due { for (&v, x) in groups[l].iter().zip(new) { now[v] = x; } }
    }
    for (&v, x) in groups[0].iter().zip(coarse) { now[v] = x; }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blend_reaches_as_far_over_finer_skin() {
        // A step in the middle of a line, and points at cells of 1, 1/2 or 1/4.
        let width = |level: u8| {
            let h = 1.0 / (1 << level) as f64;
            let n = (40.0 / h) as usize;
            let mut x: Vec<f64> = (0..n).map(|i| if i < n / 2 { 0.0 } else { 1.0 }).collect();
            for _ in 0..12 { pass(&vec![level; n], &mut x, |v, x, _| if v == 0 || v + 1 == n { x[v] } else { 0.5 * x[v] + 0.25 * (x[v - 1] + x[v + 1]) }); }
            x.iter().filter(|w| (0.1..0.9).contains(*w)).count() as f64 * h
        };
        let plain = width(0);
        for level in [1, 2] { assert!((width(level) / plain - 1.0).abs() < 0.2, "{plain} {}", width(level)); }
    }
}
