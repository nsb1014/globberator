//! Loose material: areas of the skin that a spring moves, such as a belly, a
//! dewlap or a jowl.
//!
//! ```json
//! "loose": {
//!   "belly": {"frame": {"station": "mid"}, "mask": {"sphere": [0, -0.12, 0]},
//!             "radius": 0.05, "falloff": 0.12, "freq": 2.5, "damping": 0.25}
//! }
//! ```
//!
//! Each area is one bone, `loose_NAME`, on the bone its frame rides on. With
//! `along` it is a row of them, `loose_NAME_1` and on, that pull on each other,
//! so a jolt at one end travels to the other. The skin
//! follows it by the mask, fading out along the skin
//! over `falloff`, and `gb_motion::loose` moves
//! it in every finished clip.
use crate::sculpt::{err, frame, mask, number, protect, unknown, Scene};
use anyhow::Result;
use gb_clay::sculpt::{weight, Mask};
use gb_core::{json, math::*};
use gb_parts::BoneSpec;
use rayon::prelude::*;
use serde_json::{json, Value};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashSet};

/// The most of its skin the loose bone holds. The rest stays with the bones
/// below, so the area still bends with them, and the bone moves further to
/// make up for it.
pub const SHARE: f64 = 0.5;
/// Further than this share of the falloff, the skin around the area folds over.
const MOST: f64 = 0.6;
use gb_core::field_fact::{keys, FieldFact, FieldGroup};

const FIELDS: [FieldFact; 16] = [
    FieldFact::new("frame", "Optional joint/station/socket anchor for local coordinates. Omitted means origin zero and world axes; pair reflects local X on right."),
    FieldFact::new("mask", "Required spatial mask with nonempty finite bounds; defines skin influence."),
    FieldFact::new("protect", "Optional protected zones, shared sculpt protection grammar."),
    FieldFact::new("radius", "Fallback mask radius, recipe units 1e-6..10; default 2 voxels."),
    FieldFact::new("falloff", "Recipe-unit fade distance along skin, 2 voxels..10; default 6 voxels."),
    FieldFact::new("host", "Optional exact bone or side-suffixed fallback the area hangs on. Required if no frame/along; incompatible with along."),
    FieldFact::new("pair", "Literal true resolves paired _L/_R copies with mirrored frame; otherwise one."),
    FieldFact::new("freq", "Natural spring frequency Hz, 0.2..12; default 3."),
    FieldFact::new("damping", "Dimensionless damping ratio, 0.05..2; default 0.3."),
    FieldFact::new("inertia", "Dimensionless response to body acceleration, 0..10; default 1."),
    FieldFact::new("gravity", "Dimensionless gravity response, 0..10; default 1."),
    FieldFact::new("max", "Maximum skin displacement in recipe units, 1e-6..10 and <=0.6*falloff (+1e-9). Default 0.5*falloff. With along also <=0.6*patch spacing; omitted then capped at 0.3*spacing."),
    FieldFact::with_example("along", "Optional array of at least two existing bone names in path order, successive positions differ >=1e-6. No host with along; creates linked patches.", "[\"pelvis\",\"chest\"]"),
    FieldFact::new("links", "Along only: integer linked patches 2..12, default 5."),
    FieldFact::new("speed", "Along only: propagation speed in recipe units per second, 1e-6..1000; default path length * freq."),
    FieldFact::new("note", "Optional metadata, unused."),
];
pub const KEYS: [&str; 16] = keys(&FIELDS);
pub(crate) fn field_groups() -> Vec<FieldGroup> {
    vec![FieldGroup::new("loose", &FIELDS).named()]
}

#[derive(Clone)]
pub struct Area {
    /// Its name in the recipe, with the side of a pair.
    pub name: String,
    /// Exact authored area name (not a generated side/patch suffix).
    pub source_name: String,
    pub bone: String,
    pub mask: Mask,
    pub falloff: f64,
    /// Skin that stays firm, and how wide its edge is.
    pub firm: Vec<(Mask, f64)>,
    /// How often it swings in a second, and how fast that dies: 1 stops
    /// without passing its rest.
    pub freq: f64,
    pub damping: f64,
    /// How much a moving body throws it, and how much it hangs when the body
    /// turns over. 1 is physical, in meters.
    pub inertia: f64,
    pub gravity: f64,
    /// The furthest the skin moves.
    pub max: f64,
    pub link: Option<Link>,
}

