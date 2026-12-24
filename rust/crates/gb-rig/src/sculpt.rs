//! The sculpt stack: ordered, reviewable local edits to the clay field.
//!
//! ```json
//! "sculpt": {
//!   "protect": [{"membrane": "web"}],
//!   "ops": [{"id": "ridge", "op": "inflate", "frame": {"station": "mid"},
//!            "mask": {"curve": [[0.12, 0.05, -0.06], [0.12, 0.08, 0.06]]},
//!            "radius": 0.012, "falloff": 0.02, "strength": 0.008}]
//! }
//! ```
//!
//! Operations resolve in rest space once the layout is complete, against the
//! same anchors as volumes and membranes. Mask points, directions and offsets
//! are in the op's `frame`. A `pair` op is built on each side: its right copy
//! resolves the frame for the right side and mirrors local x the way an
//! anchor's `at` does, so it is the local mirror on a bent trunk.
//!
//! Field operations never read skin weights: those are computed after the
//! mesh. A `bone` or `region` filter selects the clay whose primitives that
//! bone or region owns at rest.
use crate::anchor::{self, Anchor, Ctx};
use anyhow::Result;
use gb_clay::sculpt::{Kind, Mask, Op};
use gb_clay::{Bounds, Owner, Prim};
use gb_core::diagnostic::{pointer, Diagnostic};
use gb_core::{json, math::*};
use serde::Serialize;
use serde_json::Value;

pub const KEYS: [&str; 2] = ["protect", "ops"];
pub const OP_KEYS: [&str; 21] = ["id", "op", "stage", "target", "frame", "mask", "falloff", "radius", "strength", "mirror",
    "seed", "enabled", "vector", "normal", "length", "iterations", "size", "note", "group", "pinch", "uneven"];
pub const OPS: [&str; 14] = ["inflate", "deflate", "smooth", "grab", "flatten", "bend", "twist", "taper", "noise", "envelope", "crease", "ridge", "pinch", "folds"];
const MASK_KINDS: [&str; 10] = ["sphere", "capsule", "curve", "path", "plane", "region", "bone", "union", "intersect", "invert"];
const PROTECT_KEYS: [&str; 6] = ["membrane", "region", "mask", "frame", "radius", "band"];

/// A resolved operation, by side.
#[derive(Clone)]
pub struct SculptOp {
    /// Operation id with the side suffix of a pair.
    pub name: String,
    pub id: String,
    /// Index in `sculpt.ops`.
    pub index: usize,
    /// The region the op is confined to, if it names one.
    pub target: Option<u32>,
    /// An envelope's group: regions it may join into one surface.
    pub group: Vec<u32>,
    pub op: Op,
}

/// What the report lists per operation.
#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    pub name: String,
    pub op: String,
    pub path: String,
    pub frame: Option<V3>,
    /// The frame's axes as the op uses them (x reflected on a right copy).
    pub axes: [V3; 3],
    pub enabled: bool,
    pub bounds: [V3; 2],
}

pub(crate) fn err(code: &'static str, id: &str, path: String, message: String, fix: &str) -> anyhow::Error {
    Diagnostic::error(code, id, path, message, fix).into()
}

pub(crate) fn unknown(v: &Value, allowed: &[&str], path: &str, id: &str, what: &str) -> Result<()> {
    for k in v.as_object().into_iter().flat_map(|o| o.keys()) {
        if !allowed.contains(&k.as_str()) {
            return Err(err("recipe.unknownField", id, format!("{path}/{}", pointer(k)), format!("{what} has no field {k:?}"),
                &format!("Remove it, or check the spelling against: {}", allowed.join(", "))));
        }
    }
    Ok(())
}

pub(crate) fn number(v: &Value, key: &str, path: &str, id: &str, default: f64, lo: f64, hi: f64) -> Result<f64> {
    match v.get(key) {
        None => Ok(default),
        Some(x) => x.as_f64().filter(|n| n.is_finite() && *n >= lo && *n <= hi).ok_or_else(|| err("recipe.invalidField", id,
            format!("{path}/{key}"), format!("{key} must be a number from {lo} to {hi}, got {x}"), "Supply a number in range")),
    }
}

fn vec3(v: &Value, path: &str, id: &str) -> Result<V3> {
    json::v3(v).filter(|p| v.as_array().is_some_and(|a| a.len() == 3) && p.iter().all(|x| x.is_finite()))
        .ok_or_else(|| err("recipe.invalidField", id, path.into(), format!("{path} must be [x, y, z] finite numbers, got {v}"), "Supply three finite numbers"))
}

/// A frame resolved for one side: origin, axes, and whether local x mirrors.
#[derive(Clone, Copy)]
pub(crate) struct Frame { pub(crate) origin: V3, pub(crate) axes: [V3; 3], pub(crate) flip: bool }

impl Frame {
    fn point(&self, q: V3) -> V3 { add(self.origin, self.dir(q)) }
    fn dir(&self, q: V3) -> V3 {
        let x = if self.flip { -q[0] } else { q[0] };
        add(add(scale(self.axes[0], x), scale(self.axes[1], q[1])), scale(self.axes[2], q[2]))
    }
}

/// What resolving needs beyond the anchor context.
pub struct Scene<'a> {
    pub ctx: &'a Ctx<'a>,
    pub primitives: &'a [Prim],
    pub prim_region: &'a [u32],
    pub regions: &'a [String],
    pub membranes: &'a [crate::features::MembraneEntry],
    pub voxel: f64,
}

pub(crate) fn frame(scene: &Scene, v: Option<&Value>, path: &str, id: &str, suffix: &str) -> Result<(Frame, Option<Anchor>)> {
    let Some(v) = v else { return Ok((Frame { origin: [0.0; 3], axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], flip: suffix == "_R" }, None)) };
    if v.get("surface").is_some() {
        return Err(err("sculpt.invalidFrame", id, format!("{path}/surface"), "a sculpt frame is a joint, station or socket".into(),
            "Use a joint, station or socket anchor; put the edit on the surface with its mask"));
    }
    let a = anchor::resolve(scene.ctx, v, path, id, suffix)?;
    let right = match json::s(v, "side") { Some("R") => true, Some(_) => false, None => suffix == "_R" };
    // As an anchor's `at`: local x mirrors on the right in every frame.
    let flip = right;
    Ok((Frame { origin: a.point, axes: a.axes, flip }, Some(a)))
}

