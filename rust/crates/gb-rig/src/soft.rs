//! `soft`: skin that gives way where another part presses it, such as a belly
//! under a flipper or a flank under a folded leg.
//!
//! ```json
//! "soft": {"belly": {"by": ["fin"], "depth": 0.05}}
//! ```
//!
//! Here is only what doesn't change in a clip: which skin gives, how far and which way.
//! `gb_motion::soft` works out how a finished clip presses it, and gives the clip a few
//! shapes that show it: `soft_NAME_1` and on.
use crate::asset::Asset;
use crate::sculpt::{err, frame, mask, number, protect, unknown, Scene};
use anyhow::Result;
use gb_clay::sculpt::Mask;
use gb_core::{bvh::Bvh, json, math::*};
use rayon::prelude::*;
use serde_json::{json, Value};

pub const KEYS: [&str; 15] = ["by", "depth", "mask", "frame", "radius", "falloff", "protect", "edge", "spread", "bulge", "ease", "release", "shapes", "pair", "note"];
/// More than this share of the way through to the other side would fold the skin.
const MOST: f64 = 0.4;
#[derive(Clone)]
pub struct Soft {
    /// Its name in the recipe, with the side of a pair.
    pub name: String,
    /// The name without the side.
    pub id: String,
    /// The regions that press it.
    pub by: Vec<u32>,
    pub mask: Mask,
    pub falloff: f64,
    pub firm: Vec<(Mask, f64)>,
    pub depth: f64,
    /// How far beyond what presses it the skin is drawn in.
    /// Which of `edge` and `spread` the recipe gives. The others are sized to the body.
    pub given: [bool; 2],
    pub edge: f64,
    /// How far what is pressed in may move along the skin.
    pub spread: f64,
    /// How much of it comes out beside.
    pub bulge: f64,
    /// Seconds before it is touched that a dent may begin.
    pub ease: f64,
    /// The most shapes it may have, over all clips built together.
    pub shapes: usize,
    /// Seconds in which most of a dent fills again.
    pub release: f64,
    /// Its places on the finished skin.
    pub skin: std::sync::Arc<Vec<Place>>,
    /// For each vertex past the clay, the clay's own that it goes with.
    pub carried: std::sync::Arc<Vec<Option<usize>>>,
}

/// A vertex of soft skin.
pub struct Place {
    pub vertex: usize,
    /// Which way it goes out, at rest and without the small bumps.
    pub out: V3,
    /// The furthest it can be pressed in, and can swell.
    pub deep: f64,
    pub swell: f64,
    /// The skin around it that is its own.
    pub area: f64,
    /// The places that share an edge with it.
    pub near: Vec<u32>,
}

/// An edge of this share of the depth, or of the most that the body could give, is coarse enough to be smoothed a step at a time.
const STEP: f64 = 0.3;