/// One patch of an area that runs along several bones.
#[derive(Clone)]
pub struct Link {
    pub index: usize,
    pub count: usize,
    /// The joints the area runs along, and how far along each is.
    path: Vec<(V3, f64)>,
    /// How hard neighbouring patches pull on each other, per second squared.
    pub pull: f64,
}

impl Link {
    /// How far apart the patches are.
    pub fn step(&self) -> f64 { self.path.last().unwrap().1 / (self.count - 1) as f64 }
    /// How far along the path a place is.
    fn along(&self, p: V3) -> f64 {
        self.path.windows(2).map(|w| {
            let d = sub(w[1].0, w[0].0);
            let u = (dot(sub(p, w[0].0), d) / dot(d, d).max(1e-18)).clamp(0.0, 1.0);
            (len(sub(p, add(w[0].0, scale(d, u)))), w[0].1 + (w[1].1 - w[0].1) * u)
        }).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |x| x.1)
    }
    /// This patch's part of a place. All the patches together have the whole.
    fn part(&self, p: V3) -> f64 { 1.0 - smoothstep(0.0, 1.0, (self.along(p) / self.step() - self.index as f64).abs()) }
    /// Where the patch is on the path, and which of the path's joints is behind it.
    fn place(&self) -> (V3, usize) {
        let s = self.step() * self.index as f64;
        let i = self.path.partition_point(|p| p.1 <= s + 1e-9).clamp(1, self.path.len() - 1) - 1;
        let (a, b) = (self.path[i], self.path[i + 1]);
        let u = (s - a.1) / (b.1 - a.1);
        (lerp3(a.0, b.0, u), if u > 1.0 - 1e-6 { i + 1 } else { i })
    }
}