/// The region named, or its side's copy.
fn region(scene: &Scene, name: &str, suffix: &str, path: &str, id: &str) -> Result<u32> {
    for n in [name.to_string(), format!("{name}{suffix}")] {
        if let Some(i) = scene.regions.iter().position(|r| *r == n) { return Ok(i as u32); }
    }
    Err(err("sculpt.unknownRegion", id, path.into(), format!("no region {name}"), &format!("Name a region: {}", scene.regions.join(", "))))
}

/// A split between the chosen primitives and the rest of their field, over
/// the chosen ones' boxes grown by `pad`.
fn split(scene: &Scene, pick: &dyn Fn(usize, &Prim) -> bool, pad: f64) -> Option<Mask> {
    type Picked<'a> = Vec<(usize, &'a Prim)>;
    let (inside, outside): (Picked, Picked) = scene.primitives.iter().enumerate().partition(|(i, q)| pick(*i, q));
    if inside.is_empty() { return None; }
    let lo = [0, 1, 2].map(|k| inside.iter().map(|(_, q)| q.bounds.min[k]).fold(f64::INFINITY, f64::min));
    let hi = [0, 1, 2].map(|k| inside.iter().map(|(_, q)| q.bounds.max[k]).fold(f64::NEG_INFINITY, f64::max));
    Some(Mask::Split { inside: inside.into_iter().map(|(_, q)| q.clone()).collect(), outside: outside.into_iter().map(|(_, q)| q.clone()).collect(),
        bounds: Bounds::padded(lo, hi, pad) })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn mask(scene: &Scene, v: &Value, f: &Frame, radius: f64, pad: f64, path: &str, id: &str, suffix: &str) -> Result<Mask> {
    let kinds: Vec<&str> = MASK_KINDS.iter().copied().filter(|k| v.get(*k).is_some()).collect();
    if kinds.len() != 1 {
        return Err(err("sculpt.invalidMask", id, path.into(), format!("a mask names exactly one of {} (found {})", MASK_KINDS.join(", "),
            if kinds.is_empty() { "none".into() } else { kinds.join(", ") }), "Write e.g. {\"sphere\": [x, y, z], \"radius\": r}"));
    }
    let kind = kinds[0];
    let allowed: &[&str] = match kind { "plane" => &["plane", "normal"], "path" => &["path", "radius", "on"], "sphere" | "capsule" | "curve" => &[kind, "radius"], _ => &[kind] };
    unknown(v, allowed, path, id, &format!("a {kind} mask"))?;
    let r = number(v, "radius", path, id, radius, 1e-6, 10.0)?;
    let points = |key: &str, min: usize| -> Result<Vec<V3>> {
        let list = v[key].as_array().filter(|a| a.len() >= min).ok_or_else(|| err("sculpt.invalidMask", id, format!("{path}/{key}"),
            format!("{key} needs {min} or more points [x, y, z]"), "List points in the op's frame"))?;
        list.iter().enumerate().map(|(i, p)| vec3(p, &format!("{path}/{key}/{i}"), id).map(|q| f.point(q))).collect()
    };
    let list = |key: &str| -> Result<Vec<Mask>> {
        let list = v[key].as_array().filter(|a| !a.is_empty()).ok_or_else(|| err("sculpt.invalidMask", id, format!("{path}/{key}"),
            format!("{key} needs one or more masks"), "List masks"))?;
        list.iter().enumerate().map(|(i, m)| mask(scene, m, f, radius, pad, &format!("{path}/{key}/{i}"), id, suffix)).collect()
    };
    Ok(match kind {
        "sphere" => Mask::Sphere { c: f.point(vec3(&v["sphere"], &format!("{path}/sphere"), id)?), r },
        "capsule" => { let p = points("capsule", 2)?; if p.len() != 2 { return Err(err("sculpt.invalidMask", id, format!("{path}/capsule"), "a capsule has two points".into(), "Give [from, to]")); } Mask::Capsule { a: p[0], b: p[1], r } }
        "curve" => Mask::Curve { points: points("curve", 2)?, r },
        "path" => Mask::Path { points: points("path", 2)?, r, runs: Default::default(),
            on: match v.get("on") { None => None, Some(n) => Some(region(scene, n.as_str().unwrap_or(""), suffix, &format!("{path}/on"), id)?) } },
        "plane" => {
            let n = vec3(v.get("normal").unwrap_or(&serde_json::json!([0, 1, 0])), &format!("{path}/normal"), id)?;
            if len(n) < 1e-9 { return Err(err("sculpt.invalidMask", id, format!("{path}/normal"), "the normal is zero".into(), "Give a direction")); }
            Mask::Plane { p: f.point(vec3(&v["plane"], &format!("{path}/plane"), id)?), n: norm(f.dir(n)) }
        }
        "region" => {
            let name = v["region"].as_str().ok_or_else(|| err("sculpt.invalidMask", id, format!("{path}/region"), "region is a name".into(), "Name a region"))?;
            let r = region(scene, name, suffix, &format!("{path}/region"), id)?;
            split(scene, &|i, _| scene.prim_region[i] == r, pad).ok_or_else(|| err("sculpt.unknownRegion", id, format!("{path}/region"),
                format!("region {name} has no clay"), "Name a region with clay"))?
        }
        "bone" => {
            let name = v["bone"].as_str().ok_or_else(|| err("sculpt.invalidMask", id, format!("{path}/bone"), "bone is a name".into(), "Name a bone"))?;
            let sided = format!("{name}{suffix}");
            let exact = split(scene, &|_, q: &Prim| matches!(&q.owner, Owner::Bone(b) if b == name), pad);
            exact.or_else(|| split(scene, &|_, q: &Prim| matches!(&q.owner, Owner::Bone(b) if *b == sided), pad)).ok_or_else(|| err("sculpt.unknownBone", id, format!("{path}/bone"),
                format!("no clay is owned by bone {name}"), "Name a bone that owns clay, or use a region"))?
        }
        "union" => Mask::Union(list("union")?),
        "intersect" => Mask::Intersect(list("intersect")?),
        _ => Mask::Invert(Box::new(mask(scene, &v["invert"], f, radius, pad, &format!("{path}/invert"), id, suffix)?)),
    })
}

