//! `motion touch`: which parts of a creature touch in a clip, when, how deep and
//! where on each, from the exported file or straight from a recipe.
//!
//! Each reading comes from the posed skin at that moment, with the shapes that
//! are on then (see `gb_motion::touch`). The times are every key, the middle
//! between every two, every event, and more where parts are about to meet, let go
//! or are deepest. What happens between those times is not known.
use crate::motion_audit::{key_times, lod_skin, meters_per_unit};
use crate::motion_diagnose::{dot_at, polyline};
use anyhow::{bail, ensure, Context, Result};
use gb_core::{diagnostic::Diagnostic, json as j, math::*, Recipe};
use gb_motion::touch::{face_parts, lever, travels, Kind, Meant, Mesh, Pair, Patch, Posed, Reading, Spot};
use gb_render::{contact_sheet, render, scene::GlbAsset, video::Mp4Writer, Camera, Image, Options, RenderMesh};
use rayon::prelude::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, OnceLock};

pub mod balance;
pub mod clear;
pub mod fluid;
pub mod mend;
pub mod swing;
#[path = "touches/overlap_review.rs"]
pub(crate) mod overlap_review;

pub const USAGE: &str = "motion touch GLB|RECIPE [--list | --between A,B ...] [--clips a,b] [--from S] [--to S] [--lod N|all] [--recipe RECIPE] [--seat M] [--tolerance M] [--voxel V] [--like TOUCH.json] [--out DIR] [--video]. For multiple pairs, repeat --between A,B --between C,D";

/// No finer than this between two times, in seconds.
const STEP: f64 = 1.0 / 480.0;

#[derive(Default)]
pub struct Args {
    /// `A,B`, each a part, `bone:NAME`, or several joined by `+`.
    pub between: Vec<String>,
    pub clips: Option<Vec<String>>,
    pub from: Option<f64>,
    pub to: Option<f64>,
    /// None for the first, or every one.
    pub lod: Option<usize>,
    pub every_lod: bool,
    pub seat: Option<f64>,
    pub tolerance: Option<f64>,
    pub voxel: Option<f64>,
    pub video: bool,
}

/// What is measured: a file, or the clay of a recipe in metres.
enum From { File(GlbAsset), Clay(Box<gb_rig::Asset>, Vec<gb_motion::Clip>) }

struct Bone { name: String, parent: Option<usize> }

struct Shown {
    from: From,
    bones: Vec<Bone>,
    built: Built,
    /// Metres to a recipe unit.
    unit: f64,
}

/// What the recipe says of how the parts came to be, which no shape can tell.
#[derive(Default)]
struct Built {
    /// The rows, and how many pieces each has.
    rows: BTreeMap<String, usize>,
    /// The parts that were built onto each other, where it is known.
    onto: Option<HashSet<(String, String)>>,
    /// The bones a glide places, which are not joints to turn.
    carriers: HashSet<String>,
}

/// The rows of a recipe that isn't expanded yet, and how many pieces each has.
pub(crate) fn rows(recipe: &Recipe) -> BTreeMap<String, usize> { recipe.parts().iter().filter_map(|p| Some((j::s(p, "uid")?.to_string(), gb_core::row::count(p)?))).collect() }

/// The parts that were built onto each other, as numbers of `regions`.
pub(crate) fn onto(layout: &gb_rig::Layout, recipe: &Recipe) -> Vec<[usize; 2]> {
    let g = gb_rig::connect::region_graph(layout, recipe);
    (0..g.len()).flat_map(|a| (0..a).map(move |b| [b, a])).filter(|[b, a]| g[*a][*b]).collect()
}

/// One detail level of it.
struct Level {
    index: usize,
    name: String,
    mesh: Mesh,
    /// The part of each triangle, and the bone that moves most of it.
    part: Vec<u32>,
    own: Vec<u32>,
    parts: Vec<String>,
    /// The parts to go through one by one: a row of pieces is one.
    groups: Vec<(String, Vec<u32>)>,
    /// Which parts were built onto each other. The rest only came to overlap.
    onto: HashSet<(u32, u32)>,
    led: Vec<u32>,
    names: Vec<String>,
    joints: Vec<[usize; 4]>,
    weights: Vec<[f64; 4]>,
    digest: String,
}

/// The parts one by one, with the pieces of a row together: `scutes_12_L` is in
/// `scutes_L` if the recipe has a row called `scutes`. No other number says so.
fn grouped(parts: &[String], rows: &BTreeMap<String, usize>) -> Vec<(String, Vec<u32>)> {
    let mut out: Vec<(String, Vec<u32>)> = vec![];
    for (i, name) in parts.iter().enumerate() {
        let (base, side) = ["_L", "_R"].iter().find_map(|s| name.strip_suffix(s).map(|b| (b, *s))).unwrap_or((name, ""));
        let row = base.rsplit_once('_').filter(|(uid, n)| rows.get(*uid).is_some_and(|count| n.parse::<usize>().is_ok_and(|n| (1..=*count).contains(&n)))).map(|(uid, _)| format!("{uid}{side}"));
        let name = row.unwrap_or_else(|| name.clone());
        match out.iter_mut().find(|g| g.0 == name) { Some(g) => g.1.push(i as u32), None => out.push((name, vec![i as u32])) }
    }
    out
}

impl Shown {
    fn load(path: &Path, a: &Args) -> Result<(Shown, Option<Recipe>)> { Self::load_for(path, a, true) }

    fn load_for(path: &Path, a: &Args, bake_clips: bool) -> Result<(Shown, Option<Recipe>)> {
        let bytes = gb_core::asset_io::asset_or_recipe(path).with_context(|| path.display().to_string())?;
        if bytes.starts_with(b"glTF") {
            let glb=GlbAsset::load(&bytes).map_err(|e|anyhow::anyhow!("{}: {e:#}",path.display()))?.with_source(path);
            return Ok((Shown::from_file(glb)?, None));
        }
        ensure!(!a.every_lod && a.lod.unwrap_or(0) == 0, "a recipe has only its clay to measure. Build it, then give the GLB to measure a detail level");
        let recipe = Recipe::load(path)?;
        let whole = recipe.expanded()?.into_owned();
        let asset = gb_rig::assemble(&whole, &gb_rig::AssembleOptions { voxel: a.voxel, ..Default::default() })?;
        let clips = if bake_clips { gb_motion::build_clips(&asset, &whole, a.clips.as_deref())? } else { vec![] };
        Ok((Shown::clay(asset, clips, &whole, rows(&recipe))?, Some(recipe)))
    }

    fn from_file(glb: GlbAsset) -> Result<Shown> {
        let nodes = glb.glb.json["nodes"].as_array().cloned().unwrap_or_default();
        let mut bones: Vec<Bone> = nodes.iter().map(|n| Bone { name: n["name"].as_str().unwrap_or("").into(), parent: None }).collect();
        for (i, n) in nodes.iter().enumerate() { for c in n["children"].as_array().into_iter().flatten().filter_map(Value::as_u64) { if let Some(b) = bones.get_mut(c as usize) { b.parent = Some(i); } } }
        let extras = &glb.glb.json["scenes"][0]["extras"]["globberator"];
        // One detail level is one mesh, with what the creature wears or holds put
        // back into it. Any other mesh would be taken for another level.
        let meshes: Vec<String> = glb.mesh_nodes().into_iter().map(|n| n.1).collect();
        let level = |(i, n): (usize, &String)| n.rsplit_once("_LOD").is_some_and(|(_, k)| k == i.to_string());
        ensure!(meshes.len() < 2 || j::arr(extras, "lods").len() == meshes.len() || meshes.iter().enumerate().all(level),
            "the file has {} meshes, {}, and doesn't say that they are detail levels of one thing, so what touches between them can't be told. Join them into one mesh, or name them NAME_LOD0, NAME_LOD1 and so on if they are levels", meshes.len(), meshes.join(", "));
        let names: Vec<&str> = j::arr(extras, "regions").iter().map(|r| r.as_str().unwrap_or("")).collect();
        let built = Built {
            carriers: extras["glides"].as_object().into_iter().flatten().filter_map(|(_, g)| g["carriedBy"].as_str().map(String::from)).collect(),
            rows: extras["rows"].as_object().into_iter().flatten().filter_map(|(k, n)| Some((k.clone(), n.as_u64()? as usize))).collect(),
            onto: extras["builtOnto"].as_array().map(|a| a.iter().filter_map(|p| { let of = |k: usize| names.get(p[k].as_u64()? as usize).map(|n| n.to_string()); Some((of(0)?, of(1)?)) }).collect()),
        };
        Ok(Shown { unit: meters_per_unit(&glb), built, from: From::File(glb), bones })
    }

    /// The clay of an expanded recipe and its clips, in metres.
    fn clay(mut asset: gb_rig::Asset, mut clips: Vec<gb_motion::Clip>, whole: &Recipe, rows: BTreeMap<String, usize>) -> Result<Shown> {
        gb_motion::soft::adopt(&mut asset, &mut clips);
        let unit = gb_game::resolve_scale(&asset, whole, None)?.meters_per_unit;
        gb_game::scale_asset(&mut asset, &mut clips, unit);
        let bones = asset.bones.iter().map(|b| Bone { name: b.name.clone(), parent: b.parent }).collect();
        let built = Built { carriers: asset.layout.glides.iter().map(|g| g.carrier.clone()).collect(), rows, onto: Some(onto(&asset.layout, whole).into_iter().map(|p| (asset.regions[p[0]].clone(), asset.regions[p[1]].clone())).collect()) };
        Ok(Shown { built, from: From::Clay(Box::new(asset), clips), bones, unit })
    }

    fn levels(&self) -> usize { match &self.from { From::File(g) => g.mesh_nodes().len(), From::Clay(..) => 1 } }

    fn level(&self, index: usize) -> Result<Level> {
        let flat = |i: &[u16], w: &[f32]| (i.chunks_exact(4).map(|c| [0, 1, 2, 3].map(|k| c[k] as usize)).collect::<Vec<_>>(), w.chunks_exact(4).map(|c| [0, 1, 2, 3].map(|k| c[k] as f64)).collect::<Vec<_>>());
        let (name, rest, indices, own, parts, names, joints, weights) = match &self.from {
            From::Clay(a, _) => {
                let (joints, weights) = flat(&a.skin_index, &a.skin_weight);
                ("clay".to_string(), a.positions.clone(), a.indices.clone(), a.region.clone(), a.regions.clone(), a.bones.iter().map(|b| b.name.clone()).collect::<Vec<_>>(), joints, weights)
            }
            From::File(g) => {
                let nodes = g.mesh_nodes();
                let (node, name) = nodes.get(index).cloned().with_context(|| format!("the file has {} detail levels, from 0", nodes.len()))?;
                let (names, joints, weights) = lod_skin(g, index)?;
                let (rest, _, indices) = one(&g.scene(index, None, 0.0, false)?.meshes);
                let j = &g.glb.json;
                let mut own = vec![];
                for p in j["meshes"][j["nodes"][node]["mesh"].as_u64().context("mesh")? as usize]["primitives"].as_array().into_iter().flatten() {
                    let Some(a) = p["attributes"]["_REGION"].as_u64() else { own.clear(); break };
                    own.extend(g.glb.read(a as usize)?.0.iter().map(|x| *x as u32));
                }
                let mut parts: Vec<String> = j::arr(&j["scenes"][0]["extras"]["globberator"], "regions").iter().map(|r| r.as_str().unwrap_or("").to_string()).collect();
                if own.len() != rest.len() / 3 || own.iter().any(|r| *r as usize >= parts.len()) {
                    // A file from elsewhere says nothing of parts, but each bone moves some of it.
                    own = joints.iter().zip(&weights).map(|(i, w)| lead(i, w) as u32).collect();
                    parts = names.clone();
                }
                (name, rest, indices, own, parts, names, joints, weights)
            }
        };
        let id: HashMap<&str, u32> = parts.iter().enumerate().map(|(i, p)| (p.as_str(), i as u32)).collect();
        let onto = self.built.onto.iter().flatten().filter_map(|(a, b)| Some((*id.get(a.as_str())?, *id.get(b.as_str())?))).flat_map(|(a, b)| [(a, b), (b, a)]).collect();
        let led: Vec<u32> = joints.iter().zip(&weights).map(|(i, w)| lead(i, w) as u32).collect();
        let mut h = Sha256::new();
        for x in &rest { h.update(x.to_le_bytes()); }
        for x in &indices { h.update(x.to_le_bytes()); }
        let digest = format!("{:x}", h.finalize())[..16].to_string();
        Ok(Level { index, name, part: face_parts(&indices, &own), own, led: face_parts(&indices, &led), mesh: Mesh::new(rest, indices), groups: grouped(&parts, &self.built.rows), onto, parts, names, joints, weights, digest })
    }