/// The recipe's loose areas and the bones they need.
pub fn areas(recipe: &Value, scene: &Scene, bones: &[BoneSpec]) -> Result<(Vec<Area>, Vec<BoneSpec>)> {
    let (mut out, mut added): (Vec<Area>, Vec<BoneSpec>) = (vec![], vec![]);
    let Some(all) = recipe.get("loose") else { return Ok((out, added)) };
    let rid = json::s(recipe, "name").unwrap_or("recipe");
    let bad = |path: String, message: String, received: Option<Value>, allowed: Value| err("recipe.invalidField", rid, path, message, received, allowed);
    let all = all.as_object().ok_or_else(|| bad("/loose".into(), "loose is an object".into(), Some(all.clone()), serde_json::json!({"type":"object"})))?;
    for (name, v) in all {
        let root = format!("/loose/{}", gb_core::diagnostic::pointer(name));
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') { return Err(bad(root, "an area's name is letters, digits and _".into(), Some(serde_json::json!(name)), serde_json::json!({"type":"string","pattern":"^[A-Za-z0-9_]+$"}))); }
        if !v.is_object() { return Err(bad(root, "a loose area is an object".into(), Some(v.clone()), serde_json::json!({"type":"object"}))); }
        unknown(v, &KEYS, &root, rid, "a loose area")?;
        let n = |key: &str, default: f64, lo: f64, hi: f64| number(v, key, &root, name, default, lo, hi);
        let radius = n("radius", 2.0 * scene.voxel, 1e-6, 10.0)?;
        let falloff = n("falloff", 6.0 * scene.voxel, 2.0 * scene.voxel, 10.0)?;
        if v.get("along").is_none() { if let Some(k) = ["links", "speed"].iter().find(|k| v.get(**k).is_some()) {
            return Err(bad(format!("{root}/{k}"), format!("{k} needs along"), v.get(*k).cloned(), serde_json::json!({"not":{}})));
        } }
        let max = n("max", 0.5 * falloff, 1e-6, 10.0)?;
        if max > MOST * falloff + 1e-9 {
            return Err(bad(format!("{root}/max"), format!("moving {max} with a falloff of {falloff} would fold the skin around the area"), Some(serde_json::json!(max)), serde_json::json!({"type":"number","maximum":MOST*falloff + 1e-9})));
        }
        let Some(m) = v.get("mask") else { return Err(bad(format!("{root}/mask"), "a loose area needs a mask".into(), None, serde_json::json!({"type":"object"}))) };
        let firm = protect(scene, v, &root, name)?;
        for suffix in if v["pair"] == true { vec!["_L", "_R"] } else { vec![""] } {
            crate::sculpt::paired_frame(v.get("frame"), &format!("{root}/frame"), name, suffix)?;
            let (f, anchor) = frame(scene, v.get("frame"), &format!("{root}/frame"), name, suffix)?;
            let mask = mask(scene, m, &f, radius, falloff + 2.0 * scene.voxel, &format!("{root}/mask"), name, suffix)?;
            let Some(b) = mask.bounds().filter(|b| !b.is_empty()) else { return Err(bad(format!("{root}/mask"), "a loose area's mask has a size".into(), Some(m.clone()), serde_json::json!({"description":"bounded nonempty mask"}))) };
            let middle = scale(add(b.min, b.max), 0.5);
            let (freq, damping, inertia, gravity) = (n("freq", 3.0, 0.2, 12.0)?, n("damping", 0.3, 0.05, 2.0)?, n("inertia", 1.0, 0.0, 10.0)?, n("gravity", 1.0, 0.0, 10.0)?);
            if let Some(row) = v.get("along") {
                let names: Vec<&str> = row.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                if names.len() < 2 || Some(names.len()) != row.as_array().map(Vec::len) { return Err(err("loose.invalidAlong",rid,format!("{root}/along"),format!("along has {} bone names; expected at least 2 bone names in an array",names.len()),Some(row.clone()), serde_json::json!({"type":"array","minItems":2,"items":serde_json::json!({"type":"string"})}))); }
                if v.get("host").is_some() { return Err(bad(format!("{root}/host"), format!("host {} conflicts with along",v["host"]), v.get("host").cloned(), serde_json::json!({"not":{}}))); }
                let on = names.iter().enumerate().map(|(i,h)| [h.to_string(), format!("{h}{suffix}")].iter().find_map(|h| bones.iter().find(|b| b.name == *h))
                    .ok_or_else(|| err("loose.unknownAlongBone",rid,format!("{root}/along/{i}"),format!("no bone {h}"),Some(serde_json::json!(h)), serde_json::json!({"enum":bones.iter().map(|b|b.name.as_str()).collect::<Vec<_>>()})))).collect::<Result<Vec<_>>>()?;
                let mut path = vec![(on[0].position, 0.0)];
                for b in &on[1..] { let (p, s) = *path.last().unwrap(); path.push((b.position, s + len(sub(b.position, p)))); }
                if path.windows(2).any(|w| w[1].1 - w[0].1 < 1e-6) { return Err(bad(format!("{root}/along"), "two of the bones are in the same place".into(), Some(row.clone()), serde_json::json!({"description":"distance between successive bones at least 1e-6"}))); }
                let long = path.last().unwrap().1;
                let count = n("links", 5.0, 2.0, 12.0)?;
                if count.fract() != 0.0 { return Err(bad(format!("{root}/links"), "links is a whole number".into(), Some(serde_json::json!(count)), serde_json::json!({"type":"integer","minimum":2,"maximum":12}))); }
                let step = long / (count - 1.0);
                // Neighbours may swing opposite ways, so they fold the skin sooner.
                let max = if v.get("max").is_some() { max } else { max.min(0.5 * MOST * step) };
                if max > MOST * step + 1e-9 { return Err(err("loose.linkMotionLimit",rid,format!("{root}/max"),format!("moving {max} with patches {step:.4} apart would fold the skin between them"),Some(serde_json::json!(max)), serde_json::json!({"type":"number","maximum":MOST*step + 1e-9}))); }
                let speed = n("speed", long * freq, 1e-6, 1000.0)?;
                // Beside the path, where the skin is.
                let first = Link { index: 0, count: count as usize, path, pull: (speed / step).powi(2) };
                let off = first.path.windows(2).map(|w| { let d = sub(w[1].0, w[0].0); sub(middle, add(w[0].0, scale(d, (dot(sub(middle, w[0].0), d) / dot(d, d)).clamp(0.0, 1.0)))) }).min_by(|a, b| len(*a).total_cmp(&len(*b))).unwrap();
                for index in 0..first.count {
                    let link = Link { index, ..first.clone() };
                    let (at, host) = link.place();
                    let bone = format!("loose_{name}_{}{suffix}", index + 1);
                    if bones.iter().chain(&added).any(|b| b.name == bone) { return Err(bad(root, format!("there is already a bone named {bone}"), Some(serde_json::json!(bone)), serde_json::json!({"description":"unique expanded bone name"}))); }
                    added.push(BoneSpec { leaf: true, ..BoneSpec::new(&bone, Some(&on[host].name), add(at, off)) });
                    out.push(Area { name: format!("{name}_{}{suffix}", index + 1), source_name:name.into(), bone, mask: mask.clone(), falloff, max, firm: firm.clone(), freq, damping, inertia, gravity, link: Some(link) });
                }
                continue;
            }
            let host = match (json::s(v, "host"), anchor) {
                (Some(h), _) => [h.to_string(), format!("{h}{suffix}")].into_iter().find(|h| bones.iter().any(|b| b.name == *h))
                    .ok_or_else(|| bad(format!("{root}/host"), format!("no bone {h}"), Some(serde_json::json!(h)), serde_json::json!({"enum":bones.iter().map(|b|b.name.as_str()).collect::<Vec<_>>()})))?,
                (None, Some(a)) => a.bone,
                (None, None) => return Err(bad(root, "a loose area needs to know what it hangs on".into(), Some(v.clone()), serde_json::json!({"anyOf":[{"required":["host"]},{"required":["frame"]}]}))),
            };
            let bone = format!("loose_{name}{suffix}");
            if bones.iter().chain(&added).any(|b| b.name == bone) { return Err(bad(root, format!("there is already a bone named {bone}"), Some(serde_json::json!(bone)), serde_json::json!({"description":"unique expanded bone name"}))); }
            added.push(BoneSpec { leaf: true, ..BoneSpec::new(&bone, Some(&host), middle) });
            out.push(Area { name: format!("{name}{suffix}"), source_name:name.into(), bone, mask, falloff, max, firm: firm.clone(), freq, damping, inertia, gravity, link: None });
        }
    }
    Ok((out, added))
}