/// The zones every operation leaves alone, by side.
pub(crate) fn protect(scene: &Scene, v: &Value, root: &str, id: &str) -> Result<Vec<(Mask, f64)>> {
    let mut out = vec![];
    let list = match v.get("protect") { None => return Ok(out), Some(l) => l.as_array().ok_or_else(|| err("recipe.invalidField", id, format!("{root}/protect"),
        "protect is an array".into(), "Write protect: [{\"membrane\": UID}]"))? };
    for (i, p) in list.iter().enumerate() {
        let path = format!("{root}/protect/{i}");
        unknown(p, &PROTECT_KEYS, &path, id, "a protected zone")?;
        let band = number(p, "band", &path, id, 2.0 * scene.voxel, 0.0, 10.0)?;
        if let Some(uid) = p.get("membrane") {
            let uid = uid.as_str().unwrap_or("");
            let mems: Vec<_> = scene.membranes.iter().filter(|m| m.uid == uid).collect();
            if mems.is_empty() {
                return Err(err("sculpt.unknownMembrane", id, format!("{path}/membrane"), format!("no membrane {uid}"),
                    &format!("Name a membrane part: {}", { let mut u: Vec<&str> = scene.membranes.iter().map(|m| m.uid.as_str()).collect(); u.dedup(); u.join(", ") })));
            }
            for m in mems {
                // Each rail, as built, where the sheet is seated in the clay.
                let r = number(p, "radius", &path, id, 2.0 * m.thickness + scene.voxel, 1e-6, 10.0)?;
                for rail in &m.rails {
                    let points: Vec<V3> = rail.iter().map(|a| a.point).collect();
                    out.push((Mask::Curve { points, r }, band));
                }
            }
        } else if let Some(name) = p.get("region").and_then(Value::as_str) {
            for (k, r) in scene.regions.iter().enumerate() {
                if r == name || r.strip_suffix("_L").or(r.strip_suffix("_R")) == Some(name) {
                    if let Some(m) = split(scene, &|i, _| scene.prim_region[i] == k as u32, band) { out.push((m, band)); }
                }
            }
            if out.is_empty() { return Err(err("sculpt.unknownRegion", id, format!("{path}/region"), format!("no region {name}"), "Name a region")); }
        } else if let Some(m) = p.get("mask") {
            for suffix in ["", "_R"] {
                let (f, _) = frame(scene, p.get("frame"), &format!("{path}/frame"), id, if suffix.is_empty() { "_L" } else { suffix })?;
                let r = number(p, "radius", &path, id, scene.voxel, 1e-6, 10.0)?;
                let mk = mask(scene, m, &f, r, band, &format!("{path}/mask"), id, suffix)?;
                if mk.bounds().is_none() { return Err(err("sculpt.unboundedMask", id, format!("{path}/mask"), "a protected mask must be bounded".into(), "Intersect it with a sphere, capsule or region")); }
                out.push((mk, band));
                if p.get("frame").is_none() { break; }
            }
        } else {
            return Err(err("sculpt.invalidProtect", id, path, "a protected zone names a membrane, a region or a mask".into(), "Write {\"membrane\": UID}"));
        }
    }
    Ok(out)
}

/// Skin that paths are laid on, in the recipe's space.
pub(crate) struct Ground {
    tris: Vec<[V3; 3]>,
    region: Vec<u32>,
    /// Which connected surface each triangle is part of.
    piece: Vec<u32>,
    /// The cells each triangle is in, sorted.
    cells: Vec<(u64, u32)>,
    /// Triangles that would fill more cells than they are worth.
    large: Vec<u32>,
    step: f64,
    /// For a build that only another build reads: never fail.
    draft: bool,
}

/// A triangle whose box holds more cells than this is kept out of them.
const SPREAD: i64 = 64;
/// Places along one path. More is far finer than the skin it lies on.
const LONG: usize = 50_000;

/// Shells of cells to look through before going over every triangle.
const RINGS: i32 = 6;

impl Ground {
    /// `faces` with the region of each, `step` between the places on a line.
    /// Vertices from `split` on belong to meshes that may give each face its own.
    pub fn new(at: &(dyn Fn(usize) -> V3 + Sync), faces: &[([u32; 3], u32)], split: usize, step: f64, draft: bool) -> Ground {
        use rayon::prelude::*;
        let tris: Vec<[V3; 3]> = faces.par_iter().map(|(f, _)| f.map(|i| at(i as usize))).collect();
        fn top(up: &mut [u32], mut i: u32) -> u32 { while up[i as usize] != i { up[i as usize] = up[up[i as usize] as usize]; i = up[i as usize]; } i }
        let mut up: Vec<u32> = (0..faces.iter().flat_map(|f| f.0).max().map_or(0, |m| m + 1)).collect();
        for (f, _) in faces { for k in 1..3 { let (a, b) = (top(&mut up, f[0]), top(&mut up, f[k])); up[a as usize] = b; } }
        // Those are joined where their corners meet.
        let mut corners: Vec<([i64; 3], u32)> = tris.par_iter().zip(faces).filter(|(_, f)| f.0[0] as usize >= split).flat_map_iter(|(t, f)| [0, 1, 2].map(|k| (t[k].map(|x| (x * 1e6).round() as i64), f.0[k]))).collect();
        corners.par_sort_unstable();
        for w in corners.windows(2) { if w[0].0 == w[1].0 && w[0].1 != w[1].1 { let (a, b) = (top(&mut up, w[0].1), top(&mut up, w[1].1)); up[a as usize] = b; } }
        let boxed = |t: &[V3; 3]| [f64::min as fn(f64, f64) -> f64, f64::max].map(|f| Self::cell([0, 1, 2].map(|k| f(f(t[0][k], t[1][k]), t[2][k])), step));
        let wide = |t: &[V3; 3]| { let [lo, hi] = boxed(t); (0..3).map(|k| hi[k] as i64 - lo[k] as i64 + 1).product::<i64>() > SPREAD };
        let large: Vec<u32> = (0..tris.len() as u32).filter(|&n| wide(&tris[n as usize])).collect();
        let mut cells: Vec<(u64, u32)> = tris.par_iter().enumerate().filter(|(_, t)| !wide(t)).flat_map_iter(|(n, t)| {
            let [lo, hi] = boxed(t);
            (lo[0]..=hi[0]).flat_map(move |x| (lo[1]..=hi[1]).flat_map(move |y| (lo[2]..=hi[2]).map(move |z| (Self::key([x, y, z]), n as u32))))
        }).collect();
        cells.par_sort_unstable();
        let piece = faces.iter().map(|f| top(&mut up, f.0[0])).collect();
        Ground { tris, region: faces.iter().map(|f| f.1).collect(), piece, cells, large, step, draft }
    }