    fn clips(&self) -> Vec<String> { match &self.from { From::File(g) => g.animation_names(), From::Clay(_, c) => c.iter().map(|c| c.name.clone()).collect() } }

    fn clip(&self, name: &str) -> Option<&gb_motion::Clip> { match &self.from { From::Clay(_, c) => c.iter().find(|c| c.name == name), From::File(_) => None } }

    /// A clip's length, its keys, and when things happen in it.
    fn times(&self, clip: &str) -> Result<(f64, Vec<f64>, Vec<f64>)> {
        match &self.from {
            From::File(g) => {
                let d = g.animation_duration(clip).context("clip")?;
                let e = g.glb.json["animations"].as_array().and_then(|a| a.iter().find(|a| a["name"] == clip)).map(|a| j::arr(&a["extras"]["globberator"], "events").iter().filter_map(|e| e["time"].as_f64()).collect()).unwrap_or_default();
                Ok((d, key_times(g, clip)?, e))
            }
            From::Clay(..) => { let c = self.clip(clip).context("clip")?; Ok((c.duration, c.times.iter().map(|t| *t as f64).collect(), j::arr(&c.report, "events").iter().filter_map(|e| e["time"].as_f64()).collect())) }
        }
    }

    fn pose(&self, level: usize, at: Option<(&str, f64)>) -> Result<Posed> {
        let (p, n) = match &self.from {
            From::File(g) => { let (p, n, _) = one(&g.scene(level, at.map(|a| a.0), at.map_or(0.0, |a| a.1), false)?.meshes); (p, n) }
            From::Clay(a, _) => gb_motion::posed_skin(a, at.and_then(|x| self.clip(x.0)), at.map_or(0.0, |x| x.1)),
        };
        Ok(Posed::new(p, n))
    }

    // Ordinary exported overlap only needs posed geometry. The shared GLB
    // evaluator leaves positions/normals unchanged and omits appearance.
    fn geometry_pose(&self,level:usize,at:Option<(&str,f64)>)->Result<Posed>{
        let From::File(g)=&self.from else {return self.pose(level,at)};
        let (p,n,_)=one(&g.geometry_scene(level,at.map(|a|a.0),at.map_or(0.,|a|a.1))?.meshes);
        Ok(Posed::new(p,n))
    }

    /// Where every bone is, in the order of `bones`.
    fn skeleton(&self, at: Option<(&str, f64)>) -> Result<Vec<V3>> {
        Ok(match &self.from {
            From::File(g) => g.joint_positions(at.map(|a| a.0), at.map_or(0.0, |a| a.1))?.into_iter().map(|b| b.1).collect(),
            From::Clay(a, _) => gb_motion::pose_at(a, at.and_then(|x| self.clip(x.0)), at.map_or(0.0, |x| x.1)).1,
        })
    }

    /// The shapes that move a spot in a clip then, how far on each is, and how
    /// far it takes the spot along `way` at rest.
    fn shapes(&self, l: &Level, clip: &str, t: f64, s: Spot, way: V3) -> Result<Vec<Value>> {
        let v = [0, 1, 2].map(|k| l.mesh.indices[3 * s.face + k] as usize);
        let on: Vec<(String, f64, V3)> = match &self.from {
            From::File(g) => g.shapes_at(l.index, clip, t, v)?.into_iter().map(|(n, w, m)| (n, w, sum(m, s.share))).collect(),
            From::Clay(a, _) => self.clip(clip).filter(|c| !c.shapes.is_empty()).map(|c| c.shape_weights(t, a.shapes.len())).unwrap_or_default().iter().zip(&a.shapes)
                .map(|(w, sh)| (sh.name.clone(), *w, sum(v.map(|k| sh.moves[k].map(f64::from)), s.share))).collect(),
        };
        Ok(on.into_iter().filter(|(_, w, m)| w.abs() > 1e-6 && len(*m) > 0.0).map(|(n, w, m)| json!({"shape": n, "weight": r(w), "movesM": r(w * len(m)), "outM": r(w * dot(m, way))})).collect())
    }
}

fn sum(m: [V3; 3], s: V3) -> V3 { add(add(scale(m[0], s[0]), scale(m[1], s[1])), scale(m[2], s[2])) }
fn lead(i: &[usize; 4], w: &[f64; 4]) -> usize { i[(0..4).max_by(|&a, &b| w[a].total_cmp(&w[b]).then(b.cmp(&a))).unwrap()] }
fn r(v: f64) -> f64 { round_dp(v, 5) }
fn at(p: V3) -> Value { json!(p.map(r)) }

/// A file's surfaces as one mesh.
fn one(meshes: &[RenderMesh]) -> (Vec<f32>, Vec<f32>, Vec<u32>) {
    let (mut p, mut n, mut t) = (vec![], vec![], vec![]);
    for m in meshes {
        let base = (p.len() / 3) as u32;
        p.extend(&m.positions);
        n.extend(&m.normals);
        t.extend(m.indices.iter().map(|i| i + base));
    }
    (p, n, t)
}

/// What one side of a pair is: some parts and some bones' skin.
#[derive(Clone, PartialEq)]
struct Side { name: String, parts: Vec<u32>, bones: Vec<u32> }

impl Side {
    fn same(&self, o: &Side) -> bool { self.parts == o.parts && self.bones == o.bones }
    fn has(&self, l: &Level, f: usize) -> bool { self.parts.contains(&l.part[f]) || self.bones.contains(&l.led[f]) }
}

/// The sides a name stands for: one, or one for each of a pair.
fn sides(l: &Level, name: &str) -> Result<Vec<Side>> {
    let find = |n: &str| -> Option<Side> {
        let mut s = Side { name: n.to_string(), parts: vec![], bones: vec![] };
        for piece in n.split('+') {
            match piece.strip_prefix("bone:") {
                Some(b) => s.bones.push(l.names.iter().position(|x| x == b)? as u32),
                None => match l.groups.iter().find(|g| g.0 == piece) { Some(g) => s.parts.extend(&g.1), None => s.parts.push(l.parts.iter().position(|x| x == piece)? as u32) },
            }
        }
        for v in [&mut s.parts, &mut s.bones] { v.sort_unstable(); v.dedup(); }
        // Every piece of a row by name is the row.
        if s.bones.is_empty() { if let Some(g) = l.groups.iter().find(|g| g.1 == s.parts) { s.name = g.0.clone(); } }
        Some(s)
    };
    if let Some(s) = find(name) { return Ok(vec![s]); }
    // Each piece that has two sides goes to its own.
    let sided = |side: &str| name.split('+').map(|p| if find(p).is_some() { p.to_string() } else { format!("{p}{side}") }).collect::<Vec<_>>().join("+");
    let both: Vec<Side> = ["_L", "_R"].iter().filter_map(|s| find(&sided(s))).collect();
    ensure!(!both.is_empty(), "no part or bone is called {name:?} on {}. Showing {} of {} part groups: {}. Use motion touch INPUT --list --lod {} for all part, group and bone names. Write bone:NAME for the skin a bone moves",
        l.name, l.groups.len().min(6), l.groups.len(), l.groups.iter().take(6).map(|g| g.0.as_str()).collect::<Vec<_>>().join(", "), l.index);
    Ok(both)
}

/// The pairs that two names stand for.
fn pairs(l: &Level, a: &str, b: &str) -> Result<Vec<[Side; 2]>> {
    let (x, y) = (sides(l, a)?, sides(l, b)?);
    if a == b && x.len() == 2 { return Ok(vec![[x[0].clone(), x[1].clone()]]); }
    Ok(x.iter().flat_map(|p| y.iter().map(move |q| [p.clone(), q.clone()])).collect())
}

/// Rows of `motion.touches` that can't be read, or name what the creature hasn't got.
pub(crate) fn dangling(recipe: &Recipe, layout: &gb_rig::Layout) -> Vec<Diagnostic> {
    let touches = match Meant::read(recipe) {
        Ok(touches) => touches,
        Err(e) => return vec![e.downcast::<Diagnostic>().unwrap_or_else(|e| Diagnostic::error("recipe.invalidField", recipe.name(), "/motion/touches", e.to_string(), "Correct the row"))],
    };
    // A row not yet expanded is one part here. Once it is, its pieces are named.
    let parts: Vec<String> = layout.regions.iter().cloned().chain(grouped(&layout.regions, &rows(recipe)).into_iter().map(|g| g.0)).collect();
    let is = |n: &str| match n.strip_prefix("bone:") { Some(b) => layout.bones.iter().any(|x| x.name == b), None => parts.iter().any(|p| p == n) };
    let mut out = vec![];
    match gb_motion::correct::read(recipe) {
        Err(e) => out.push(e.downcast::<Diagnostic>().unwrap_or_else(|e| Diagnostic::error("recipe.invalidField", recipe.name(), "/motion/corrections", e.to_string(), "Correct the row"))),
        Ok(rows) => for c in rows {
            for (b, _) in c.bones.iter().filter(|b| !layout.bones.iter().any(|x| x.name == b.0)) { out.push(Diagnostic::error("rig.orphanBinding", b, format!("{}/bones/{}", c.path, gb_core::diagnostic::pointer(b)), "no bone has this name", "Name a bone of the creature, or run motion clear again")); }
            if recipe.get("motion")["clips"].get(&c.clip).is_none() {
                out.push(Diagnostic::error("motion.unknownClip", &c.clip, format!("{}/clip", c.path), "no clip has this name", "Use a declared clip in motion.clips, or remove the correction"));
            }
        },
    }
    for m in &touches {
        for (k, name) in m.between.iter().enumerate() {
            for n in name.split('+').filter(|n| !is(n) && !["_L", "_R"].iter().any(|s| is(&format!("{n}{s}")))) {
                out.push(Diagnostic::error("rig.orphanBinding", n, format!("{}/between/{k}", m.path), "no part or bone has this name", format!("Use a part ({}), or bone:NAME for the skin a bone moves", layout.regions.join(", "))));
            }
        }
        for (k, c) in m.clips.iter().enumerate().filter(|(_, c)| recipe.get("motion")["clips"].get(c.as_str()).is_none()) {
            out.push(Diagnostic::error("motion.unknownClip", c, format!("{}/clips/{k}", m.path), "no clip has this name", "Use a declared clip in motion.clips, or leave clips out for all of them"));
        }
    }
    out
}

