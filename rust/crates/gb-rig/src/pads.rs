//! `pads`: skin that carries the body's weight, such as a belly or a flank.
//!
//! ```json
//! "pads": {"belly": {"depth": 0.05}}
//! ```
//!
//! A pad is a row of shapes along the body, `pad_NAME_1` and on. Each lifts the
//! skin that is less than `depth` above the lowest skin there up to that height,
//! and moves the skin beside it out to make room. So a shape that is on by `u`
//! raises the lowest skin by `u * depth` and leaves nothing below it.
//! `gb_motion::pads` turns them on where a finished clip presses the pad into
//! the ground.
use crate::asset::{turned, Asset, Shape};
use crate::sculpt::{err, frame, mask, number, protect, unknown, Scene};
use anyhow::Result;
use gb_clay::sculpt::{weight, Mask};
use gb_core::{json, math::*};
use rayon::prelude::*;
use serde_json::{json, Value};

use gb_core::field_fact::{keys, FieldFact, FieldGroup};

const FIELDS: [FieldFact; 11] = [
    FieldFact::new("depth", "Required maximum compression, recipe units 1e-6..10; refuses >0.4 of measured pad thickness."),
    FieldFact::new("mask", "Optional spatial mask; default {region:body}. Must cover at least three core clay vertices."),
    FieldFact::new("frame", "Optional joint/station/socket anchor for local coordinates. Omitted means origin zero and world axes; pair reflects local X on right."),
    FieldFact::new("radius", "Fallback mask radius, recipe units 1e-6..10; default 2 voxels."),
    FieldFact::new("falloff", "Mask fade distance, recipe units 1e-6..10; default max(6 voxels,2*depth)."),
    FieldFact::new("protect", "Optional protected zones, shared sculpt protection grammar."),
    FieldFact::new("bulge", "Unitless amount of flattened volume pushed beside pad, 0..2; default 1."),
    FieldFact::new("count", "Integer morph targets along pad, 1..16; default 4."),
    FieldFact::with_example("down", "Nonzero rest direction facing ground, normalized; default [0,-1,0]. Right pair flips X.", "[0,-1,0]"),
    FieldFact::new("pair", "Literal true resolves paired _L/_R copies with mirrored frame; otherwise one."),
    FieldFact::new("note", "Optional metadata, unused."),
];
pub const KEYS: [&str; 11] = keys(&FIELDS);
pub(crate) fn field_groups() -> Vec<FieldGroup> {
    vec![FieldGroup::new("pads", &FIELDS).named()]
}
/// A pad deeper than this share of the skin it is on would fold it.
const MOST: f64 = 0.4;
/// Skin that is more than this much a part of the pad carries weight. Where the
/// pad fades out, such as the root of a leg, it holds nothing up.
pub const BEARS: f64 = 0.9;

#[derive(Clone)]
pub struct Pad {
    /// Its name in the recipe, with the side of a pair.
    pub name: String,
    /// The name without the side, as a clip gives it.
    pub id: String,
    pub mask: Mask,
    pub falloff: f64,
    pub firm: Vec<(Mask, f64)>,
    pub depth: f64,
    /// How much of the flattened volume comes out beside it.
    pub bulge: f64,
    /// Shapes along the body.
    pub count: usize,
    /// The way it faces the ground at rest.
    pub down: V3,
}