    /// The triangles that reach into a cell.
    fn held(&self, c: [i32; 3]) -> impl Iterator<Item = usize> + '_ {
        let c = Self::key(c);
        let from = self.cells.partition_point(|x| x.0 < c);
        self.cells[from..].iter().take_while(move |x| x.0 == c).map(|x| x.1 as usize)
    }

    fn key(c: [i32; 3]) -> u64 { c.iter().fold(0, |k, x| k << 21 | (*x as i64 + (1 << 20)) as u64 & 0x1f_ffff) }

    fn cell(p: V3, step: f64) -> [i32; 3] { p.map(|x| (x / step).floor() as i32) }

    /// The place nearest `p` on the triangles `of` accepts, and which triangle has it.
    fn nearest(&self, p: V3, of: &(dyn Fn(usize) -> bool + Sync)) -> Option<(V3, usize)> {
        use rayon::prelude::*;
        let look = |best: &mut (f64, V3, usize), i: usize| {
            let [a, b, c] = self.tris[i];
            // Too far for any place on it to be nearer.
            if len(sub(p, a)) - len(sub(b, a)).max(len(sub(c, a))) >= best.0 || !of(i) { return; }
            let q = gb_clay::mesh_sdf::on_triangle(p, a, b, c);
            let d = len(sub(p, q));
            if d < best.0 { *best = (d, q, i); }
        };
        let none = (f64::INFINITY, p, usize::MAX);
        let mut best = none;
        for &i in &self.large { look(&mut best, i as usize); }
        let c = Self::cell(p, self.step);
        for ring in 0..=RINGS {
            for x in -ring..=ring { for y in -ring..=ring { for z in -ring..=ring {
                if x.abs().max(y.abs()).max(z.abs()) != ring { continue; }
                for i in self.held([c[0] + x, c[1] + y, c[2] + z]) { look(&mut best, i); }
            } } }
            if best.0 <= ring as f64 * self.step { return Some((best.1, best.2)); }
        }
        let all: Vec<usize> = (0..self.tris.len()).collect();
        let best = all.par_chunks(4096).map(|list| { let mut best = none; for &i in list { look(&mut best, i); } best }).min_by(|a, b| a.0.total_cmp(&b.0))?;
        (best.2 != usize::MAX).then_some((best.1, best.2))
    }

    /// A smooth line through the places nearest `points`, all on one surface.
    fn path(&self, points: &[V3], on: Option<u32>, id: &str, names: &[String]) -> Result<Vec<V3>> {
        let all = |i: usize| on.is_none_or(|r| self.region[i] == r);
        let Some(first) = self.nearest(points[0], &all) else {
            return Err(err("sculpt.pathNoSkin", id, String::new(), format!("there is no skin{} for the path to lie on here", on.map_or(String::new(), |r| format!(" of {}", names[r as usize]))), "Name a part with skin of its own, or leave out on"));
        };
        let piece = self.piece[first.1];
        let one = |i: usize| self.draft || self.piece[i] == piece;
        if on.is_none() && !self.draft {
            for (i, p) in points.iter().enumerate() {
                let (_, t) = self.nearest(*p, &|_| true).unwrap();
                if self.piece[t] != piece {
                    let name = |t: usize| &names[self.region[t] as usize];
                    return Err(err("sculpt.pathJumps", id, String::new(), format!("the path starts on {} and its point {i} is nearest to {}, a separate surface", name(first.1), name(t)), "Name a part of the surface to draw on with on, or give each surface its own path"));
                }
            }
        }
        let near = |p: V3| self.nearest(p, &one).map_or(p, |x| x.0);
        let on: Vec<V3> = points.iter().map(|p| near(*p)).collect();
        let n = on.len();
        let mut out = vec![on[0]];
        for i in 0..n - 1 {
            let (a, b) = (on[i], on[i + 1]);
            // A cubic through the points, straight past the ends.
            let before = if i > 0 { on[i - 1] } else { sub(scale(a, 2.0), b) };
            let after = if i + 2 < n { on[i + 2] } else { sub(scale(b, 2.0), a) };
            let steps = (len(sub(b, a)) / self.step).ceil().clamp(1.0, 2.0 * LONG as f64) as usize;
            for k in 1..=steps {
                let t = k as f64 / steps as f64;
                let (t2, t3) = (t * t, t * t * t);
                let p = [0, 1, 2].map(|c| 0.5 * (2.0 * a[c] + (b[c] - before[c]) * t + (2.0 * before[c] - 5.0 * a[c] + 4.0 * b[c] - after[c]) * t2 + (3.0 * a[c] - before[c] - 3.0 * b[c] + after[c]) * t3));
                let q = if k == steps { b } else { near(p) };
                if out.len() > LONG { return Err(err("sculpt.pathTooLong", id, String::new(), format!("the path is more than {LONG} steps of {} long", self.step), "Use a coarser clay.voxel, or a shorter path")); }
                if !self.join(&near, &mut out, q, 8) {
                    return Err(err("sculpt.pathJumps", id, String::new(), format!("the path can't stay on the skin between its points {i} and {}", i + 1), "Add a point between them, on the side the path should take"));
                }
            }
        }
        Ok(out)
    }

    /// Go on to `q`, with places between if it is far. False when the skin has a gap there.
    fn join(&self, near: &dyn Fn(V3) -> V3, out: &mut Vec<V3>, q: V3, deep: usize) -> bool {
        let last = *out.last().unwrap();
        if len(sub(q, last)) <= 2.0 * self.step { out.push(q); return true; }
        if deep == 0 { if self.draft { out.push(q); } return self.draft; }
        let mid = near(scale(add(last, q), 0.5));
        self.join(near, out, mid, deep - 1) && self.join(near, out, q, deep - 1)
    }

    pub fn lay(&self, m: &mut Mask, id: &str, names: &[String]) -> Result<()> { m.lay(&|p, on| self.path(p, on, id, names)) }
}