/// What the recipe says of holds: a limb on the skin of a part rests on it, while
/// the hold is firm. Also says which holds can't be told that way.
fn held(recipe: &Recipe, clips: &[String]) -> (Vec<Meant>, Vec<Value>) {
    let (mut firm, mut rest) = (vec![], vec![]);
    let all = &recipe.get("motion")["clips"];
    for clip in clips {
        let c = &all[clip.as_str()];
        for (i, o) in j::arr(c, "ops").iter().enumerate().filter(|(_, o)| o["op"] == "hold") {
            let Some(on) = o["to"].as_str().and_then(|t| t.strip_prefix("skin:")) else { continue };
            let path = format!("/motion/clips/{}/ops/{i}", gb_core::diagnostic::pointer(clip));
            let by = o["limb"].as_str().or(o["bone"].as_str()).unwrap_or("");
            let ramp = j::f(o, "ramp", 0.0);
            let span = (j::f(o, "start", 0.0) + ramp, j::f(o, "end", j::f(c, "length", f64::INFINITY)) - ramp);
            let why = if o["gap"].as_f64().is_some_and(|g| g != 0.0) { Some("it keeps a gap at one place, which says nothing of the rest of the limb") }
                else if o["limb"].is_null() || o.get("point").is_some() { Some("it holds one place and not a limb") }
                else if j::f(o, "weight", 1.0) < 1.0 || span.0 >= span.1 { Some("it is never firm") } else { None };
            match why {
                Some(why) => rest.push(json!({"clip": clip, "between": [by, on], "path": path, "why": format!("{why}. `check` measures the grip. To judge the touch here too, add a row to motion.touches")})),
                None => firm.push(Meant { path, between: [by.into(), on.into()], kind: Kind::Rest, gap: 0.0, depth: 0.0, clips: vec![clip.clone()], span }),
            }
        }
    }
    (firm, rest)
}

/// A fold beside the join of two parts that are one skin is mild up to this share of how far
/// the seat goes. Every joint that bends has one.
const MILD: f64 = 0.1;

/// Whether one moment is as it was meant, and by how much not.
#[derive(Clone, Copy, PartialEq, Debug)]
enum State { Apart, Touching, Inside }

struct Moment { t: f64, r: Reading, meant: Option<usize>, some: [Vec<V3>; 2] }

struct Judge<'a> { itself: bool, shared: bool, reach: f64, meant: Vec<&'a Meant>, unit: f64, enough: f64 }

impl Judge<'_> {
    fn state(&self, m: &Moment) -> State { self.of(&m.r, m.meant.is_some()) }
    fn of(&self, r: &Reading, meant: bool) -> State {
        // A piece that is set into the other touches it there. That only matters to what is meant of the two.
        if meant && !self.shared && r.set > 0.0 && r.depth <= self.enough { return State::Touching; }
        if r.depth > self.enough { State::Inside } else if r.depth > 0.0 || r.gap.is_some_and(|g| g <= self.enough) { State::Touching } else { State::Apart }
    }
    /// Rows further down the recipe have the last word.
    fn on(&self, clip: &str, t: f64) -> Option<usize> { (0..self.meant.len()).rev().find(|&i| self.meant[i].on(clip, t)) }
    /// How deep it counts for. What is meant of two parts covers the seat too, where one is
    /// set into the other. Where they are one skin the join itself is no touch, so a fold
    /// beside it is told of and not judged.
    fn depth(&self, m: &Moment) -> f64 { if m.meant.is_some() && !self.shared { m.r.depth.max(m.r.set) } else { m.r.depth } }
    /// Whether a fold beside the join is deeper than what is meant allows, and wasn't judged.
    fn unsure(&self, m: &Moment) -> bool { self.shared && m.meant.is_some() && m.r.seat > self.allowed(m) + self.enough.max(MILD * self.reach) }
    fn allowed(&self, m: &Moment) -> f64 { m.meant.map_or(0.0, |i| self.meant[i].depth * self.unit) }
    /// What is wrong, and by how many metres.
    fn wrong(&self, m: &Moment) -> Option<(&'static str, f64)> {
        let row = m.meant.map(|i| self.meant[i]);
        let over = self.depth(m) - self.allowed(m);
        if over > self.enough { return Some((match row { None if self.itself => "folds into itself", None => "overlap", Some(w) if w.kind == Kind::Press => "too deep", _ => "goes in" }, over)); }
        match row {
            Some(w) if w.kind == Kind::Clear => { let short = w.gap * self.unit - m.r.gap.unwrap_or(if self.depth(m) > 0.0 { 0.0 } else { f64::INFINITY }); (short > self.enough).then_some(("too close", short)) }
            Some(_) if self.state(m) == State::Apart => Some(("does not touch", m.r.gap.unwrap_or(0.0))),
            _ => None,
        }
    }
}

/// One pair at one time. A quick look doesn't say how far apart they are.
fn look(l: &Level, pair: &Pair, judge: &Judge, clip: &str, t: f64, pose: &Posed, quick: bool) -> Moment {
    let (r, some) = if quick { (pair.measure_touch(&l.mesh, pose, judge.enough), [vec![], vec![]]) } else { (pair.measure(&l.mesh, pose, judge.enough), [pair.a.some(&pose.p), pair.other().some(&pose.p)]) };
    Moment { t, r, meant: judge.on(clip, t), some }
}

/// How many times were looked at, and how close together.
#[derive(Default)]
struct Cover { added: usize, cut: bool }

/// More moments of one pair in one clip, between the ones there are, in order.
#[allow(clippy::too_many_arguments)]
fn watch(s: &Shown, l: &Level, pair: &Pair, judge: &Judge, clip: &str, span: (f64, f64), mut all: Vec<Moment>) -> Result<(Vec<Moment>, Cover)> {
    // Room to look closer: as many again as there were.
    let mut left = all.len().clamp(24, 240);
    let mut cover = Cover::default();
    loop {
        let deepest = (0..all.len()).filter(|&i| judge.state(&all[i]) == State::Inside).max_by(|&a, &b| all[a].r.depth.total_cmp(&all[b].r.depth).then(b.cmp(&a)));
        let more: Vec<f64> = (1..all.len()).filter(|&i| {
            let (a, b) = (&all[i - 1], &all[i]);
            if b.t - a.t < 2.0 * STEP || b.t <= span.0 || a.t >= span.1 { return false; }
            let (x, y) = (judge.state(a), judge.state(b));
            if x != y || deepest == Some(i) || deepest == Some(i - 1) { return true; }
            // They could have met and parted again on the way.
            let went = travels([&a.some[0], &b.some[0]], [&a.some[1], &b.some[1]]).min(travels([&a.some[1], &b.some[1]], [&a.some[0], &b.some[0]]));
            x == State::Apart && pair.b.is_some() && a.r.gap.unwrap_or(pair.reach) + b.r.gap.unwrap_or(pair.reach) < went
        }).map(|i| 0.5 * (all[i - 1].t + all[i].t)).collect();
        if more.is_empty() { break; }
        cover.cut |= more.len() > left;
        let found: Vec<Moment> = more[..more.len().min(left)].par_iter().map(|&t| Ok(look(l, pair, judge, clip, t, &s.pose(l.index, Some((clip, t)))?, false))).collect::<Result<_>>()?;
        left -= found.len();
        cover.added += found.len();
        all.extend(found);
        all.sort_by(|a, b| a.t.total_cmp(&b.t));
        if left == 0 { cover.cut = true; break; }
    }
    Ok((all, cover))
}

/// One moment, as a report has it.
fn tell(s: &Shown, l: &Level, pair: &Pair, names: [&str; 2], judge: &Judge, clip: &str, m: &Moment) -> Result<Value> {
    let mut v = json!({"time": r(m.t), "state": match judge.state(m) { State::Apart => "apart", State::Touching => "touching", State::Inside => "inside" }, "depthM": r(m.r.depth)});
    if let Some(g) = m.r.gap { v["gapM"] = json!(r(g)); }
    if let Some(i) = m.meant { v["meant"] = json!({"as": judge.meant[i].kind.name(), "limitM": r(if judge.meant[i].kind == Kind::Clear { judge.meant[i].gap * judge.unit } else { judge.allowed(m) }), "path": judge.meant[i].path}); }
    if let Some((what, by)) = judge.wrong(m) { v["wrong"] = json!(what); v["byM"] = json!(r(by)); }
    if m.r.set > 0.0 { v["setInM"] = json!(r(m.r.set)); }
    if m.r.seat > judge.enough { v["seatM"] = json!(r(m.r.seat)); }
    if m.r.inside > 0 { v["placesInside"] = json!(m.r.inside); }
    if m.r.crosses { v["crosses"] = json!(true); }
    if let Some(i) = m.r.within { v["wholly"] = json!(format!("{} is inside {}", names[i], names[1 - i])); }
    if let Some(why) = m.r.doubt { v["estimate"] = json!(why); }
    let Some(spots) = m.r.spots else { return Ok(v) };
    v["out"] = at(m.r.out);
    v["places"] = json!([0, 1].map(|k| place(l, spots[k], m.r.points[k], names[k])));
    let mut shapes = vec![];
    for k in 0..if pair.b.is_some() { 2 } else { 1 } { shapes.extend(s.shapes(l, clip, m.t, spots[k], scale(m.r.out, if k == 0 { 1.0 } else { -1.0 }))?); }
    if !shapes.is_empty() { v["shapes"] = json!(shapes); }
    // The joints between the two, and what a turn of each does here.
    let skeleton = s.skeleton(Some((clip, m.t)))?;
    let bone = |sp: Spot| { let i = l.mesh.indices[3 * sp.face + (0..3).max_by(|&a, &b| sp.share[a].total_cmp(&sp.share[b])).unwrap()] as usize; s.bones.iter().position(|b| b.name == l.names[lead(&l.joints[i], &l.weights[i])]) };
    let up = |b: Option<usize>| std::iter::successors(b, |&b| s.bones[b].parent).collect::<Vec<_>>();
    let chains = spots.map(|x| up(bone(x)));
    let need = judge.wrong(m).map_or(m.r.depth, |w| w.1);
    if need <= judge.enough { return Ok(v); }
    let mut turns: Vec<(f64, Value)> = vec![];
    for k in 0..2 {
        // Away from the other, or back to it where they should touch.
        let way = scale(m.r.out, if k == 0 { 1.0 } else { -1.0 } * if judge.wrong(m).is_some_and(|w| w.0 == "does not touch") { -1.0 } else { 1.0 });
        for &b in chains[k].iter().take_while(|b| !chains[1 - k].contains(b)).filter(|b| !s.built.carriers.contains(&s.bones[**b].name)) {
            let (per, axis) = lever(skeleton[b], m.r.points[k], way);
            // More than this is another pose, not a correction.
            if per > 1e-7 && need / per <= 45.0 { turns.push((per, json!({"bone": s.bones[b].name, "moves": names[k], "axis": at(axis), "mPerDegree": round_dp(per, 6), "degrees": round_dp(need / per, 2)}))); }
        }
    }
    turns.sort_by(|a, b| b.0.total_cmp(&a.0));
    turns.truncate(6);
    v["joints"] = json!(turns.into_iter().map(|t| t.1).collect::<Vec<_>>());
    Ok(v)
}