pub fn resolve(recipe: &Value, scene: &Scene) -> Result<Vec<Pad>> {
    let Some(all) = recipe.get("pads") else { return Ok(vec![]) };
    let rid = json::s(recipe, "name").unwrap_or("recipe");
    let bad = |path: String, message: &str, received: Option<Value>, allowed: Value| err("recipe.invalidField", rid, path, message.into(), received, allowed);
    let mut out = vec![];
    for (name, v) in all.as_object().ok_or_else(|| bad("/pads".into(), "pads is an object", Some(all.clone()), serde_json::json!({"type":"object"})))? {
        let root = format!("/pads/{}", gb_core::diagnostic::pointer(name));
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') { return Err(bad(root, "a pad's name is letters, digits and _", Some(serde_json::json!(name)), serde_json::json!({"type":"string","pattern":"^[A-Za-z0-9_]+$"}))); }
        if !v.is_object() { return Err(bad(root, "a pad is an object", Some(v.clone()), serde_json::json!({"type":"object"}))); }
        unknown(v, &KEYS, &root, rid, "a pad")?;
        let n = |key: &str, default: f64, lo: f64, hi: f64| number(v, key, &root, name, default, lo, hi);
        if v.get("depth").is_none() { return Err(bad(format!("{root}/depth"), "a pad needs a depth: how far its skin can be pressed in", None, serde_json::json!({"type":"number","minimum":1e-6,"maximum":10.0}))); }
        let depth = n("depth", 0.0, 1e-6, 10.0)?;
        let radius = n("radius", 2.0 * scene.voxel, 1e-6, 10.0)?;
        let falloff = n("falloff", (6.0 * scene.voxel).max(2.0 * depth), 1e-6, 10.0)?;
        let count = n("count", 4.0, 1.0, 16.0)?;
        if count.fract() != 0.0 { return Err(bad(format!("{root}/count"), "count is a whole number", Some(serde_json::json!(count)), serde_json::json!({"type":"integer","minimum":1,"maximum":16}))); }
        let down = match v.get("down") { None => [0.0, -1.0, 0.0], Some(d) => json::v3(d).filter(|d| len(*d) > 1e-9).map(norm)
            .ok_or_else(|| bad(format!("{root}/down"), "down is a direction", v.get("down").cloned(), serde_json::json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"},"description":"nonzero direction"})))? };
        let firm = protect(scene, v, &root, name)?;
        let whole = json!({"region": "body"});
        for suffix in if v["pair"] == true { vec!["_L", "_R"] } else { vec![""] } {
            crate::sculpt::paired_frame(v.get("frame"), &format!("{root}/frame"), name, suffix)?;
            let (f, _) = frame(scene, v.get("frame"), &format!("{root}/frame"), name, suffix)?;
            let mask = mask(scene, v.get("mask").unwrap_or(&whole), &f, radius, falloff + 2.0 * scene.voxel, &format!("{root}/mask"), name, suffix)?;
            let down = if suffix == "_R" { [-down[0], down[1], down[2]] } else { down };
            out.push(Pad { name: format!("{name}{suffix}"), id: name.clone(), mask, falloff, firm: firm.clone(), depth, down, count: count as usize, bulge: n("bulge", 1.0, 0.0, 2.0)? });
        }
    }
    Ok(out)
}

impl Pad {
    /// How much a vertex is part of the pad, 0 to 1.
    pub fn share(&self, asset: &Asset, v: usize) -> f64 {
        share(asset, v, &self.mask, self.falloff, 0.0, &self.firm)
    }
}

/// How much a vertex is part of a mask grown by `more`, less what is `firm`.
pub(crate) fn share(asset: &Asset, v: usize, mask: &Mask, falloff: f64, more: f64, firm: &[(Mask, f64)]) -> f64 {
    // Masks are read where the skin was before the cages.
    let p = asset.rests.get(v).copied().unwrap_or_else(|| { let p = [0, 1, 2].map(|k| asset.positions[3 * v + k] as f64); [p[0], p[1] - asset.ground, p[2]] });
    firm.iter().fold(weight(mask.distance(p) - more, falloff), |x, (zone, edge)| x * (1.0 - weight(zone.distance(p), *edge)))
}

/// For each vertex past the clay, the one of these that it goes with: the nearest, if the
/// same bones move both.
pub(crate) fn carried(asset: &Asset, moving: &[usize], clay: usize, near: f64, own: &(dyn Fn(usize) -> bool + Sync)) -> Vec<Option<usize>> {
    let at = |v: usize| [0, 1, 2].map(|k| asset.positions[3 * v + k] as f64);
    let shared = |v: usize, u: usize| (0..4).flat_map(|k| (0..4).map(move |l| (4 * v + k, 4 * u + l))).filter(|(k, l)| asset.skin_index[*k] == asset.skin_index[*l]).map(|(k, l)| asset.skin_weight[k].min(asset.skin_weight[l])).sum::<f32>() > 0.5;
    (clay..asset.vertex_count()).into_par_iter().map(|v| {
        if !own(v) { return None; }
        let p = at(v);
        moving.iter().map(|&u| (len(sub(at(u), p)), u)).filter(|x| x.0 < near).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|x| shared(v, x.1)).map(|x| x.1)
    }).collect()
}

/// The shapes of each pad on a finished asset, in the order they run along the body.
pub fn shapes(asset: &Asset) -> Vec<(&Pad, std::ops::Range<usize>)> {
    if asset.shapes.is_empty() { return vec![]; }
    let mut at = crate::stretch::authored_target_count(asset);
    asset.layout.pads.iter().map(|p| { at += p.count; (p, at - p.count..at) }).collect()
}

/// Add each pad's shapes to the finished skin, after any cage.
pub(crate) fn apply(asset: &mut Asset) -> Result<()> {
    let pads = asset.layout.pads.clone();
    for pad in &pads {
        if let Some(s) = asset.layout.shapes.iter().find(|s| s.name.starts_with("pad_")) {
            return Err(err("recipe.invalidField", &s.name, format!("/shapes/{}", s.name), "names that start with pad_ belong to pads".into(), Some(serde_json::json!(s.name)), serde_json::json!({"type":"string","not":{"pattern":"^pad_"}})));
        }
        let (moves, row) = flatten(asset, pad)?;
        asset.shapes.extend(moves.into_iter().enumerate().map(|(k, moves)| {
            let normals = turned(&asset.positions, &moves, &asset.normals, &asset.indices);
            Shape { name: format!("pad_{}_{}", pad.name, k + 1), moves, normals }
        }).collect::<Vec<_>>());
        if asset.report["pads"].is_null() { asset.report["pads"] = json!([]); }
        asset.report["pads"].as_array_mut().unwrap().push(row);
    }
    Ok(())
}

/// The way places are spread furthest, level with the ground. It runs forward,
/// or else to the left.
pub fn longest(places: &[V3], up: V3) -> V3 {
    let a = norm(if up[1].abs() < 0.9 { cross([0.0, 1.0, 0.0], up) } else { cross([0.0, 0.0, 1.0], up) });
    let b = cross(up, a);
    let c = scale(places.iter().fold([0.0; 3], |c, p| add(c, *p)), 1.0 / places.len().max(1) as f64);
    let m = places.iter().fold([0.0; 3], |m, p| { let d = sub(*p, c); let (x, y) = (dot(d, a), dot(d, b)); [m[0] + x * x, m[1] + x * y, m[2] + y * y] });
    let turn = 0.5 * (2.0 * m[1]).atan2(m[0] - m[2]);
    let long = add(scale(a, turn.cos()), scale(b, turn.sin()));
    if long[2] + 1e-3 * long[0] < 0.0 { scale(long, -1.0) } else { long }
}

/// The skin across the body at one place along it.
#[derive(Clone, Copy)]
struct Slice { low: f64, middle: f64, half: f64 }

fn flatten(asset: &Asset, pad: &Pad) -> Result<(Vec<Vec<[f32; 3]>>, Value)> {
    let n = asset.vertex_count();
    let at = |v: usize| [0, 1, 2].map(|k| asset.positions[3 * v + k] as f64);
    let path = format!("/pads/{}", pad.id);
    let clay = asset.mesh_start.first().copied().unwrap_or(n);
    let on: Vec<f64> = (0..clay).into_par_iter().map(|v| pad.share(asset, v)).collect();
    let core: Vec<usize> = (0..clay).filter(|&v| on[v] > BEARS).collect();
    if core.len() < 3 { return Err(err("pads.missesSkin", &pad.name, path, "the mask misses the skin".into(), Some(serde_json::json!(core.len())), serde_json::json!({"type":"integer","minimum":3}))); }
    let up = scale(pad.down, -1.0);
    let tall = |v: usize| dot(at(v), up);
    let (lo, hi) = core.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &v| (a.min(tall(v)), b.max(tall(v))));
    if pad.depth > MOST * (hi - lo) {
        return Err(err("pads.tooDeep", &pad.name, format!("{path}/depth"), format!("a depth of {} is most of the skin's own thickness, {:.4}", pad.depth, hi - lo), Some(serde_json::json!(pad.depth)), serde_json::json!({"type":"number","maximum":MOST*(hi-lo)})));
    }
    let long = longest(&core.iter().map(|&v| at(v)).collect::<Vec<_>>(), up);
    let across = cross(up, long);
    let (from, to) = core.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &v| (a.min(dot(at(v), long)), b.max(dot(at(v), long))));
    let edge = {
        let (sum, k) = asset.indices.chunks_exact(3).step_by(16).fold((0.0, 0), |(s, k), t| (s + len(sub(at(t[0] as usize), at(t[1] as usize))), k + 1));
        sum / f64::from(k.max(1))
    };
    let slices = slices(&core, &|v| [dot(at(v), long), tall(v), dot(at(v), across)], from, to, pad.depth, edge);
    let slice = |s: f64| {
        let x = ((s - from) / (to - from).max(1e-9)).clamp(0.0, 1.0) * (slices.len() - 1) as f64;
        let i = (x as usize).min(slices.len().max(2) - 2);
        let (p, q) = (slices[i], slices[(i + 1).min(slices.len() - 1)]);
        let u = x - i as f64;
        Slice { low: p.low + (q.low - p.low) * u, middle: p.middle + (q.middle - p.middle) * u, half: p.half + (q.half - p.half) * u }
    };
    // What an arc of depth d and half width w loses is 4/3 d w. Skin over a height
    // of w above it takes that up when it moves out by up to 4/3 d on either side.
    let out = 4.0 / 3.0 * pad.depth * pad.bulge;
    let mut moves: Vec<V3> = (0..clay).into_par_iter().map(|v| {
        if on[v] == 0.0 { return [0.0; 3]; }
        let s = slice(dot(at(v), long));
        let h = tall(v) - s.low;
        let wide = out * (1.0 - smoothstep(pad.depth, pad.depth + s.half, h)) * ((dot(at(v), across) - s.middle) / s.half).clamp(-1.0, 1.0);
        scale(add(scale(up, (pad.depth - h).max(0.0)), scale(across, wide)), on[v])
    }).collect();
    // A plate or a scale goes where the clay under it does, if the same bones move both.
    let moving: Vec<usize> = (0..clay).filter(|&v| moves[v] != [0.0; 3]).collect();
    let pieces: Vec<V3> = carried(asset, &moving, clay, 2.0 * edge + pad.depth, &|_| true).iter().map(|u| u.map_or([0.0; 3], |u| moves[u])).collect();
    moves.extend(pieces);
    // Shared out between the shapes, so that together they are the whole.
    let step = (to - from).max(1e-9) / pad.count.max(2).saturating_sub(1) as f64;
    let shapes = (0..pad.count).map(|k| moves.par_iter().enumerate().map(|(v, m)| {
        if *m == [0.0; 3] { return [0.0; 3]; }
        let x = ((dot(at(v), long) - from) / step).clamp(0.0, (pad.count - 1) as f64);
        scale(*m, 1.0 - smoothstep(0.0, 1.0, (x - k as f64).abs())).map(|x| x as f32)
    }).collect()).collect();
    let row = json!({"name": pad.name, "vertices": moves.iter().filter(|m| **m != [0.0; 3]).count(), "shapes": pad.count, "along": long.map(|x| round_dp(x, 3)), "length": round_dp(to - from, 4)});
    Ok((shapes, row))
}