/// Resolve the stack. A recipe without `sculpt` has none.
pub fn resolve(recipe: &Value, scene: &Scene) -> Result<(Vec<SculptOp>, Vec<Entry>)> {
    let Some(s) = recipe.get("sculpt") else { return Ok((vec![], vec![])) };
    stack(scene, s, "/sculpt", json::s(recipe, "name").unwrap_or("recipe"))
}

/// A surface the skin can move to and back while a clip plays.
#[derive(Clone)]
pub struct Shape { pub name: String, pub ops: Vec<Op>, pub moves: Option<Moves>, pub stretch: Option<Stretch>, pub follow: Option<Follow>,
    /// The joint whose bend `motion mend` made this for.
    pub mends: Option<String> }

/// Moves given place by place, as `motion mend` writes them: the skin at each place on the skin
/// at rest goes by so much, and the skin between goes by a mix of those within `reach`.
#[derive(Clone)]
pub struct Moves { pub at: Vec<[V3; 2]>, pub reach: f64, /// Skin that stays, and over what distance it lets go.
    pub firm: Vec<(Mask, f64)> }

/// More than this is a mesh, not an edit.
pub const PLACES: usize = 400;

impl Moves {
    /// How much a place counts for skin at `p` that faces along `n`. The other side of a thin
    /// part, or of a crease, is near by but faces away.
    pub fn share(&self, from: V3, facing: V3, p: V3, n: V3) -> f64 {
        let d = sub(p, from);
        let near = 1.0 - dot(d, d) / (self.reach * self.reach);
        if near <= 0.0 { return 0.0; }
        let same = (0.5 + 0.5 * dot(n, facing)).max(0.0);
        near * near * near * same * same
    }

    /// The move of every vertex, from its place at rest and the way it faces.
    pub fn carry(&self, skin: &[(V3, V3)]) -> Vec<V3> {
        use rayon::prelude::*;
        let facing: Vec<V3> = self.at.par_iter().map(|[at, _]| skin.iter().min_by(|a, b| len(sub(a.0, *at)).total_cmp(&len(sub(b.0, *at)))).map_or([0.0; 3], |v| v.1)).collect();
        skin.par_iter().map(|&(p, n)| {
            let (mut sum, mut all) = ([0.0; 3], 0.0);
            for ([at, by], facing) in self.at.iter().zip(&facing) { let w = self.share(*at, *facing, p, n); if w > 0.0 { sum = add(sum, scale(*by, w)); all += w; } }
            if all <= 0.0 { return [0.0; 3]; }
            // Past the last places there is less and less of any of them.
            let let_go = self.firm.iter().fold(1.0, |s, (m, band)| s * (1.0 - gb_clay::sculpt::weight(m.distance(p), *band)));
            scale(sum, let_go / all.max(0.3))
        }).collect()
    }
}

fn moves(v: &Value, scene: &Scene, root: &str, rid: &str, right: bool) -> Result<Option<Moves>> {
    let Some(m) = v.get("moves") else { return Ok(None) };
    let path = format!("{root}/moves");
    let write = "Write {\"reach\": 0.05, \"at\": [[x, y, z, dx, dy, dz], ...]}, or let motion mend write it";
    let bad = |path: String, what: String| err("recipe.invalidField", rid, path, what, write);
    if !m.is_object() { return Err(bad(path, "moves is an object".into())); }
    unknown(m, &["at", "reach"], &path, rid, "moves")?;
    if m.get("reach").is_none() { return Err(bad(format!("{path}/reach"), "moves needs a reach: how far each place takes the skin round it along".into())); }
    let reach = number(m, "reach", &path, rid, 0.0, 1e-6, 10.0)?;
    let rows = m["at"].as_array().filter(|a| !a.is_empty()).ok_or_else(|| bad(format!("{path}/at"), "at is a list of places".into()))?;
    if rows.len() > PLACES { return Err(bad(format!("{path}/at"), format!("at has {} places, and the most is {PLACES}", rows.len()))); }
    let side = if right { [-1.0, 1.0, 1.0] } else { [1.0; 3] };
    let at = rows.iter().enumerate().map(|(i, r)| {
        let x: Vec<f64> = r.as_array().into_iter().flatten().filter_map(Value::as_f64).filter(|x| x.is_finite()).collect();
        if x.len() != 6 || r.as_array().map(Vec::len) != Some(6) { return Err(bad(format!("{path}/at/{i}"), "a place is six numbers: where it is on the skin at rest, and how far that goes along x, y and z".into())); }
        Ok([[x[0], x[1], x[2]], [x[3], x[4], x[5]]].map(|p| [0, 1, 2].map(|k| p[k] * side[k])))
    }).collect::<Result<_>>()?;
    Ok(Some(Moves { at, reach, firm: protect(scene, v, root, rid)? }))
}

/// Turn a shape on by how far `bones` have together turned from rest towards
/// `by`: an axis times an angle in radians.
#[derive(Clone, Debug)]
pub struct Follow { pub bones: Vec<String>, pub by: V3, /// The share of `by` at which it starts.
    pub from: f64 }

fn follow(v: &Value, root: &str, rid: &str) -> Result<Option<Follow>> {
    let Some(f) = v.get("follow") else { return Ok(None) };
    let bad = |what: &str| err("recipe.invalidField", rid, format!("{root}/follow"), what.into(), "Write {\"bones\": [\"neck\"], \"by\": [30, 0, 0]}");
    if !f.is_object() { return Err(bad("follow is an object")); }
    unknown(f, &["bones", "by", "from"], &format!("{root}/follow"), rid, "a follow")?;
    if v.get("stretch").is_some() { return Err(err("recipe.invalidField", rid, format!("{root}/follow"), "a stretch moves joints, so it can't follow one".into(), "Put the ops that follow in a shape of their own")); }
    let bones: Vec<String> = f["bones"].as_array().into_iter().flatten().filter_map(|b| b.as_str().map(str::to_string)).collect();
    if bones.is_empty() || Some(bones.len()) != f["bones"].as_array().map(Vec::len) { return Err(bad("bones is a list of bone names")); }
    let by = vec3(f.get("by").unwrap_or(&Value::Null), &format!("{root}/follow/by"), rid)?;
    if !(1.0..=180.0).contains(&len(by)) { return Err(bad("by is the turn in degrees, about x, y and z, at which the shape is fully on: 1 to 180 in all")); }
    let from = match f.get("from") { None => 0.0, Some(x) => x.as_f64().filter(|x| (0.0..=0.95).contains(x)).ok_or_else(|| bad("from is the share of by at which the shape starts to come on, from 0 to 0.95"))? };
    Ok(Some(Follow { bones, by: scale(by, 1f64.to_radians()), from }))
}