fn place(l: &Level, s: Spot, posed: V3, part: &str) -> Value {
    let mut on: BTreeMap<usize, f64> = BTreeMap::new();
    for k in 0..3 { let v = l.mesh.indices[3 * s.face + k] as usize; for (b, w) in l.joints[v].iter().zip(&l.weights[v]) { *on.entry(*b).or_default() += w * s.share[k]; } }
    let mut on: Vec<_> = on.into_iter().filter(|x| x.1 > 0.005).collect();
    on.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    json!({"part": part, "at": at(posed), "restAt": at(l.mesh.at(&l.mesh.rest, s)), "triangle": s.face, "share": s.share.map(|x| round_dp(x, 6)), "bones": on.iter().map(|(b, w)| json!([l.names[*b], round_dp(*w, 3)])).collect::<Vec<_>>()})
}

/// What to change, and where, once it is known what is wrong.
fn next_step(clip: &str, names: [&str; 2], what: &str, built: bool) -> Value {
    json!(match what {
        "overlap" | "goes in" | "too deep" if built => format!("They are already that far into each other at rest, so no clip can fix it. Move one in the recipe, or say how {} and {} should meet in motion.touches. If one is mounted on the other, name it in its mount or connect.", names[0], names[1]),
        "does not touch" => format!("Bring them together in motion.clips.{clip}, or change when the touch is meant."),
        "folds into itself" => format!("Turn the joints less in motion.clips.{clip}, share the bend among more of them, or change how the skin blends there (skin.paint)."),
        "too close" => format!("Turn one of the joints away in motion.clips.{clip}, or lower the gap."),
        _ => format!("Look at the skeleton first. If the pose is wrong, turn one of the joints in motion.clips.{clip}. If {} should rest on or press into {}, say so in motion.touches.", names[0], names[1]),
    })
}

/// Review ordering is not a measurement or a new verdict. In a wide scan,
/// a confirmed new overlap or an actual authored violation merits attention
/// before an overlap already there at rest. Uncertain depth estimates are
/// kept together at the end, not compared against observed depths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReviewKind { NewOrWorsened, AuthoredViolation, Existing, AsMeant, Estimate }
impl ReviewKind {
    fn group(self) -> u8 { match self { Self::NewOrWorsened | Self::AuthoredViolation => 0, Self::Existing => 1, Self::AsMeant => 2, Self::Estimate => 3 } }
    fn name(self) -> &'static str { match self { Self::NewOrWorsened => "newOrWorsened", Self::AuthoredViolation => "authoredViolation", Self::Existing => "existing", Self::AsMeant => "asMeant", Self::Estimate => "estimate" } }
}
struct ReviewRank { kind: ReviewKind, amount: f64, worsening: Option<f64> }
fn review_rank(estimated: bool, wrong: Option<(&str, f64)>, authored: bool, depth: f64, at_rest: f64, tolerance: f64) -> ReviewRank {
    let by = wrong.map_or(0., |w| w.1);
    let worsening = (depth - at_rest).max(0.);
    let (kind, amount) = if estimated { (ReviewKind::Estimate, by) }
        else if wrong.is_none() { (ReviewKind::AsMeant, depth) }
        else if authored { (ReviewKind::AuthoredViolation, by) }
        else if worsening > tolerance { (ReviewKind::NewOrWorsened, worsening) }
        else { (ReviewKind::Existing, by) };
    ReviewRank { kind, amount, worsening: (!estimated && !authored && wrong.is_some()).then_some(worsening) }
}