pub fn resolve(recipe: &Value, scene: &Scene) -> Result<Vec<Soft>> {
    let Some(all) = recipe.get("soft") else { return Ok(vec![]) };
    let rid = json::s(recipe, "name").unwrap_or("recipe");
    let bad = |path: String, message: &str, fix: &str| err("recipe.invalidField", rid, path, message.into(), fix);
    let example = "Write {\"NAME\": {\"by\": [\"PART\"], \"depth\": 0.04}}";
    let mut out = vec![];
    for (name, v) in all.as_object().ok_or_else(|| bad("/soft".into(), "soft is an object", example))? {
        let root = format!("/soft/{}", gb_core::diagnostic::pointer(name));
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') { return Err(bad(root, "its name is letters, digits and _", "Rename it")); }
        if !v.is_object() { return Err(bad(root, "each is an object", example)); }
        unknown(v, &KEYS, &root, rid, "soft skin")?;
        let n = |key: &str, default: f64, lo: f64, hi: f64| number(v, key, &root, name, default, lo, hi);
        if v.get("depth").is_none() { return Err(bad(format!("{root}/depth"), "soft skin needs a depth: how far it can be pressed in", "Add depth, in recipe units")); }
        let depth = n("depth", 0.0, 1e-6, 10.0)?;
        let names: Vec<&str> = v["by"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        if names.is_empty() || v["by"].as_array().is_some_and(|a| a.len() != names.len()) { return Err(bad(format!("{root}/by"), "say what presses it", "Write by: [\"PART\"], with the uid of each limb or part. Without _L or _R, both sides count")); }
        let mut by = vec![];
        for (i, p) in names.iter().enumerate() {
            let found: Vec<u32> = scene.regions.iter().enumerate().filter(|(_, r)| r == p || r.strip_suffix("_L").or_else(|| r.strip_suffix("_R")) == Some(p)).map(|(k, _)| k as u32).collect();
            if found.is_empty() { return Err(err("recipe.invalidField", rid, format!("{root}/by/{i}"), format!("no part {p:?}"), &format!("Name one of: {}", scene.regions.join(", ")))); }
            by.extend(found);
        }
        let edge = n("edge", 3.0 * depth, 1e-6, 10.0)?;
        if edge < 0.75 * depth { return Err(err("recipe.invalidField", rid, format!("{root}/edge"), format!("an edge of {edge} would fold skin that is pressed in by {depth}"), &format!("Use at least {:.4}, or a smaller depth", 0.75 * depth))); }
        let spread = n("spread", 2.0 * edge, 1e-6, 10.0)?;
        let radius = n("radius", 2.0 * scene.voxel, 1e-6, 10.0)?;
        let falloff = n("falloff", (6.0 * scene.voxel).max(2.0 * depth), 1e-6, 10.0)?;
        let firm = protect(scene, v, &root, name)?;
        let whole = json!({"region": "body"});
        for suffix in if v["pair"] == true { vec!["_L", "_R"] } else { vec![""] } {
            let (f, _) = frame(scene, v.get("frame"), &format!("{root}/frame"), name, suffix)?;
            let mask = mask(scene, v.get("mask").unwrap_or(&whole), &f, radius, falloff + 2.0 * scene.voxel, &format!("{root}/mask"), name, suffix)?;
            out.push(Soft { name: format!("{name}{suffix}"), id: name.clone(), by: by.clone(), mask, falloff, firm: firm.clone(), depth, given: ["edge", "spread"].map(|k| !v[k].is_null()), edge, spread,
                bulge: n("bulge", 1.0, 0.0, 1.0)?, release: n("release", 0.1, 0.0, 10.0)?, ease: n("ease", 0.07, 0.0, 1.0)?, shapes: n("shapes", 24.0, 1.0, 128.0)? as usize, skin: Default::default(), carried: Default::default() });
        }
    }
    // Skin over bone is firm whoever presses it.
    let firm: Vec<_> = out.iter().flat_map(|s: &Soft| s.firm.clone()).collect();
    for s in &mut out { s.firm = firm.clone(); }
    Ok(out)
}

/// Find the places of each on the finished skin, after any cage.
pub(crate) fn apply(asset: &mut Asset) -> Result<()> {
    for i in 0..asset.layout.soft.len() {
        if let Some(s) = asset.layout.shapes.iter().find(|s| s.name.starts_with("soft_")) {
            return Err(err("recipe.invalidField", &s.name, format!("/shapes/{}", s.name), "names that start with soft_ belong to soft skin".into(), "Rename the shape"));
        }
        let mut soft = asset.layout.soft[i].clone();
        size(asset, &mut soft);
        let (skin, carried, row) = places(asset, &soft)?;
        asset.layout.soft[i] = soft;
        asset.layout.soft[i].skin = skin.into();
        asset.layout.soft[i].carried = carried.into();
        if asset.report["soft"].is_null() { asset.report["soft"] = json!([]); }
        asset.report["soft"].as_array_mut().unwrap().push(row);
    }
    Ok(())
}

/// A deep dent in a small body would draw in all of it, so by default it goes no wider than a
/// share of how thick the body is.
fn size(asset: &Asset, soft: &mut Soft) {
    if let (false, Some(t)) = (soft.given[0], thick(asset, soft)) { soft.edge = soft.edge.min((MOST * t).max(1.5 * soft.depth)); }
    if !soft.given[1] { soft.spread = 2.0 * soft.edge; }
}

/// How far it is through to the other side of the body, at the middle one of many places.
fn thick(asset: &Asset, soft: &Soft) -> Option<f64> {
    let clay = asset.mesh_start.first().copied().unwrap_or(asset.vertex_count());
    let faces: Vec<u32> = asset.indices.chunks_exact(3).filter(|f| (f[0] as usize) < clay).flatten().copied().collect();
    let tree = Bvh::new(&asset.positions[..3 * clay], &faces);
    let step = (clay / 4096).max(1);
    let mut thick: Vec<f64> = (0..clay).into_par_iter().step_by(step).filter(|&v| !soft.by.contains(&asset.region[v]) && crate::pads::share(asset, v, &soft.mask, soft.falloff, 0.0, &soft.firm) > 0.3).filter_map(|v| {
        let [at, n] = [&asset.positions, &asset.normals].map(|x| [0, 1, 2].map(|k| x[3 * v + k] as f64));
        tree.raycast(add(at, scale(n, -0.05 * soft.depth)), scale(n, -1.0), 0.0, f64::INFINITY).map(|h| h.t)
    }).collect();
    thick.sort_by(f64::total_cmp);
    thick.get(thick.len() / 2).copied()
}

fn places(asset: &Asset, soft: &Soft) -> Result<(Vec<Place>, Vec<Option<usize>>, Value)> {
    let n = asset.vertex_count();
    let at = |v: usize| [0, 1, 2].map(|k| asset.positions[3 * v + k] as f64);
    let path = format!("/soft/{}", soft.id);
    let clay = asset.mesh_start.first().copied().unwrap_or(n);
    // What presses it isn't part of it, even where the mask covers both.
    let own = |v: usize| !soft.by.contains(&asset.region[v]);
    let share = |v: usize, more: f64| if own(v) { crate::pads::share(asset, v, &soft.mask, soft.falloff, more, &soft.firm) } else { 0.0 };
    // It may swell a little further out than it can be pressed.
    let (on, swells): (Vec<f64>, Vec<f64>) = (0..clay).into_par_iter().map(|v| (share(v, 0.0), share(v, 0.5 * soft.spread))).unzip();
    // What is firm gives nothing, but what goes into it has to be told all the same.
    let covers: Vec<bool> = if soft.firm.is_empty() { vec![false; clay] } else { (0..clay).into_par_iter().map(|v| own(v) && crate::pads::share(asset, v, &soft.mask, soft.falloff, 0.0, &[]) > 0.3).collect() };
    let core: Vec<usize> = (0..clay).filter(|&v| on[v] > 0.3).collect();
    if core.len() < 3 { return Err(err("soft.missesSkin", &soft.name, if covers.contains(&true) { format!("{path}/protect") } else { format!("{path}/mask") }, if covers.contains(&true) { "all of its skin is protected" } else { "the mask misses the skin" }.into(), if covers.contains(&true) { "Protect less. What one area protects is firm for all of them" } else { "Move the mask onto the surface, or raise its radius" })); }
    let close = reached(asset, soft, &core);
    let some: Vec<usize> = (0..clay).filter(|&v| (on[v] > 0.0 || swells[v] > 0.0 || covers[v]) && close(at(v))).collect();
    let near = neighbours(asset, clay);
    let mut area = vec![0.0; clay];
    let clay_faces: Vec<u32> = asset.indices.chunks_exact(3).filter(|f| (f[0] as usize) < clay).flatten().copied().collect();
    for f in clay_faces.chunks_exact(3) { let [a, b, c] = [f[0], f[1], f[2]].map(|v| at(v as usize)); let s = len(cross(sub(b, a), sub(c, a))) / 6.0; for v in f { area[*v as usize] += s; } }
    let mut index = vec![u32::MAX; clay];
    for (i, v) in some.iter().enumerate() { index[*v] = i as u32; }
    let mut skin: Vec<Place> = some.iter().map(|&v| Place { vertex: v, out: [0, 1, 2].map(|k| asset.normals[3 * v + k] as f64), deep: 0.0, swell: 0.0, area: area[v], near: near[v].iter().map(|u| index[*u as usize]).filter(|u| *u != u32::MAX).collect() }).collect();
    // Which way is out is smoothed as far over fine clay as over coarse, or a crease in fine
    // clay would send its places every way. `pass` takes four steps for each halving of a cell.
    let coarse = STEP * thick(asset, soft).map_or(soft.depth, |t| soft.depth.min(MOST * t));
    let fine: Vec<u8> = skin.par_iter().map(|p| {
        let step = p.near.iter().map(|u| len(sub(at(some[*u as usize]), at(p.vertex)))).sum::<f64>() / p.near.len().max(1) as f64;
        if step > 0.0 { (coarse / step).log2().round().clamp(0.0, 3.0) as u8 } else { 0 }
    }).collect();
    let mut out: Vec<V3> = skin.iter().map(|p| p.out).collect();
    for _ in 0..8 { crate::detail::pass(&fine, &mut out, |i, x, _| norm(skin[i].near.iter().fold(x[i], |s, u| add(s, x[*u as usize])))); }
    // How far it is to the other side. No more than a share of that can be pressed in.
    let tree = Bvh::new(&asset.positions[..3 * clay], &clay_faces);
    let tiny = 0.05 * soft.depth;
    let far = 2.0 * soft.depth / MOST;
    let mut thick: Vec<f64> = some.par_iter().zip(&out).map(|(v, o)| tree.raycast(add(at(*v), scale(*o, -tiny)), scale(*o, -1.0), 0.0, far).map_or(far, |h| h.t + tiny)).collect();
    let mut sorted: Vec<f64> = some.iter().zip(&thick).filter(|(v, _)| on[**v] > 0.3).map(|x| *x.1).collect();
    sorted.sort_by(f64::total_cmp);
    let thickest = sorted.get(sorted.len() * 9 / 10).copied().unwrap_or(0.0);
    if soft.depth > MOST * thickest {
        return Err(err("soft.tooDeep", &soft.name, format!("{path}/depth"), format!("a depth of {} is most of the way through what is there, which is {thickest:.4} thick", soft.depth), &format!("Lower depth to {:.4} or less", MOST * thickest)));
    }
    for _ in 0..8 { crate::detail::pass(&fine, &mut thick, |i, x, _| skin[i].near.iter().fold(x[i], |s, u| s + x[*u as usize]) / (1 + skin[i].near.len()) as f64); }
    for (i, p) in skin.iter_mut().enumerate() {
        let most = soft.depth.min(MOST * thick[i]);
        (p.out, p.deep, p.swell) = (out[i], most * on[p.vertex], most * swells[p.vertex]);
    }
    // A plate or a scale goes where the clay under it does.
    let under = crate::pads::carried(asset, &some, clay, soft.edge, &|v| own(v));
    let (all, thin) = skin.iter().filter(|p| on[p.vertex] > 0.3).fold((0.0, 0.0), |s, p| (s.0 + p.area, s.1 + if p.deep < 0.95 * soft.depth * on[p.vertex] { p.area } else { 0.0 }));
    let mut row = json!({"name": soft.name, "vertices": skin.iter().filter(|p| p.deep > 0.0).count(), "area": round_dp(all, 4)});
    if thin > 0.01 * all { row["thin"] = json!({"share": round_dp(thin / all, 3), "depth": round_dp(MOST * thick.iter().copied().fold(f64::INFINITY, f64::min), 4)}); }
    Ok((skin, under, row))
}

/// Whether what presses the skin can get to a place: no further from where it joins than it
/// is long. One that joins it nowhere could come from anywhere.
fn reached(asset: &Asset, soft: &Soft, core: &[usize]) -> impl Fn(V3) -> bool {
    let at = |v: u32| [0, 1, 2].map(|k| asset.positions[3 * v as usize + k] as f64);
    let region = |v: u32| asset.region[v as usize];
    let home: std::collections::BTreeSet<u32> = core.iter().map(|v| asset.region[*v]).collect();
    let limbs: Option<Vec<(V3, f64)>> = soft.by.iter().map(|by| {
        let ring: Vec<V3> = asset.indices.chunks_exact(3).filter(|f| f.iter().any(|v| region(*v) == *by) && f.iter().any(|v| home.contains(&region(*v)))).flatten().map(|v| at(*v)).collect();
        if ring.is_empty() { return None; }
        let middle = scale(ring.iter().fold([0.0; 3], |s, p| add(s, *p)), 1.0 / ring.len() as f64);
        let far = (0..asset.vertex_count() as u32).filter(|v| region(*v) == *by).map(|v| len(sub(at(v), middle))).fold(0.0, f64::max);
        Some((middle, far + soft.edge + soft.spread))
    }).collect();
    move |p| limbs.as_ref().is_none_or(|l| l.iter().any(|(m, far)| len(sub(p, *m)) < *far))
}

/// The vertices that share an edge with each.
fn neighbours(asset: &Asset, clay: usize) -> Vec<Vec<u32>> {
    let mut near = vec![vec![]; clay];
    for f in asset.indices.chunks_exact(3).filter(|f| (f[0] as usize) < clay) {
        for k in 0..3 { let (a, b) = (f[k], f[(k + 1) % 3]); near[a as usize].push(b); near[b as usize].push(a); }
    }
    for n in &mut near { n.sort_unstable(); n.dedup(); }
    near
}