/// The finished skin before its loose areas are given over.
pub struct Skin<'a> {
    pub indices: &'a [u32],
    /// Where each piece that is not clay starts.
    pub pieces: &'a [usize],
    /// The part each vertex came from.
    pub region: &'a [u32],
    pub regions: &'a [String],
    /// Where each vertex rests, in the recipe's space.
    pub rest: Vec<V3>,
    pub bones: Vec<V3>,
    pub parents: Vec<Option<usize>>,
    pub voxel: f64,
}

/// How much longer a path along the triangles' edges can be than the straight
/// line it follows.
const ZIGZAG: f64 = 1.15;

impl Skin<'_> {
    /// How loose each vertex is, 0 to 1. It fades along the skin, so a leg
    /// beside a belly stays out of it.
    fn looseness(&self, area: &Area, near: &[Vec<usize>], stiff: &[Stiff], index: &[u16], weights: &[f32]) -> Vec<f64> {
        let clay = self.pieces.first().copied().unwrap_or(self.rest.len());
        let straight: Vec<f64> = self.rest.iter().map(|p| area.mask.distance(*p).max(0.0)).collect();
        let mut along = vec![f64::INFINITY; self.rest.len()];
        let mut next: BinaryHeap<(Reverse<u64>, usize)> = BinaryHeap::new();
        // Lengths of at least 0 keep their order as bits.
        // The area is one patch: the largest the mask covers. An ear tip that hangs
        // inside a throat's mask is not part of the throat.
        let mut seen = vec![false; clay];
        let mut core: Vec<usize> = vec![];
        for start in 0..clay {
            if seen[start] || straight[start] > 0.0 { continue; }
            let mut patch = vec![start];
            seen[start] = true;
            let mut i = 0;
            while i < patch.len() {
                for &u in &near[patch[i]] { if u < clay && !seen[u] && straight[u] == 0.0 { seen[u] = true; patch.push(u); } }
                i += 1;
            }
            if patch.len() > core.len() { core = patch; }
        }
        for v in core { along[v] = 0.0; next.push((Reverse(0), v)); }
        while let Some((Reverse(d), v)) = next.pop() {
            let d = f64::from_bits(d);
            if d > along[v] { continue; }
            for &u in &near[v] {
                let to = d + len(sub(self.rest[u], self.rest[v]));
                if to < along[u] && to < ZIGZAG * area.falloff { along[u] = to; next.push((Reverse(to.to_bits()), u)); }
            }
        }
        let mut out: Vec<f64> = (0..self.rest.len()).map(|v| {
            let loose = weight(straight[v].max(along[v] / ZIGZAG), area.falloff);
            if loose == 0.0 { return 0.0; }
            area.firm.iter().fold(loose, |x, (zone, edge)| x * (1.0 - weight(zone.distance(self.rest[v]), *edge)))
        }).collect();
        let moving: Vec<usize> = (0..clay).filter(|&v| straight[v] < area.falloff).collect();
        let under = |p: V3| moving.iter().copied().min_by(|&a, &b| len(sub(self.rest[a], p)).total_cmp(&len(sub(self.rest[b], p))));
        // A sheet follows as far as it shares its bones with the clay beside it. An
        // ear that hangs against a loose throat has its own, and stays out.
        let shared = |v: usize, u: usize| (0..4).map(|k| (0..4).filter(|l| index[4 * v + k] == index[4 * u + l]).map(|l| weights[4 * v + k].min(weights[4 * u + l])).fold(0.0, f32::max)).sum::<f32>().min(1.0) as f64;
        let mut on: Vec<(usize, f64)> = (clay..self.rest.len()).into_par_iter().filter(|&v| straight[v] < area.falloff)
            .filter_map(|v| under(self.rest[v]).map(|u| (v, out[u] * shared(v, u)))).collect();
        // A stiff piece rides on the clay at its root, all of it alike.
        // It is not a sheet, so what the loop above gave it doesn't count.
        on.extend(stiff.iter().flat_map(|s| {
            let x = area.firm.iter().fold(s.on.map_or(0.0, |u| out[u]), |x, (zone, edge)| x * (1.0 - weight(zone.distance(s.root), *edge)));
            s.piece.clone().map(move |v| (v, x))
        }));
        for v in clay..self.rest.len() { out[v] = 0.0; }
        for (v, x) in on { out[v] = x; }
        out
    }
}

