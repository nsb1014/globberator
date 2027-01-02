//! `rig reach`: pose joints by angle and solve chains toward targets under
//! their limits.
//!
//! Rotations are parent-relative and expressed in rest-world coordinates,
//! because every bind is translation-only: a joint's world rotation is its
//! parent's times its own. Limits come from the joint that rotates:
//!
//! - an authored joint's `constraint` (fixed, hinge or swing in its local
//!   frame, mirrored for a right copy so the pair moves as mirror images);
//! - a generated limb's signed bend limits (`bendLimits` or `articulation`),
//!   as a hinge about the limb's rest bend axis measured from its rest bend;
//! - otherwise none.
//!
//! A three-joint chain whose root is free and whose middle is a hinge or
//! free is solved in closed form (two-link), with an optional pole target
//! that chooses the bend plane. Every other chain is solved by bounded
//! damped least squares, projecting each step onto the joint's limits.
//! Both report the residual, the limits they ended on, whether they
//! converged and how many iterations they took, and whether the target is
//! reachable: proven by the solve, proven out of the chain's reach range,
//! or inconclusive (see [`reach_range`]). Solves run in dependency
//! order: a solve whose target, pole or chain root is moved by another runs
//! after it, and a loop is refused.
use anyhow::{Context, Result};
use gb_core::diagnostic::Diagnostic;
use gb_core::{json as j, math::*, Recipe};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

pub use gb_rig::joint_limits::Limit;
pub(crate) use gb_rig::joint_limits::project;
use gb_rig::joint_limits::quat_angle;

/// The bones of an assembled asset with their limits.
pub struct Body {
    pub names: Vec<String>,
    pub parent: Vec<Option<usize>>,
    pub rest: Vec<V3>,
    pub limits: Vec<Limit>,
    /// Where each limit came from.
    pub sources: Vec<&'static str>,
    pub joint_table:gb_rig::joint_limits::JointTable,
}

fn invalid(code: &'static str, id: &str, path: String, message: String, received: Option<Value>, allowed: Value) -> anyhow::Error {
    Diagnostic::error(code, id, path, message, received, allowed).into()
}

impl Body {
    pub fn new(recipe: &Recipe, asset: &gb_rig::Asset) -> Result<Body> {
        let names: Vec<String> = asset.bones.iter().map(|b| b.name.clone()).collect();
        let parent = asset.bones.iter().map(|b| b.parent).collect();
        let rest = asset.bones.iter().map(|b| b.rest).collect();
        let table=gb_rig::joint_limits::JointTable::new(asset,recipe)?;
        let (limits,sources)=table.rows.iter().map(|r|{
            let limit=r.intent.effective_rotation();
            let source=match &r.intent.rotation{
                gb_rig::joint_limits::RotationIntent::Undeclared=>"undeclared",
                gb_rig::joint_limits::RotationIntent::Unresolved{..}=>"unresolved",
                gb_rig::joint_limits::RotationIntent::Declared{source,..} if source.starts_with("/skeleton/")=>"constraint",
                gb_rig::joint_limits::RotationIntent::Declared{source,..} if source.starts_with("/rig/constraints/")=>"rig.constraints",
                gb_rig::joint_limits::RotationIntent::Declared{source,..} if source.starts_with("/rig/constraintGroups/")=>"rig.constraintGroups",
                gb_rig::joint_limits::RotationIntent::Declared{..} if r.declared_bend.is_some()=>"bendLimits",
                gb_rig::joint_limits::RotationIntent::Declared{..}=>"articulation",
            };
            (limit,source)
        }).unzip();
        Ok(Body { names, parent, rest, limits, sources, joint_table:table })
    }

    fn index(&self, name: &str, path: &str) -> Result<usize> {
        self.names.iter().position(|n| n == name).ok_or_else(|| invalid("rig.unknownJoint", name, path.into(),
            format!("no bone {name}"), Some(json!(name)), json!({"enum":self.names})))
    }

    fn descendants(&self, i: usize) -> BTreeSet<usize> {
        let mut out = BTreeSet::new();
        for b in 0..self.names.len() {
            let mut p = self.parent[b];
            while let Some(q) = p {
                if q == i { out.insert(b); break; }
                p = self.parent[q];
            }
        }
        out
    }
}

/// Parent-relative rotations of every bone, and the world pose they give.
#[derive(Clone)]
pub struct Pose {
    pub q: Vec<Quat>,
    /// Hinge angle from rest, radians, where a hinge was driven.
    pub hinge: Vec<f64>,
}

const ID: Quat = [0.0, 0.0, 0.0, 1.0];

impl Pose {
    fn rest(n: usize) -> Pose { Pose { q: vec![ID; n], hinge: vec![0.0; n] } }

