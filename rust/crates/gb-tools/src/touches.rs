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
use gb_motion::touch::{face_parts, lever, travels, Kind, Meant, Mesh, Pair, Posed, Reading, Spot};
use gb_render::{contact_sheet, render, scene::GlbAsset, video::Mp4Writer, Camera, Image, Options, RenderMesh};
use rayon::prelude::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

pub const USAGE: &str = "motion touch GLB|RECIPE [--between A,B ...] [--clips a,b] [--from S] [--to S] [--lod N|all] [--recipe RECIPE] [--seat M] [--tolerance M] [--voxel V] [--like TOUCH.json] [--out DIR] [--video]";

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
    /// Metres to a recipe unit.
    unit: f64,
}

/// One detail level of it.
struct Level {
    index: usize,
    name: String,
    mesh: Mesh,
    /// The part of each triangle, and the bone that moves most of it.
    part: Vec<u32>,
    parts: Vec<String>,
    led: Vec<u32>,
    names: Vec<String>,
    joints: Vec<[usize; 4]>,
    weights: Vec<[f64; 4]>,
    digest: String,
}

/// The rows of a scale or feather row count as one part: `scutes_12_L` is `scutes_L`.
fn row_of(name: &str) -> String {
    let (base, side) = ["_L", "_R"].iter().find_map(|s| name.strip_suffix(s).map(|b| (b, *s))).unwrap_or((name, ""));
    match base.rsplit_once('_') { Some((b, n)) if !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()) => format!("{b}{side}"), _ => name.to_string() }
}