/// The lowest skin, and how wide it is `depth` above that, along the body.
/// `place` gives a vertex's distance along, up and across.
fn slices(core: &[usize], place: &dyn Fn(usize) -> V3, from: f64, to: f64, depth: f64, edge: f64) -> Vec<Slice> {
    let count = (((to - from) / (3.0 * edge).max(1e-9)) as usize).clamp(2, 64);
    let bin = |s: f64| (((s - from) / (to - from).max(1e-9) * count as f64) as usize).min(count - 1);
    let mut low = vec![f64::INFINITY; count];
    for &v in core { let p = place(v); let b = bin(p[0]); low[b] = low[b].min(p[1]); }
    let mut span = vec![(f64::INFINITY, f64::NEG_INFINITY); count];
    for &v in core { let p = place(v); let b = bin(p[0]); if p[1] < low[b] + depth { span[b] = (span[b].0.min(p[2]), span[b].1.max(p[2])); } }
    let rows: Vec<Option<Slice>> = low.iter().zip(&span).map(|(l, s)| l.is_finite().then(|| Slice { low: *l, middle: 0.5 * (s.0 + s.1), half: (0.5 * (s.1 - s.0)).max(edge) })).collect();
    // Averaged with the slices beside it, so that the shape has no steps.
    (0..count).map(|i| {
        let mut reach = 1;
        loop {
            let near: Vec<Slice> = rows[i.saturating_sub(reach)..(i + reach + 1).min(count)].iter().flatten().copied().collect();
            if near.is_empty() { reach += 1; continue; }
            let mean = |f: fn(&Slice) -> f64| near.iter().map(f).sum::<f64>() / near.len() as f64;
            break Slice { low: mean(|s| s.low), middle: mean(|s| s.middle), half: mean(|s| s.half) };
        }
    }).collect()
}