    /// World position and rotation of every bone.
    pub fn world(&self, body: &Body) -> (Vec<V3>, Vec<Quat>) {
        let n = body.names.len();
        let (mut p, mut w) = (vec![[0.0; 3]; n], vec![ID; n]);
        let mut done = vec![false; n];
        fn place(i: usize, body: &Body, pose: &Pose, p: &mut [V3], w: &mut [Quat], done: &mut [bool]) {
            if done[i] { return; }
            match body.parent[i] {
                None => { p[i] = body.rest[i]; w[i] = pose.q[i]; }
                Some(par) => {
                    place(par, body, pose, p, w, done);
                    p[i] = add(p[par], quat_rotate(w[par], sub(body.rest[i], body.rest[par])));
                    w[i] = quat_normalize(quat_mul(w[par], pose.q[i]));
                }
            }
            done[i] = true;
        }
        for i in 0..n { place(i, body, self, &mut p, &mut w, &mut done); }
        (p, w)
    }
}

/// A point, or a bone's current position.
#[derive(Clone)]
enum Aim { Point(V3), Bone(usize) }

fn aim(body: &Body, v: &Value, path: &str) -> Result<Aim> {
    if let Some(name) = v.as_str() { return Ok(Aim::Bone(body.index(name, path)?)); }
    let p = j::v3(v).filter(|p| v.as_array().is_some_and(|a| a.len() == 3) && p.iter().all(|x| x.is_finite()))
        .ok_or_else(|| invalid("recipe.invalidField", "reach", path.into(), format!("{path} must be [x, y, z] or a bone name"), Some(v.clone()), json!({"anyOf":[{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"}},{"enum":body.names}]})))?;
    Ok(Aim::Point(p))
}

struct Solve {
    chain: Vec<usize>,
    target: Aim,
    pole: Option<Aim>,
    solver: String,
    iterations: usize,
    tolerance: f64,
    path: String,
}

fn chain_of(body: &Body, s: &Value, path: &str) -> Result<Vec<usize>> {
    let chain: Vec<usize> = if let Some(c) = s["chain"].as_array() {
        c.iter().enumerate().map(|(k, x)| body.index(x.as_str().unwrap_or(""), &format!("{path}/chain/{k}"))).collect::<Result<_>>()?
    } else {
        let from = body.index(j::s(s, "from").context("a solve needs chain, or from and to")?, &format!("{path}/from"))?;
        let to = body.index(j::s(s, "to").context("a solve needs chain, or from and to")?, &format!("{path}/to"))?;
        let mut c = vec![to];
        while *c.last().unwrap() != from {
            match body.parent[*c.last().unwrap()] {
                Some(p) => c.push(p),
                None => return Err(invalid("rig.invalidChain", &body.names[to], format!("{path}/from"),
                    format!("{} is not an ancestor of {}", body.names[from], body.names[to]), Some(json!(body.names[from])), json!({"relation":"from is ancestor of to","to":body.names[to]}))),
            }
        }
        c.reverse();
        c
    };
    if chain.len() < 2 {
        return Err(invalid("rig.invalidChain", "reach", format!("{path}/chain"), "a chain needs two or more joints".into(), Some(json!(chain.len())), json!({"minimum":2})));
    }
    for (k, w) in chain.windows(2).enumerate() {
        if body.parent[w[1]] != Some(w[0]) {
            return Err(invalid("rig.invalidChain", &body.names[w[1]], format!("{path}/chain/{}", k + 1),
                format!("{} is not a child of {}", body.names[w[1]], body.names[w[0]]), Some(json!(body.names[w[1]])), json!({"relation":"direct child","parent":body.names[w[0]]})));
        }
    }
    Ok(chain)
}

/// Closed-form solve of a three-joint chain with a free root.
fn two_link(body: &Body, pose: &mut Pose, chain: &[usize], target: V3, pole: Option<V3>) -> Vec<(usize, &'static str)> {
    let (c0, c1, c2) = (chain[0], chain[1], chain[2]);
    let (p, w) = pose.world(body);
    let base = body.parent[c0].map_or(ID, |b| w[b]);
    // Work in rest coordinates about the chain root.
    let r0 = body.rest[c0];
    let to_rest = |x: V3| add(r0, quat_rotate(quat_conj(base), sub(x, p[c0])));
    let t = to_rest(target);
    let pole=pole.map(to_rest).or_else(||{
        let a=sub(body.rest[c1],r0);let b=sub(body.rest[c2],body.rest[c1]);
        if len(cross(a,b))>1e-6*len(a)*len(b){return None;}
        let frame=body.joint_table.rows[c0].intent.reference_frame()?;
        let toward=norm(sub(t,r0));
        let side=frame.into_iter().map(|v|sub(v,scale(toward,dot(v,toward)))).max_by(|a,b|len(*a).total_cmp(&len(*b)))?;
        Some(add(r0,side))
    });
    let (wv, v) = (sub(body.rest[c1], r0), sub(body.rest[c2], body.rest[c1]));
    let d = len(sub(t, r0));
    let (axis, lo, hi) = match &body.limits[c1] {
        Limit::Hinge { axis, min, max, .. } => (*axis, *min, *max),
        _ => {
            let bend = cross(wv, v);
            let axis = if len(bend) > 1e-9 { norm(bend) }
                else if let Some(pl) = pole.map(|pl| cross(sub(t, r0), sub(pl, r0))).filter(|n| len(*n) > 1e-9) { norm(pl) }
                else {
                    let frame=body.joint_table.rows[c1].intent.reference_frame().expect("declared free joint reference");
                    frame.into_iter().map(|a|cross(wv,a)).max_by(|a,b|len(*a).total_cmp(&len(*b))).map(norm).unwrap()
                };
            (axis, -PI, PI)
        }
    };
    let vpar = scale(axis, dot(v, axis));
    let vperp = sub(v, vpar);
    let (a, b) = (dot(wv, vperp), dot(wv, cross(axis, v)));
    let c = 0.5 * (d * d - dot(wv, wv) - dot(v, v)) - dot(wv, vpar);
    let reach = |th: f64| len(add(wv, quat_rotate(quat_axis_angle(axis, th), v)));
    let r = (a * a + b * b).sqrt();
    let mut candidates = vec![lo, hi, 0.0f64.clamp(lo, hi)];
    if r > 1e-12 {
        let phi = b.atan2(a);
        let k = (c / r).clamp(-1.0, 1.0).acos();
        for th in [phi + k, phi - k, phi, phi + PI] { candidates.push(gb_rig::joint_limits::nearest_equivalent(th,lo,hi,None).clamp(lo,hi)); }
    }
    let theta = candidates.into_iter().min_by(|x, y| {
        let (ex, ey) = ((reach(*x) - d).abs(), (reach(*y) - d).abs());
        (ex, x.abs()).partial_cmp(&(ey, y.abs())).unwrap()
    }).unwrap();
    let q1 = quat_axis_angle(axis, theta);
    let end = add(wv, quat_rotate(q1, v));
    let mut q0 = if d > 1e-12 && len(end) > 1e-12 { quat_from_unit_vectors(norm(end), norm(sub(t, r0))) } else { ID };
    if let (Some(pl), true) = (pole, d > 1e-12) {
        let x = norm(sub(t, r0));
        let m = quat_rotate(q0, wv);
        let (m, pp) = (sub(m, scale(x, dot(m, x))), sub(sub(pl, r0), scale(x, dot(sub(pl, r0), x))));
        if len(m) > 1e-9 && len(pp) > 1e-9 {
            q0 = quat_normalize(quat_mul(quat_axis_angle(x, dot(x, cross(m, pp)).atan2(dot(m, pp))), q0));
        }
    }
    pose.q[c0] = q0;
    pose.q[c1] = q1;
    pose.hinge[c1] = theta;
    let mut active = vec![];
    if matches!(body.limits[c1], Limit::Hinge { .. }) {
        if theta <= lo + 1e-9 { active.push((c1, "min")); }
        if theta >= hi - 1e-9 { active.push((c1, "max")); }
    }
    active
}

/// Largest end-effector move one iteration aims for, in chain lengths. Small
/// steps follow the gradient flow and keep joints off their limits early.
const STEP: f64 = 0.05;

/// One rotational degree of freedom of a chain joint, about a world axis.
struct Dof { joint: usize, axis: V3, hinge: bool }

fn solve3(m: [[f64; 3]; 3], r: V3) -> V3 {
    let det = |m: [[f64; 3]; 3]| m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    let d = det(m);
    if d.abs() < 1e-300 { return [0.0; 3]; }
    [0, 1, 2].map(|c| { let mut x = m; for row in 0..3 { x[row][c] = r[row]; } det(x) / d })
}

/// Apply angle steps to the chain's joints, projecting each onto its limit.
fn step(body: &Body, pose: &Pose, dofs: &[Dof], delta: &[f64]) -> Pose {
    let mut next = pose.clone();
    let (_, w) = pose.world(body);
    let mut free: BTreeMap<usize, V3> = BTreeMap::new();
    for (d, x) in dofs.iter().zip(delta) {
        if d.hinge {
            let (q, h, _) = project(&body.limits[d.joint], ID, pose.hinge[d.joint] + x);
            next.q[d.joint] = q;
            next.hinge[d.joint] = h;
        } else {
            let e = free.entry(d.joint).or_insert([0.0; 3]);
            *e = add(*e, scale(d.axis, *x));
        }
    }
    for (i, v) in free {
        if len(v) < 1e-15 { continue; }
        let base = body.parent[i].map_or(ID, |b| w[b]);
        let turn = quat_axis_angle(norm(v), len(v));
        let q = quat_normalize(quat_mul(quat_mul(quat_mul(quat_conj(base), turn), base), pose.q[i]));
        next.q[i] = project(&body.limits[i], q, 0.0).0;
    }
    next
}

/// Bounded damped least squares with limit projection: each iteration
/// solves for small joint rotations that move the end effector toward the
/// target, drops a limited joint already pressed against its bound, and
/// halves the step until the residual falls.
fn iterate(body: &Body, pose: &mut Pose, chain: &[usize], target: V3, max: usize, tol: f64) -> (usize, Vec<(usize, &'static str)>) {
    let n = chain.len();
    let span: f64 = chain.windows(2).map(|x| len(sub(body.rest[x[1]], body.rest[x[0]]))).sum::<f64>().max(1e-9);
    let lambda = 0.05 * span;
    let end = |pose: &Pose| pose.world(body).0[chain[n - 1]];
    let mut residual = len(sub(end(pose), target));
    let mut done = 0;
    let mut quiet = 0;
    // A trust region on the end-effector move: it grows while full steps
    // succeed and shrinks when one has to be cut back.
    let mut trust = STEP;
    for it in 1..=max {
        done = it;
        if residual <= tol { break; }
        let (p, w) = pose.world(body);
        let e = p[chain[n - 1]];
        let mut dofs = vec![];
        for &i in &chain[..n - 1] {
            let base = body.parent[i].map_or(ID, |b| w[b]);
            match &body.limits[i] {
                Limit::Fixed|Limit::Zero => {}
                Limit::Hinge{axis,min,max,..}=>{
                    if max-min>1e-12{dofs.push(Dof{joint:i,axis:quat_rotate(base,*axis),hinge:true});}
                }
                Limit::Free|Limit::Swing{..}=>{
                    let frame=body.joint_table.rows[i].intent.reference_frame().expect("declared rotation reference");
                    let allowed=match body.limits[i]{Limit::Swing{cone,twist,..}=>[cone>1e-12,cone>1e-12,twist[1]-twist[0]>1e-12],_=>[true;3]};
                    for (a,on) in frame.into_iter().zip(allowed){if on{dofs.push(Dof{joint:i,axis:quat_rotate(base,a),hinge:false});}}
                }
            }
        }
        let err = { let d = sub(target, e); let m = len(d); if m > trust * span { scale(d, trust * span / m) } else { d } };
        let cols: Vec<V3> = dofs.iter().map(|d| cross(d.axis, sub(e, p[d.joint]))).collect();
        let solve = |mask: &[bool]| -> Vec<f64> {
            let mut m = [[0.0; 3]; 3];
            for (c, &on) in cols.iter().zip(mask) { if on { for r in 0..3 { for k in 0..3 { m[r][k] += c[r] * c[k]; } } } }
            for (r, row) in m.iter_mut().enumerate() { row[r] += lambda * lambda; }
            let y = solve3(m, err);
            cols.iter().zip(mask).map(|(c, &on)| if on { dot(*c, y) } else { 0.0 }).collect()
        };
        let mut mask = vec![true; dofs.len()];
        let mut delta = solve(&mask);
        // A hinge at its bound that the step pushes further out stays put.
        let mut pinned = false;
        for (k, d) in dofs.iter().enumerate() {
            if let (true, Limit::Hinge { min, max, .. }) = (d.hinge, &body.limits[d.joint]) {
                let h = pose.hinge[d.joint];
                if (h <= min + 1e-9 && delta[k] < 0.0) || (h >= max - 1e-9 && delta[k] > 0.0) { mask[k] = false; pinned = true; }
            }
        }
        if pinned { delta = solve(&mask); }
        let mut scale_by = 1.0;
        let mut accepted = false;
        for _ in 0..12 {
            let trial = step(body, pose, &dofs, &delta.iter().map(|x| x * scale_by).collect::<Vec<_>>());
            let r = len(sub(end(&trial), target));
            if r < residual {
                trust = if scale_by == 1.0 { (trust * 1.5).min(0.5) } else { (trust * 0.5).max(0.1 * STEP) };
                quiet = if residual - r < 1e-10 * span { quiet + 1 } else { 0 };
                *pose = trial;
                residual = r;
                accepted = true;
                break;
            }
            scale_by *= 0.5;
        }
        if !accepted || quiet >= 3 { break; }
    }
    let mut active = vec![];
    for &i in &chain[..n - 1] {
        let (_, _, act) = project(&body.limits[i], pose.q[i], pose.hinge[i]);
        active.extend(act.into_iter().filter(|a| *a != "fixed" || matches!(body.limits[i], Limit::Fixed)).map(|a| (i, a)));
    }
    (done, active)
}

/// Run a reach spec against a recipe.
pub(crate) fn file_help(command: &str) -> Vec<(&'static str, String)> {
    if command != "rig reach" { return vec![]; }
    vec![("", String::from(r#"--spec JSON object, angles and/or solve requests:
angles: optional {BONE:DEGREES,...} map from exact hinge bone name -> signed angle degrees (including rest reference), "min" or "max". Applied first; clamps declared hinge limits.
solves: optional array of objects below. Without solves, a single object with target acts as one solve. If both supplied, solves takes precedence.
Each solve object: {chain:[BONE,...], target:[X,Y,Z] or BONE, pole?:[X,Y,Z] or BONE, solver?:SOLVER, iterations?:N, tolerance?:DISTANCE}; alternative from:BONE, to:BONE replaces chain.
chain: ordered array of at least two exact bone names; every next bone direct child. Alternative from and to: ancestor and descendant names; resolves actual chain.
target: required finite [x,y,z] in assembled, grounded recipe units, or a bone name (its current posed pivot).
pole: optional same point/name form, guides bend.
solver: auto (default), twoLink, iterative. twoLink requires three joints, free root and free/hinge middle; auto chooses it when eligible, otherwise iterative.
iterations: unsigned integer default 200, clamped 1..10000; iterative only.
tolerance: recipe-unit endpoint distance default 0.00001, effective minimum 1e-12.
No joint driven by multiple solves. Targets/poles cannot move with their own chain; cyclic dependency rejected. Declared authority and limits apply, undeclared rotation locked. Measures solved joint angles and residual without writing recipe."#))]
}
#[cfg(test)]
#[test]
fn file_help_reach_lists_read_solver_variants() {
    let help=&file_help("rig reach")[0].1;
    for key in ["angles","solves","chain","from","to","target","pole","solver","auto","twoLink","iterative","iterations","tolerance"] { assert!(help.contains(key)); }
    assert!(help.chars().count()<4000);
}
pub fn reach(recipe: &Recipe, spec: &Value) -> Result<Value> {
    // The full assembly, so positions match rig resolve and the exported binds
    // (grounding and volume pivots come from the clay).
    let asset = gb_rig::assemble(recipe, &Default::default())?;
    let body = Body::new(recipe, &asset)?;
    let mut pose = Pose::rest(body.names.len());
    let mut angles = vec![];
    // Forward poses: a hinge angle in degrees from its reference, or min / max.
    for (name, v) in spec["angles"].as_object().into_iter().flatten() {
        let path = format!("/angles/{}", gb_core::diagnostic::pointer(name));
        let i = body.index(name, &path)?;
        let Limit::Hinge { axis, min, max, reference } = body.limits[i] else {
            return Err(invalid("rig.invalidPose", name, path, format!("{name} has no hinge limit to pose by angle"), Some(v.clone()), json!({"requiresLimit":"hinge"})));
        };
        let want = match v { Value::String(s) if s == "min" => min, Value::String(s) if s == "max" => max,
            x => x.as_f64().map(|d| d.to_radians() - reference).ok_or_else(|| invalid("recipe.invalidField", name, path.clone(), "an angle is degrees, min or max".into(), Some(x.clone()), json!({"anyOf":[{"type":"number"},{"enum":["min","max"]}]})))? };
        let (q, h, act) = project(&body.limits[i], ID, want);
        pose.q[i] = q;
        pose.hinge[i] = h;
        let _ = axis;
        angles.push(json!({"joint": name, "requested": v, "degrees": (h + reference).to_degrees(), "clamped": (h - want).abs() > 1e-9, "active": act}));
    }
    // Solves.
    let raw: Vec<Value> = match (spec.get("solves"), spec.get("target")) {
        (Some(s), _) => s.as_array().context("solves is a list")?.clone(),
        (None, Some(_)) => vec![spec.clone()],
        _ => vec![],
    };
    let mut solves = vec![];
    for (k, s) in raw.iter().enumerate() {
        let path = if spec.get("solves").is_some() { format!("/solves/{k}") } else { String::new() };
        let chain = chain_of(&body, s, &path)?;
        let target = aim(&body, s.get("target").unwrap_or(&Value::Null), &format!("{path}/target"))?;
        let pole = s.get("pole").map(|p| aim(&body, p, &format!("{path}/pole"))).transpose()?;
        let solver = j::s(s, "solver").unwrap_or("auto").to_string();
        if !matches!(solver.as_str(), "auto" | "twoLink" | "iterative") {
            return Err(invalid("recipe.invalidField", "reach", format!("{path}/solver"), format!("solver {solver}"), Some(json!(solver)), json!({"enum":["auto","twoLink","iterative"]})));
        }
        let iterations = s["iterations"].as_u64().unwrap_or(200).clamp(1, 10_000) as usize;
        let tolerance = j::f(s, "tolerance", 1e-5).max(1e-12);
        solves.push(Solve { chain, target, pole, solver, iterations, tolerance, path });
    }
    // Dependency order. A solve depends on another that moves its target,
    // pole or chain root; a joint driven by two solves is a contradiction.
    let moves: Vec<BTreeSet<usize>> = solves.iter().map(|s| body.descendants(s.chain[0])).collect();
    let reads = |s: &Solve| -> Vec<usize> {
        let mut r = vec![s.chain[0]];
        for a in std::iter::once(&s.target).chain(s.pole.iter()) { if let Aim::Bone(b) = a { r.push(*b); } }
        r
    };
    let mut driven: BTreeMap<usize, usize> = BTreeMap::new();
    for (k, s) in solves.iter().enumerate() {
        for &i in &s.chain[..s.chain.len() - 1] {
            if let Some(other) = driven.insert(i, k) {
                return Err(invalid("rig.contradiction", &body.names[i], format!("{}/chain", s.path),
                    format!("{} is driven by solves {other} and {k}", body.names[i]), Some(json!([other,k])), json!({"maxItems":1})));
            }
        }
        for a in std::iter::once(&s.target).chain(s.pole.iter()) {
            if let Aim::Bone(b) = a { if moves[k].contains(b) {
                return Err(invalid("rig.cycle", &body.names[*b], s.path.clone(),
                    format!("dependency loop: {} moves with the chain that aims at it", body.names[*b]), Some(json!(body.names[*b])), json!({"relation":"aim outside driven chain"})));
            } }
        }
    }
    let deps: Vec<Vec<usize>> = solves.iter().enumerate().map(|(k, s)| {
        (0..solves.len()).filter(|&o| o != k && reads(s).iter().any(|r| moves[o].contains(r))).collect()
    }).collect();
    let mut order = vec![];
    let mut state = vec![0u8; solves.len()];
    fn visit(k: usize, deps: &[Vec<usize>], state: &mut [u8], order: &mut Vec<usize>, solves: &[Solve]) -> Result<()> {
        match state[k] {
            2 => return Ok(()),
            1 => return Err(invalid("rig.cycle", "reach", solves[k].path.clone(),
                "dependency loop between solves: each moves what another aims at".into(), Some(json!(k)), json!({"acyclic":true}))),
            _ => {}
        }
        state[k] = 1;
        for &d in &deps[k] { visit(d, deps, state, order, solves)?; }
        state[k] = 2;
        order.push(k);
        Ok(())
    }
    for k in 0..solves.len() { visit(k, &deps, &mut state, &mut order, &solves)?; }

    let mut results = vec![Value::Null; solves.len()];
    for &k in &order {
        let s = &solves[k];
        let (p, _) = pose.world(&body);
        let at = |a: &Aim| match a { Aim::Point(x) => *x, Aim::Bone(b) => p[*b] };
        let target = at(&s.target);
        let pole = s.pole.as_ref().map(at);
        for &i in &s.chain[..s.chain.len()-1]{
            let h=if let Limit::Hinge{axis,min,max,..}=body.limits[i]{gb_rig::joint_limits::hinge_angle(pose.q[i],axis,min,max,Some(pose.hinge[i]))}else{0.};
            let(q,h,_)=project(&body.limits[i],pose.q[i],h);pose.q[i]=q;pose.hinge[i]=h;
        }
        let two = s.chain.len() == 3 && matches!(body.limits[s.chain[0]], Limit::Free)
            && matches!(body.limits[s.chain[1]], Limit::Free | Limit::Hinge { .. });
        if s.solver == "twoLink" && !two {
            return Err(invalid("rig.invalidChain", &body.names[s.chain[0]], format!("{}/solver", s.path),
                "twoLink needs three joints with a free root and a hinge or free middle".into(), Some(json!(s.solver)), json!({"relation":"twoLink needs three joints, free root and hinge or free middle"})));
        }
        let (solver, iterations, active) = if two && s.solver != "iterative" {
            ("twoLink", 0, two_link(&body, &mut pose, &s.chain, target, pole))
        } else {
            let (n, a) = iterate(&body, &mut pose, &s.chain, target, s.iterations, s.tolerance);
            ("iterative", n, a)
        };
        let (p, w) = pose.world(&body);
        let end = p[*s.chain.last().unwrap()];
        let residual = len(sub(end, target));
        let span: f64 = s.chain.windows(2).map(|x| len(sub(body.rest[x[1]], body.rest[x[0]]))).sum();
        let distance = len(sub(target, p[s.chain[0]]));
        let range = reach_range(&body, &s.chain);
        let converged = residual <= s.tolerance;
        let (reachable, proof) = feasibility(&range, distance, converged, s.tolerance, matches!(body.limits[s.chain[0]], Limit::Free));
        let mut seen = BTreeSet::new();
        let active: Vec<Value> = active.into_iter().filter(|a| seen.insert(*a))
            .map(|(i, l)| json!({"joint": body.names[i], "limit": l, "source": body.sources[i]})).collect();
        let joints: Vec<Value> = s.chain.iter().map(|&i| {
            let mut v = json!({"joint": body.names[i], "position": p[i], "rotation": pose.q[i], "world": w[i], "limit": match &body.limits[i] {
                Limit::Free => "free", Limit::Fixed => "fixed", Limit::Zero => "undeclared", Limit::Hinge { .. } => "hinge", Limit::Swing { .. } => "swing" }, "source": body.sources[i]});
            if let Limit::Hinge { reference, min, max, .. } = &body.limits[i] {
                v["degrees"] = json!((pose.hinge[i] + reference).to_degrees());
                v["range"] = json!([(min + reference).to_degrees(), (max + reference).to_degrees()]);
            }
            v
        }).collect();
        let finite = residual.is_finite() && p.iter().all(|x| x.iter().all(|c| c.is_finite()));
        ensure_finite(finite, &s.path)?;
        results[k] = json!({"solver": solver, "chain": s.chain.iter().map(|&i| &body.names[i]).collect::<Vec<_>>(),
            "target": target, "pole": pole, "end": end, "residual": residual, "converged": converged,
            "reachable": reachable, "proof": proof,
            "distance": distance, "reachRange": {"min": range.min, "max": range.max, "exact": range.exact},
            "withinSpan": distance <= span + s.tolerance,
            "iterations": iterations, "activeLimits": active, "joints": joints});
    }
    let (p, _) = pose.world(&body);
    Ok(json!({"schema": 1, "angles": angles, "solves": results, "order": order,
        "positions": body.names.iter().zip(&p).map(|(n, x)| (n.clone(), json!(x))).collect::<serde_json::Map<_, _>>(),
        "tracks": tracks(&body, &pose)}))
}

/// The distances from a chain's root that its end can take under the
/// chain's bone lengths and limits. The root's own rotation never changes
/// the distance, and a fixed joint merges the segments either side of it.
/// With one moving joint left between root and end the range is exact: a
/// free joint folds from |a - b| to a + b, and a hinge sweeps
/// |a + R(axis, t) b| over its limits, whose extremes are at a limit or at
/// a stationary angle. Otherwise it is the bound every chain of those links
/// obeys, however its joints are limited: at most the sum of the links, and
/// at least the longest link less the others.
#[derive(Clone, Copy, Debug)]
pub struct ReachRange { pub min: f64, pub max: f64, pub exact: bool }

pub fn reach_range(body: &Body, chain: &[usize]) -> ReachRange {
    let (root, end) = (chain[0], chain[chain.len() - 1]);
    let mut pivots = vec![root];
    pivots.extend(chain[1..chain.len() - 1].iter().copied().filter(|&i| !matches!(body.limits[i], Limit::Fixed|Limit::Zero)));
    pivots.push(end);
    let links: Vec<V3> = pivots.windows(2).map(|w| sub(body.rest[w[1]], body.rest[w[0]])).collect();
    let lens: Vec<f64> = links.iter().map(|v| len(*v)).collect();
    let total: f64 = lens.iter().sum();
    let longest = lens.iter().copied().fold(0.0, f64::max);
    let bound = ReachRange { min: (2.0 * longest - total).max(0.0), max: total, exact: false };
    match (links.len(), body.limits.get(pivots[1])) {
        (1, _) => ReachRange { min: lens[0], max: lens[0], exact: true },
        (2, Some(Limit::Free)) => ReachRange { exact: true, ..bound },
        (2, Some(Limit::Hinge { axis, min, max, .. })) => {
            let (a, b) = (links[0], links[1]);
            let along = scale(*axis, dot(*axis, b));
            let across = sub(b, along);
            // |a + R b|^2 = k + 2 (bc cos t + bs sin t).
            let k = dot(a, a) + dot(b, b) + 2.0 * dot(a, along);
            let (bc, bs) = (dot(a, across), dot(a, cross(*axis, across)));
            let at = |t: f64| (k + 2.0 * (bc * t.cos() + bs * t.sin())).max(0.0).sqrt();
            let phase = bs.atan2(bc);
            let mut ds = vec![at(*min), at(*max)];
            for n in -4..=4 {
                let t = phase + n as f64 * PI;
                if t > *min && t < *max { ds.push(at(t)); }
            }
            ReachRange { min: ds.iter().copied().fold(f64::INFINITY, f64::min), max: ds.iter().copied().fold(0.0, f64::max), exact: true }
        }
        _ => bound,
    }
}

/// Whether a target is reachable, and what shows it. `true` when the solve
/// reached it ("solved"), or when a free root can point an exact range's
/// distance anywhere ("withinRange"); `false` when the target's distance
/// lies outside the range the chain can take ("beyondReach" or
/// "insideFold"); otherwise `null`: the solve stopped short without a proof
/// either way.
fn feasibility(range: &ReachRange, distance: f64, converged: bool, tol: f64, free_root: bool) -> (Value, Value) {
    if converged { return (json!(true), json!("solved")); }
    if distance > range.max + tol { return (json!(false), json!("beyondReach")); }
    if distance < range.min - tol { return (json!(false), json!("insideFold")); }
    if range.exact && free_root { return (json!(true), json!("withinRange")); }
    (Value::Null, Value::Null)
}

/// Degrees (x, y, z) that a direct bone `rotation` key composes as
/// Ry(y) Rx(x) Rz(z), for a parent-relative rotation.
pub fn track_euler(q: Quat) -> V3 {
    let m = quat_to_mat3(quat_normalize(q));
    // quat_to_mat3 is column-major.
    let at = |r: usize, c: usize| m[c * 3 + r];
    let a = (-at(1, 2)).clamp(-1.0, 1.0).asin();
    let (b, c) = if a.cos().abs() > 1e-9 { (at(0, 2).atan2(at(2, 2)), at(1, 0).atan2(at(1, 1))) }
        else { ((-at(2, 0)).atan2(at(0, 0)), 0.0) };
    [a.to_degrees(), b.to_degrees(), c.to_degrees()]
}

/// The posed joints as direct bone keys (`bone:NAME.rotation`), ready for a
/// clip's `tracks`, so a reached or limit pose can be baked.
fn tracks(body: &Body, pose: &Pose) -> Value {
    let mut out = serde_json::Map::new();
    for (i, q) in pose.q.iter().enumerate() {
        if quat_angle(*q) < 1e-12 { continue; }
        out.insert(format!("bone:{}.rotation", body.names[i]), json!(track_euler(*q)));
    }
    Value::Object(out)
}

fn ensure_finite(ok: bool, path: &str) -> Result<()> {
    if ok { Ok(()) } else { Err(invalid("rig.nonFinite", "reach", path.into(), "the solve produced a non-finite pose".into(), None, json!({"finite":true}))) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn track_euler_round_trips_through_the_bone_track_convention() {
        for (axis, angle) in [([1.0, 0.0, 0.0], 0.3), ([0.2, 0.9, -0.4], 1.1), ([0.0, 0.0, 1.0], -2.0), ([-0.7, 0.1, 0.7], 2.9)] {
            let q = quat_axis_angle(norm(axis), angle);
            let [x, y, z] = track_euler(q).map(f64::to_radians);
            let back = gb_motion::anim::m3::euler(x, y, z).to_quat();
            let d = (0..4).map(|k| q[k] * back[k]).sum::<f64>().abs();
            assert!((d - 1.0).abs() < 1e-12, "{axis:?} {angle}: {q:?} vs {back:?}");
        }
    }
}

// BEGIN RESULT FACTS
/// Field meanings for the command’s emitted report.
pub(crate) fn result_facts(command: &str) -> &'static [(&'static str, &'static str)] {
    match command {
        "rig reach" => &[
            ("activeLimits", "Joint/limit/source rows for constraints met during the iterative or closed-form solve."),
            ("beyondReach", "Proof of unreachable target: root-to-target distance exceeds the upper reach bound plus tolerance (recipe units)."),
            ("insideFold", "Proof of unreachable target: root-to-target distance is below the lower reach bound minus tolerance (recipe units)."),
            ("reachRange", "Minimum and maximum attainable radial span from the chain root, in recipe units; exact=false means conservative bounds, not a directional reach guarantee."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