struct Found { names: [String; 2], clip: String, level: usize, peak: f64, wrong: Option<(&'static str, f64)>, review: ReviewRank, row: Value }

/// A stretch of time that two parts touch or are wrong, and its worst moment.
struct Span { from: f64, to: f64, last: usize, peak: (f64, f64, Option<(&'static str, f64)>) }

/// What a pair does in a clip, a moment at a time, so that the moments needn't be kept.
#[derive(Default)]
struct Track { rigid_samples: usize, spans: Vec<Span>, worst: Option<Moment>, fold: Option<Fold>, unsure: bool, count: usize, inside: bool, wrong: bool }

/// Skin that a pose buries beside the join of two parts, and where.
struct Fold { t: f64, deep: f64, at: Option<([Spot; 2], [V3; 2])> }

impl Track {
    /// Take in the moment that is number `i` in time. Those left out were clear.
    fn add(&mut self, judge: &Judge, i: usize, m: Moment) {
        let (state, wrong) = (judge.state(&m), judge.wrong(&m));
        self.count += 1;
        self.inside |= state == State::Inside;
        self.wrong |= wrong.is_some();
        self.unsure |= judge.unsure(&m);
        if m.r.seat > judge.enough && self.fold.as_ref().is_none_or(|f| m.r.seat > f.deep) { self.fold = Some(Fold { t: m.t, deep: m.r.seat, at: m.r.fold }); }
        // The most wrong, then the deepest, then the nearest, then the first.
        let gap = |m: &Moment| m.r.gap.unwrap_or(f64::INFINITY);
        let by = |w: &Option<(&str, f64)>| w.map_or(0.0, |w| w.1);
        if state != State::Apart || wrong.is_some() {
            let (deep, now) = (judge.depth(&m), (m.t, judge.depth(&m), wrong));
            match self.spans.last_mut().filter(|s| s.last + 1 == i) {
                Some(s) => { (s.to, s.last) = (m.t, i); if by(&wrong).total_cmp(&by(&s.peak.2)).then(deep.total_cmp(&s.peak.1)).is_gt() { s.peak = now; } }
                None => self.spans.push(Span { from: m.t, to: m.t, last: i, peak: now }),
            }
        }
        let worse = self.worst.as_ref().is_none_or(|w| by(&wrong).total_cmp(&by(&judge.wrong(w))).then(m.r.depth.total_cmp(&w.r.depth)).then(gap(w).total_cmp(&gap(&m))).is_gt());
        if worse { self.worst = Some(m); }
    }
}

/// Two sides that can be measured, and what is meant of them.
struct Two<'a> { sides: [Side; 2], pair: Pair, judge: Judge<'a> }

/// Every row of what is meant, with the pairs it stands for on one detail level.
type Said<'a> = Vec<(&'a Meant, Vec<[Side; 2]>)>;

fn same_two(a: &[Side; 2], b: &[Side; 2]) -> bool { a[0].same(&b[0]) && a[1].same(&b[1]) || a[0].same(&b[1]) && a[1].same(&b[0]) }

fn judge<'a>(sides: &[Side; 2], pair: Option<&Pair>, said: &Said<'a>, unit: f64, enough: f64) -> Judge<'a> {
    Judge { itself: sides[0].same(&sides[1]), shared: pair.is_some_and(Pair::one_skin), reach: pair.map_or(0.0, |p| p.reach), meant: said.iter().filter(|(_, p)| p.iter().any(|p| same_two(p, sides))).map(|x| x.0).collect(), unit, enough }
}

/// The patches of one level, each made once however many pairs it is in.
#[derive(Default)]
struct Patches(std::sync::Mutex<HashMap<(Vec<u32>, Vec<u32>), Arc<Patch>>>);

impl Patches {
    fn get(&self, l: &Level, s: &Side) -> Arc<Patch> {
        let key = (s.parts.clone(), s.bones.clone());
        if let Some(p) = self.0.lock().unwrap().get(&key) { return p.clone(); }
        let p = Arc::new(Patch::new(&l.mesh, &|f| s.has(l, f)));
        self.0.lock().unwrap().entry(key).or_insert(p).clone()
    }
}

/// Two sides as a pair to measure, or why they can't be.
fn pair_up(l: &Level, patches: &Patches, sides: &[Side; 2], seat: Option<f64>) -> std::result::Result<Pair, String> {
    let [x, y] = sides;
    let own = x.same(y);
    let apart = own || x.bones.is_empty() && y.bones.is_empty() && !x.parts.iter().any(|p| y.parts.contains(p));
    if !apart && (0..l.part.len()).any(|f| x.has(l, f) && y.has(l, f)) { return Err(format!("{} and {} share skin, so they can't be measured against each other. Name parts that have none in common", x.name, y.name)); }
    let (a, b) = (patches.get(l, x), patches.get(l, y));
    for (s, p) in [(x, &a), (y, &b)] { if p.is_empty() { return Err(format!("{} has no skin on {}", s.name, l.name)); } }
    Ok(Pair::new(&l.mesh, a, (!own).then_some(b), seat, &|f, g| { let (p, q) = (l.part[f as usize], l.part[g as usize]); p == q || l.onto.contains(&(p, q)) }))
}

fn rigid_joints(s: &Shown, l: &Level, clip: &str) -> Option<HashSet<usize>> {
    let From::File(g) = &s.from else { return None };
    let j = &g.glb.json;
    if j["asset"]["generator"] != "globberator" { return None; }
    let nodes = j["nodes"].as_array()?;
    if nodes.iter().any(|n| n.get("matrix").is_some() ||
        n.get("scale").is_some_and(|v| !v.as_array().is_some_and(|a| a.len() == 3 && a.iter().all(|c| c.as_f64() == Some(1.0))))) { return None; }
    let node = g.mesh_nodes().get(l.index)?.0;
    let nd = nodes.get(node)?;
    let mesh = j["meshes"].as_array()?.get(nd["mesh"].as_u64()? as usize)?;
    let skin = j["skins"].as_array()?.get(nd["skin"].as_u64()? as usize)?;
    let joints = skin["joints"].as_array()?;
    if joints.len() != l.names.len() { return None; }
    let regions: Vec<_> = j::arr(&j["scenes"][0]["extras"]["globberator"], "regions").iter().map(Value::as_str).collect();
    if regions.len() != l.parts.len() || regions.iter().zip(&l.parts).any(|(a,b)| *a != Some(b.as_str())) { return None; }
    if nd.get("weights").is_some() || mesh.get("weights").is_some() { return None; }
    let mut authored_regions = vec![];
    for p in mesh["primitives"].as_array()? {
        if p["targets"].as_array().is_some_and(|a| !a.is_empty()) { return None; }
        for attr in ["POSITION","NORMAL","JOINTS_0","WEIGHTS_0","_REGION"] {
            p["attributes"][attr].as_u64()?;
        }
        let (own, _) = g.glb.read(p["attributes"]["_REGION"].as_u64()? as usize).ok()?;
        if own.iter().any(|r| !r.is_finite() || *r < 0.0 || r.fract() != 0.0 || *r as usize >= l.parts.len()) { return None; }
        authored_regions.extend(own.into_iter().map(|r| r as u32));
    }
    if authored_regions != l.own { return None; }
    // Native inverse binds are translations, not arbitrary affine matrices.
    let (bind, _) = g.glb.read(skin["inverseBindMatrices"].as_u64()? as usize).ok()?;
    if bind.len() != 16 * joints.len() || bind.chunks_exact(16).any(|m| {
        m.iter().enumerate().any(|(k, v)| !v.is_finite() ||
            (k < 12 || k == 15) && *v != if [0,5,10,15].contains(&k) { 1.0 } else { 0.0 })
    }) { return None; }
    let unit = |q: &[f64]| q.len() == 4 && q.iter().all(|v| v.is_finite()) &&
        (q.iter().map(|v| v*v).sum::<f64>() - 1.0).abs() <= 1e-6;
    for n in nodes {
        if let Some(q) = n.get("rotation") {
            let q: Vec<f64> = q.as_array()?.iter().map(Value::as_f64).collect::<Option<_>>()?;
            if !unit(&q) { return None; }
        }
    }
    let a = j["animations"].as_array()?.iter().find(|a| a["name"].as_str() == Some(clip))?;
    for ch in a["channels"].as_array()? {
        let target = ch["target"]["node"].as_u64()? as usize;
        let path = ch["target"]["path"].as_str()?;
        if target >= nodes.len() || !matches!(path, "translation" | "rotation") { return None; }
        let sampler = a["samplers"].as_array()?.get(ch["sampler"].as_u64()? as usize)?;
        if sampler["interpolation"].as_str().unwrap_or("LINEAR") != "LINEAR" { return None; }
        let (values, _) = g.glb.read(sampler["output"].as_u64()? as usize).ok()?;
        if !values.iter().all(|v| v.is_finite()) || path == "rotation" &&
            (values.len() % 4 != 0 || values.chunks_exact(4).any(|q| !unit(q))) { return None; }
    }
    Some((0..joints.len()).collect())
}

#[derive(Default)]
struct RigidGroup { joint: Option<usize>, uncertain: bool, places: HashSet<u32> }
impl RigidGroup {
    fn vertex(&mut self, joint: Option<usize>, place: u32) {
        self.places.insert(place);
        if let Some(joint) = joint {
            if self.joint.is_some_and(|j| j != joint) { self.uncertain = true; }
            self.joint = Some(joint);
        } else { self.uncertain = true; }
    }
    fn together(&self, other: &Self) -> bool {
        !self.uncertain && !other.uncertain && self.joint.is_some() &&
        self.joint == other.joint && self.places.is_disjoint(&other.places)
    }
}

/// The default broad groups partition faces, but welded representatives
/// can cross group boundaries. Test every triangle vertex AND its exact
/// rest-bit representative, as used by Mesh::new. This deliberately
/// leaves self/shared-skin folds measured (they also inspect the whole skin).
fn rigid_groups(l: &Level, fixed: &HashSet<usize>) -> Option<Vec<RigidGroup>> {
    if l.mesh.rest.len() / 3 != l.joints.len() || l.joints.len() != l.weights.len() { return None; }
    let mut first: HashMap<[u32; 3], u32> = HashMap::new();
    let places: Vec<u32> = l.mesh.rest.chunks_exact(3).enumerate().map(|(v, p)| {
        *first.entry([p[0].to_bits(),p[1].to_bits(),p[2].to_bits()]).or_insert(v as u32)
    }).collect();
    let rigid = |v: usize| -> Option<usize> {
        let w = l.weights.get(v)?;
        let slot = w.iter().position(|w| *w == 1.0)?;
        if w.iter().enumerate().any(|(i,w)| i != slot && *w != 0.0) { return None; }
        let j = l.joints.get(v)?[slot];
        fixed.contains(&j).then_some(j)
    };
    let mut of = vec![None; l.parts.len()];
    for (i,(_,parts)) in l.groups.iter().enumerate() {
        for &part in parts { *of.get_mut(part as usize)? = Some(i); }
    }
    let mut groups: Vec<RigidGroup> = l.groups.iter().map(|_| RigidGroup::default()).collect();
    for (f, tri) in l.mesh.indices.chunks_exact(3).enumerate() {
        let group = &mut groups[of.get(*l.part.get(f)? as usize).copied().flatten()?];
        for &v in tri {
            let place = *places.get(v as usize)?;
            group.vertex(rigid(v as usize), place);
            group.vertex(rigid(place as usize), place);
        }
    }
    Some(groups)
}

/// A confirmed overlap of two disconnected, single-joint pieces cannot
/// change geometrically under their shared rigid transform. The evaluator and
/// winding approximation are numerical, so check actual posed samples and
/// retain the ordinary full path near decision boundaries or any uncertainty.
/// Never extrapolate a clear, estimated, seated, or authored result.
fn rigid_track(l: &Level, b: &Two<'_>, clip: &str, samples: &[(f64, Posed)], rest: &Posed, end: f64, guard: f64) -> Option<Track> {
    let mut track = Track::default();
    let mut first: Option<Reading> = None;
    // In metres. Small enough to preserve review decisions well away from
    // their tolerance; scale the guard upward for large float coordinates.
    let mut before = None;
    for (i, (t, pose)) in samples.iter().enumerate() {
        let m = look(l, &b.pair, &b.judge, clip, *t, pose, true);
        let r = &m.r;
        if r.doubt.is_some() || r.depth <= b.judge.enough + guard || r.spots.is_none() ||
            r.seat != 0.0 || r.set != 0.0 ||
            first.as_ref().is_some_and(|f| (r.depth - f.depth).abs() > 1e-5 ||
                r.crosses != f.crosses || r.within != f.within || r.inside != f.inside) {
            return None;
        }
        let before = before.get_or_insert_with(|| b.pair.measure_touch(&l.mesh, rest, b.judge.enough));
        if before.doubt.is_some() || (r.depth - before.depth - b.judge.enough).abs() <= guard { return None; }
        if first.is_none() { first = Some(r.clone()); }
        track.add(&b.judge, i, m);
    }
    track.spans.last_mut()?.to = end;
    track.rigid_samples = samples.len();
    Some(track)
}

/// A broad scan separates uncertain estimates from measured pairs. Older
/// reports and named-pair reports put both in pairs, so read both lists.
fn receipt_pairs(before: &Value) -> impl Iterator<Item = &Value> {
    j::arr(before, "pairs").iter().chain(j::arr(before, "estimates"))
}

/// Which of the clips and detail levels a report covers, to measure the same again.
fn covered(before: &Value) -> Vec<String> {
    let mut c: Vec<String> = j::arr(before, "lods").iter().flat_map(|l| j::arr(l, "coverage")).filter_map(|c| j::s(c, "clip").map(String::from)).collect();
    c.sort();
    c.dedup();
    c
}

/// Discover exact accepted names from the same rest skin as measurement,
/// without baking clips, building patches, or reading any posed moments.
pub fn list(path: &Path, recipe: Option<Recipe>, a: &Args) -> Result<Value> {
    let (mut shown, own) = Shown::load_for(path, a, false)?;
    if let Some(recipe) = recipe.or(own) { if shown.built.rows.is_empty() { shown.built.rows = rows(&recipe); } }
    let levels: Vec<_> = if a.every_lod { (0..shown.levels()).collect() } else { vec![a.lod.unwrap_or(0)] };
    let mut lods = vec![];
    for index in levels {
        let l = shown.level(index)?;
        let groups: Vec<_> = l.groups.iter().map(|(name, members)| json!({"name":name,
            "parts":members.iter().map(|&i| &l.parts[i as usize]).collect::<Vec<_>>() })).collect();
        let bones: Vec<_> = l.names.iter().map(|n| format!("bone:{n}")).collect();
        let exact: HashSet<_> = l.groups.iter().map(|g| g.0.as_str()).chain(l.parts.iter().map(String::as_str)).chain(bones.iter().map(String::as_str)).collect();
        let mut aliases = BTreeMap::new();
        for name in &exact {
            if let Some(base) = name.strip_suffix("_L").or_else(|| name.strip_suffix("_R")) {
                if !exact.contains(base) && !aliases.contains_key(base) {
                    if let Ok(resolved) = sides(&l, base) {
                        aliases.insert(base.to_string(), resolved.into_iter().map(|s| s.name).collect::<Vec<_>>());
                    }
                }
            }
        }
        lods.push(json!({"lod":index,"name":l.name,"groups":groups,"parts":l.parts,"bones":bones,"aliases":aliases}));
    }
    Ok(json!({"file":path.display().to_string(),"lods":lods,
        "note":"Use two listed names in --between A,B. Join names with +; aliases select their resolved sides. No animation or contact was measured."}))
}

/// Measure a file or recipe. `like` is an earlier report to measure again.
pub fn command(path: &Path, recipe: Option<Recipe>, a: &Args, like: Option<&Value>, out: Option<&Path>) -> Result<Value> {
    let began = std::time::Instant::now();
    let (mut shown, own) = Shown::load(path, a)?;
    let recipe = recipe.or(own);
    if let Some(recipe) = &recipe { if shown.built.rows.is_empty() { shown.built.rows = rows(recipe); } }
    let have = shown.clips();
    // The same clips as last time.
    let asked = a.clips.clone().or_else(|| like.map(covered));
    for c in asked.iter().flatten() { ensure!(have.contains(c), "no clip is called {c:?}. There are {}", have.join(", ")); }
    let clips = asked.unwrap_or(have);
    ensure!(!clips.is_empty(), "there are no clips to measure");
    let (mut meant, mut unmeasured) = recipe.as_ref().map(|r| held(r, &clips)).unwrap_or_default();
    if let Some(recipe) = &recipe { meant.extend(Meant::read(recipe)?); }
    let levels: Vec<usize> = if a.every_lod { (0..shown.levels()).collect() } else if let Some(l) = a.lod { vec![l] } else {
        let last: Vec<usize> = like.into_iter().flat_map(|l| j::arr(l, "lods")).filter_map(|l| l["lod"].as_u64()).map(|l| l as usize).filter(|l| *l < shown.levels()).collect();
        if last.is_empty() { vec![0] } else { last }
    };
    let named: Vec<(String, String)> = if a.between.is_empty() { like.into_iter().flat_map(receipt_pairs).filter_map(|p| Some((p["between"][0].as_str()?.to_string(), p["between"][1].as_str()?.to_string()))).fold(vec![], |mut v, p| { if !v.contains(&p) { v.push(p); } v }) }
        else { a.between.iter().map(|b| b.split_once(',').map(|(a, b)| (a.trim().to_string(), b.trim().to_string())).with_context(|| format!("--between is two parts, A,B: got {b:?}"))).collect::<Result<_>>()? };
    let scan = named.is_empty();
    let (mut found, mut lods, mut clear, mut cleared, mut enough) = (vec![], vec![], 0usize, vec![], 0.0);
    let mut comparison = vec![];
    let mut folds: Vec<(f64, Value)> = vec![];
    let mut drawn: Vec<Level> = vec![];
    for &index in &levels {
        let l = shown.level(index)?;
        enough = a.tolerance.unwrap_or(1e-3 * l.mesh.height());
        let said: Said = meant.iter().map(|m| Ok((m, pairs(&l, &m.between[0], &m.between[1]).with_context(|| format!("{}/between", m.path))?))).collect::<Result<_>>()?;
        let mut todo: Vec<[Side; 2]> = vec![];
        if scan {
            let one: Vec<Side> = l.groups.iter().map(|g| Side { name: g.0.clone(), parts: g.1.clone(), bones: vec![] }).collect();
            for x in 0..one.len() { for y in x..one.len() { todo.push([one[x].clone(), one[y].clone()]); } }
            // What is meant of two sides is looked at too, whatever they are.
            for p in said.iter().flat_map(|s| &s.1) { if !(p.iter().all(|s| one.iter().any(|o| o.same(s)))) && !todo.iter().any(|t| same_two(t, p)) { todo.push(p.clone()); } }
        }
        for (x, y) in &named { for p in pairs(&l, x, y)? { if !todo.contains(&p) { todo.push(p); } } }
        let patches = Patches::default();
        let made: Vec<_> = todo.into_par_iter().map(|sides| { let pair = pair_up(&l, &patches, &sides, a.seat); (sides, pair) }).collect();
        let mut built: Vec<Two> = vec![];
        for (sides, pair) in made {
            let judge = judge(&sides, pair.as_ref().ok(), &said, shown.unit, enough);
            match pair {
                Ok(pair) => built.push(Two { sides, pair, judge }),
                Err(why) if !scan => bail!(why),
                Err(why) => for m in judge.meant { unmeasured.push(json!({"between": [sides[0].name, sides[1].name], "lod": index, "path": m.path, "why": why})); },
            }
        }
        let still = OnceLock::new();
        let mut coverage = vec![];
        for clip in &clips {
            let (d, keys, events) = shown.times(clip)?;
            let span = (a.from.unwrap_or(0.0).max(0.0), a.to.unwrap_or(d).min(d));
            ensure!(span.0 <= span.1, "{clip} is {d:.3} s long, which leaves nothing between --from and --to");
            let mut times: Vec<f64> = keys.iter().copied().chain(keys.windows(2).map(|w| 0.5 * (w[0] + w[1]))).chain(events).chain([span.0, span.1])
                .chain(meant.iter().filter(|m| m.clips.is_empty() || m.clips.contains(clip)).flat_map(|m| [m.span.0, m.span.1])).filter(|t| *t >= span.0 && *t <= span.1).collect();
            times.sort_by(f64::total_cmp);
            times.dedup_by(|x, y| (*x - *y).abs() < 1e-6);
            // Every pair in one pose, then the next, so that few poses are held at once.
            // Of the pairs in a scan, only those that something is meant of keep every
            // moment. The rest keep what is worst, and most keep nothing.
            let keep: Vec<bool> = built.iter().map(|b| !scan || b.judge.meant.iter().any(|m| m.clips.is_empty() || m.clips.contains(clip))).collect();
            let mut kept: Vec<Vec<Moment>> = built.iter().map(|_| vec![]).collect();
            let mut tracks: HashMap<usize, Track> = HashMap::new();
            // Only default broad pairs: explicit pairs, receipts and any
            // author intent keep the full original sampling.
            if scan && like.is_none() && unmeasured.is_empty() && times.len() > 3 {
                if let Some(groups) = rigid_joints(&shown, &l, clip).and_then(|j| rigid_groups(&l, &j)) {
                    let by_name: HashMap<_,_> = l.groups.iter().enumerate().map(|(i,g)| (g.0.as_str(),i)).collect();
                    let candidates: Vec<_> = built.iter().enumerate().filter(|(_, b)| {
                        let default = |s: &Side| by_name.get(s.name.as_str()).copied()
                            .filter(|&i| s.bones.is_empty() && s.parts == l.groups[i].1);
                        !b.pair.one_skin() && !b.pair.joined && b.judge.meant.is_empty() &&
                            default(&b.sides[0]).zip(default(&b.sides[1])).is_some_and(|(a,b)| a != b && groups[a].together(&groups[b]))
                    }).collect();
                    if !candidates.is_empty() {
                        let samples: Vec<_> = [times[0], times[times.len()/2], *times.last().unwrap()].into_iter().map(|t| {
                            let pose = shown.pose(index, Some((clip, t)))?;
                            if built.len() > 2 { pose.cross_all(&l.mesh); }
                            Ok((t, pose))
                        }).collect::<Result<_>>()?;
                        if still.get().is_none() { let _ = still.set(shown.pose(index, None)?); }
                        let magnitude = samples.iter().flat_map(|(_, p)| &p.p).fold(l.mesh.height(), |m, x| m.max(x.abs() as f64));
                        let guard = 1e-5_f64.max(64.0 * f32::EPSILON as f64 * magnitude);
                        tracks.extend(candidates.par_iter().filter_map(|(i,b)| rigid_track(&l, b, clip, &samples, still.get().unwrap(), *times.last().unwrap(), guard).map(|t| (*i,t))).collect::<Vec<_>>());
                    }
                }
            }
            let rigid: Vec<bool> = (0..built.len()).map(|i| tracks.contains_key(&i)).collect();
            let rigid_count = tracks.len();
            for (k, some) in times.chunks(32).enumerate() {
                let seen: Vec<Vec<(usize, Moment)>> = some.par_iter().map(|&t| {
                    let pose = shown.pose(index, Some((clip, t)))?;
                    if built.len() > 2 { pose.cross_all(&l.mesh); }
                    Ok(built.iter().enumerate().filter_map(|(i, b)| {
                        if rigid[i] { return None; }
                        let m = look(&l, &b.pair, &b.judge, clip, t, &pose, !keep[i]);
                        (keep[i] || b.judge.state(&m) != State::Apart || m.r.seat > enough).then_some((i, m))
                    }).collect())
                }).collect::<Result<_>>()?;
                for (n, row) in seen.into_iter().enumerate() { for (i, m) in row {
                    if keep[i] { kept[i].push(m); } else { tracks.entry(i).or_default().add(&built[i].judge, 32 * k + n, m); }
                } }
            }
            let (mut added, mut cut) = (0, false);
            for (i, b) in built.iter().enumerate() {
                let (track, cover) = if keep[i] {
                    let (all, cover) = watch(&shown, &l, &b.pair, &b.judge, clip, span, std::mem::take(&mut kept[i]))?;
                    let mut track = Track::default();
                    for (n, m) in all.into_iter().enumerate() { track.add(&b.judge, n, m); }
                    (Some(track), cover)
                } else { (tracks.remove(&i).map(|t| Track { count: if t.rigid_samples > 0 { t.rigid_samples } else { times.len() }, ..t }), Cover::default()) };
                added += cover.added;
                cut |= cover.cut;
                if let Some(t) = track.as_ref().filter(|t| t.unsure) {
                    let f = t.fold.as_ref().unwrap();
                    unmeasured.push(json!({"between": [b.sides[0].name, b.sides[1].name], "clip": clip, "lod": index, "path": b.judge.meant.last().map(|m| m.path.clone()), "why": format!("their skin folds {} m deep beside their join at {} s. They are one skin there, so it can't be told from a bend. Look at it", r(f.deep), r(f.t))}));
                }
                // A pair that only folds beside its join is told of, though it isn't wrong.
                if let Some(f) = track.as_ref().filter(|t| scan && !t.inside && !t.wrong).and_then(|t| t.fold.as_ref()) { folds.push((f.deep, fold_row(&l, &b.sides, clip, f))); }
                match track.filter(|t| !scan || t.inside || t.wrong) {
                    Some(track) => found.push(row(&shown, &l, b, clip, track, &cover, &still)?),
                    None => { clear += 1; if cleared.len() <= 12 { cleared.push(json!([b.sides[0].name, b.sides[1].name, clip])); } }
                }
            }
            coverage.push(json!({"clip": clip, "from": r(span.0), "to": r(span.1), "keysAndMiddles": times.len(), "closerLooks": added, "ranOut": cut}));
            if rigid_count > 0 { coverage.last_mut().unwrap()["rigidPairs"] = json!(rigid_count); }
        }
        lods.push(json!({"lod": index, "name": l.name, "mesh": l.digest, "triangles": l.part.len(), "toleranceM": r(enough), "coverage": coverage}));
        if let Some(before) = like { compare(&shown, &l, &patches, &said, a, before, lods.last().unwrap(), &found, enough, &mut comparison)?; }
        drawn.push(l);
    }
    // Named measurements retain their previous actual-violation ordering.
    // For a scan, order the same measured rows/witnesses by review priority.
    found.sort_by(|x: &Found, y: &Found| {
        let actual = || y.wrong.map_or(0.0, |w| w.1).total_cmp(&x.wrong.map_or(0.0, |w| w.1)).then(y.row["worst"]["depthM"].as_f64().unwrap_or(0.0).total_cmp(&x.row["worst"]["depthM"].as_f64().unwrap_or(0.0)));
        if scan { x.review.kind.group().cmp(&y.review.kind.group()).then(y.review.amount.total_cmp(&x.review.amount)).then_with(actual) }
        else { actual() }
    });
    if scan {
        for f in &mut found {
            f.row["reviewPriority"] = json!(f.review.kind.name());
            if let Some(w) = f.review.worsening { f.row["worsenedByM"] = json!(r(w)); }
            if f.review.kind == ReviewKind::NewOrWorsened && f.row.get("atRestM").is_some() {
                f.row["next"] = json!(format!("They overlap at rest, and this clip makes it worse. Move one in the recipe if the rest pose is wrong, and look at the turns in motion.clips.{} to reduce the added overlap.", f.clip));
            }
        }
    }
    let mut report = json!({"file": path.display().to_string(), "units": {"length": "m", "time": "s"}, "toleranceM": r(enough), "lods": lods,
        // Nobody knows while something that is meant wasn't measured.
        "asMeant": if found.iter().any(|f| f.wrong.is_some()) { json!(false) } else if unmeasured.is_empty() { json!(true) } else { Value::Null },
        "pairs": found.iter().filter(|f| !scan || f.review.kind != ReviewKind::Estimate).map(|f| f.row.clone()).collect::<Vec<_>>(),
        "note": "Only sampled times under coverage; no continuous clearance. toleranceM defaults to 0.001 of each LOD height (top-level: last measured LOD). depthM is inside distance, gapM excludes joined seats, byM is the intent violation, atRestM is existing overlap, setInM is mounting seat depth. asMeant:null means incomplete. Joint degrees are linear single-joint estimates ignoring limits; >45 degrees omitted."});
    if j::arr(&report, "lods").iter().any(|l| j::arr(l, "coverage").iter().any(|c| c.get("rigidPairs").is_some())) {
        report["rigidNote"] = json!("rigidSamples/rigidPairs: three agreeing real samples on constant relative rigid geometry; each depth agrees with the first within 0.00001 m. Not a separate measurement at every frame; named pairs use full sampling.");
    }
    if !unmeasured.is_empty() { report["unmeasured"] = json!(unmeasured); }
    if shown.built.onto.is_none() { report["mounts"] = json!("The file doesn't say which parts were built onto each other, so parts that share no skin and overlap at rest are reported. Build it again with this version to leave out what is mounted there."); }
    if !folds.is_empty() {
        folds.sort_by(|a, b| b.0.total_cmp(&a.0));
        report["seatFolds"] = json!({"count": folds.len(), "deepest": folds.into_iter().take(8).map(|f| f.1).collect::<Vec<_>>(),
            "note": "These fold deeper beside their join than at rest. A little is normal where a joint bends. They aren't counted as clear of it, or as wrong. If one looks bad, bend it less, share the bend among more joints, or change how the skin blends there (skin.paint)."});
    }
    if scan {
        report["reviewOrder"] = json!("Observed new or worsened overlap (increase over rest greater than tolerance) and authored violations (actual byM) first; existing overlap and as-meant contact next.");
        report["estimates"] = json!(found.iter().filter(|f| f.review.kind == ReviewKind::Estimate).map(|f| f.row.clone()).collect::<Vec<_>>());
        if !j::arr(&report, "estimates").is_empty() {
            report["estimateNote"] = json!("These depths are estimates, not verified inside measurements. Each worst.estimate says why. They are not ranked against the measured pairs.");
        }
        report["clear"] = json!(clear);
        report["next"] = json!("This looked for parts inside each other, at the keys and between them. Name two with --between A,B to see when they meet, how near they come and what moves them.");
        if found.iter().all(|f| f.level == levels[0]) && clear <= 12 { report["clearPairs"] = json!(cleared); }
    }
    if let Some(before) = like {
        for p in receipt_pairs(before).filter(|p| !levels.iter().any(|l| p["lod"] == *l)) { comparison.push(json!({"between": p["between"], "clip": p["clip"], "lod": p["lod"], "gone": "that detail level was not measured"})); }
        report["comparison"] = json!(comparison);
        report["comparisonNote"] = json!("sameTime/changeM compares the old worst time; worstNow/worstChangeM compares each run's worst. Negative change is better. Changed intent/coverage makes readings incomparable as-is; samePlaces is stale if the mesh changed.");
    }
    if let Some(dir) = out {
        gb_core::file_access::create_dir_all(dir)?;
        if let Some(f) = found.first().filter(|f| !f.row["worst"]["places"].is_null()) {
            let l = drawn.iter().find(|l| l.index == f.level).unwrap();
            let sheet = dir.join("touch.png");
            draw(&shown, l, f)?.save(&sheet)?;
            report["sheet"] = json!(sheet);
            if a.video { let to = dir.join("touch.mp4"); film(&shown, l, f, &to)?; report["video"] = json!(to); }
        }
        report["report"] = json!(dir.join("touch.json"));
        gb_core::file_access::write(dir.join("touch.json"), crate::jsfmt::pretty(&report) + "\n")?;
    }
    report["seconds"] = json!(round_dp(began.elapsed().as_secs_f64(), 2));
    Ok(report)
}

/// One pair in one clip: each stretch of time that they touch, and the worst of it.
fn row(s: &Shown, l: &Level, two: &Two, clip: &str, track: Track, cover: &Cover, still: &OnceLock<Posed>) -> Result<Found> {
    let Two { sides, pair, judge } = two;
    let names = [sides[0].name.as_str(), sides[1].name.as_str()];
    let worst = track.worst.as_ref().context("no times")?;
    let spans: Vec<Value> = track.spans.iter().map(|x| {
        let mut v = json!({"from": r(x.from), "to": r(x.to), "peakTime": r(x.peak.0), "depthM": r(x.peak.1)});
        if let Some((what, by)) = x.peak.2 { v["wrong"] = json!(what); v["byM"] = json!(r(by)); }
        v
    }).collect();
    let wrong = judge.wrong(worst);
    let mut out = json!({"between": names, "clip": clip, "lod": l.index, "joined": pair.joined, "spans": spans, "worst": tell(s, l, pair, names, judge, clip, worst)?, "times": track.count});
    if track.rigid_samples > 0 { out["rigidSamples"] = json!(track.rigid_samples); }
    if let Some(f) = &track.fold { out["seatFold"] = fold_row(l, sides, clip, f); }
    if pair.joined { out["seatReachM"] = json!(r(pair.reach)); }
    if cover.cut { out["ranOut"] = json!("not every close pass was looked into. Narrow it with --from and --to"); }
    if worst.r.spots.is_none() { out["note"] = json!("Nothing past their seat comes near."); }
    let mut at_rest = 0.;
    if let Some((what, _)) = wrong {
        // How they were built, which no clip changes.
        if still.get().is_none() { let _ = still.set(s.pose(l.index, None)?); }
        let was = pair.measure_touch(&l.mesh, still.get().unwrap(), judge.enough);
        at_rest = was.depth;
        let was = if worst.meant.is_some() { was.depth.max(was.set) } else { was.depth };
        if was > judge.enough { out["atRestM"] = json!(r(was)); }
        out["next"] = next_step(clip, names, what, was > judge.allowed(worst) + judge.enough);
    }
    let review = review_rank(worst.r.doubt.is_some(), wrong, worst.meant.is_some(), worst.r.depth, at_rest, judge.enough);
    Ok(Found { names: names.map(String::from), clip: clip.into(), level: l.index, peak: worst.t, wrong, review, row: out })
}

/// Where the skin of two parts folds deepest beside their join, beyond the rest pose.
fn fold_row(l: &Level, sides: &[Side; 2], clip: &str, f: &Fold) -> Value {
    let mut v = json!({"between": [sides[0].name, sides[1].name], "clip": clip, "lod": l.index, "time": r(f.t), "seatM": r(f.deep)});
    if let Some((spots, points)) = &f.at { v["places"] = json!([0, 1].map(|k| place(l, spots[k], points[k], &sides[k].name))); }
    v
}

/// Each pair of an earlier report on this level again: at the time that was worst
/// then, and at what is worst now, which can be another time.
#[allow(clippy::too_many_arguments)]
fn compare(s: &Shown, l: &Level, patches: &Patches, said: &Said, a: &Args, before: &Value, now: &Value, found: &[Found], enough: f64, out: &mut Vec<Value>) -> Result<()> {
    // How far a moment is from what was meant, which is what an edit should bring down.
    let brief = |w: &Value| { let mut v = json!({"time": w["time"], "depthM": w["depthM"], "byM": w["byM"].as_f64().unwrap_or(0.0)}); for k in ["gapM", "setInM", "wrong"] { if !w[k].is_null() { v[k] = w[k].clone(); } } v };
    let intent = |w: &Value| w["meant"]["as"].as_str().map_or("nothing".to_string(), |k| format!("{k} {}", w["meant"]["limitM"]));
    let old = before["lods"].as_array().into_iter().flatten().find(|b| b["lod"] == l.index);
    let looked = |lod: Option<&Value>, clip: &str| lod.and_then(|b| j::arr(b, "coverage").iter().find(|c| c["clip"] == clip)).cloned().unwrap_or(Value::Null);
    for p in receipt_pairs(before).filter(|p| p["lod"] == l.index) {
        let (Some(x), Some(y), Some(clip), Some(t)) = (p["between"][0].as_str(), p["between"][1].as_str(), j::s(p, "clip"), p["worst"]["time"].as_f64()) else { continue };
        let mut v = json!({"between": [x, y], "clip": clip, "lod": l.index});
        if !s.clips().iter().any(|c| c == clip) { v["gone"] = json!("the clip is not in this file"); out.push(v); continue; }
        let (Ok(xs), Ok(ys)) = (sides(l, x), sides(l, y)) else { v["gone"] = json!("a part is not in this file"); out.push(v); continue };
        let two = [xs[0].clone(), ys[0].clone()];
        let pair = match pair_up(l, patches, &two, a.seat) { Ok(p) => p, Err(why) => { v["gone"] = json!(why); out.push(v); continue } };
        let judge = judge(&two, Some(&pair), said, s.unit, enough);
        let pose = s.pose(l.index, Some((clip, t)))?;
        let after = tell(s, l, &pair, [x, y], &judge, clip, &look(l, &pair, &judge, clip, t, &pose, false))?;
        let (was, is) = (brief(&p["worst"]), brief(&after));
        let by = |v: &Value| v["byM"].as_f64().unwrap_or(0.0);
        v["changeM"] = json!(r(by(&is) - by(&was)));
        (v["before"], v["sameTime"]) = (was.clone(), is);
        if let Some(f) = found.iter().find(|f| f.level == l.index && f.clip == clip && f.names == [x, y]) {
            let peak = brief(&f.row["worst"]);
            v["worstChangeM"] = json!(r(by(&peak) - by(&was)));
            v["worstNow"] = peak;
            let folded = [p, &f.row].map(|p| p["seatFold"]["seatM"].as_f64().unwrap_or(0.0));
            if folded != [0.0; 2] { v["seatFoldM"] = json!({"before": folded[0], "now": folded[1]}); }
        }
        if intent(&p["worst"]) != intent(&after) { v["intentChanged"] = json!({"before": p["worst"]["meant"], "now": after["meant"]}); }
        let (c, d) = (looked(old, clip), looked(Some(now), clip));
        if ["from", "to", "keysAndMiddles"].iter().any(|k| c[k].as_f64() != d[k].as_f64()) { v["coverageChanged"] = json!({"before": c, "now": d}); }
        // A triangle's number means nothing on another mesh.
        let same = old.is_some_and(|b| b["mesh"] == l.digest.as_str());
        let spot = |k: usize| -> Option<Spot> { let q = &p["worst"]["places"][k]; Some(Spot { face: q["triangle"].as_u64()? as usize, share: j::v3(&q["share"])? }).filter(|s| s.face < l.part.len()) };
        match (same, spot(0), spot(1)) {
            (true, Some(m), Some(n)) => v["samePlacesApartM"] = json!(r(len(sub(l.mesh.at(&pose.p, m), l.mesh.at(&pose.p, n))))),
            (false, Some(_), _) => v["samePlaces"] = json!("stale: the mesh has changed, so the places in the earlier report are not on it"),
            _ => {}
        }
        out.push(v);
    }
    Ok(())
}

const PINK: [f32; 3] = [0.80, 0.33, 0.50];
const BLUE: [f32; 3] = [0.30, 0.46, 0.72];
const CLAY: [f32; 3] = [0.62, 0.60, 0.56];

/// The skin as the picture shows it: the two parts in color, the rest as clay.
fn dressed(l: &Level, pose: &Posed, on: &dyn Fn(usize) -> Option<[f32; 3]>) -> Vec<RenderMesh> {
    let mut m = RenderMesh::default();
    for f in 0..l.part.len() {
        let Some(c) = on(f) else { continue };
        for k in 0..3 {
            let v = l.mesh.indices[3 * f + k] as usize;
            m.indices.push((m.positions.len() / 3) as u32);
            m.positions.extend(&pose.p[3 * v..3 * v + 3]);
            m.normals.extend(&pose.n[3 * v..3 * v + 3]);
            m.colors.extend(c);
        }
    }
    vec![m]
}

/// Bones as lines, those of each side in its color.
fn bones(s: &Shown, img: &mut Image, cam: &Camera, at: &[V3], own: &[Vec<String>; 2]) {
    for (i, b) in s.bones.iter().enumerate() {
        if b.name.starts_with("socket_") || b.name.starts_with("contact_") { continue; }
        let Some(p) = b.parent else { continue };
        if matches!(&s.from, From::File(g) if g.glb.json["nodes"][i].get("mesh").is_some()) { continue; }
        let c = if own[0].contains(&b.name) { [205, 60, 110] } else if own[1].contains(&b.name) { [50, 95, 185] } else { [120, 118, 112] };
        polyline(img, cam, &[at[p], at[i]], c);
        dot_at(img, cam, at[i], 2, c);
    }
}

// Shared presentation rule: across the exit direction, on the body's
// outward side, with enough elevation to recognize the silhouette.
pub(crate) fn contact_view_direction(out: V3, middle: V3, center: V3) -> V3 {
    let across = cross(out, if out[1].abs() < 0.8 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] });
    let across = norm(if dot(across, sub(middle, center)) < 0.0 { scale(across, -1.0) } else { across });
    norm(add(across, [0.0, 0.25, 0.0]))
}