/// A piece that can't bend, and the clay vertex it is seated on.
struct Stiff { piece: std::ops::Range<usize>, root: V3, on: Option<usize> }

/// A root further out of the skin than this many voxels is not seated on it.
const SEATED: f64 = 3.0;

impl Skin<'_> {
    /// Which way each clay vertex faces.
    fn facing(&self, clay: usize) -> Vec<V3> {
        let mut out = vec![[0.0; 3]; clay];
        for t in self.indices.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|v| v as usize);
            if a.max(b).max(c) >= clay { continue; }
            let n = cross(sub(self.rest[b], self.rest[a]), sub(self.rest[c], self.rest[a]));
            for v in [a, b, c] { out[v] = add(out[v], n); }
        }
        out.into_iter().map(norm).collect()
    }

    /// Where a stiff piece is seated: its root, and the clay nearest to that
    /// which the same bone moves. None when the root stands off the skin.
    fn seat(&self, piece: std::ops::Range<usize>, bone: usize, clay: usize, facing: &[V3], led: &HashSet<u16>, index: &[u16], weights: &[f32]) -> Stiff {
        let own = !led.contains(&(bone as u16));
        // A piece's own bone moves no clay. What it hangs from does.
        let host = std::iter::successors(Some(bone), |b| self.parents[*b]).find(|b| led.contains(&(*b as u16)));
        let clay: Vec<usize> = host.map_or(vec![], |h| (0..clay).filter(|&u| (0..4).any(|k| index[4 * u + k] as usize == h && weights[4 * u + k] > 0.05)).collect());
        let nearest = |p: V3| clay.iter().map(|&u| (len(sub(self.rest[u], p)), u)).min_by(|a, b| a.0.total_cmp(&b.0));
        // Its own bone sits at its root. Without one, it is the point nearest the clay.
        let points: Vec<V3> = if own { vec![self.bones[bone]] } else { piece.clone().step_by(piece.len().div_ceil(64).max(1)).map(|v| self.rest[v]).collect() };
        let best = points.par_iter().filter_map(|p| nearest(*p).map(|n| (n, *p))).min_by(|a, b| a.0.0.total_cmp(&b.0.0).then(a.0.1.cmp(&b.0.1)));
        let on = best.filter(|((far, u), p)| *far <= SEATED * self.voxel || dot(sub(*p, self.rest[*u]), facing[*u]) <= 0.0).map(|((_, u), _)| u);
        Stiff { root: best.map_or(points[0], |b| b.1), piece, on }
    }
}

