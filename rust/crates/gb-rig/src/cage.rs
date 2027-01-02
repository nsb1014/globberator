//! `cages`: a box of points round part of the creature. Moving the points
//! carries everything in the box with them: skin, plates, eyes, joints and
//! contacts, so a head can change its proportions as one thing.
//!
//! ```json
//! "cages": {"muzzle": {"frame": {"station": "r1"}, "box": [[-0.1, -0.1, 0], [0.1, 0.1, 0.3]], "grid": [2, 2, 3],
//!   "points": [{"z": 2, "by": [0, 0, 0.08]}, {"z": 1, "scale": [0.8, 0.8, 1]}]}}
//! ```
//!
//! A cage is the last thing a build does. Every other place in the recipe is
//! read as if there were none, so adding one never shifts another edit.
use crate::sculpt::{err, frame, mask, number, unknown, Scene};
use crate::{Asset, Layout};
use anyhow::Result;
use gb_clay::sculpt::{weight, Mask};
use gb_core::math::*;
use rayon::prelude::*;
use serde_json::{json, Value};

use gb_core::field_fact::{keys, FieldFact, FieldGroup};

const FIELDS: [FieldFact; 7] = [
    FieldFact::new("frame", "Optional joint/station/socket anchor for local coordinates. Omitted means origin zero and world axes; pair reflects local X on right."),
    FieldFact::with_example("box", "Required opposite corners in cage frame, recipe units: [[x,y,z],[x,y,z]]; each axis span >=1e-6.", "[[-0.1,-0.1,0],[0.1,0.1,0.3]]"),
    FieldFact::with_example("grid", "Three integer control-point counts [nx,ny,nz], each 2..8; default [2,2,2].", "[2,2,3]"),
    FieldFact::new("points", "Required nonempty ordered edits of selected lattice points; later rows start from earlier point positions. Each row needs by, scale or turn."),
    FieldFact::new("falloff", "Recipe-unit fade outside the box, 0..10; default max(2*largest point displacement,2 voxels). A resulting fold or tear is refused (cage.folds)."),
    FieldFact::new("mask", "Optional shared spatial mask limiting the cage. Fallback radius 2 voxels; cage box bounds its effect."),
    FieldFact::new("pair", "Boolean default false; true resolves mirrored left/right cages."),
];
const POINT_FIELDS: [FieldFact; 6] = [
    FieldFact::new("x", "Integer or nonempty list of x-layer indices, from -nx to nx-1. Negative counts from end; omitted means all."),
    FieldFact::new("y", "Integer or nonempty list of y-layer indices, from -ny to ny-1. Negative counts from end; omitted means all."),
    FieldFact::new("z", "Integer or nonempty list of z-layer indices, from -nz to nz-1. Negative counts from end; omitted means all."),
    FieldFact::with_example("by", "Finite [x,y,z] translation in recipe units in cage frame; default [0,0,0].", "[0,0,0.05]"),
    FieldFact::new("scale", "Positive scalar or finite positive [x,y,z] scale about selected points' current mean; default 1."),
    FieldFact::new("turn", "Finite [x,y,z] Euler degrees about selected points' current mean in cage frame (Rz*Ry*Rx); default [0,0,0]."),
];
const NOTE: FieldFact = FieldFact::new("note", "Optional metadata, unused.");
const KEYS: [&str; 7] = keys(&FIELDS);
const POINT_KEYS: [&str; 6] = keys(&POINT_FIELDS);
pub(crate) fn field_groups() -> Vec<FieldGroup> {
    vec![FieldGroup::new("cages", &FIELDS).named(), FieldGroup::new("cages", &[NOTE]),
        FieldGroup::new("cages.points", &POINT_FIELDS).rows()]
}
/// Points along one side of a cage. More is a sculpt, not a proportion.
const MOST: usize = 8;

#[derive(Clone)]
pub struct Cage {
    pub name: String,
    pub path: String,
    origin: V3,
    axes: [V3; 3],
    lo: V3,
    hi: V3,
    n: [usize; 3],
    /// How far each point moves, in the frame's axes, x fastest.
    moves: Vec<V3>,
    falloff: f64,
    pub(crate) mask: Option<Mask>,
}