struct Scene { cam: Camera, sides: [Side; 2], bones: [Vec<String>; 2], points: [V3; 2] }

fn scene(s: &Shown, l: &Level, f: &Found, wide: bool) -> Result<Scene> {
    let two = [0, 1].map(|k| sides(l, &f.names[k]).map(|mut s| s.remove(0)));
    let [a, b] = two;
    let sides = [a?, b?];
    let w = &f.row["worst"];
    let points = [0, 1].map(|k| j::v3(&w["places"][k]["at"]).unwrap_or([0.0; 3]));
    let out = j::v3(&w["out"]).unwrap_or([0.0, 1.0, 0.0]);
    let pose = s.pose(l.index, Some((&f.clip, f.peak)))?;
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in pose.p.chunks_exact(3) { for k in 0..3 { lo[k] = lo[k].min(p[k] as f64); hi[k] = hi[k].max(p[k] as f64); } }
    let center = lerp3(lo, hi, 0.5);
    let middle = lerp3(points[0], points[1], 0.5);
    // Across the way out, so that depth shows, from the side the skin is on.
    let direction = contact_view_direction(out, middle, center);
    let deep = len(sub(points[0], points[1]));
    let (target, size) = if wide { (center, 0.55 * len(sub(hi, lo))) } else { (middle, (3.0 * deep).max(0.16 * l.mesh.height())) };
    let d = size / 15f64.to_radians().sin();
    let cam = Camera { eye: add(target, scale(direction, d)), target, fov_deg: 30.0, near: 0.02 * d, far: 20.0 * d };
    // The bones that lead each side's skin.
    let mut lead = [vec![], vec![]];
    for f in 0..l.part.len() { for k in 0..2 { if sides[k].has(l, f) { let n = &l.names[l.led[f] as usize]; if !lead[k].contains(n) { lead[k].push(n.clone()); } } } }
    Ok(Scene { cam, sides, bones: lead, points })
}