/// Areas one by one, and the patches of a linked one together.
pub fn rows<T>(areas: &[T], area: impl Fn(&T) -> &Area) -> Vec<&[T]> {
    let mut out = vec![];
    let mut i = 0;
    while i < areas.len() { let n = area(&areas[i]).link.as_ref().map_or(1, |l| l.count); out.push(&areas[i..i + n]); i += n; }
    out
}

/// Hand each area's skin to its bone.
pub fn bind(areas: &[(usize, &Area)], skin: &Skin, index: &mut [u16], weights: &mut [f32]) -> Result<Vec<Value>> {
    if areas.is_empty() { return Ok(vec![]); }
    let mut report = vec![];
    let near = crate::skin::neighbours(skin.rest.len(), skin.indices);
    // Stiff pieces near an area: all of one's vertices on one and the same bone.
    let clay = skin.pieces.first().copied().unwrap_or(skin.rest.len());
    let led: HashSet<u16> = (0..4 * clay).filter(|&k| weights[k] > 0.0).map(|k| index[k]).collect();
    let facing = skin.facing(clay);
    let stiff: Vec<Stiff> = skin.pieces.iter().enumerate().map(|(i, &a)| a..skin.pieces.get(i + 1).copied().unwrap_or(skin.rest.len()))
        .filter(|r| !r.is_empty() && r.clone().all(|v| index[4 * v] == index[4 * r.start] && weights[4 * v] > 0.999))
        .map(|r| {
            let b = index[4 * r.start] as usize;
            let near = |p: V3| areas.iter().any(|(_, a)| a.mask.distance(p) < a.falloff);
            if near(skin.bones[b]) || r.clone().any(|v| near(skin.rest[v])) { skin.seat(r, b, clay, &facing, &led, index, weights) } else { Stiff { root: skin.bones[b], piece: r, on: None } }
        }).collect();
    for row in rows(areas, |a| a.1) {
        let area = row[0].1;
        let loose = skin.looseness(area, &near, &stiff, index, weights);
        // A stiff piece belongs to one place along the row, or it would bend.
        let mut at = if area.link.is_some() { skin.rest.clone() } else { vec![] };
        if area.link.is_some() { for s in &stiff { for v in s.piece.clone() { at[v] = s.root; } } }
        let mut from = vec![BTreeMap::new(); row.len()];
        let mut held = vec![0; row.len()];
        for (v, &x) in loose.iter().enumerate() {
            let parts: Vec<(usize, f64)> = row.iter().enumerate().map(|(k, (_, a))| (k, SHARE * x * a.link.as_ref().map_or(1.0, |l| l.part(at[v])))).filter(|p| p.1 >= 1e-3).collect();
            if parts.is_empty() { continue; }
            for (k, _) in &parts {
                held[*k] += 1;
                *from[*k].entry(skin.regions[skin.region[v] as usize].clone()).or_insert(0) += 1;
            }
            let share: f64 = parts.iter().map(|p| p.1).sum();
            let mut on: Vec<(u16, f32)> = (0..4).map(|k| (index[4 * v + k], weights[4 * v + k])).filter(|e| e.1 > 0.0).collect();
            on.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            on.truncate(4 - parts.len());
            let sum: f32 = on.iter().map(|e| e.1).sum();
            for e in &mut on { e.1 *= (1.0 - share as f32) / sum; }
            on.extend(parts.iter().map(|&(k, x)| (row[k].0 as u16, x as f32)));
            for k in 0..4 { let (b, w) = on.get(k).copied().unwrap_or((0, 0.0)); index[4 * v + k] = b; weights[4 * v + k] = w; }
        }
        for (k, &(_, area)) in row.iter().enumerate() {
        if held[k] == 0 {
            return Err(err("loose.missesSkin", &area.name, format!("/loose/{}{}",gb_core::diagnostic::pointer(&area.source_name),if area.firm.is_empty(){"/mask"}else{""}), "the mask misses the skin".into(),
                Some(serde_json::json!(held[k])), serde_json::json!({"type":"integer","minimum":1})));
        }
        report.push(json!({"name": area.name, "bone": area.bone, "vertices": held[k], "regions": from[k]}));
        }
    }
    Ok(report)
}