/// Make the skin on `bones` `by` times as long. `volume` is how much of its
/// volume it keeps by growing thinner or fatter: 1 all of it, 0 none.
#[derive(Clone, Debug)]
pub struct Stretch { pub bones: Vec<String>, pub by: f64, pub volume: f64 }

fn stretch(v: &Value, root: &str, rid: &str) -> Result<Option<Stretch>> {
    let Some(v) = v.get("stretch") else { return Ok(None) };
    let bad = |what: &str| err("recipe.invalidField", rid, format!("{root}/stretch"), what.into(), "Write {\"bones\": [\"neck_1\", \"neck_2\"], \"by\": 1.4}");
    if !v.is_object() { return Err(bad("stretch is an object")); }
    unknown(v, &["bones", "by", "volume"], &format!("{root}/stretch"), rid, "a stretch")?;
    let names: Vec<String> = v["bones"].as_array().into_iter().flatten().filter_map(|b| b.as_str().map(str::to_string)).collect();
    if names.is_empty() || Some(names.len()) != v["bones"].as_array().map(Vec::len) { return Err(bad("bones is a list of bone names")); }
    let by = v["by"].as_f64().filter(|b| (0.3..=3.0).contains(b) && *b != 1.0).ok_or_else(|| bad("by is how many times as long the skin gets, from 0.3 to 3"))?;
    let volume = match v.get("volume") { None => 1.0, Some(x) => x.as_f64().filter(|x| (0.0..=1.0).contains(x)).ok_or_else(|| bad("volume is how much of it to keep, from 0 to 1"))? };
    Ok(Some(Stretch { bones: names, by, volume }))
}

/// `shapes.NAME {pair, ops, stretch, protect}`: the sculpt ops that move a surface
/// point, applied to the finished skin instead of the clay.
pub fn shapes(recipe: &Value, scene: &Scene) -> Result<Vec<Shape>> {
    let Some(all) = recipe.get("shapes") else { return Ok(vec![]) };
    let rid = json::s(recipe, "name").unwrap_or("recipe");
    let all = all.as_object().ok_or_else(|| err("recipe.invalidField", rid, "/shapes".into(), "shapes is an object".into(), "Write {\"NAME\": {\"ops\": [...]}}"))?;
    let mut out: Vec<Shape> = vec![];
    for (name, v) in all {
        let root = format!("/shapes/{name}");
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(err("recipe.invalidField", rid, root, "a shape's name is letters, digits and _".into(), "Rename it"));
        }
        if !v.is_object() { return Err(err("recipe.invalidField", rid, root, "a shape is an object".into(), "Write {\"ops\": [...]}")); }
        unknown(v, &["ops", "moves", "stretch", "follow", "protect", "pair", "note", "mend"], &root, rid, "a shape")?;
        // What `motion mend` was asked when it wrote this. It says which shapes are its own.
        if v.get("mend").is_some_and(|m| !m.is_object()) { return Err(err("recipe.invalidField", rid, format!("{root}/mend"), "mend says what motion mend was asked, as an object".into(), "Leave it out in a shape of your own")); }
        let pair = v["pair"] == true;
        let long = stretch(v, &root, rid)?;
        let turned = follow(v, &root, rid)?;
        let none = if long.is_some() || v.get("moves").is_some() { Value::Array(vec![]) } else { Value::Null };
        let mut s = serde_json::json!({"ops": v.get("ops").cloned().unwrap_or(none)});
        if let Some(p) = v.get("protect") { s["protect"] = p.clone(); }
        for (i, op) in s["ops"].as_array_mut().into_iter().flatten().enumerate() {
            let kind = json::s(op, "op").unwrap_or("");
            if ["smooth", "noise", "envelope"].contains(&kind) {
                return Err(err("shape.unsupportedOp", name, format!("{root}/ops/{i}/op"), format!("{kind} changes the clay, and a shape moves the finished skin"), "Use inflate, deflate, grab, flatten, bend, twist, taper, crease, ridge, pinch or folds"));
            }
            if !op.is_object() { continue; }
            if op.get("id").is_none() { op["id"] = Value::from(format!("op{i}")); }
            if pair { op["mirror"] = Value::from("pair"); }
        }
        let (ops, _) = stack(scene, &s, &root, rid)?;
        if ops.is_empty() && long.is_none() && v.get("moves").is_none() { return Err(err("recipe.invalidField", rid, format!("{root}/ops"), "a shape needs ops or a stretch, or moves".into(), "Add ops: [{\"op\": \"inflate\", ...}]")); }
        for side in if pair { vec!["_L", "_R"] } else { vec![""] } {
            out.push(Shape { name: format!("{name}{side}"), ops: ops.iter().filter(|o| !pair || o.name.ends_with(side)).map(|o| o.op.clone()).collect(),
                moves: moves(v, scene, &root, rid, side == "_R")?,
                stretch: long.clone().map(|s| Stretch { bones: s.bones.iter().map(|b| format!("{b}{side}")).collect(), ..s }),
                follow: match &turned {
                    None => None,
                    Some(f) => Some(Follow { from: f.from, by: if side == "_R" { [f.by[0], -f.by[1], -f.by[2]] } else { f.by },
                        // A bone on the middle line has no side of its own.
                        bones: f.bones.iter().map(|b| [format!("{b}{side}"), b.clone()].into_iter().find(|b| scene.ctx.bones.iter().any(|x| x.name == *b))
                            .ok_or_else(|| err("recipe.invalidField", rid, format!("{root}/follow/bones"), format!("no bone {b}"), "Name bones from `describe`"))).collect::<Result<_>>()? }),
                },
                mends: json::s(&v["mend"], "bone").map(|b| match (side, b.strip_suffix("_L").or(b.strip_suffix("_R"))) { ("", _) | (_, None) => b.to_string(), (side, Some(own)) => format!("{own}{side}") }) });
        }
    }
    for (i, a) in out.iter().enumerate() {
        if out[..i].iter().any(|b| b.name == a.name) { return Err(err("recipe.invalidField", rid, "/shapes".into(), format!("two shapes are named {}", a.name), "Rename one")); }
    }
    Ok(out)
}