fn draw(s: &Shown, l: &Level, f: &Found) -> Result<Image> {
    let (near, far) = (scene(s, l, f, false)?, scene(s, l, f, true)?);
    let opts = Options { width: 320, height: 260, ground: false, ..Default::default() };
    let color = |c: usize| if near.sides[0].has(l, c) { PINK } else if near.sides[1].has(l, c) { BLUE } else { CLAY };
    let (d, keys, _) = s.times(&f.clip)?;
    // Before and after: where that touch starts and ends, or the keys beside it.
    let span = j::arr(&f.row, "spans").iter().find(|x| x["from"].as_f64() <= Some(f.peak + 1e-4) && x["to"].as_f64() >= Some(f.peak - 1e-4));
    let beside = |k: &str, step: f64| span.and_then(|x| x[k].as_f64()).filter(|t| (t - f.peak).abs() > 1e-3).unwrap_or(f.peak + step * d / keys.len().max(2) as f64).clamp(0.0, d);
    let shot = |t: f64, cam: &Camera, on: &dyn Fn(usize) -> Option<[f32; 3]>, dots: bool| -> Result<Image> {
        let mut img = render(&dressed(l, &s.pose(l.index, Some((&f.clip, t)))?, on), cam, &opts);
        if dots { dot_at(&mut img, cam, near.points[0], 4, [255, 255, 255]); dot_at(&mut img, cam, near.points[0], 2, [205, 30, 90]); dot_at(&mut img, cam, near.points[1], 4, [255, 255, 255]); dot_at(&mut img, cam, near.points[1], 2, [30, 70, 190]); }
        Ok(img)
    };
    let two = |c: usize| (near.sides[0].has(l, c) || near.sides[1].has(l, c)).then(|| color(c));
    let mut stick = Image::new(opts.width, opts.height, [245, 244, 240]);
    bones(s, &mut stick, &far.cam, &s.skeleton(Some((&f.clip, f.peak)))?, &far.bones);
    for (k, c) in [[205, 30, 90], [30, 70, 190]].into_iter().enumerate() { dot_at(&mut stick, &far.cam, near.points[k], 4, c); }
    let (from, to) = (beside("from", -1.0), beside("to", 1.0));
    let tiles = vec![
        (format!("skeleton {:.2}s", f.peak), stick),
        (format!("whole {:.2}s", f.peak), shot(f.peak, &far.cam, &|c| Some(color(c)), false)?),
        (format!("before {from:.2}s"), shot(from, &near.cam, &two, false)?),
        (format!("worst {:.2}s", f.peak), shot(f.peak, &near.cam, &two, true)?),
        (format!("only {}", f.names[0]), shot(f.peak, &near.cam, &|c| near.sides[0].has(l, c).then_some(PINK), true)?),
        (format!("after {to:.2}s"), shot(to, &near.cam, &two, false)?),
    ];
    let depth = f.row["worst"]["depthM"].as_f64().unwrap_or(0.0);
    let title = format!("{} (pink) and {} (blue) in {}: {}", f.names[0], f.names[1], f.clip, if depth > 0.0 { format!("{}{:.1} mm deep", if f.row["reviewPriority"] == "estimate" {"estimated "} else {""}, 1000.0 * depth) } else { format!("{:.1} mm apart", 1000.0 * f.row["worst"]["gapM"].as_f64().unwrap_or(0.0)) });
    contact_sheet(&tiles, 3, Some(&title))
}