impl Shown {
    fn load(path: &Path, a: &Args) -> Result<(Shown, Option<Recipe>)> {
        let bytes = std::fs::read(path).with_context(|| path.display().to_string())?;
        if bytes.starts_with(b"glTF") {
            let glb = GlbAsset::load(&bytes)?;
            let nodes = glb.glb.json["nodes"].as_array().cloned().unwrap_or_default();
            let mut bones: Vec<Bone> = nodes.iter().map(|n| Bone { name: n["name"].as_str().unwrap_or("").into(), parent: None }).collect();
            for (i, n) in nodes.iter().enumerate() { for c in n["children"].as_array().into_iter().flatten().filter_map(Value::as_u64) { if let Some(b) = bones.get_mut(c as usize) { b.parent = Some(i); } } }
            return Ok((Shown { unit: meters_per_unit(&glb), from: From::File(glb), bones }, None));
        }
        ensure!(!a.every_lod && a.lod.unwrap_or(0) == 0, "a recipe has only its clay to measure. Build it, then give the GLB to measure a detail level");
        let recipe = Recipe::load(path)?;
        let whole = recipe.expanded()?.into_owned();
        let mut asset = gb_rig::assemble(&whole, &gb_rig::AssembleOptions { voxel: a.voxel, ..Default::default() })?;
        let mut clips = gb_motion::build_clips(&asset, &whole, a.clips.as_deref())?;
        let unit = gb_game::resolve_scale(&asset, &whole, None)?.meters_per_unit;
        gb_game::scale_asset(&mut asset, &mut clips, unit);
        let bones = asset.bones.iter().map(|b| Bone { name: b.name.clone(), parent: b.parent }).collect();
        Ok((Shown { from: From::Clay(Box::new(asset), clips), bones, unit }, Some(recipe)))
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
        // One part to a row of pieces.
        let mut all: Vec<String> = vec![];
        let to: Vec<u32> = parts.iter().map(|p| { let r = row_of(p); let r = if parts.contains(&r) { p.clone() } else { r }; all.iter().position(|x| *x == r).unwrap_or_else(|| { all.push(r); all.len() - 1 }) as u32 }).collect();
        let own: Vec<u32> = own.iter().map(|r| to[*r as usize]).collect();
        let led: Vec<u32> = joints.iter().zip(&weights).map(|(i, w)| lead(i, w) as u32).collect();
        let mut h = Sha256::new();
        for x in &rest { h.update(x.to_le_bytes()); }
        for x in &indices { h.update(x.to_le_bytes()); }
        let digest = format!("{:x}", h.finalize())[..16].to_string();
        Ok(Level { index, name, part: face_parts(&indices, &own), led: face_parts(&indices, &led), mesh: Mesh::new(rest, indices), parts: all, names, joints, weights, digest })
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
    fn has(&self, l: &Level, f: usize) -> bool { self.parts.contains(&l.part[f]) || self.bones.contains(&l.led[f]) }
}

/// The sides a name stands for: one, or one for each of a pair.
fn sides(l: &Level, name: &str) -> Result<Vec<Side>> {
    let find = |n: &str| -> Option<Side> {
        let mut s = Side { name: n.to_string(), parts: vec![], bones: vec![] };
        for piece in n.split('+') {
            match piece.strip_prefix("bone:") {
                Some(b) => s.bones.push(l.names.iter().position(|x| x == b)? as u32),
                None => s.parts.push(l.parts.iter().position(|x| x == piece)? as u32),
            }
        }
        Some(s)
    };
    if let Some(s) = find(name) { return Ok(vec![s]); }
    // Each piece that has two sides goes to its own.
    let sided = |side: &str| name.split('+').map(|p| if find(p).is_some() { p.to_string() } else { format!("{p}{side}") }).collect::<Vec<_>>().join("+");
    let both: Vec<Side> = ["_L", "_R"].iter().filter_map(|s| find(&sided(s))).collect();
    ensure!(!both.is_empty(), "no part or bone is called {name:?} on {}. Its parts are {}. Write bone:NAME for the skin a bone moves", l.name, l.parts.join(", "));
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
    let rows = match Meant::read(recipe) {
        Ok(rows) => rows,
        Err(e) => return vec![e.downcast::<Diagnostic>().unwrap_or_else(|e| Diagnostic::error("recipe.invalidField", recipe.name(), "/motion/touches", e.to_string(), "Correct the row"))],
    };
    let parts: Vec<String> = layout.regions.iter().flat_map(|r| [r.clone(), row_of(r)]).collect();
    let is = |n: &str| match n.strip_prefix("bone:") { Some(b) => layout.bones.iter().any(|x| x.name == b), None => parts.iter().any(|p| p == n) };
    let mut out = vec![];
    for m in &rows {
        for (k, name) in m.between.iter().enumerate() {
            for n in name.split('+').filter(|n| !is(n) && !["_L", "_R"].iter().any(|s| is(&format!("{n}{s}")))) {
                out.push(Diagnostic::error("rig.orphanBinding", n, format!("{}/between/{k}", m.path), "no part or bone has this name", format!("Use a part ({}), or bone:NAME for the skin a bone moves", layout.regions.join(", "))));
            }
        }
        for (k, c) in m.clips.iter().enumerate().filter(|(_, c)| recipe.get("motion")["clips"].get(c.as_str()).is_none() && !j::arr(recipe.get("motion"), "include").iter().any(|i| i == c.as_str())) {
            out.push(Diagnostic::error("motion.unknownClip", c, format!("{}/clips/{k}", m.path), "no clip has this name", "Use a clip in motion.clips or motion.include, or leave clips out for all of them"));
        }
    }
    out
}

/// What the recipe says of holds: a limb on the skin of a part rests on it.
fn held(recipe: &Recipe) -> Vec<Meant> {
    recipe.get("motion")["clips"].as_object().into_iter().flatten().filter(|(_, c)| c.get("base").is_none()).flat_map(|(clip, c)| {
        j::arr(c, "ops").iter().enumerate().filter_map(move |(i, o)| {
            if o["op"] != "hold" { return None; }
            let on = o["to"].as_str()?.strip_prefix("skin:")?;
            Some(Meant { path: format!("/motion/clips/{}/ops/{i}", gb_core::diagnostic::pointer(clip)), between: [o["limb"].as_str()?.into(), on.into()], kind: Kind::Rest, gap: 0.0, depth: 0.0, clips: vec![clip.clone()], span: (j::f(o, "start", 0.0), j::f(o, "end", f64::INFINITY)) })
        })
    }).collect()
}

/// Whether one moment is as it was meant, and by how much not.
#[derive(Clone, Copy, PartialEq, Debug)]
enum State { Apart, Touching, Inside }

struct Moment { t: f64, r: Reading, meant: Option<usize>, some: [Vec<V3>; 2] }

struct Judge<'a> { itself: bool, meant: Vec<&'a Meant>, unit: f64, enough: f64 }