fn stack(scene: &Scene, s: &Value, root: &str, rid: &str) -> Result<(Vec<SculptOp>, Vec<Entry>)> {
    if !s.is_object() { return Err(err("recipe.invalidField", rid, root.into(), "sculpt is an object".into(), "Write {\"ops\": [...]}")); }
    unknown(s, &KEYS, root, rid, "sculpt")?;
    let zones = protect(scene, s, root, rid)?;
    let ops = match s.get("ops") { None => return Ok((vec![], vec![])), Some(o) => o.as_array().ok_or_else(|| err("recipe.invalidField", rid, format!("{root}/ops"),
        "ops is an array".into(), "Write ops: [{...}]"))? };
    let mut out = vec![];
    let mut entries = vec![];
    let mut ids = std::collections::HashSet::new();
    for (i, v) in ops.iter().enumerate() {
        let path = format!("{root}/ops/{i}");
        unknown(v, &OP_KEYS, &path, rid, "a sculpt op")?;
        let id = json::s(v, "id").filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
            .ok_or_else(|| err("recipe.invalidField", rid, format!("{path}/id"), "every op has an id of letters, digits and _".into(), "Give the op an id"))?;
        if !ids.insert(id.to_string()) { return Err(err("sculpt.duplicateId", id, format!("{path}/id"), format!("two ops are named {id}"), "Give each op its own id")); }
        let name = json::s(v, "op").unwrap_or("");
        if !OPS.contains(&name) {
            return Err(err("sculpt.unknownOp", id, format!("{path}/op"), format!("no sculpt op {name:?}"), &format!("Use one of: {}", OPS.join(", "))));
        }
        match json::s(v, "stage").unwrap_or("field") {
            "field" => {}
            "mesh" => return Err(err("sculpt.unsupportedStage", id, format!("{path}/stage"), "mesh-stage detail is not available: fine detail bakes to a normal map or is sculpted after the Blender handoff".into(),
                "Use stage field, or sculpt the detail in Blender after `handoff`")),
            other => return Err(err("recipe.invalidField", id, format!("{path}/stage"), format!("stage is field or mesh, got {other:?}"), "Use field")),
        }
        let enabled = match v.get("enabled") { None => true, Some(Value::Bool(b)) => *b, Some(x) => return Err(err("recipe.invalidField", id, format!("{path}/enabled"), format!("enabled is true or false, got {x}"), "Use true or false")) };
        let pair = match json::s(v, "mirror").unwrap_or("none") { "none" => false, "pair" => true,
            other => return Err(err("recipe.invalidField", id, format!("{path}/mirror"), format!("mirror is none or pair, got {other:?}"), "Use none or pair")) };
        // A crease is a line, and its width is its falloff.
        let line = ["crease", "ridge", "pinch"].contains(&name);
        let radius = number(v, "radius", &path, id, if line { 1e-6 } else { 2.0 * scene.voxel }, 1e-6, 10.0)?;
        let falloff = number(v, "falloff", &path, id, if line { 4.0 } else { 2.0 } * scene.voxel, if line { 1e-6 } else { 0.0 }, 10.0)?;
        if v.get("pinch").is_some() && !["crease", "ridge"].contains(&name) {
            return Err(err("recipe.invalidField", id, format!("{path}/pinch"), format!("pinch is for crease and ridge, not {name}"), "Remove it, or add a pinch op"));
        }
        if v.get("uneven").is_some() && name != "folds" {
            return Err(err("recipe.invalidField", id, format!("{path}/uneven"), format!("uneven is for folds, not {name}"), "Remove it"));
        }
        let seed = match v.get("seed") { None => 0, Some(x) => x.as_u64().ok_or_else(|| err("recipe.invalidField", id, format!("{path}/seed"), "seed is a whole number".into(), "Use e.g. 1"))? };
        let names: Vec<&str> = match v.get("group") {
            None if name == "envelope" => return Err(err("sculpt.invalidGroup", id, format!("{path}/group"), "an envelope needs a group of regions".into(), "Add group: [\"region\", ...]")),
            None => vec![],
            Some(_) if name != "envelope" => return Err(err("recipe.invalidField", id, format!("{path}/group"), format!("group is for envelope, not {name}"), "Remove group, or use a region mask")),
            Some(g) => g.as_array().filter(|a| !a.is_empty() && a.iter().all(Value::is_string)).map(|a| a.iter().filter_map(Value::as_str).collect())
                .ok_or_else(|| err("sculpt.invalidGroup", id, format!("{path}/group"), "group is a list of region names".into(), "Write group: [\"region\", ...]"))?,
        };
        let v_mask = v.get("mask");
        if v_mask.is_none() && name != "envelope" {
            return Err(err("sculpt.invalidMask", id, format!("{path}/mask"), "an op needs a mask".into(), "Add mask: {\"sphere\": [x, y, z]}"));
        }
        for suffix in if pair { vec!["_L", "_R"] } else { vec![""] } {
            let (f, a) = frame(scene, v.get("frame"), &format!("{path}/frame"), id, suffix)?;
            // An envelope's group: each name's region on this side, or both
            // sides' for a one-sided op; its mask is the group's clay.
            let mut group = vec![];
            for (k, g) in names.iter().enumerate() {
                let found: Vec<u32> = if suffix.is_empty() {
                    scene.regions.iter().enumerate().filter(|(_, r)| *r == g || r.strip_suffix("_L").or(r.strip_suffix("_R")) == Some(g)).map(|(i, _)| i as u32).collect()
                } else { vec![region(scene, g, suffix, &format!("{path}/group/{k}"), id)?] };
                if found.is_empty() { return Err(err("sculpt.unknownRegion", id, format!("{path}/group/{k}"), format!("no region {g}"), &format!("Name a region: {}", scene.regions.join(", ")))); }
                group.extend(found);
            }
            let clay = (!group.is_empty()).then(|| split(scene, &|k, _| group.contains(&scene.prim_region[k]), falloff)).flatten();
            if !group.is_empty() && clay.is_none() { return Err(err("sculpt.unknownRegion", id, format!("{path}/group"), "the group has no clay".into(), "Name regions with clay")); }
            let mut m = match (v_mask, clay) {
                (Some(vm), None) => mask(scene, vm, &f, radius, falloff, &format!("{path}/mask"), id, suffix)?,
                (Some(vm), Some(c)) => Mask::Intersect(vec![mask(scene, vm, &f, radius, falloff, &format!("{path}/mask"), id, suffix)?, c]),
                (None, Some(c)) => c,
                (None, None) => unreachable!("checked above"),
            };
            let target = match v.get("target").and_then(Value::as_str) {
                None => None,
                Some(t) => {
                    let r = region(scene, t, suffix, &format!("{path}/target"), id)?;
                    let own = split(scene, &|k, _| scene.prim_region[k] == r, falloff).ok_or_else(|| err("sculpt.unknownRegion", id, format!("{path}/target"), format!("region {t} has no clay"), "Name a region with clay"))?;
                    m = Mask::Intersect(vec![m, own]);
                    Some(r)
                }
            };
            let strength = |default: f64, lo: f64, hi: f64| number(v, "strength", &path, id, default, lo, hi);
            let length = number(v, "length", &path, id, radius, 1e-6, 10.0)?;
            let kind = match name {
                "inflate" => Kind::Inflate(strength(scene.voxel, 0.0, 1.0)?),
                "deflate" => Kind::Inflate(-strength(scene.voxel, 0.0, 1.0)?),
                "smooth" => Kind::Smooth { strength: strength(0.5, 0.0, 1.0)?, iterations: number(v, "iterations", &path, id, 2.0, 1.0, 50.0)? as usize },
                "grab" => {
                    let d = vec3(v.get("vector").ok_or_else(|| err("recipe.invalidField", id, format!("{path}/vector"), "grab needs a vector in the op's frame".into(), "Add vector: [x, y, z]"))?, &format!("{path}/vector"), id)?;
                    Kind::Grab(scale(f.dir(d), strength(1.0, 0.0, 10.0)?))
                }
                "flatten" => {
                    let n = vec3(v.get("normal").unwrap_or(&serde_json::json!([0, 1, 0])), &format!("{path}/normal"), id)?;
                    if len(n) < 1e-9 { return Err(err("recipe.invalidField", id, format!("{path}/normal"), "the normal is zero".into(), "Give a direction")); }
                    Kind::Flatten { strength: strength(1.0, 0.0, 1.0)?, normal: norm(f.dir(n)) }
                }
                "bend" => Kind::Bend { degrees: strength(15.0, -180.0, 180.0)? * if f.flip { -1.0 } else { 1.0 }, length },
                "twist" => Kind::Twist { degrees: strength(15.0, -180.0, 180.0)? * if f.flip { -1.0 } else { 1.0 }, length },
                "taper" => Kind::Taper { scale: strength(0.8, 0.05, 20.0)?, length },
                "envelope" => Kind::Envelope { offset: strength(2.0 * scene.voxel, 0.0, 1.0)?, iterations: number(v, "iterations", &path, id, 2.0, 0.0, 50.0)? as usize },
                "crease" | "ridge" => Kind::Crease { raise: strength(2.0 * scene.voxel, 0.0, 1.0)? * if name == "crease" { -1.0 } else { 1.0 }, pinch: number(v, "pinch", &path, id, 0.5, 0.0, 0.9)? },
                "folds" => {
                    let size = number(v, "size", &path, id, 8.0 * scene.voxel, 1e-6, 10.0)?;
                    let height = strength(0.25 * size, 0.0, 10.0)?;
                    if height > 0.5 * size { return Err(err("recipe.invalidField", id, format!("{path}/strength"), format!("a fold is at most half as high as it is wide: strength {height}, size {size}"), "Lower strength, or raise size")); }
                    if m.along([0.0; 3]).is_none() { return Err(err("sculpt.invalidMask", id, format!("{path}/mask"), "folds lie side by side along a line".into(), "Use a capsule, curve or path mask, on its own or in an intersect")); }
                    if !m.along([0.0; 3]).is_some_and(|(_, whole)| whole.is_finite() && whole > 1e-6) { return Err(err("sculpt.invalidMask", id, format!("{path}/mask"), "the line the folds lie along has no length".into(), "Give it two different ends, or more points")); }
                    Kind::Folds { height, size, uneven: number(v, "uneven", &path, id, 0.3, 0.0, 1.0)?, seed }
                }
                "pinch" => Kind::Crease { raise: 0.0, pinch: strength(0.5, 0.0, 0.9)? },
                _ => Kind::Noise { amount: strength(scene.voxel * 0.5, 0.0, 1.0)?, size: number(v, "size", &path, id, 2.0 * scene.voxel, 1e-6, 10.0)?, seed },
            };
            if let Kind::Crease { raise, .. } = kind { if raise.abs() >= falloff {
                return Err(err("recipe.invalidField", id, format!("{path}/strength"), format!("a {name} is wider than it is deep: strength {} is not less than falloff {falloff}", raise.abs()), "Widen falloff, or lower strength"));
            } }
            if line && m.core([0.0; 3]).is_none() {
                return Err(err("sculpt.invalidMask", id, format!("{path}/mask"), format!("{name} draws the skin toward a point or a line"), "Use a path, curve, capsule or sphere mask, or a union of only those"));
            }
            let mut axes = f.axes;
            if f.flip { axes[0] = scale(axes[0], -1.0); }
            let op = Op { id: format!("{id}{suffix}"), kind, mask: m, falloff, protect: zones.clone(), origin: f.origin, axes };
            let axes = op.axes;
            let b = op.bounds().ok_or_else(|| err("sculpt.unboundedMask", id, format!("{path}/mask"), "the mask is unbounded (a plane or inversion on its own)".into(),
                "Intersect it with a sphere, capsule, curve or region"))?;
            entries.push(Entry { name: op.id.clone(), op: name.into(), path: path.clone(), frame: a.map(|a| a.point), axes, enabled, bounds: [b.min, b.max] });
            if enabled { out.push(SculptOp { name: op.id.clone(), id: id.into(), index: i, target, group, op }); }
        }
    }
    Ok((out, entries))
}