/// The whole clip at its own speed, beside its skeleton, marked while they touch.
fn film(s: &Shown, l: &Level, f: &Found, to: &Path) -> Result<()> {
    let sc = scene(s, l, f, true)?;
    let (d, ..) = s.times(&f.clip)?;
    let opts = Options { width: 480, height: 400, ground: false, ..Default::default() };
    let fps = 30.0;
    let frames = ((2.0 / d.max(1e-3)).ceil().max(1.0) * d * fps).round().max(1.0) as usize;
    let mut enc = Mp4Writer::new(960, 400, fps, to)?;
    let spots = [0, 1].map(|k| { let p = &f.row["worst"]["places"][k]; Some(Spot { face: p["triangle"].as_u64()? as usize, share: j::v3(&p["share"])? }) });
    for chunk in (0..frames).collect::<Vec<_>>().chunks(16) {
        let imgs: Vec<Image> = chunk.par_iter().map(|&i| {
            let t = (i as f64 / fps) % d.max(1e-9);
            let pose = s.pose(l.index, Some((&f.clip, t)))?;
            let skin = dressed(l, &pose, &|c| Some(if sc.sides[0].has(l, c) { PINK } else if sc.sides[1].has(l, c) { BLUE } else { CLAY }));
            let mut left = render(&skin, &sc.cam, &opts);
            let mut right = Image::new(opts.width, opts.height, [245, 244, 240]);
            bones(s, &mut right, &sc.cam, &s.skeleton(Some((&f.clip, t)))?, &sc.bones);
            let on = j::arr(&f.row, "spans").iter().any(|x| x["from"].as_f64() <= Some(t) && x["to"].as_f64() >= Some(t));
            for (k, c) in [[205, 30, 90], [30, 70, 190]].into_iter().enumerate() {
                let Some(q) = spots[k].map(|x| l.mesh.at(&pose.p, x)) else { continue };
                for img in [&mut left, &mut right] { dot_at(img, &sc.cam, q, if on { 5 } else { 2 }, c); }
            }
            let mut all = Image::new(960, 400, [245, 244, 240]);
            all.blit(&left, 0, 0);
            all.blit(&right, 480, 0);
            all.text(8, 6, &format!("{} {t:.2}s{}", f.clip, if on { " touching" } else { "" }), 2, [30, 30, 30]);
            Ok(all)
        }).collect::<Result<_>>()?;
        for img in &imgs { enc.push(img)?; }
    }
    enc.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_priority_does_not_replace_an_authored_violation_with_rest_change() {
        let rest = review_rank(false, Some(("overlap", 0.08)), false, 0.08, 0.08, 0.001);
        let worse = review_rank(false, Some(("overlap", 0.06)), false, 0.06, 0.02, 0.001);
        let new = review_rank(false, Some(("overlap", 0.03)), false, 0.03, 0., 0.001);
        let estimate = review_rank(true, Some(("overlap", 0.3)), false, 0.3, 0.05, 0.001);
        let tiny = review_rank(false, Some(("overlap", 0.0805)), false, 0.0805, 0.08, 0.001);
        let permitted = review_rank(false, None, true, 0.03, 0., 0.001);
        assert_eq!(rest.kind, ReviewKind::Existing);
        assert_eq!(tiny.kind, ReviewKind::Existing);
        assert_eq!(worse.kind, ReviewKind::NewOrWorsened);
        assert_eq!(new.kind, ReviewKind::NewOrWorsened);
        assert!((worse.amount - 0.04).abs() < 1e-12);
        assert!(worse.amount > new.amount);
        assert_eq!(estimate.kind, ReviewKind::Estimate);
        assert_eq!(estimate.worsening, None);
        assert_eq!(permitted.kind, ReviewKind::AsMeant);
        assert!(worse.kind.group() < rest.kind.group() && rest.kind.group() < estimate.kind.group());
        for what in ["too close", "too deep", "does not touch", "goes in"] {
            let authored = review_rank(false, Some((what, 0.07)), true, 0.08, 0.08, 0.001);
            assert_eq!(authored.kind, ReviewKind::AuthoredViolation);
            assert_eq!(authored.amount, 0.07);
            assert_eq!(authored.worsening, None);
            assert_eq!(authored.kind.group(), worse.kind.group());
        }
    }

    #[test]
    fn only_pieces_of_a_row_are_one_part() {
        let parts = ["body", "scutes_1_L", "scutes_2_L", "scutes_1_R", "scutes_2_R", "scutes_9_L", "arm_1", "arm_2", "fin2"].map(String::from);
        let of = |rows: &BTreeMap<String, usize>| grouped(&parts, rows).into_iter().map(|g| (g.0, g.1.len())).collect::<Vec<_>>();
        assert!(of(&BTreeMap::new()).iter().all(|g| g.1 == 1));
        let row = of(&BTreeMap::from([("scutes".to_string(), 2)]));
        let want = [("body", 1), ("scutes_L", 2), ("scutes_R", 2), ("scutes_9_L", 1), ("arm_1", 1), ("arm_2", 1), ("fin2", 1)];
        assert_eq!(row, want.map(|(n, k)| (n.to_string(), k)));
    }
}

// BEGIN RESULT FACTS
pub(crate) fn result_facts(command: &str) -> &'static [(&'static str, &'static str)] {
    match command {
        "motion touch" => &[
            ("asMeant", "True when sampled declared/implicit intent is met; false if measured violation; null if remaining intent is unmeasured and no measured violation."),
            ("atRestM", "At-rest overlap depth in metres; includes full mount set-in when intent is declared."),
            ("byM", "Magnitude of disagreement with contact intent, in metres."),
            ("changeM", "Change in byM at the earlier report's worst time, new minus old (m)."),
            ("coverageChanged", "Earlier and current sampling interval/key-and-midpoint count differ; not equivalent comparisons."),
            ("gapM", "Separation of surfaces in metres, excluding the join seat for joined parts."),
            ("intentChanged", "Earlier and current declared contact intent differ."),
            ("ranOut", "Adaptive close-pass sampling budget exhausted; coverage is incomplete."),
            ("reviewCounts", "Count of all measured review-priority groups and uncertain estimates, including omitted console rows."),
            ("reviewPriority", "Broad measured pair classification: newOrWorsened, authoredViolation, existing or asMeant; uncertain estimates separately. New/worsened means depth increased beyond tolerance."),
            ("rigidSamples", "Number of actual samples reused for a pair with constant relative rigid geometry, not every posed time measured individually."),
            ("samePlaces", "Earlier witness locations are stale when mesh changed, rather than valid correspondence."),
            ("samePlacesApartM", "Distance between identical earlier mesh witness locations now, in metres."),
            ("sameTime", "Current contact measure at earlier report's worst time (seconds)."),
            ("seatFold", "Deepened overlap beside the joined seat beyond rest; witness and time, depth in metres."),
            ("seatFolds", "Count and worst rows of overlaps confined to joined seats; deep fused skin can remain unmeasured."),
            ("seatM", "Measured overlap confined to a join seat (m); inside seatFold the reported depth is increase beyond rest."),
            ("worsenedByM", "Increase in new overlap depth over rest, in metres."),
            ("worstChangeM", "New worst byM minus earlier worst byM (m), which may occur at another time."),
            ("worstNow", "Current worst contact measurement (time in seconds, depth/gap/violation in metres)."),
            ("restAt", "Rest coordinates of the same surface witness, in metres; not the current posed point."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