fn invalid(id: &str, path: String, message: &str, received: Option<Value>, allowed: Value) -> anyhow::Error { err("recipe.invalidField", id, path, message.into(), received, allowed) }

/// `cages` as the recipe gives them, by side.
pub fn resolve(recipe: &Value, scene: &Scene) -> Result<Vec<Cage>> {
    let Some(all) = recipe.get("cages") else { return Ok(vec![]) };
    let all = all.as_object().ok_or_else(|| invalid("cages", "/cages".into(), "cages is an object", Some(all.clone()), serde_json::json!({"type":"object"})))?;
    let mut out: Vec<Cage> = vec![];
    for (id, v) in all {
        let path = format!("/cages/{}", gb_core::diagnostic::pointer(id));
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') { return Err(invalid(id, path, "a cage's name is letters, digits and _", Some(serde_json::json!(id)), serde_json::json!({"type":"string","pattern":"^[A-Za-z0-9_]+$"}))); }
        if !v.is_object() { return Err(invalid(id, path, "a cage is an object", Some(v.clone()), serde_json::json!({"type":"object"}))); }
        unknown(v, &[&KEYS[..], &[NOTE.key]].concat(), &path, id, "a cage")?;
        let [a, b]: [V3; 2] = serde_json::from_value(v["box"].clone()).map_err(|_| invalid(id, format!("{path}/box"), "box is two opposite corners in the cage's frame", v.get("box").cloned(), serde_json::json!({"type":"array","minItems":2,"maxItems":2,"items":crate::sculpt::vector_schema(3)})))?;
        let (lo, hi) = ([0, 1, 2].map(|k| a[k].min(b[k])), [0, 1, 2].map(|k| a[k].max(b[k])));
        if (0..3).any(|k| hi[k] - lo[k] < 1e-6) { return Err(invalid(id, format!("{path}/box"), "the box is flat", v.get("box").cloned(), serde_json::json!({"description":"each box axis span at least 1e-6"}))); }
        let n: [usize; 3] = match v.get("grid") { None => [2; 3], Some(g) => serde_json::from_value(g.clone()).ok().filter(|g: &[usize; 3]| g.iter().all(|n| (2..=MOST).contains(n)))
            .ok_or_else(|| invalid(id, format!("{path}/grid"), &format!("grid is how many points on x, y and z, 2 to {MOST} each"), Some(g.clone()), serde_json::json!({"type":"array","minItems":3,"maxItems":3,"items":serde_json::json!({"type":"integer","minimum":2,"maximum":MOST})})))? };
        let rest = |i: usize| -> V3 { let at = [i % n[0], i / n[0] % n[1], i / n[0] / n[1]]; [0, 1, 2].map(|k| lo[k] + (hi[k] - lo[k]) * at[k] as f64 / (n[k] - 1) as f64) };
        let count = n[0] * n[1] * n[2];
        let mut at: Vec<V3> = (0..count).map(rest).collect();
        let rows = v["points"].as_array().filter(|r| !r.is_empty()).ok_or_else(|| invalid(id, format!("{path}/points"), "a cage needs points to move", v.get("points").cloned(), serde_json::json!({"type":"array","minItems":1,"items":serde_json::json!({"type":"object"})})))?;
        for (i, row) in rows.iter().enumerate() {
            let path = format!("{path}/points/{i}");
            if !row.is_object() { return Err(invalid(id, path, "a row is an object", Some(row.clone()), serde_json::json!({"type":"object"}))); }
            unknown(row, &POINT_KEYS, &path, id, "a row of points")?;
            // Which layers of points on each axis. Left out, all of them.
            let mut on: [Vec<bool>; 3] = n.map(|n| vec![true; n]);
            for (k, axis) in ["x", "y", "z"].iter().enumerate() {
                let Some(x) = row.get(axis) else { continue };
                let list: Vec<i64> = x.as_i64().map(|x| vec![x]).or_else(|| serde_json::from_value(x.clone()).ok()).unwrap_or_default();
                let size = n[k] as i64;
                if list.is_empty() || list.iter().any(|x| !(-size..size).contains(x)) {
                    return Err(invalid(id, format!("{path}/{axis}"), &format!("{axis} picks layers of points from 0 to {}, or from the end with -1", size - 1), Some(x.clone()), serde_json::json!({"oneOf":[{"type":"integer","minimum":-size,"maximum":size-1},{"type":"array","minItems":1,"items":{"type":"integer","minimum":-size,"maximum":size-1}}]})));
                }
                on[k] = (0..size).map(|i| list.iter().any(|x| x.rem_euclid(size) == i)).collect();
            }
            let picked: Vec<usize> = (0..count).filter(|i| on[0][i % n[0]] && on[1][i / n[0] % n[1]] && on[2][i / n[0] / n[1]]).collect();
            let vector = |key: &str, one: f64| -> Result<V3> {
                let Some(x) = row.get(key) else { return Ok([one; 3]) };
                x.as_f64().filter(|_| key == "scale").map(|x| [x; 3]).or_else(|| serde_json::from_value::<V3>(x.clone()).ok()).filter(|v| v.iter().all(|x| x.is_finite() && (key != "scale" || *x > 0.)))
                    .ok_or_else(|| invalid(id, format!("{path}/{key}"), if key == "scale" { "scale is a positive number or [x, y, z]" } else { "expected [x, y, z]" }, Some(x.clone()), if key == "scale" { serde_json::json!({"oneOf":[{"type":"number","exclusiveMinimum":0},{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","exclusiveMinimum":0}}]}) } else { crate::sculpt::vector_schema(3) }))
            };
            let (by, size, turn) = (vector("by", 0.)?, vector("scale", 1.)?, vector("turn", 0.)?);
            if ["by", "scale", "turn"].iter().all(|k| row.get(k).is_none()) { return Err(invalid(id, path, "a row moves its points", Some(row.clone()), serde_json::json!({"anyOf":[{"required":["by"]},{"required":["scale"]},{"required":["turn"]}]}))); }
            let middle = scale(picked.iter().fold([0.; 3], |s, &i| add(s, at[i])), 1. / picked.len() as f64);
            let q = quat_mul(quat_axis_angle([0., 0., 1.], turn[2].to_radians()), quat_mul(quat_axis_angle([0., 1., 0.], turn[1].to_radians()), quat_axis_angle([1., 0., 0.], turn[0].to_radians())));
            for &i in &picked {
                let d = sub(at[i], middle);
                at[i] = add(add(middle, quat_rotate(q, [0, 1, 2].map(|k| d[k] * size[k]))), by);
            }
        }
        let moves: Vec<V3> = (0..count).map(|i| sub(at[i], rest(i))).collect();
        let most = moves.iter().map(|m| len(*m)).fold(0., f64::max);
        // Wide enough that what moves never overtakes what stays.
        let falloff = number(v, "falloff", &path, id, (2. * most).max(2. * scene.voxel), 0., 10.)?;
        let pair = match v.get("pair") { None => false, Some(Value::Bool(b)) => *b, Some(_) => return Err(invalid(id, format!("{path}/pair"), "pair is true or false", v.get("pair").cloned(), serde_json::json!({"type":"boolean"}))) };
        for suffix in if pair { vec!["_L", "_R"] } else { vec![""] } {
            crate::sculpt::paired_frame(v.get("frame"), &format!("{path}/frame"), id, suffix)?;
            let (f, _) = frame(scene, v.get("frame"), &format!("{path}/frame"), id, suffix)?;
            let mask = v.get("mask").map(|m| mask(scene, m, &f, 2. * scene.voxel, falloff, &format!("{path}/mask"), id, suffix)).transpose()?;
            let mut axes = f.axes;
            if f.flip { axes[0] = scale(axes[0], -1.); }
            out.push(Cage { name: format!("{id}{suffix}"), path: path.clone(), origin: f.origin, axes, lo, hi, n, moves: moves.clone(), falloff, mask });
        }
    }
    Ok(out)
}

/// How much each of `n` evenly spaced points counts at `u` in 0..1: a smooth
/// curve through all of them.
fn shares(u: f64, n: usize) -> [f64; MOST] {
    let mut out = [0.; MOST];
    let x = u * (n - 1) as f64;
    let i = (x as usize).min(n - 2);
    let t = x - i as f64;
    let (t2, t3) = (t * t, t * t * t);
    // The slope at a point is half the way between its neighbours. It is flat
    // at both ends, as the falloff outside is, or the edge would leave a crease.
    let mut slope = |k: usize, w: f64| if k > 0 && k + 1 < n {
        out[k + 1] += 0.5 * w;
        out[k - 1] -= 0.5 * w;
    };
    slope(i, t3 - 2. * t2 + t);
    slope(i + 1, t3 - t2);
    out[i] += 2. * t3 - 3. * t2 + 1.;
    out[i + 1] += 3. * t2 - 2. * t3;
    out
}

impl Cage {
    /// How much of the cage's move applies at `p`: all of it in the box.
    fn weight(&self, p: V3) -> f64 {
        let d = sub(p, self.origin);
        let q = self.axes.map(|a| dot(d, a));
        let w = weight(len(sub(q, [0, 1, 2].map(|k| q[k].clamp(self.lo[k], self.hi[k])))), self.falloff);
        match &self.mask { Some(m) if w > 0. => w * weight(m.distance(p), self.falloff), _ => w }
    }

    /// How far the cage moves what rests at `p`.
    fn shift(&self, p: V3) -> V3 {
        let d = sub(p, self.origin);
        let q = self.axes.map(|a| dot(d, a));
        let near = [0, 1, 2].map(|k| q[k].clamp(self.lo[k], self.hi[k]));
        let w = self.weight(p);
        if w <= 0. { return [0.; 3]; }
        let on = [0, 1, 2].map(|k| shares((near[k] - self.lo[k]) / (self.hi[k] - self.lo[k]), self.n[k]));
        let mut m = [0.; 3];
        for z in (0..self.n[2]).filter(|&z| on[2][z] != 0.) { for y in (0..self.n[1]).filter(|&y| on[1][y] != 0.) {
            let row = self.n[0] * (y + self.n[1] * z);
            for x in (0..self.n[0]).filter(|&x| on[0][x] != 0.) { m = add(m, scale(self.moves[row + x], on[0][x] * on[1][y] * on[2][z])); }
        } }
        scale(add(add(scale(self.axes[0], m[0]), scale(self.axes[1], m[1])), scale(self.axes[2], m[2])), w)
    }
}

/// Where the cages take a place. Each reads the resting form, and their moves add up.
pub fn carry(cages: &[Cage], p: V3) -> V3 { cages.iter().fold(p, |q, c| add(q, c.shift(p))) }

/// What the cages did to a finished build, for a place written as if there were none.
#[derive(Clone)]
pub struct Reshape { cages: Vec<Cage>, from: f64, to: f64, yaw: f64 }

impl Reshape {
    /// Where a place on the creature went. Both count from the ground.
    pub fn carry(&self, p: V3) -> V3 {
        let turn = |p: V3, a: f64| { let (s, c) = a.sin_cos(); [c * p[0] + s * p[2], p[1], c * p[2] - s * p[0]] };
        let q = turn(p, -self.yaw);
        let q = carry(&self.cages, [q[0], q[1] - self.from, q[2]]);
        turn([q[0], q[1] + self.to, q[2]], self.yaw)
    }
    /// The same for a copy of the build turned about the vertical axis by `yaw` more.
    pub fn turned(&self, yaw: f64) -> Reshape { Reshape { yaw: self.yaw + yaw, ..self.clone() } }
}

impl std::fmt::Debug for Reshape {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, "Reshape({} cages)", self.cages.len()) }
}

/// How the cages turn and stretch space at `p`: where each axis goes.
fn spread(cages: &[Cage], p: V3, h: f64) -> [V3; 3] {
    [0, 1, 2].map(|k| { let mut d = [0.; 3]; d[k] = h; scale(sub(carry(cages, add(p, d)), carry(cages, sub(p, d))), 0.5 / h) })
}

fn at(v: &[f32], i: usize, ground: f64) -> V3 { [v[3 * i] as f64, v[3 * i + 1] as f64 - ground, v[3 * i + 2] as f64] }

/// Move a finished build with its cages. `firm` is the skin's bones and weights
/// before any loose area, which is what feet are measured on.
pub(crate) fn apply(mut a: Asset, firm: Option<(Vec<u16>, Vec<f32>)>) -> Result<Asset> {
    let cages = std::mem::take(&mut a.layout.cages);
    let old = a.ground;
    let keep = (!a.layout.sculpt.is_empty() && a.unsculpted.is_some()).then(|| Box::new({ let base = a.unsculpted.take(); Asset { unsculpted: base, ..a.clone() } }));
    let n = a.vertex_count();
    let before = a.positions.clone();
    let h = 1e-4 * (0..3).map(|k| { let (lo, hi) = a.bounds(); hi[k] - lo[k] }).fold(1e-3, f64::max);
    // Skin that ends up inside out, or squeezed to nothing.
    let spreads: Vec<[V3; 3]> = (0..n).into_par_iter().map(|i| spread(&cages, at(&before, i, old), h)).collect();
    let to: Vec<V3> = (0..n).into_par_iter().map(|i| carry(&cages, at(&before, i, old))).collect();
    // A narrow falloff can also fit between two vertices, where neither sees it.
    let tris = a.indices.par_chunks_exact(3);
    let between = |t: &[u32]| {
        let v = [t[0] as usize, t[1] as usize, t[2] as usize];
        let rest = v.map(|i| at(&before, i, old));
        let by = [0, 1, 2].map(|k| sub(to[v[k]], rest[k]));
        if by == [[0.; 3]; 3] { return false; }
        let went = |d: V3| v.iter().fold([0.; 3], |s, &i| { let [x, y, z] = spreads[i]; add(s, add(add(scale(x, d[0]), scale(y, d[1])), scale(z, d[2]))) });
        let (e, f) = (sub(rest[1], rest[0]), sub(rest[2], rest[0]));
        let over = dot(cross(sub(to[v[1]], to[v[0]]), sub(to[v[2]], to[v[0]])), cross(went(e), went(f))) < 0.;
        over || (0..3).any(|k| {
            let j = (k + 1) % 3;
            len(sub(by[k], by[j])) > len(sub(rest[k], rest[j])) && cages.iter().any(|c| (c.weight(rest[k]) - c.weight(rest[j])).abs() > 0.9)
        })
    };
    let folded = (0..n).into_par_iter().find_first(|&i| { let [x, y, z] = spreads[i]; dot(x, cross(y, z)) < 0.02 })
        .or_else(|| tris.clone().find_first(|t| between(t)).map(|t| t.iter().map(|&i| i as usize).max_by(|&i, &j| len(sub(to[i], at(&before, i, old))).total_cmp(&len(sub(to[j], at(&before, j, old))))).unwrap()));
    if let Some(i) = folded {
        let p = at(&before, i, old);
        let c = cages.iter().max_by(|a, b| len(a.shift(p)).total_cmp(&len(b.shift(p)))).unwrap();
        return Err(err("cage.folds", &c.name, c.path.clone(), format!("the cage folds or tears the skin near {:?}", p.map(|x| round_dp(x, 3))),
            Some(serde_json::json!({"point":p,"maxControlDisplacement":c.moves.iter().map(|m|len(*m)).fold(0.0,f64::max),"falloff":c.falloff,"vertexDisplacement":len(c.shift(p))})), serde_json::json!({"description":"cage does not fold or tear skin"})));
    }
    let ground = if n == 0 { old } else { -to.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min) };
    let lift = |p: V3| [p[0], p[1] + ground, p[2]];
    a.positions = to.iter().flat_map(|p| lift(*p).map(|x| x as f32)).collect();
    a.ground = ground;
    let mut joints = vec![vec![]; cages.len()];
    for b in &mut a.bones {
        // The root is the ground origin.
        if b.parent.is_none() { continue; }
        let p = [b.rest[0], b.rest[1] - old, b.rest[2]];
        for (c, list) in cages.iter().zip(&mut joints) { let d = len(c.shift(p)); if d > 1e-6 { list.push(json!({"joint": b.name, "by": round_dp(d, 5)})); } }
        b.rest = lift(carry(&cages, p));
    }
    for (_, p) in &mut a.contacts { *p = lift(carry(&cages, [p[0], p[1] - old, p[2]])); }
    layout(&cages, &mut a.layout);
    if n > 0 {
        let fitted = crate::asset::fit_contacts(&a.layout, &a.bones, &a.bone_index, &a.positions, firm.as_ref().map_or(&a.skin_index, |f| &f.0), firm.as_ref().map_or(&a.skin_weight, |f| &f.1), &mut a.contacts)?;
        a.report["fittedContacts"] = Value::Object(fitted);
        a.normals = crate::asset::vertex_normals(&a.positions, &a.indices);
        let normals = &a.normals;
        for s in &mut a.shapes {
            let moves: Vec<[f32; 3]> = s.moves.par_iter().enumerate().map(|(i, m)| {
                if *m == [0.; 3] { return *m; }
                sub(carry(&cages, add(at(&before, i, old), m.map(|x| x as f64))), to[i]).map(|x| x as f32)
            }).collect();
            let there: Vec<f32> = a.positions.iter().zip(moves.iter().flatten()).map(|(a, b)| a + b).collect();
            s.normals = crate::asset::vertex_normals(&there, &a.indices).chunks_exact(3).zip(normals.chunks_exact(3)).map(|(a, b)| [a[0] - b[0], a[1] - b[1], a[2] - b[2]]).collect();
            s.moves = moves;
        }
        let (lo, hi) = a.bounds();
        a.report["bounds"] = json!({"min": lo, "max": hi});
    }
    a.report["groundShift"] = json!(ground);
    a.report["cages"] = cages.iter().zip(joints).map(|(c, joints)| {
        let moved: Vec<f64> = (0..n).map(|i| len(c.shift(at(&before, i, old)))).filter(|d| *d > 1e-6).collect();
        if n > 0 && moved.is_empty() && joints.is_empty() { return Err(err("cage.empty", &c.name, c.path.clone(), "the cage holds no skin and no joints".into(), Some(serde_json::json!({"skinVertices":0,"joints":0})), serde_json::json!({"description":"at least one skin vertex or joint"}))); }
        Ok(json!({"name": c.name, "vertices": moved.len(), "moves": round_dp(moved.iter().copied().fold(0., f64::max), 5), "falloff": round_dp(c.falloff, 5), "joints": joints}))
    }).collect::<Result<_>>()?;
    a.rests = (0..n).map(|i| at(&before, i, old)).collect();
    a.uncaged = keep;
    a.reshape = Some(Reshape { cages: cages.clone(), from: old, to: ground, yaw: 0. });
    a.layout.cages = cages;
    Ok(a)
}

/// The places a build still reads from its layout.
fn layout(cages: &[Cage], lay: &mut Layout) {
    let go = |p: &mut V3| *p = carry(cages, *p);
    for l in &mut lay.links { for p in &mut l.pins { go(&mut p.at); } }
    for (_, l) in &mut lay.limbs { l.joints.iter_mut().for_each(go); for c in &mut l.contacts { go(&mut c.1); } }
    for s in &mut lay.skeleton.joints { go(&mut s.position); }
    for m in &mut lay.meshes { for p in m.positions.chunks_exact_mut(3) { let q = carry(cages, [p[0], p[1], p[2]].map(|x| x as f64)); for k in 0..3 { p[k] = q[k] as f32; } } }
    // The nose says where the mouth and the head's front are.
    for p in &mut lay.primitives { if p.tag == "nose" { if let gb_clay::Shape::Ellipsoid { center, .. } = &mut p.shape { go(center); } } }
}