impl Judge<'_> {
    fn state(&self, r: &Reading) -> State {
        if r.depth > self.enough { State::Inside } else if r.depth > 0.0 || r.gap.is_some_and(|g| g <= self.enough) { State::Touching } else { State::Apart }
    }
    /// Rows further down the recipe have the last word.
    fn on(&self, clip: &str, t: f64) -> Option<usize> { (0..self.meant.len()).rev().find(|&i| self.meant[i].on(clip, t)) }
    fn allowed(&self, m: &Moment) -> f64 { m.meant.map_or(0.0, |i| self.meant[i].depth * self.unit) }
    /// What is wrong, and by how many metres.
    fn wrong(&self, m: &Moment) -> Option<(&'static str, f64)> {
        let row = m.meant.map(|i| self.meant[i]);
        let over = m.r.depth - self.allowed(m);
        if over > self.enough { return Some((match row { None if self.itself => "folds into itself", None => "overlap", Some(w) if w.kind == Kind::Press => "too deep", _ => "goes in" }, over)); }
        match row {
            Some(w) if w.kind == Kind::Clear => { let short = w.gap * self.unit - m.r.gap.unwrap_or(if m.r.depth > 0.0 { 0.0 } else { f64::INFINITY }); (short > self.enough).then_some(("too close", short)) }
            Some(_) if self.state(&m.r) == State::Apart => Some(("does not touch", m.r.gap.unwrap_or(0.0))),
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
        let deepest = (0..all.len()).filter(|&i| judge.state(&all[i].r) == State::Inside).max_by(|&a, &b| all[a].r.depth.total_cmp(&all[b].r.depth).then(b.cmp(&a)));
        let more: Vec<f64> = (1..all.len()).filter(|&i| {
            let (a, b) = (&all[i - 1], &all[i]);
            if b.t - a.t < 2.0 * STEP || b.t <= span.0 || a.t >= span.1 { return false; }
            let (x, y) = (judge.state(&a.r), judge.state(&b.r));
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
    let mut v = json!({"time": r(m.t), "state": match judge.state(&m.r) { State::Apart => "apart", State::Touching => "touching", State::Inside => "inside" }, "depthM": r(m.r.depth)});
    if let Some(g) = m.r.gap { v["gapM"] = json!(r(g)); }
    if let Some(i) = m.meant { v["meant"] = json!({"as": judge.meant[i].kind.name(), "allowedM": r(judge.allowed(m)), "path": judge.meant[i].path}); }
    if let Some((what, by)) = judge.wrong(m) { v["wrong"] = json!(what); v["byM"] = json!(r(by)); }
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
        for &b in chains[k].iter().take_while(|b| !chains[1 - k].contains(b)) {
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
fn next_step(clip: &str, names: [&str; 2], what: &str) -> Value {
    json!(match what {
        "does not touch" => format!("Bring them together in motion.clips.{clip}, or change when the touch is meant."),
        "folds into itself" => format!("Turn the joints less in motion.clips.{clip}, share the bend among more of them, or change how the skin blends there (skin.paint)."),
        "too close" => format!("Turn one of the joints away in motion.clips.{clip}, or lower the gap."),
        _ => format!("Look at the skeleton first. If the pose is wrong, turn one of the joints in motion.clips.{clip}. If {} should rest on or press into {}, say so in motion.touches.", names[0], names[1]),
    })
}

struct Found { names: [String; 2], clip: String, level: usize, peak: f64, wrong: Option<(&'static str, f64)>, row: Value }

/// Measure a file or recipe. `like` is an earlier report to measure again.
pub fn command(path: &Path, recipe: Option<Recipe>, a: &Args, like: Option<&Value>, out: Option<&Path>) -> Result<Value> {
    let began = std::time::Instant::now();
    let (shown, own) = Shown::load(path, a)?;
    let recipe = recipe.or(own);
    let mut meant = recipe.as_ref().map(held).unwrap_or_default();
    if let Some(recipe) = &recipe { meant.extend(Meant::read(recipe)?); }
    let have = shown.clips();
    // The same clips as last time.
    let asked = a.clips.clone().or_else(|| like.map(|l| { let mut c: Vec<String> = j::arr(l, "pairs").iter().filter_map(|p| j::s(p, "clip").map(String::from)).collect(); c.dedup(); c.sort(); c.dedup(); c }));
    for c in asked.iter().flatten() { ensure!(have.contains(c), "no clip is called {c:?}. There are {}", have.join(", ")); }
    let clips = asked.unwrap_or(have);
    ensure!(!clips.is_empty(), "there are no clips to measure");
    let levels: Vec<usize> = if a.every_lod { (0..shown.levels()).collect() } else { vec![a.lod.or_else(|| like.and_then(|l| l["lods"][0]["lod"].as_u64()).map(|x| x as usize)).unwrap_or(0)] };
    let named: Vec<(String, String)> = if a.between.is_empty() { like.into_iter().flat_map(|l| j::arr(l, "pairs")).filter_map(|p| Some((p["between"][0].as_str()?.to_string(), p["between"][1].as_str()?.to_string()))).fold(vec![], |mut v, p| { if !v.contains(&p) { v.push(p); } v }) }
        else { a.between.iter().map(|b| b.split_once(',').map(|(a, b)| (a.trim().to_string(), b.trim().to_string())).with_context(|| format!("--between is two parts, A,B: got {b:?}"))).collect::<Result<_>>()? };
    let scan = named.is_empty();
    let (mut found, mut lods, mut clear, mut enough) = (vec![], vec![], vec![], 0.0);
    let mut drawn: Vec<Level> = vec![];
    for &index in &levels {
        let l = shown.level(index)?;
        enough = a.tolerance.unwrap_or(1e-3 * l.mesh.height());
        let mut todo: Vec<[Side; 2]> = vec![];
        if scan { for x in 0..l.parts.len() { for y in x..l.parts.len() { let s = |k: usize| Side { name: l.parts[k].clone(), parts: vec![k as u32], bones: vec![] }; todo.push([s(x), s(y)]); } } }
        for (x, y) in &named { for p in pairs(&l, x, y)? { if !todo.contains(&p) { todo.push(p); } } }
        let built: Vec<([Side; 2], Pair)> = todo.into_par_iter().map(|[x, y]| {
            let own = x == y;
            if !own && (0..l.part.len()).any(|f| x.has(&l, f) && y.has(&l, f)) { bail!("{} and {} share skin, so they can't be measured against each other. Name parts that have none in common", x.name, y.name); }
            let other = |f: usize| y.has(&l, f);
            let pair = Pair::new(&l.mesh, &|f| x.has(&l, f), if own { None } else { Some(&other) }, a.seat);
            if !scan { for (s, p) in [(&x, &pair.a), (&y, pair.other())] { ensure!(!p.is_empty(), "{} has no skin on {}", s.name, l.name); } }
            Ok(([x, y], pair))
        }).collect::<Result<Vec<_>>>()?.into_iter().filter(|(_, p)| !p.a.is_empty() && !p.other().is_empty()).collect();
        let judges: Vec<Judge> = built.iter().map(|([x, y], _)| -> Judge {
            let speaks = |m: &&Meant| pairs(&l, &m.between[0], &m.between[1]).is_ok_and(|p| p.iter().any(|[p, q]| (p.name == x.name && q.name == y.name) || (p.name == y.name && q.name == x.name)));
            Judge { itself: x == y, meant: meant.iter().filter(speaks).collect(), unit: shown.unit, enough }
        }).collect();
        if let Some(recipe) = &recipe { for m in Meant::read(recipe)? { pairs(&l, &m.between[0], &m.between[1]).with_context(|| format!("{}/between", m.path))?; } }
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
            let mut seen: Vec<Vec<Moment>> = times.par_iter().map(|&t| {
                let pose = shown.pose(index, Some((clip, t)))?;
                if built.len() > 2 { pose.cross_all(&l.mesh); }
                Ok(built.iter().zip(&judges).map(|((_, pair), judge)| look(&l, pair, judge, clip, t, &pose, scan)).collect())
            }).collect::<Result<_>>()?;
            let mut by_pair: Vec<Vec<Moment>> = built.iter().map(|_| Vec::with_capacity(times.len())).collect();
            for row in &mut seen { for (own, m) in by_pair.iter_mut().zip(row.drain(..)) { own.push(m); } }
            let (mut added, mut cut) = (0, false);
            for ((([x, y], pair), judge), all) in built.iter().zip(&judges).zip(by_pair) {
                let names = [x.name.as_str(), y.name.as_str()];
                // A scan only finds what is in the way of something. Room for a closer look comes once it is named.
                let (all, cover) = if scan { (all, Cover::default()) } else { watch(&shown, &l, pair, judge, clip, span, all)? };
                added += cover.added;
                cut |= cover.cut;
                if scan && all.iter().all(|m| judge.state(&m.r) != State::Inside && (m.meant.is_none() || judge.wrong(m).is_none_or(|w| w.0 == "does not touch"))) { clear.push(json!([names[0], names[1], clip])); continue; }
                found.push(row(&shown, &l, pair, names, judge, clip, &all, &cover)?);
            }
            coverage.push(json!({"clip": clip, "from": r(span.0), "to": r(span.1), "keysAndMiddles": times.len(), "closerLooks": added, "ranOut": cut}));
        }
        lods.push(json!({"lod": index, "name": l.name, "mesh": l.digest, "triangles": l.part.len(), "coverage": coverage}));
        drawn.push(l);
    }
    // What was not meant first, the worst of it first, then by depth.
    found.sort_by(|x: &Found, y: &Found| y.wrong.map_or(0.0, |w| w.1).total_cmp(&x.wrong.map_or(0.0, |w| w.1)).then(y.row["worst"]["depthM"].as_f64().unwrap_or(0.0).total_cmp(&x.row["worst"]["depthM"].as_f64().unwrap_or(0.0))));
    let mut report = json!({"file": path.display().to_string(), "units": {"length": "m", "time": "s"}, "toleranceM": r(enough), "lods": lods,
        "asMeant": found.iter().all(|f| f.wrong.is_none()),
        "pairs": found.iter().map(|f| f.row.clone()).collect::<Vec<_>>(),
        "note": "Read at the times counted under coverage. Nothing is known between them."});
    if scan {
        clear.dedup();
        report["clear"] = json!(clear.len());
        report["next"] = json!("This looked for parts inside each other, at the keys and between them. Name two with --between A,B to see when they meet, how near they come and what moves them.");
        if found.iter().all(|f| f.level == levels[0]) && clear.len() <= 12 { report["clearPairs"] = json!(clear); }
    }
    if let Some(before) = like { report["comparison"] = compare(&shown, &drawn, a, before, enough)?; }
    if let Some(dir) = out {
        std::fs::create_dir_all(dir)?;
        if let Some(f) = found.first().filter(|f| !f.row["worst"]["places"].is_null()) {
            let l = drawn.iter().find(|l| l.index == f.level).unwrap();
            let sheet = dir.join("touch.png");
            draw(&shown, l, f)?.save(&sheet)?;
            report["sheet"] = json!(sheet);
            if a.video { let to = dir.join("touch.mp4"); film(&shown, l, f, &to)?; report["video"] = json!(to); }
        }
        report["report"] = json!(dir.join("touch.json"));
        std::fs::write(dir.join("touch.json"), crate::jsfmt::pretty(&report) + "\n")?;
    }
    report["seconds"] = json!(round_dp(began.elapsed().as_secs_f64(), 2));
    Ok(report)
}

/// One pair in one clip: each stretch of time that they touch, and the worst of it.
#[allow(clippy::too_many_arguments)]
fn row(s: &Shown, l: &Level, pair: &Pair, names: [&str; 2], judge: &Judge, clip: &str, all: &[Moment], cover: &Cover) -> Result<Found> {
    let mark = |m: &Moment| judge.wrong(m).map_or(0.0, |w| w.1);
    let worse = |a: &&Moment, b: &&Moment| mark(a).total_cmp(&mark(b)).then(a.r.depth.total_cmp(&b.r.depth)).then(b.r.gap.unwrap_or(f64::INFINITY).total_cmp(&a.r.gap.unwrap_or(f64::INFINITY))).then(b.t.total_cmp(&a.t));
    let worst = all.iter().max_by(worse).unwrap();
    let mut spans = vec![];
    let mut i = 0;
    while i < all.len() {
        let on = |m: &Moment| judge.state(&m.r) != State::Apart || judge.wrong(m).is_some();
        if !on(&all[i]) { i += 1; continue; }
        let from = i;
        while i < all.len() && on(&all[i]) { i += 1; }
        let peak = all[from..i].iter().max_by(worse).unwrap();
        let mut v = json!({"from": r(all[from].t), "to": r(all[i - 1].t), "peakTime": r(peak.t), "depthM": r(peak.r.depth)});
        if let Some((what, by)) = judge.wrong(peak) { v["wrong"] = json!(what); v["byM"] = json!(r(by)); }
        spans.push(v);
    }
    let wrong = judge.wrong(worst);
    let mut out = json!({"between": names, "clip": clip, "lod": l.index, "joined": pair.joined, "spans": spans, "worst": tell(s, l, pair, names, judge, clip, worst)?, "times": all.len()});
    if pair.joined { out["seatReachM"] = json!(r(pair.reach)); }
    if cover.cut { out["ranOut"] = json!("not every close pass was looked into. Narrow it with --from and --to"); }
    let nowhere = worst.r.spots.is_none();
    if nowhere { out["note"] = json!("Nothing past their seat comes near."); }
    if let Some((what, _)) = wrong { out["next"] = next_step(clip, names, what); }
    Ok(Found { names: names.map(String::from), clip: clip.into(), level: l.index, peak: worst.t, wrong, row: out })
}

/// The worst moment of each pair of an earlier report, measured again.
fn compare(s: &Shown, drawn: &[Level], a: &Args, before: &Value, enough: f64) -> Result<Value> {
    let mut out = vec![];
    for p in j::arr(before, "pairs") {
        let (Some(x), Some(y), Some(clip), Some(t)) = (p["between"][0].as_str(), p["between"][1].as_str(), j::s(p, "clip"), p["worst"]["time"].as_f64()) else { continue };
        let Some(l) = drawn.iter().find(|l| p["lod"] == l.index) else { continue };
        let mut v = json!({"between": [x, y], "clip": clip, "lod": l.index, "time": t, "beforeM": p["worst"]["depthM"]});
        if !s.clips().iter().any(|c| c == clip) { v["gone"] = json!("the clip is not in this file"); out.push(v); continue; }
        let (Ok(xs), Ok(ys)) = (sides(l, x), sides(l, y)) else { v["gone"] = json!("a part is not in this file"); out.push(v); continue };
        let (xs, ys) = (&xs[0], &ys[0]);
        let other = |f: usize| ys.has(l, f);
        let pair = Pair::new(&l.mesh, &|f| xs.has(l, f), if x == y { None } else { Some(&other) }, a.seat);
        let pose = s.pose(l.index, Some((clip, t)))?;
        let now = pair.measure(&l.mesh, &pose, enough);
        v["afterM"] = json!(r(now.depth));
        v["changeM"] = json!(r(now.depth - p["worst"]["depthM"].as_f64().unwrap_or(0.0)));
        // A triangle's number means nothing on another mesh.
        let same = before["lods"].as_array().into_iter().flatten().any(|b| b["lod"] == l.index && b["mesh"] == l.digest.as_str());
        let spot = |k: usize| -> Option<Spot> { let q = &p["worst"]["places"][k]; Some(Spot { face: q["triangle"].as_u64()? as usize, share: j::v3(&q["share"])? }).filter(|s| s.face < l.part.len()) };
        match (same, spot(0), spot(1)) {
            (true, Some(m), Some(n)) => v["samePlacesApartM"] = json!(r(len(sub(l.mesh.at(&pose.p, m), l.mesh.at(&pose.p, n))))),
            (false, Some(_), _) => v["samePlaces"] = json!("stale: the mesh has changed, so the places in the earlier report are not on it"),
            _ => {}
        }
        out.push(v);
    }
    Ok(json!(out))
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
    let across = cross(out, if out[1].abs() < 0.8 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] });
    let across = norm(if dot(across, sub(middle, center)) < 0.0 { scale(across, -1.0) } else { across });
    let deep = len(sub(points[0], points[1]));
    let (target, size) = if wide { (center, 0.55 * len(sub(hi, lo))) } else { (middle, (3.0 * deep).max(0.16 * l.mesh.height())) };
    let d = size / 15f64.to_radians().sin();
    let cam = Camera { eye: add(target, scale(norm(add(across, [0.0, 0.25, 0.0])), d)), target, fov_deg: 30.0, near: 0.02 * d, far: 20.0 * d };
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
    let title = format!("{} (pink) and {} (blue) in {}: {}", f.names[0], f.names[1], f.clip, if depth > 0.0 { format!("{:.1} mm deep", 1000.0 * depth) } else { format!("{:.1} mm apart", 1000.0 * f.row["worst"]["gapM"].as_f64().unwrap_or(0.0)) });
    Ok(contact_sheet(&tiles, 3, Some(&title)))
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
    fn pieces_of_a_row_are_one_part() {
        for (name, row) in [("scutes_12_L", "scutes_L"), ("scutes_3", "scutes"), ("arm_L", "arm_L"), ("body", "body"), ("fin2", "fin2")] { assert_eq!(row_of(name), row); }
    }
}
