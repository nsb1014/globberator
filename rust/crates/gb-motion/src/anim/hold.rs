//! `hold` ops: keep a limb's grip, or a carried bone, on something that moves.
//! They run last, after tracks, other ops and springs, so nothing moves the
//! grip afterward. Lengths never change: what is out of reach is reported.
use gb_rig::asset::Felt;
use super::ops::Compiled;
use super::m3::ZERO;
use gb_rig::joint_limits::{JointIntent, Limit, hinge_angle, project};
use super::rig::AnimRig;
use super::skin::{Patch, Posed, Spot};
use anyhow::{ensure, Result};
use gb_core::math::*;
use serde_json::{json, Value};

pub struct Hold {
    /// What moves: a limb by its joints, or one bone carried rigidly.
    pub limb: Option<usize>,
    pub bones: Vec<usize>,
    /// The bone held onto. None is the scene, or the skin.
    pub to: Option<usize>,
    pub(super) target: Option<crate::environment::Target>,
    /// `skin` or `skin:PART` as written, and the skin itself once there is one.
    pub skin: Option<String>,
    pub patch: Option<Patch>,
    /// The place held, in the rest frame. None keeps the place at the start.
    pub at: Option<Way>,
    /// The gripping point, in the rest frame. None is the last bone's own place.
    pub point: Option<V3>,
    /// Keep the end's direction on the thing held, as it was at the start.
    pub turn: bool,
    pub align_sole: bool,
}

/// Where a grip is over time: one place, or several it slides between.
pub struct Way { rows: Vec<[f64; 4]>, linear: bool, reshape: Option<gb_rig::cage::Reshape>, periodic: bool, seam: V3 }

impl Way {
    /// `reshape` is for a place on the creature, which moves with its cages.
    pub fn new(v: &Value, linear: bool, full: f64, reshape: Option<gb_rig::cage::Reshape>, periodic: bool,source:&str) -> Result<Way> {
        if let Ok([x, y, z]) = serde_json::from_value::<V3>(v.clone()) { return Ok(Way { rows: vec![[0., x, y, z]], linear, reshape, periodic, seam: ZERO }); }
        let rows: Vec<[f64; 4]> = serde_json::from_value(v.clone()).ok().filter(|r: &Vec<_>| !r.is_empty())
            .ok_or_else(||gb_core::diagnostic::Diagnostic::error("motion.holdPath","hold",source,"expected point or timed path",Some(v.clone()),json!({"anyOf":[{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"}},{"type":"array","minItems":1,"items":{"type":"array","minItems":4,"maxItems":4,"items":{"type":"number"}}}]})))?;
        if let Some((i,w))=rows.windows(2).enumerate().find(|(_,w)|w[1][0]<=w[0][0]){return Err(gb_core::diagnostic::Diagnostic::error("motion.holdPathOrder","hold",format!("{source}/{}/0",i+1),"hold path times must increase",Some(json!(w[1][0])),json!({"exclusiveMinimum":w[0][0]})).into());}
        ensure!(rows[0][0] >= 0. && rows[rows.len() - 1][0] <= full + 1e-9,gb_core::diagnostic::Diagnostic::error("motion.holdPathTime","hold",source,"hold path times outside clip duration",Some(json!({"first":rows[0][0],"last":rows.last().unwrap()[0]})),json!({"properties":{"first":{"minimum":0},"last":{"maximum":full+1e-9}}})));
        Ok(Way { rows, linear, reshape, periodic, seam: ZERO })
    }

    pub(super) fn slides(&self) -> bool { self.rows.len() > 1 }

    /// Continue through the seam only when the authored path actually spans
    /// the cycle and its ends agree in the target's frame. Use the same
    /// bounded tangent as continuous numeric tracks, but preserve the old
    /// interior arithmetic exactly (including planted-at-seam paths).
    fn prepare_seam(&mut self, full: f64, lap: V3, limit: f64) {
        self.seam = ZERO;
        if !self.periodic || self.linear || !self.slides() { return; }
        let r = &self.rows;
        let last = r.len() - 1;
        if r[0][0] != 0. || r[last][0] != full ||
            !(self.seam_gap(full, lap) <= limit) { return; }
        let h0 = r[last][0] - r[last-1][0];
        let h1 = r[1][0] - r[0][0];
        self.seam = [1,2,3].map(|k| super::continuous::joined_tangent(
            (r[last][k] - r[last-1][k]) / h0, (r[1][k] - r[0][k]) / h1, h0, h1));
    }

    // End discrepancy in grounded recipe units, after any local cage
    // reshape. Do not snap either authored endpoint; the finished hold is
    // still measured against both, including any deformation/scale.
    fn seam_gap(&self, full: f64, lap: V3) -> f64 {
        len(sub(sub(self.at(full), self.at(0.)), lap))
    }

    /// The place at `t`, on the creature as it is now.
    fn at(&self, t: f64) -> V3 { let p = self.written(t); self.reshape.as_ref().map_or(p, |r| r.carry(p)) }

    /// The place as written. Outside a matching full loop, it eases out of
    /// the first row and into the last, and passes the others without going past them.
    fn written(&self, t: f64) -> V3 {
        let r = &self.rows;
        let i = r.partition_point(|x| x[0] <= t);
        if i == 0 || i == r.len() { let x = r[if i == 0 { 0 } else { i - 1 }]; return [x[1], x[2], x[3]]; }
        let (a, b) = (r[i - 1], r[i]);
        let (h, u) = (b[0] - a[0], (t - a[0]) / (b[0] - a[0]));
        [1, 2, 3].map(|c| {
            if self.linear { return a[c] + (b[c] - a[c]) * u; }
            let slope = |k: usize| (r[k + 1][c] - r[k][c]) / (r[k + 1][0] - r[k][0]);
            let pass = |k: usize| {
                if k == 0 || k + 1 == r.len() { return self.seam[c - 1]; }
                let (x, y) = (slope(k - 1), slope(k));
                if x * y <= 0. { 0. } else { 2. * x * y / (x + y) }
            };
            let (u2, u3) = (u * u, u * u * u);
            (2. * u3 - 3. * u2 + 1.) * a[c] + (u3 - 2. * u2 + u) * h * pass(i - 1) + (3. * u2 - 2. * u3) * b[c] + (u3 - u2) * h * pass(i)
        })
    }
}

/// Scene paths are in the actual baked root frame; bone and skin paths
/// are local, so they must return to the same written point. Prepare the
/// same path once for solving, skin lookup and final hold measurement.
pub(super) fn prepare_loop_paths(ops: &mut Compiled, rig: &AnimRig, lap: V3) {
    for op in &mut ops.ops {
        if let Some(h) = &mut op.hold {
            let delta = h.loop_delta(lap);
            let limit = OFF * h.length(rig);
            if let Some(way) = &mut h.at { way.prepare_seam(ops.length, delta, limit); }
        }
    }
}

/// What a hold keeps to.
#[derive(Clone, Copy)]
enum Place {
    /// In the axes of the bone held, or in the scene.
    Fixed(V3),
    /// Wherever its `Way` has got to.
    Along,
    /// One point of the skin.
    Skin(Spot),
}

/// How far on each shape is, at every frame.
pub type Shapes = [(usize, Vec<f32>)];

/// What the skin does under a hold: the clip's own shapes, and what came on after them when
/// the clip was finished before. A limb goes in as far as it presses, and isn't led by that.
fn under(h: &Hold, rig: &AnimRig, shapes: &Shapes, felt: &[Felt], from: Option<&Spot>, keys: usize) -> Vec<(usize, Vec<f32>)> {
    let own = h.own(rig);
    shapes.iter().cloned().chain(felt.iter().filter(|f| f.on.len() == keys && from.is_some_and(|s| !super::grip::presses(f, own, s.place))).map(|f| (f.shape, f.on.clone()))).collect()
}

/// The shapes `x` frames in.
fn shapes_at(shapes: &Shapes, x: f64) -> Vec<(usize, f64)> {
    shapes.iter().map(|(s, w)| {
        let k = (x as usize).min(w.len() - 1);
        let (a, b) = (w[k] as f64, w[(k + 1).min(w.len() - 1)] as f64);
        (*s, a + (b - a) * (x - k as f64))
    }).filter(|s| s.1 != 0.).collect()
}

/// A grip further off than this share of the limb's length is reported.
pub const OFF: f64 = 0.01;

/// One frame of the clip.
struct PoseMut<'a> { q: &'a mut Vec<Quat>, t: &'a mut Vec<V3>, s: &'a [V3] }

/// The same, only read.
pub(super) struct Pose<'a> { pub q: &'a [Quat], pub t: &'a [V3], pub s: &'a [V3] }

pub(super) type World = ([V3; 3], Quat, V3);

impl Hold {
    fn length(&self, rig: &AnimRig) -> f64 {
        self.limb.map_or(rig.body_len, |li| rig.limbs[li].joints.windows(2).map(|w| len(sub(w[1], w[0]))).sum()).max(1e-9)
    }
    fn loop_delta(&self, lap: V3) -> V3 {
        if self.to.is_none() && self.skin.is_none() { lap } else { ZERO }
    }

    /// The region of what holds.
    fn own<'a>(&self, rig: &'a AnimRig) -> &'a str { self.limb.map_or_else(|| rig.names[*self.bones.last().unwrap()].as_str(), |l| rig.limbs[l].key.as_str()) }

    /// The gripping point, from the last bone. On skin or a finite scene object, a leg stands on its sole.
    fn grip(&self, rig: &AnimRig) -> V3 {
        let end = *self.bones.last().unwrap();
        match (self.point, self.limb) {
            (Some(p), _) => sub(p, rig.rest[end]),
            (None, Some(li)) if (self.skin.is_some() || self.target.is_some()) && rig.limbs[li].role == "leg" => rig.limbs[li].sole_local,
            _ => [0.; 3],
        }
    }

    /// Where the grip belongs at `t`, in the op's own time, and how what it is on has turned.
    /// `path` has the places on the skin already looked up. False when the skin has no clear side there.
    #[allow(clippy::too_many_arguments)]
    fn goal(&self, rig: &AnimRig, place: Place, from: Option<&Spot>, path: &[(f64, Spot)], pose: &PoseMut, parents: &[Option<usize>], t: f64, shapes: &[(usize, f64)]) -> (V3, Quat, bool) {
        if let Some(target)=&self.target {return target.goal(t);}
        if let (Some(patch), Some(from)) = (&self.patch, from) {
            let spot = match place { Place::Skin(s) => s, _ => {
                let i = path.partition_point(|p| p.0 < t - 1e-9);
                path.get(i).filter(|p| p.0 < t + 1e-9).map_or_else(|| patch.nearest(self.at.as_ref().unwrap().at(t)), |p| p.1)
            } };
            return patch.posed(&spot, from, &pose.posed(rig, parents, shapes.to_vec()));
        }
        let p = match place { Place::Fixed(p) => p, _ => { let p = self.at.as_ref().unwrap().at(t); self.to.map_or(p, |b| sub(p, rig.rest[b])) } };
        self.to.map_or((p, QID, true), |b| { let w = pose.world(parents, b); (point(&w, p), w.1, true) })
    }
}

impl PoseMut<'_> {
    fn posed<'a>(&self, rig: &'a AnimRig, parents: &[Option<usize>], shapes: Vec<(usize, f64)>) -> Posed<'a> {
        let mut bones: Vec<World> = Vec::with_capacity(parents.len());
        for b in 0..parents.len() {
            let w = match parents[b] { Some(p) if p < b => Pose { q: self.q, t: self.t, s: self.s }.under(&bones[p], b), _ => self.world(parents, b) };
            bones.push(w);
        }
        Posed { bones, rest: &rig.rest, shapes, more: vec![] }
    }

    fn world(&self, parents: &[Option<usize>], bone: usize) -> World { Pose { q: self.q, t: self.t, s: self.s }.world(parents, bone) }
}

impl Pose<'_> {
    /// A bone's axes (with scale), direction and place in the scene.
    pub(super) fn world(&self, parents: &[Option<usize>], bone: usize) -> World {
        self.under(&parents[bone].map_or(([[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]], QID, [0.; 3]), |p| self.world(parents, p)), bone)
    }

    /// The same, when its parent's is known.
    pub(super) fn under(&self, &(axes, turn, place): &World, bone: usize) -> World {
        let go = |v: V3| add(add(scale(axes[0], v[0]), scale(axes[1], v[1])), scale(axes[2], v[2]));
        let own = [[self.s[bone][0], 0., 0.], [0., self.s[bone][1], 0.], [0., 0., self.s[bone][2]]].map(|v| go(quat_rotate(self.q[bone], v)));
        (own, quat_normalize(quat_mul(turn, self.q[bone])), add(place, go(self.t[bone])))
    }
}

pub(super) fn point(w: &World, v: V3) -> V3 { add(w.2, add(add(scale(w.0[0], v[0]), scale(w.0[1], v[1])), scale(w.0[2], v[2]))) }

/// The place `p` in the axes of `w`.
fn local(w: &World, p: V3) -> V3 {
    let (d, [x, y, z]) = (sub(p, w.2), w.0);
    let det = dot(x, cross(y, z));
    if det.abs() < 1e-12 { return [0.; 3]; }
    [dot(d, cross(y, z)) / det, dot(d, cross(z, x)) / det, dot(d, cross(x, y)) / det]
}

/// The direction and length `d` in the axes of `w`.
pub(super) fn turned(w: &World, d: V3) -> V3 { local(w, add(w.2, d)) }

/// The order to solve holds in: by start, but after any hold they depend on.
fn order(rig: &AnimRig, ops: &Compiled, parents: &[Option<usize>], rides: &[Vec<usize>],clip:&str) -> Result<Vec<usize>> {
    let above = |b: Option<usize>| { let mut out = vec![]; let mut b = b; while let Some(i) = b { out.push(i); b = parents[i]; } out };
    let mut left: Vec<usize> = (0..ops.ops.len()).filter(|&i| ops.ops[i].hold.as_ref().is_some_and(|h| h.skin.is_none() || h.patch.is_some())).collect();
    left.sort_by(|&a, &b| ops.ops[a].start.total_cmp(&ops.ops[b].start));
    let needs = |a: usize, b: usize| {
        let (x, y) = (ops.ops[a].hold.as_ref().unwrap(), ops.ops[b].hold.as_ref().unwrap());
        let reads: Vec<usize> = above(x.to).into_iter().chain(rides[a].iter().flat_map(|&b| above(Some(b)))).chain(above(parents[x.bones[0]])).collect();
        // What it moves includes the bars of a loop that one of its bones drives.
        let led = rig.links.led_by(&y.bones);
        a != b && y.bones.iter().chain(&led).any(|w| reads.contains(w)) && ops.together(a, b)
    };
    let mut out = vec![];
    while !left.is_empty() {
        let next = left.iter().position(|&a| !left.iter().any(|&b| needs(a, b)));
        ensure!(next.is_some(),gb_core::diagnostic::Diagnostic::error("motion.holdCycle",clip,format!("/motion/clips/{}/ops",gb_core::diagnostic::pointer(clip)),"cyclic hold dependency",Some(json!(left.iter().map(|&i|&ops.ops[i].id).collect::<Vec<_>>())),json!({"description":"Acyclic hold dependency graph"})));
        out.push(left.remove(next.unwrap()));
    }
    Ok(out)
}

/// When `op` holds at full strength, in seconds and starting with the first.
/// Empty when its weight never lets it, or its ramps meet and leave only an instant.
fn firm_spans(op: &super::ops::Op, phase: bool, duration: f64) -> Vec<(f64, f64)> {
    if op.weight < 1. - 1e-9 { return vec![]; }
    if !phase {
        let (a, b) = ((op.start + op.ramp).max(0.), (op.end - op.ramp).min(duration));
        return if a < b - 1e-9 { vec![(a, b)] } else { vec![] };
    }
    if op.end - op.start >= 1. - 1e-9 { return vec![(0., duration)]; }
    let span = (op.end - op.start).rem_euclid(1.) - 2. * op.ramp;
    if span < 1e-9 { return vec![]; }
    let a = (op.start + op.ramp).rem_euclid(1.);
    let b = a + span;
    if b <= 1. { vec![(a * duration, b * duration)] } else { vec![(a * duration, duration), (0., (b - 1.) * duration)] }
}

/// A hold as solved, to be measured once every hold is.
pub struct Solved { op: usize, facing: Quat, place: Place, captured_target_gap: Option<f64>, from: Option<Spot>, path: Vec<(f64, Spot)>, rides: Vec<usize>, jump: Option<(f64, f64)>, grip: V3, length: f64, spans: Vec<(f64, f64)>, baked: Vec<[f64; 2]> }

/// The actual authored target at a firm key before solving its chain.
/// Part-strength ramps and rival holds retain the original solve.
#[derive(Clone, Copy)]
struct Goal { aim: V3, wrist: Option<Quat> }

/// Position is relative to the actual chain length, direction is radians.
/// The latter is a numerical retry trigger, not a new gate.
fn goal_errors(pose: &PoseMut, parents: &[Option<usize>], end: usize, grip: V3, goal: Goal, length: f64) -> (f64, f64) {
    let w = pose.world(parents, end);
    (len(sub(point(&w, grip), goal.aim)) / length,
     goal.wrist.map_or(0., |want| len(orientation_error(w.1, want))))
}
fn needs_retry(e: (f64, f64)) -> bool { e.0 > OFF || e.1 > 0.01 }

fn better_goal(old: (f64, f64), new: (f64, f64)) -> bool {
    // Do not trade a positional miss for a prettier wrist (or vice versa).
    // The same point precision used by solve_goals permits numerical noise.
    new.0 <= old.0.max(1e-4) && new.1 <= old.1.max(1e-4)
        && ((old.0 > OFF && new.0 + 1e-7 < old.0) || (old.1 > 0.01 && new.1 + 1e-6 < old.1))
}

/// A missed firm frame can be in a different local minimum from its adjacent
/// solved pose. Retry from an actual neighboring solution, rather than choose
/// a fixed phase as the one bend for all limbs. Two directional sweeps bound
/// the added work; good frames, partial holds, and all declared limits remain.
#[allow(clippy::too_many_arguments)]
fn retry_neighbors(parents: &[Option<usize>], bones: &[usize], intents: &[&JointIntent], goals: &[Option<Goal>],
    grip: V3, length: f64, looped: bool, quats: &mut [Vec<Quat>], trans: &mut [Vec<V3>], scales: &[Vec<V3>]) -> bool {
    let last = quats.len()-1;
    let count = if looped { last } else { last+1 };
    if count<2 { return false; }
    let end = *bones.last().unwrap();
    let local = |q: &[Quat]| bones.iter().map(|&b|q[b]).collect::<Vec<_>>();
    let mut errors = (0..count).map(|f| goals[f].map(|g| goal_errors(
        &PoseMut { q: &mut quats[f], t: &mut trans[f], s: &scales[f] }, parents, end, grip, g, length))).collect::<Vec<_>>();
    if !errors.iter().flatten().any(|&e| needs_retry(e)) { return false; }
    let original = quats[..count].iter().map(|q|local(q)).collect::<Vec<_>>();
    let mut changed=vec![false;count];
    let neighbor = |f: usize, reverse: bool| {
        if reverse { if f+1<count {Some(f+1)} else {looped.then_some(0)} }
        else if f>0 {Some(f-1)} else {looped.then_some(count-1)}
    };
    for reverse in [false,true] {
        for k in 0..count {
            let f=if reverse {count-1-k} else {k};
            let Some(old)=errors[f].filter(|&e|needs_retry(e)) else {continue};
            let Some(n)=neighbor(f,reverse) else {continue};
            if !errors[n].is_some_and(|e|!needs_retry(e)) {continue;}
            let goal=goals[f].unwrap();
            let before=local(&quats[f]);
            let seed=before.iter().zip(local(&quats[n])).map(|(&q,next)|quat_normalize(quat_mul(quat_conj(q),next))).collect::<Vec<_>>();
            // Optimize the requested direction from the neighboring basin
            // directly. Point-only minimization can select another bend.
            let (candidate,new) = {
                let mut pose=PoseMut {q:&mut quats[f],t:&mut trans[f],s:&scales[f]};
                solve_inner(&mut pose,parents,bones,&seed,intents,goal.aim,grip,goal.wrist,length,true,goal.wrist.is_some());
                let new=goal_errors(&pose,parents,end,grip,goal,length);
                let candidate=local(pose.q);
                for (&b,&q) in bones.iter().zip(&before){pose.q[b]=q;}
                (candidate,new)
            };
            if !better_goal(old,new){continue;}
            // The last local pose of a loop is the first. A successful repair
            // on frame zero must not spoil the independently authored end goal.
            if looped && f==0 {
                let Some(g)=goals[last] else {continue};
                // Evaluate the same full local closure used by close_local,
                // preserving the independently authored scene root at the end.
                let (mut q,mut t)=(quats[0].clone(),trans[0].clone());
                q[0]=quats[last][0];t[0]=trans[last][0];
                let pose=PoseMut {q:&mut q,t:&mut t,s:&scales[last]};
                let was=goal_errors(&pose,parents,end,grip,g,length);
                for (&b,&q) in bones.iter().zip(&candidate){pose.q[b]=q;}
                let now=goal_errors(&pose,parents,end,grip,g,length);
                if now.0>was.0.max(1e-4)||now.1>was.1.max(1e-4){continue;}
            }
            for (&b,&q) in bones.iter().zip(&candidate){quats[f][b]=q;}
            errors[f]=Some(new);
            changed[f]=true;
        }
    }
    // Compare each repaired contiguous span and its two boundary neighbors
    // against the original adjacent rotation steps. A repair cannot introduce
    // a new larger swivel jump; retain the original span if it does.
    let step = |p: Quat,q: Quat| gb_rig::joint_limits::quat_angle(quat_normalize(quat_mul(quat_conj(p),q)));
    let mut seen=vec![false;count];
    for f in 0..count {
        if !changed[f]||seen[f]{continue;}
        let mut span=vec![f];seen[f]=true;
        let mut i=0;
        while i<span.len(){
            for n in [neighbor(span[i],false),neighbor(span[i],true)].into_iter().flatten(){
                if changed[n]&&!seen[n]{seen[n]=true;span.push(n);}
            }
            i+=1;
        }
        let mut peaks=vec![[0f64;2];bones.len()];
        for &f in &span {
            for n in [neighbor(f,false),neighbor(f,true)].into_iter().flatten(){
                for (k,&b) in bones.iter().enumerate(){
                    peaks[k][0]=peaks[k][0].max(step(original[f][k],original[n][k]));
                    peaks[k][1]=peaks[k][1].max(step(quats[f][b],quats[n][b]));
                }
            }
        }
        if peaks.iter().any(|&[old,new]|new>old+1e-6) {
            for f in span {for (&b,&q) in bones.iter().zip(&original[f]){quats[f][b]=q;}}
        }
    }
    true
}

/// Evaluate exactly one sample of the same lattice used by the final hold
/// measurement. Candidate rejection may only inspect finalized key pairs.
#[allow(clippy::too_many_arguments)]
fn measure_at(rig: &AnimRig, h: &Hold, s: &Solved, parents: &[Option<usize>], duration: f64, period: f64,
    quats: &[Vec<Quat>], trans: &[Vec<V3>], scales: &[Vec<V3>], shapes: &Shapes,
    t: f64, compare_facing: bool) -> (f64, f64, bool, f64) {
    let frames=quats.len()-1;
    let x = (t / duration * frames as f64).clamp(0., frames as f64);
    let k = (x as usize).min(frames.max(1) - 1);
    let (u, n) = (x - k as f64, (k + 1).min(frames));
    let mix = |v: &[Vec<V3>]| -> Vec<V3> { v[k].iter().zip(&v[n]).map(|(p, q)| lerp3(*p, *q, u)).collect() };
    let mut q: Vec<Quat> = quats[k].iter().zip(&quats[n]).map(|(p, q)| quat_slerp(*p, *q, u)).collect();
    let (mut t3, s3) = (mix(trans), mix(scales));
    let pose = PoseMut { q: &mut q, t: &mut t3, s: &s3 };
    let (goal, held, clear) = h.goal(rig, s.place, s.from.as_ref(), &s.path, &pose, parents, t / duration * period, &shapes_at(shapes, x));
    let hand = pose.world(parents, *h.bones.last().unwrap());
    let miss = len(sub(point(&hand, s.grip), goal));
    let angular = if compare_facing {
        let wanted = quat_mul(held,s.facing);
        gb_rig::joint_limits::quat_angle(quat_normalize(quat_mul(quat_conj(wanted),hand.1))).to_degrees()
    } else {0.};
    (miss,angular,clear,x)
}

/// The largest miss of a hold on the clip as it will play, and when: at both
/// ends of each firm span, on every key in it and between the keys.
/// Facing is evaluated only for internal solver candidates, not the position
/// report; final public facing is measured separately after refinement.
fn measure(rig: &AnimRig, h: &Hold, s: &Solved, parents: &[Option<usize>], duration: f64, period: f64, quats: &[Vec<Quat>], trans: &[Vec<V3>], scales: &[Vec<V3>], shapes: &Shapes, compare_facing: bool) -> (f64, f64, usize, Option<f64>, f64, f64, f64) {
    let frames = quats.len() - 1;
    let (mut off, mut when, mut keys, mut unsure) = (0f64, 0., 0, None);
    let mut angular = 0f64;
    let (mut key_off, mut sum_off, mut samples) = (0f64, 0f64, 0usize);
    for &(a, b) in &s.spans {
        let mut times = vec![a, b];
        for f in 0..=2 * frames {
            let t = duration * f as f64 / (2 * frames) as f64;
            if t >= a - 1e-9 && t <= b + 1e-9 { times.push(t); keys += usize::from(f % 2 == 0); }
        }
        for (sample, t) in times.into_iter().enumerate() {
            let (miss,angle,clear,x)=measure_at(rig,h,s,parents,duration,period,quats,trans,scales,shapes,t,compare_facing);
            if !clear && unsure.is_none() { unsure = Some(t); }
            // The two span-end samples precede the regular key/midpoint
            // lattice. Measure saved-key residual even in the public report.
            if sample>=2 && (x-x.round()).abs()<1e-6 { key_off=key_off.max(miss); }
            if compare_facing {
                if sample>=2 { sum_off+=miss; samples+=1; }
                angular = angular.max(angle);
            }
            if miss > off { (off, when) = (miss, t); }
        }
    }
    (off, when, keys, unsure, angular, key_off, sum_off/samples.max(1) as f64)
}


/// A missed firm span may contain multiple incompatible
/// local minima. Compare complete temporal candidates on the same actual
/// interpolated hold samples, not a separate winner at each frame.
/// Partial keys outside the firm bracket, other holds and the point-only solve stay unchanged.
#[allow(clippy::too_many_arguments)]
fn retry_facing_span(rig: &AnimRig, h: &Hold, solved: &Solved, parents: &[Option<usize>],
    intents: &[&JointIntent], goals: &[Option<Goal>], duration: f64, period: f64, looped: bool,
    quats: &mut [Vec<Quat>], trans: &mut [Vec<V3>], scales: &[Vec<V3>], shapes: &Shapes) {
    if !h.turn || quats.len() < 2 { return; }
    let frames=quats.len()-1;
    let Some(first)=goals.iter().position(Option::is_some) else {return};
    let last=goals.iter().rposition(Option::is_some).unwrap();
    // A single firm island is in scope, or all of a closed loop. A
    // partially held island and its unchanged neighbors must clear the seam.
    let cyclic=looped && frames>=3 && first==0 && last==frames
        && solved.spans.len()==1 && solved.spans[0].0.abs()<1e-9
        && (solved.spans[0].1-duration).abs()<1e-9;
    if goals[first..=last].iter().any(Option::is_none)
        || (looped && !cyclic && (first<2 || last+1>=frames)) {return;}
    let partial=first!=0 || last!=frames;
    if partial && solved.spans.len()!=1 {return;}
    let guarded=partial||cyclic;
    let active=first..=last;
    let adjacent=first.saturating_sub(1)..=(last+1).min(frames);
    let end=*h.bones.last().unwrap();
    if cyclic {
        // The same local chain pose must be able to satisfy both endpoint
        // goals. Compare in the actual carrier frame, rather than world
        // coordinates (a valid loop can travel or turn in the scene).
        let local_goal=|f:usize,q:&[Quat],t:&[V3]| {
            let pose=Pose{q,t,s:&scales[f]};
            let g=goals[f].unwrap();
            parents[h.bones[0]].map_or((g.aim,g.wrist),|p|{
                let w=pose.world(parents,p);
                (local(&w,g.aim),g.wrist.map(|want|quat_mul(quat_conj(w.1),want)))
            })
        };
        let (a,qa)=local_goal(0,&quats[0],&trans[0]);
        let (b,qb)=local_goal(frames,&quats[frames],&trans[frames]);
        if len(sub(a,b))>1e-6*solved.length
            || qa.zip(qb).is_some_and(|(a,b)|StepBound::distance(a,b)>1e-6) {return;}
    }
    // A fixed upstream chain holding at the terminal pivot has no coupled
    // position/facing solution to search. The original terminal projection
    // already returns the closest allowed facing.
    if len(solved.grip)<1e-9 && !intents[..intents.len()-1].iter().any(|i|can_turn(i)) { return; }
    if !active.clone().any(|f| needs_retry(goal_errors(&PoseMut{q:&mut quats[f],t:&mut trans[f],s:&scales[f]},
        parents,end,solved.grip,goals[f].unwrap(),solved.length))) { return; }
    let original=quats.to_vec();
    let metric=|qs:&[Vec<Quat>], trans:&[Vec<V3>]| {
        let (off,_,_,_,ang,key,mean)=measure(rig,h,solved,parents,duration,period,qs,trans,scales,shapes,true);
        let step=h.bones.iter().map(|&b|qs[adjacent.clone()].windows(2).map(|w|gb_rig::joint_limits::quat_angle(
            quat_normalize(quat_mul(quat_conj(w[0][b]),w[1][b])))).fold(0.,f64::max)).collect::<Vec<_>>();
        (off,ang,step,key,mean)
    };
    let old=metric(&original,trans);
    let mut best=old.clone();
    let tolerance=1e-4*solved.length;
    let key_limit=old.3.max(tolerance)/solved.length;
    // Preserve each held key, not merely its worst aggregate, when
    // repairing a partial island or a closed loop. Nonlooping full spans
    // keep the existing exploratory path.
    let point_caps=if guarded {active.clone().map(|f| goal_errors(
        &PoseMut{q:&mut quats[f],t:&mut trans[f],s:&scales[f]},parents,end,
        solved.grip,goals[f].unwrap(),solved.length).0.max(1e-4)).collect::<Vec<_>>()} else {vec![]};
    let point_ok=|f:usize,e:f64| e<=key_limit+1e-7 && (!guarded || e<=point_caps[f-first]);
    // The final comparison measures span endpoints followed by each
    // regular key/midpoint. Index by both interpolation keys, so a sample
    // is evaluated only once both of those keys are irrevocably final.
    let mut samples=Vec::new();
    let mut by_key=vec![Vec::new();quats.len()];
    for &(a,b) in &solved.spans {
        let mut times=vec![(a,false),(b,false)];
        for f in 0..=2*frames {
            let t=duration*f as f64/(2*frames) as f64;
            if t>=a-1e-9 && t<=b+1e-9 {times.push((t,true));}
        }
        for (t,regular) in times {
            let x=(t/duration*frames as f64).clamp(0.,frames as f64);
            let k=(x as usize).min(frames.max(1)-1);
            let n=(k+1).min(frames);
            let sample=samples.len();
            samples.push((t,regular,k,n));
            by_key[k].push(sample);
            if n!=k {by_key[n].push(sample);}
        }
    }
    let regular_count=samples.iter().filter(|s|s.1).count();
    // Persistent absolute point errors are compared on the same regular
    // firm lattice, not on intentional partial envelopes outside it.
    let mm=0.001/rig.meters_per_unit;
    let over_mm=|qs:&[Vec<Quat>],trans:&[Vec<V3>]| samples.iter().filter(|&&(t,regular,_,_)|
        regular && measure_at(rig,h,solved,parents,duration,period,qs,trans,scales,shapes,t,true).0>mm).count();
    let old_over=if guarded {over_mm(&original,trans)} else {0};
    let acceptable=|got:&(f64,f64,Vec<f64>,f64,f64),best:&(f64,f64,Vec<f64>,f64,f64),
        candidate:&[Vec<Quat>],trans:&[Vec<V3>]| {
        got.0<=old.0+1e-7*solved.length && got.1<=old.1+1e-5
            && got.3<=old.3.max(tolerance) && got.4<=old.4+tolerance
            && got.3<=best.3.max(tolerance) && got.4<=best.4+tolerance
            && got.2.iter().zip(&old.2).all(|(a,b)|*a<=*b+1e-6)
            && got.0<=best.0+1e-7*solved.length && got.1<=best.1+1e-5
            && (got.0+1e-7*solved.length<best.0 || got.1+1e-5<best.1)
            && (!guarded || over_mm(candidate,trans)<=old_over)
    };
    if guarded {
        // Repair one trajectory with both neighbors in the legal search.
        // A full loop has only frames unique keys; key zero also drives the
        // stored duplicate last key while preserving its authored scene root.
        let mut candidate=original.clone();
        let identity=vec![QID;h.bones.len()];
        let unique_last=if cyclic{frames-1}else{last};
        let seam=|qs:&[Vec<Quat>]| h.bones.iter().map(|&b| {
            if !cyclic {return 0.;}
            let before=orientation_error(qs[0][b],qs[frames-1][b]);
            let after=orientation_error(qs[1][b],qs[0][b]);
            len(sub(after,before))
        }).collect::<Vec<_>>();
        let old_seam=seam(&original);
        for reverse in [false,true,false,true] {
            let mut changed=false;
            for k in first..=unique_last {
                let f=if reverse {unique_last-(k-first)}else{k};
                let g=goals[f].unwrap();
                let bounds=h.bones.iter().zip(&old.2).map(|(&b,&cap)|StepBound{
                    before:f.checked_sub(1).or_else(||cyclic.then_some(unique_last)).map(|n|candidate[n][b]),
                    after:if cyclic && f==unique_last {Some(candidate[0][b])}else{(f<frames).then(||candidate[f+1][b])},cap,arc:false,
                }).collect::<Vec<_>>();
                let saved=h.bones.iter().map(|&b|candidate[f][b]).collect::<Vec<_>>();
                if !saved.iter().zip(intents).zip(&bounds).all(|((&q,i),c)|c.allows(i,q)){continue;}
                let mut pose=PoseMut{q:&mut candidate[f],t:&mut trans[f],s:&scales[f]};
                let before=goal_errors(&pose,parents,end,solved.grip,g,solved.length);
                solve_inner_bounded(&mut pose,parents,&h.bones,&identity,intents,g.aim,solved.grip,g.wrist,solved.length,true,true,true,Some(&bounds));
                let e=goal_errors(&pose,parents,end,solved.grip,g,solved.length);
                if !point_ok(f,e.0) {
                    solve_inner_bounded(&mut pose,parents,&h.bones,&identity,intents,g.aim,solved.grip,g.wrist,solved.length,true,false,true,Some(&bounds));
                }
                let e=goal_errors(&pose,parents,end,solved.grip,g,solved.length);
                let legal=h.bones.iter().zip(intents).zip(&bounds).all(|((&b,i),c)|c.allows(i,pose.q[b]));
                if !legal || !point_ok(f,e.0) || e.1>before.1.max(1e-4) {
                    for (&b,&q) in h.bones.iter().zip(&saved){pose.q[b]=q;}
                    continue;
                }
                if cyclic && f==0 {
                    let g=goals[frames].unwrap();
                    let new_first=h.bones.iter().map(|&b|candidate[0][b]).collect::<Vec<_>>();
                    let last_pose=PoseMut{q:&mut candidate[frames],t:&mut trans[frames],s:&scales[frames]};
                    let before=goal_errors(&last_pose,parents,end,solved.grip,g,solved.length);
                    for (&b,&q) in h.bones.iter().zip(&new_first){last_pose.q[b]=q;}
                    let e=goal_errors(&last_pose,parents,end,solved.grip,g,solved.length);
                    if !point_ok(frames,e.0)||e.1>before.1.max(1e-4){
                        for (&b,&q) in h.bones.iter().zip(&saved){last_pose.q[b]=q;}
                        for (&b,&q) in h.bones.iter().zip(&saved){candidate[f][b]=q;}
                        continue;
                    }
                }
                if cyclic && (f==0 || f==1 || f==unique_last)
                    && seam(&candidate).iter().zip(&old_seam).any(|(s,old)|*s>*old+1e-6) {
                    for (&b,&q) in h.bones.iter().zip(&saved){candidate[f][b]=q;}
                    if f==0 {for (&b,&q) in h.bones.iter().zip(&saved){candidate[frames][b]=q;}}
                    continue;
                }
                changed|=h.bones.iter().zip(&saved).any(|(&b,&q)|StepBound::distance(q,candidate[f][b])>1e-7);
            }
            let got=metric(&candidate,trans);
            if acceptable(&got,&best,&candidate,trans) {
                quats.clone_from_slice(&candidate);
                best=got;
            }
            if !changed || (best.0<=tolerance && best.1<0.01){break;}
        }
        return;
    }
    // The complete-span retry keeps the original exploratory path.
    // Partial islands return above and never build or search these seeds.
    let anchor=active.clone().max_by(|&a,&b| {
        let mut get=|f:usize| {let e=goal_errors(&PoseMut{q:&mut quats[f],t:&mut trans[f],s:&scales[f]},
            parents,end,solved.grip,goals[f].unwrap(),solved.length); e.0+0.25*e.1};
        let a=get(a);let b=get(b);a.total_cmp(&b)
    }).unwrap();
    let refine=|pose:&mut PoseMut,seed:&[Quat],g:Goal| {
        solve_inner_mode(pose,parents,&h.bones,seed,intents,g.aim,solved.grip,g.wrist,solved.length,true,true,true);
        let e=goal_errors(pose,parents,end,solved.grip,g,solved.length);
        if e.0>1e-4 {
            solve_inner_mode(pose,parents,&h.bones,&vec![QID;h.bones.len()],intents,g.aim,solved.grip,g.wrist,solved.length,true,false,true);
        }
        goal_errors(pose,parents,end,solved.grip,g,solved.length)
    };
    // A coupled solve may settle on the wrong side of a joint limit.
    // A small set of legal local bend seeds can restore the point without
    // abandoning the nearby temporal pose. Only run on missed keys, never
    // on good ones or on every exploratory anchor seed.
    let recover_point=|pose:&mut PoseMut,g:Goal| {
        let initial=goal_errors(pose,parents,end,solved.grip,g,solved.length);
        if initial.0<=1e-4 {return initial;}
        let before=h.bones.iter().map(|&b|pose.q[b]).collect::<Vec<_>>();
        let mut best_q=None; let mut best_score=f64::INFINITY;
        let mut tries=0;
        'local: for (k,_) in h.bones.iter().enumerate().take(h.bones.len()-1) {
            for axis in axes(intents[k],before[k]) {
                for d in [-0.12,0.12,-0.35,0.35] {
                    if tries>=36 {break 'local;}
                    tries+=1;
                    for (&b,&q) in h.bones.iter().zip(&before){pose.q[b]=q;}
                    let q=before[k];let mut seed=vec![QID;h.bones.len()];
                    seed[k]=quat_normalize(quat_mul(quat_conj(q),quat_mul(quat_axis_angle(axis,d),q)));
                    // Restore point with the existing projected terminal
                    // solve. The desired facing remains the wrist target.
                    solve_inner_mode(pose,parents,&h.bones,&seed,intents,g.aim,solved.grip,g.wrist,solved.length,true,false,false);
                    let e=goal_errors(pose,parents,end,solved.grip,g,solved.length);
                    if e.0<=1e-4 {
                        let change=h.bones.iter().zip(&before).map(|(&b,&q)|gb_rig::joint_limits::quat_angle(
                            quat_normalize(quat_mul(quat_conj(q),pose.q[b])))).fold(0.,f64::max);
                        let score=e.1+0.5*change;
                        if score<best_score {
                            best_score=score;best_q=Some(h.bones.iter().map(|&b|pose.q[b]).collect::<Vec<_>>());
                        }
                    }
                }
            }
        }
        for (&b,&q) in h.bones.iter().zip(best_q.as_ref().unwrap_or(&before)){pose.q[b]=q;}
        goal_errors(pose,parents,end,solved.grip,g,solved.length)
    };
    'method: for method in 0..3 {
        let mut candidate=original.clone();
        let mut finalized=(0..quats.len()).map(|f|!active.contains(&f)).collect::<Vec<_>>();
        let mut errors=vec![0.;samples.len()];
        let mut finalize=|f:usize, qs:&[Vec<Quat>], trans:&[Vec<V3>]| {
            finalized[f]=true;
            for n in [f.checked_sub(1),(f<frames).then_some(f+1)].into_iter().flatten() {
                if !finalized[n] {continue;}
                let (a,b)=(f.min(n),f.max(n));
                for (&joint,&cap) in h.bones.iter().zip(&old.2) {
                    let step=gb_rig::joint_limits::quat_angle(quat_normalize(quat_mul(quat_conj(qs[a][joint]),qs[b][joint])));
                    if step>cap+1e-6 {return false;}
                }
            }
            for &i in &by_key[f] {
                let (t,regular,k,n)=samples[i];
                if !finalized[k] || !finalized[n] {continue;}
                let (miss,angle,_,x)=measure_at(rig,h,solved,parents,duration,period,qs,trans,scales,shapes,t,true);
                if miss>old.0+1e-7*solved.length || miss>best.0+1e-7*solved.length
                    || angle>old.1+1e-5 || angle>best.1+1e-5 {return false;}
                if regular {
                    if (x-x.round()).abs()<1e-6 && (miss>old.3.max(tolerance) || miss>best.3.max(tolerance)) {return false;}
                    errors[i]=miss;
                }
            }
            // Unknown regular samples are zero. Summing in exactly the
            // final chronological order is a conservative lower bound by
            // monotonicity of nonnegative floating-point addition.
            let mut sum=0.;
            for (s,e) in samples.iter().zip(&errors) {if s.1 {sum+=e;}}
            let mean=sum/regular_count.max(1) as f64;
            !(mean>old.4+tolerance || mean>best.4+tolerance)
        };
        let order=if method==0 {active.clone().map(|f|(f,(f>first).then(||f-1))).collect::<Vec<_>>()}
        else if method==1 {active.clone().rev().map(|f|(f,(f<last).then_some(f+1))).collect::<Vec<_>>()}
        else {
            // At the worst actual key, try legal local perturbations along
            // resolved axes. Continue through the whole span from the best.
            let mut anchor_best=(f64::INFINITY,f64::INFINITY);
            let mut anchor_pose=original[anchor].clone();
            let mut seeds=vec![vec![QID;h.bones.len()]];
            'local: for (k,&b) in h.bones.iter().enumerate() {
                for axis in axes(intents[k],original[anchor][b]) {
                    for d in [-0.7,0.7] {
                        let mut seed=vec![QID;h.bones.len()];
                        let q=original[anchor][b];
                        seed[k]=quat_normalize(quat_mul(quat_conj(q),quat_mul(quat_axis_angle(axis,d),q)));
                        seeds.push(seed);
                        if seeds.len()>=25 {break 'local;}
                    }
                }
            }
            // Additional deterministic legal seeds span the actual joint
            // coordinates, not a guessed species-specific bend direction.
            let mut rng=0x9e3779b97f4a7c15u64;
            let mut unit=||{rng=rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);(rng>>11) as f64 / (1u64<<53) as f64};
            for _ in 0..24 {
                let mut seed=vec![QID;h.bones.len()];
                for (k,&b) in h.bones.iter().enumerate() {
                    let goal=match intents[k].effective_rotation() {
                        Limit::Zero|Limit::Fixed=>continue,
                        Limit::Hinge{axis,min,max,..}=>quat_axis_angle(axis,lerp(min,max,unit())),
                        Limit::Swing{axis,cone,twist}=>{
                            let basis=intents[k].reference_frame().expect("resolved swing basis");
                            let a=std::f64::consts::TAU*unit();
                            let sw=quat_axis_angle(add(scale(basis[0],a.cos()),scale(basis[1],a.sin())),cone*unit().sqrt());
                            quat_normalize(quat_mul(sw,quat_axis_angle(axis,lerp(twist[0],twist[1],unit()))))
                        }
                        Limit::Free=>{
                            let z=2.*unit()-1.;let a=std::f64::consts::TAU*unit();let r=(1.-z*z).sqrt();
                            quat_axis_angle([r*a.cos(),r*a.sin(),z],std::f64::consts::PI*unit())
                        }
                    };
                    seed[k]=quat_normalize(quat_mul(quat_conj(original[anchor][b]),goal));
                }
                seeds.push(seed);
            }
            for seed in seeds {
                let mut q=original[anchor].clone();
                let mut pose=PoseMut{q:&mut q,t:&mut trans[anchor],s:&scales[anchor]};
                let e=refine(&mut pose,&seed,goals[anchor].unwrap());
                let score=|e:(f64,f64)| (e.0.max(1e-4),e.1);
                if score(e)<score(anchor_best){anchor_best=e;anchor_pose=q;}
                if anchor_best.0<1e-7 && anchor_best.1<1e-6 {break;}
            }
            candidate[anchor]=anchor_pose;
            let mut pose=PoseMut{q:&mut candidate[anchor],t:&mut trans[anchor],s:&scales[anchor]};
            let e=recover_point(&mut pose,goals[anchor].unwrap());
            if !point_ok(anchor,e.0) || !finalize(anchor,&candidate,trans) {continue 'method;}
            (first..anchor).rev().map(|f|(f,Some(f+1))).chain((anchor+1..=last).map(|f|(f,Some(f-1)))).collect()
        };
        for (f,neighbor) in order {
            let g=goals[f].unwrap();
            let seed = match neighbor {None=>vec![QID;h.bones.len()],Some(n)=>{
                h.bones.iter().map(|&b|quat_normalize(quat_mul(quat_conj(candidate[f][b]),candidate[n][b]))).collect()
            }};
            let mut pose=PoseMut{q:&mut candidate[f],t:&mut trans[f],s:&scales[f]};
            let e=refine(&mut pose,&seed,g);
            let e=if e.0>1e-4{recover_point(&mut pose,g)}else{e};
            // This key is now final for this candidate; do not spend time
            // solving more of a trajectory that already loses the point.
            if !point_ok(f,e.0) || !finalize(f,&candidate,trans) {continue 'method;}
        }
        let got=metric(&candidate,trans);
        if acceptable(&got,&best,&candidate,trans) {
            quats.clone_from_slice(&candidate);
            best=got;
        }
    }
}

/// Retry an invalid interpolated arc as a continuous trajectory from a
/// neighboring solution rather than selecting independent per-frame bends.
/// The declared point and facing remain the objectives; neither the limits
/// nor the authored ranges change. Only an illegal actual midpoint triggers
/// this additional work.
#[allow(clippy::too_many_arguments)]
fn repair_turn_midpoints(rig:&AnimRig,h: &Hold, solved:&Solved, parents: &[Option<usize>], intents: &[&JointIntent], goals: &[Option<Goal>],
    grip: V3, length: f64, duration:f64, period:f64, shapes:&Shapes, looped: bool, quats: &mut [Vec<Quat>], trans: &mut [Vec<V3>], scales: &[Vec<V3>]) {
    if !h.turn || h.limb.is_none() || quats.len()<2 {return;}
    let frames=quats.len()-1;
    let end=*h.bones.last().unwrap();
    let metric=|qs:&[Vec<Quat>]| {
        let mut violations=0;
        let mut peak=0f64;
        for w in qs.windows(2){for (&b,intent) in h.bones.iter().zip(intents){
            let mid=quat_slerp(w[0][b],w[1][b],0.5);
            if crate::intent::rotation_excess(intent,mid).is_some_and(|e|!e.passes()){violations+=1;}
            peak=peak.max(StepBound::distance(w[0][b],w[1][b]));
        }}
        (violations,peak)
    };
    let old=metric(quats);
    if old.0==0{return;}
    let original=quats.to_vec();
    let original_measure=measure(rig,h,solved,parents,duration,period,&original,trans,scales,shapes,true);
    let retains_target=|candidate:&[Vec<Quat>],trans:&[Vec<V3>]| {
        let got=measure(rig,h,solved,parents,duration,period,candidate,trans,scales,shapes,true);
        got.0<=original_measure.0+1e-7*length && got.4<=original_measure.4+1e-5
    };

    let original_errors=(0..=frames).map(|f|goals[f].map(|g|goal_errors(
        &PoseMut{q:&mut quats[f],t:&mut trans[f],s:&scales[f]},parents,end,grip,g,length))).collect::<Vec<_>>();
    let old_point=original_errors.iter().flatten().map(|e|e.0).fold(0.,f64::max);
    let old_angle=original_errors.iter().flatten().map(|e|e.1).fold(0.,f64::max);
    let mut best=old;
    let identity=vec![QID;h.bones.len()];
    // First search the intersection of the two neighboring arcs
    // at the offending key, before a broader trajectory retry.
    // This keeps all unrelated poses and the actual authored target intact.
    let mut candidate=original.clone();
    for reverse in [false,true,false,true] {
        for k in 1..frames {
            let f=if reverse{frames-k}else{k};
            let Some(g)=goals[f] else{continue};
            if goals[f-1].is_none()||goals[f+1].is_none(){continue;}
            let bounds=h.bones.iter().map(|&b|StepBound{before:Some(candidate[f-1][b]),after:Some(candidate[f+1][b]),cap:old.1,arc:true}).collect::<Vec<_>>();
            let saved=h.bones.iter().map(|&b|candidate[f][b]).collect::<Vec<_>>();
            if saved.iter().zip(intents).zip(&bounds).all(|((&q,intent),bound)|bound.allows(intent,q)){continue;}
            let mut initial=Vec::new();
            for (j,(&q,bound)) in saved.iter().zip(&bounds).enumerate(){
                let middle=projected(intents[j],quat_slerp(bound.before.unwrap(),bound.after.unwrap(),0.5),q);
                let Some(legal)=[0.,0.125,0.25,0.5,1.].into_iter().find_map(|u|{
                    let p=projected(intents[j],quat_slerp(q,middle,u),q);
                    bound.allows(intents[j],p).then_some(p)
                }) else {break;};
                initial.push(legal);
            }
            if initial.len()!=h.bones.len(){continue;}
            let mut pose=PoseMut{q:&mut candidate[f],t:&mut trans[f],s:&scales[f]};
            for (&b,q) in h.bones.iter().zip(initial){pose.q[b]=q;}
            solve_inner_bounded(&mut pose,parents,&h.bones,&identity,intents,g.aim,grip,g.wrist,length,true,false,false,Some(&bounds));
            let first=h.bones.iter().map(|&b|pose.q[b]).collect::<Vec<_>>();
            let e=goal_errors(&pose,parents,end,grip,g,length);
            solve_inner_bounded(&mut pose,parents,&h.bones,&identity,intents,g.aim,grip,g.wrist,length,true,true,true,Some(&bounds));
            let final_error=goal_errors(&pose,parents,end,grip,g,length);
            if final_error.0>e.0.max(1e-4)+1e-7 || final_error.1>e.1+1e-6 {for (&b,q) in h.bones.iter().zip(first){pose.q[b]=q;}}
            let e=goal_errors(&pose,parents,end,grip,g,length);
            if e.0>old_point.max(1e-4)+1e-7 || e.1>old_angle.max(0.01)+1e-6 {for (&b,&q) in h.bones.iter().zip(&saved){pose.q[b]=q;}}
        }
        let got=metric(&candidate);
        if got.0<best.0 && got.1<=old.1+1e-6 && retains_target(&candidate,trans) {
            best=got;quats.clone_from_slice(&candidate);
        }
        if best.0==0{return;}
    }
    // Start a continuous solve from the earlier or later known pose. Every
    // accepted differential step must stay on a legal interpolation arc,
    // not merely reach a legal endpoint independently.
    for reverse in [false,true] {
        for explicit in [false,true] {
            let mut candidate=original.clone();
            for k in 0..=frames {
                let f=if reverse{frames-k}else{k};
                let Some(g)=goals[f] else{continue};
                if looped && (f==0 || f==frames){continue;}
                let n=if reverse{(f<frames).then_some(f+1)}else{f.checked_sub(1)};
                let Some(n)=n.filter(|&n|goals[n].is_some()) else{continue;};
                let bounds=h.bones.iter().map(|&b|StepBound{before:Some(candidate[n][b]),after:None,cap:old.1,arc:true}).collect::<Vec<_>>();
                if h.bones.iter().zip(intents).zip(&bounds).all(|((&b,intent),bound)|bound.allows(intent,candidate[f][b])){continue;}
                // Retain the original authored target solution whenever it
                // belongs to the feasible branch from the adjacent key.
                // Only a discontinuous/infeasible transition needs a solve.
                for &b in &h.bones{candidate[f][b]=candidate[n][b];}
                let mut pose=PoseMut{q:&mut candidate[f],t:&mut trans[f],s:&scales[f]};
                solve_inner_bounded(&mut pose,parents,&h.bones,&identity,intents,g.aim,grip,g.wrist,length,true,false,false,Some(&bounds));
                let saved=h.bones.iter().map(|&b|pose.q[b]).collect::<Vec<_>>();
                let was=goal_errors(&pose,parents,end,grip,g,length);
                solve_inner_bounded(&mut pose,parents,&h.bones,&identity,intents,g.aim,grip,g.wrist,length,true,true,explicit,Some(&bounds));
                let got=goal_errors(&pose,parents,end,grip,g,length);
                if got.0>was.0.max(1e-4)+1e-7 || got.1>was.1+1e-6 {
                    for (&b,q) in h.bones.iter().zip(saved){pose.q[b]=q;}
                }
            }
            let got=metric(&candidate);
            let mut point=0f64;let mut angle=0f64;
            for f in 0..=frames{if let Some(g)=goals[f]{let e=goal_errors(&PoseMut{q:&mut candidate[f],t:&mut trans[f],s:&scales[f]},parents,end,grip,g,length);point=point.max(e.0);angle=angle.max(e.1);}}
            if got.0<best.0 && got.1<=old.1+1e-6 && point<=old_point.max(1e-4)+1e-7 && angle<=old_angle.max(0.01)+1e-6 && retains_target(&candidate,trans) {
                best=got;quats.clone_from_slice(&candidate);
            }
            if best.0==0{return;}
        }
    }

}

/// Solve every hold on the finished clip.
pub fn apply(rig: &AnimRig, parents: &[Option<usize>], ops: &Compiled, duration: f64, looped: bool, quats: &mut [Vec<Quat>], trans: &mut [Vec<V3>], scales: &[Vec<V3>], shapes: &Shapes, felt: &[Felt], clip:&str) -> Result<Vec<Solved>> {
    let frames = quats.len() - 1;
    let period = if ops.phase { 1. } else { duration };
    let mut solved = vec![];
    let (mut spots, mut paths, mut rides, mut jumps) = (vec![None; ops.ops.len()], vec![vec![]; ops.ops.len()], vec![vec![]; ops.ops.len()], vec![None; ops.ops.len()]);
    for (i, op) in ops.ops.iter().enumerate() {
        let Some((h, patch)) = op.hold.as_ref().and_then(|h| Some((h, h.patch.as_ref()?))) else { continue };
        let first = ((op.start / period * frames as f64).round() as usize).min(frames);
        let path: Vec<(f64, Spot)> = match &h.at {
            Some(way) if way.slides() => (0..=2 * frames).map(|f| period * f as f64 / (2 * frames) as f64).filter(|&t| op.envelope(t, ops.phase) > 0.).map(|t| (t, patch.nearest(way.at(t)))).collect(),
            Some(way) => vec![(op.start, patch.nearest(way.at(op.start)))],
            // Nearest to the grip in the clip as it stands before any hold.
            None => {
                let pose = PoseMut { q: &mut quats[first], t: &mut trans[first], s: &scales[first] };
                let hand = pose.world(parents, *h.bones.last().unwrap());
                vec![(op.start, patch.nearest_posed(point(&hand, h.grip(rig)), &pose.posed(rig, parents, shapes_at(shapes, first as f64))))]
            }
        };
        let mut on: Vec<usize> = path.iter().flat_map(|p| patch.rides(&p.1)).collect();
        on.sort();
        on.dedup();
        rides[i] = on;
        spots[i] = match &h.at { Some(way) if way.slides() => Some(patch.nearest(way.at(op.start))), _ => path.first().map(|p| p.1) };
        // The nearest skin can be across a hollow from where it was a moment ago.
        if let Some(way) = &h.at {
            jumps[i] = path.windows(2).filter(|w| w[1].0 - w[0].0 < 0.75 * period / frames as f64).map(|w| (len(sub(w[1].1.place, w[0].1.place)), len(sub(way.at(w[1].0), way.at(w[0].0))), w[1].0))
                .filter(|j| j.0 > 4. * j.1 + 0.01 * rig.body_len).max_by(|a, b| a.0.total_cmp(&b.0)).map(|j| (j.0, j.2));
        }
        paths[i] = path;
    }
    for i in order(rig, ops, parents, &rides,clip)? {
        let op = &ops.ops[i];
        let h = op.hold.as_ref().unwrap();
        let end = *h.bones.last().unwrap();
        let grip = h.grip(rig);
        let shapes = &under(h, rig, shapes, felt, spots[i].as_ref(), frames + 1);
        // Where it takes hold, from the clip itself.
        let first = ((op.start / period * frames as f64).round() as usize).min(frames);
        let (place, facing, captured_target_gap) = {
            let pose = PoseMut { q: &mut quats[first], t: &mut trans[first], s: &scales[first] };
            let hand = pose.world(parents, end);
            let place = match (spots[i], &h.at) {
                (Some(s), None) => Place::Skin(s),
                (_, Some(way)) if way.slides() => Place::Along,
                (Some(s), _) => Place::Skin(s),
                (None, Some(way)) => Place::Fixed(h.to.map_or(way.at(0.), |b| sub(way.at(0.), rig.rest[b]))),
                (None, None) => Place::Fixed(h.to.map_or(point(&hand, grip), |b| local(&pose.world(parents, b), point(&hand, grip)))),
            };
            let held = h.goal(rig, place, spots[i].as_ref(), &paths[i], &pose, parents, op.start, &shapes_at(shapes, first as f64)).1;
            let facing=if h.align_sole {
                let normal=h.target.as_ref().unwrap().normal(op.start);
                let limb=&rig.limbs[h.limb.unwrap()];
                let heading=limb.contacts.as_ref().map(|c|sub(c.toe,c.heel)).unwrap_or([0.,0.,1.]);
                let heading=norm([heading[0],0.,heading[2]]);
                let heading=if len(heading)<1e-8 {[0.,0.,1.]} else {heading};
                let rotated=quat_rotate(hand.1,heading);
                let aligned=quat_mul(quat_from_unit_vectors(quat_rotate(hand.1,[0.,1.,0.]),normal),hand.1);
                let a=quat_rotate(aligned,heading);
                let b=norm(sub(rotated,scale(normal,dot(rotated,normal))));
                if len(b)<1e-8 {aligned} else {
                    quat_mul(quat_axis_angle(normal,dot(normal,cross(a,b)).atan2(dot(a,b))),aligned)
                }
            } else {hand.1};
            // This is the world-space distance retained by a bone-relative
            // grip captured from the starting pose, not a miss or skin gap.
            let captured_target_gap = if h.at.is_none() && h.skin.is_none() && h.target.is_none() {
                h.to.map(|b| len(sub(point(&hand, grip), pose.world(parents, b).2)))
            } else { None };
            (place, quat_mul(quat_conj(held), facing), captured_target_gap)
        };
        let length = h.length(rig);
        let intents: Vec<_> = h.bones.iter().map(|&b| &rig.joint_intents.rows[b].intent).collect();
        // A clip only has poses on its keys. A firm grip that starts or ends
        // between two needs the key on either side too, unless another hold
        // already has these bones there. The report says when that is.
        let spans = firm_spans(op, ops.phase, duration);
        let key = duration / frames as f64;
        let keys: Vec<(usize, usize)> = spans.iter().map(|s| ((s.0 / key + 1e-6).floor() as usize, ((s.1 / key - 1e-6).ceil() as usize).min(frames))).collect();
        let rivals: Vec<usize> = (0..ops.ops.len()).filter(|&j| j != i && ops.ops[j].hold.as_ref().is_some_and(|o| o.bones.iter().any(|b| h.bones.contains(b)))).collect();
        let strength = |f: usize| {
            let time = period * f as f64 / frames as f64;
            let w = op.envelope(time, ops.phase);
            let beside = keys.iter().any(|k| (k.0..=k.1).contains(&f));
            if beside && !rivals.iter().any(|&j| ops.ops[j].envelope(time, ops.phase) > 0.) { 1. } else { w }
        };
        // The first firm grip decides how the limb bends. Every other frame
        // starts from that bend, so a limb that could go two ways keeps to one.
        let firm = (0..=frames).map(|k| (first + k) % (frames + 1)).max_by(|&a, &b| {
            strength(a).total_cmp(&strength(b)).then(std::cmp::Ordering::Greater)
        }).unwrap_or(first);
        let mut bend: Vec<Quat> = vec![QID; h.bones.len()];
        let mut goals = vec![None; frames+1];
        for f in std::iter::once(firm).chain((0..=frames).filter(|&f| f != firm)) {
            let w = strength(f);
            if w <= 0. { continue; }
            let mut pose = PoseMut { q: &mut quats[f], t: &mut trans[f], s: &scales[f] };
            let (goal, held, _) = h.goal(rig, place, spots[i].as_ref(), &paths[i], &pose, parents, period * f as f64 / frames as f64, &shapes_at(shapes, f as f64));
            let turned = quat_mul(held, facing);
            let hand = pose.world(parents, end);
            if h.limb.is_none() {
                // Carried: it moves with what it is held by, turning about the grip.
                carry(&mut pose, parents, end, quat_slerp(hand.1, turned, w), lerp3(point(&hand, grip), goal, w), grip);
                // Rigid carry is an exact requested TRS write, not generic IK
                // authority. Check its actual local result before a later
                // operation or a native link can obscure the illegal write.
                let row = &rig.joint_intents.rows[end];
                let limit = row.intent.effective_rotation();
                let rest_t = parents[end].map_or(rig.rest[end], |p| sub(rig.rest[end],rig.rest[p]));
                let delta = sub(pose.t[end],rest_t);
                let coordinates = row.intent.translation.frame_rest_world.map(|a| dot(a,delta));
                let range = row.intent.translation.range;
                ensure!(limit.past(pose.q[end]) <= 1e-5 && (0..3).all(|k| coordinates[k] >= range[k][0]-1e-6 && coordinates[k] <= range[k][1]+1e-6),
                    crate::intent::refusal(row,crate::intent::rotation_path(row),"carried joint exceeds declared local ranges",json!({"hold":op.id,"clip":clip,"time":duration*f as f64/frames as f64,"translation":coordinates,"rotationExcess":limit.past(pose.q[end])}),json!({"range":range,"translationTolerance":1e-6,"rotationExcessMaximum":1e-5})));
            } else {
                let aim = lerp3(point(&hand, grip), goal, w);
                let wrist = h.turn.then(|| quat_slerp(hand.1, turned, w));
                if w >= 1. - 1e-9 { goals[f] = Some(Goal { aim, wrist }); }
                let clip: Vec<Quat> = h.bones.iter().map(|&b| pose.q[b]).collect();
                let start: Vec<Quat> = bend.iter().map(|b| quat_slerp(QID, *b, w)).collect();
                solve(&mut pose, parents, &h.bones, &start, &intents, aim, grip, wrist, length);
                if f == firm { bend = clip.iter().zip(&h.bones).map(|(c, &b)| quat_normalize(quat_mul(quat_conj(*c), pose.q[b]))).collect(); }
            }
        }
        let missed=h.limb.is_some() && retry_neighbors(parents, &h.bones, &intents, &goals, grip, length, looped, quats, trans, scales);
        if looped { super::record::close_local(quats, trans); }
        // A loop it drives closes before the next hold looks for its grip.
        if !rig.links.led_by(&h.bones).is_empty() { rig.links.apply(quats, trans, scales); }
        let baked = keys.iter().filter_map(|&(a, b)| {
            let mut on = (a..=b).filter(|&f| strength(f) >= 1. - 1e-9);
            let first = on.next()?;
            Some([first, on.next_back().unwrap_or(first)].map(|f| round_dp(key * f as f64, 6)))
        }).collect();
        let outcome= Solved { op: i, facing, place, captured_target_gap, from: spots[i], path: std::mem::take(&mut paths[i]), rides: std::mem::take(&mut rides[i]), jump: jumps[i], grip, length, spans, baked };
        if (missed || h.turn && h.limb.is_some()) && h.patch.is_none() && rig.links.led_by(&h.bones).is_empty() {
            // The retry changes only firm keys and consults their immediate
            // neighbors. Sharing a chain at a different time is harmless,
            // but a rival influencing that neighborhood must keep the
            // original solve. Include its rounded anchor and bracket
            // extensions, even where the authored envelope is zero.
            let isolated = rivals.is_empty() || goals.iter().position(Option::is_some).is_some_and(|first| {
                let last = goals.iter().rposition(Option::is_some).unwrap();
                let a = first.saturating_sub(1);
                let b = (last + 1).min(frames);
                !rivals.iter().any(|&j| {
                    let rival = &ops.ops[j];
                    let anchor = ((rival.start / period * frames as f64).round() as usize).min(frames);
                    (a..=b).contains(&anchor)
                        || (a.saturating_sub(1)..=(b + 1).min(frames)).any(|f| {
                            rival.envelope(period * f as f64 / frames as f64, ops.phase) > 0.
                        })
                        || firm_spans(rival, ops.phase, duration).iter().any(|&(s, e)| {
                            let lo = (s / key + 1e-6).floor() as usize;
                            let hi = ((e / key - 1e-6).ceil() as usize).min(frames);
                            lo <= b && hi >= a
                        })
                })
            });
            if isolated {
                if missed {retry_facing_span(rig,h,&outcome,parents,&intents,&goals,duration,period,looped,quats,trans,scales,shapes);}
                repair_turn_midpoints(rig,h,&outcome,parents,&intents,&goals,grip,length,duration,period,shapes,looped,quats,trans,scales);
            }
        }
        solved.push(outcome);
    }
    Ok(solved)
}

/// The bones that place a grip or what it holds. Moving one moves the grip.
pub fn placing(ops: &Compiled, parents: &[Option<usize>], solved: &[Solved]) -> std::collections::BTreeSet<usize> {
    let mut out = std::collections::BTreeSet::new();
    for s in solved {
        let h = ops.ops[s.op].hold.as_ref().unwrap();
        for start in h.to.into_iter().chain(s.rides.iter().copied()).chain(h.bones.last().copied()) {
            let mut b = Some(start);
            while let Some(i) = b { out.insert(i); b = parents[i]; }
        }
    }
    out
}

/// One report row for each hold, measured on the poses that are exported: a
/// later hold or the loop can move what an earlier one settled.
pub fn report(rig: &AnimRig, parents: &[Option<usize>], ops: &Compiled, solved: &[Solved], duration: f64, looped: bool, quats: &[Vec<Quat>], trans: &[Vec<V3>], scales: &[Vec<V3>], shapes: &Shapes, felt: &[Felt]) -> Vec<Value> {
    let period = if ops.phase { 1. } else { duration };
    solved.iter().map(|s| {
        let op = &ops.ops[s.op];
        let h = op.hold.as_ref().unwrap();
        let (off, when, keys, unsure, _, key_off, _) = measure(rig, h, s, parents, duration, period, quats, trans, scales, &under(h, rig, shapes, felt, s.from.as_ref(), quats.len()), false);
        let mut row = json!({"id": op.id, "holds": h.target.as_ref().map(|t|t.name.as_str()).or(h.skin.as_deref()).unwrap_or(h.to.map_or("scene", |b| &rig.names[b])), "start": op.start, "end": op.end,
            "by": &rig.names[*h.bones.last().unwrap()], "keysHeld": keys});
        if ops.phase { row["phase"] = json!(true); }
        if h.patch.is_some() { row["rides"] = json!(s.rides.iter().map(|&b| &rig.names[b]).collect::<Vec<_>>()); }
        if let Some((far, t)) = s.jump {
            row["jumps"] = json!({"by": round_dp(far, 5), "at": round_dp(t / period * duration, 4),
                "reason": "the nearest skin moved farther than the path"});
        }
        if let Some(t) = unsure.filter(|_| h.turn || h.limb.is_none() || h.patch.as_ref().is_some_and(|p| p.gap != 0.)) {
            row["noClearSide"] = json!({"at": round_dp(t, 4), "reason": "skin orientation is indeterminate at this sample; bone orientation was used"});
        }
        let Some(&(firm, _)) = s.spans.first() else {
            row["partial"] = json!(true);
            if h.turn || h.limb.is_none() { row["facingReached"] = Value::Null; row["facingUnmeasured"] = json!("the hold is never at full strength"); }
            row["reached"] = Value::Null;
            row["code"] = json!("motion.holdPartial");
            row["reason"] = json!("the hold is never at full strength, so its grip was not measured");
            return row;
        };
        // For `grip`, which measures the finished clip and takes it out again, and for `follow::grips`.
        let path: Vec<(f64, [(usize, f64); 3])> = match (&s.place, h.patch.is_some()) {
            (_, false) => vec![],
            (Place::Skin(p), _) => vec![(0., p.corners)],
            _ => s.path.iter().map(|p| (p.0 / period * duration, p.1.corners)).collect(),
        };
        // The place on a bone, in its own axes, or in the scene. A slide has one for each key and between.
        let aim: Vec<(f64, V3)> = match s.place {
            _ if h.patch.is_some() || h.target.is_some() => vec![],
            Place::Fixed(p) => vec![(0., p)],
            _ => { let n = 2 * (quats.len() - 1); (0..=n).map(|f| { let t = f as f64 / n as f64; let p = h.at.as_ref().unwrap().at(t * period); (t * duration, h.to.map_or(p, |b| sub(p, rig.rest[b]))) }).collect() }
        };
        row[crate::follow::SKIN] = json!({"length": s.length, "path": path, "from": s.from.map(|p| p.corners), "gap": h.patch.as_ref().map_or(0., |p| p.gap), "aim": aim,
            "to": h.to.map(|b| &rig.names[b]), "spans": s.spans, "own": h.own(rig), "grip": s.grip, "turn": h.turn, "facing": (h.turn || h.limb.is_none()).then_some(s.facing)});
        if let Some(target)=&h.target {row[crate::follow::SKIN]["sceneTarget"]=json!(target);}
        // Seconds, also where the op's own times are phases of a base clip.
        if let Some(gap) = s.captured_target_gap { row["capturedTargetGap"] = json!(round_dp(gap, 6)); }
        row["firmAt"] = json!(round_dp(firm, 6));
        row["firmKeys"] = json!(s.baked);
        row["maxError"] = json!(round_dp(off, 6));
        row["maxErrorOfLength"] = json!(round_dp(off / s.length, 5));
        row["worstAt"] = json!(round_dp(when, 4));
        row["reached"] = json!(off <= OFF * s.length);
        if off > OFF * s.length {
            row["code"] = json!("motion.holdOutOfReach");
            row["allowedError"] = json!(round_dp(OFF * s.length, 6));
            if keys > 0 { row["maxSavedFrameError"] = json!(round_dp(key_off, 6)); }
            let last = looped && when > duration * (1. - 1.01 / (quats.len() - 1) as f64);
            let seam = last && !s.spans.iter().any(|s| s.0 < 1e-9);
            let lap = sub(trans[trans.len()-1][0], trans[0][0]);
            let open = last && h.at.as_ref().is_some_and(|w| w.slides() && w.seam_gap(period, h.loop_delta(lap)) > OFF * s.length);
            row["reason"] = json!(if h.bones.iter().any(|b| rig.links.moves(*b)) { "a native link places a held bar after the hold" }
                else if open { "the clip loops, and the slide does not end where it began" }
                else if seam { "the clip loops, and its first pose does not have this grip" }
                else if keys > 0 && key_off <= OFF * s.length { "the grip reaches within the limit at the saved frames, but misses between them" }
                else { "the measured grip error exceeds the allowance" });
        }
        row
    }).collect()
}

/// Move a limb's carrier `to` its place, and turn the limb so that its foot stays where
/// it was and as flat, or at `want`. Gives how it would have to turn and move from there to be so.
#[allow(clippy::too_many_arguments)]
pub fn keep(rig: &AnimRig, parents: &[Option<usize>], li: usize, bones: &[usize], carrier: usize, to: (Quat, V3), want: Option<(Quat, V3)>, q: &mut Vec<Quat>, t: &mut Vec<V3>, s: &[V3]) -> (Quat, V3) {
    let mut pose = PoseMut { q, t, s };
    let n = bones.len();
    // The last bone is only the tip of the foot. Where there are joints to spare, all of the foot stays.
    let k = end(n);
    let was = want.unwrap_or_else(|| { let w = pose.world(parents, bones[k]); (w.1, w.2) });
    (pose.q[carrier], pose.t[carrier]) = to;
    let length = rig.limbs[li].joints.windows(2).map(|w| len(sub(w[1], w[0]))).sum::<f64>().max(1e-9);
    let intents: Vec<_> = bones[..=k].iter().map(|&b| &rig.joint_intents.rows[b].intent).collect();
    let own: Vec<Quat> = bones.iter().map(|b| pose.q[*b]).collect();
    let along = pose.world(parents, bones[k]);
    let root = pose.world(parents, bones[0]).2;
    let mut stays = |aim: V3, x: f64| {
        for (b, q) in bones.iter().zip(&own) { pose.q[*b] = *q; }
        solve(&mut pose, parents, &bones[..=k], &vec![QID; k + 1], &intents, aim, [0.; 3], Some(quat_slerp(along.1, was.0, x)), length);
        len(sub(pose.world(parents, bones[k]).2, aim)) < 1e-4 * length
    };
    // Out of reach, it gives by the least it can. A solver sent after a place it can't
    // reach wanders, and never the same way on two keys. The nearest it can come is on the
    // way there from the root of the limb. Where its joints keep it off that, it goes as far
    // as it can from where the root would carry it.
    if !stays(was.1, 1.) {
        let (r, whole) = (len(sub(along.2, root)), len(sub(was.1, root)));
        let straight = |x: f64| add(root, scale(sub(was.1, root), lerp(r, whole, x) / whole.max(1e-12)));
        let across = |x: f64| lerp3(along.2, was.1, x);
        let way: &dyn Fn(f64) -> V3 = if whole > r && stays(straight(0.), 0.) { &straight } else { &across };
        let (mut lo, mut hi) = (0., 1.);
        for _ in 0..14 { let x = 0.5 * (lo + hi); if stays(way(x), x) { lo = x } else { hi = x } }
        stays(way(lo), lo);
    }
    let now = pose.world(parents, bones[k]);
    (quat_normalize(quat_mul(was.0, quat_conj(now.1))), sub(was.1, now.2))
}

/// The bones that hold on with a limb's grips.
pub fn gripping(ops: &Compiled, solved: &[Solved]) -> Vec<usize> { solved.iter().filter_map(|s| ops.ops[s.op].hold.as_ref()?.bones.last().copied()).collect() }

/// Which of a limb's bones is held to keep its foot.
pub fn end(bones: usize) -> usize { if bones > 3 { bones - 2 } else { bones - 1 } }

/// Turn a bone to `q` and put its grip at `aim`.
fn carry(pose: &mut PoseMut, parents: &[Option<usize>], bone: usize, q: Quat, aim: V3, grip: V3) {
    let up = parents[bone].map(|p| pose.world(parents, p));
    pose.q[bone] = quat_normalize(quat_mul(quat_conj(up.as_ref().map_or(QID, |u| u.1)), q));
    // Scale moves the grip too, so ask the turned bone where it is.
    let now = pose.world(parents, bone);
    let at = add(now.2, sub(aim, point(&now, grip)));
    pose.t[bone] = up.as_ref().map_or(at, |u| local(u, at));
}

/// A real rotational DOF, not a role- or shape-derived guess. Equality
/// ranges still constrain the pose but have no differential freedom.
pub(super) fn can_turn(intent: &JointIntent) -> bool {
    match intent.effective_rotation() {
        Limit::Hinge { min, max, .. } => max > min + 1e-12,
        Limit::Swing { cone, twist, .. } => cone > 1e-12 || twist[1] > twist[0] + 1e-12,
        Limit::Free => true,
        Limit::Zero | Limit::Fixed => false,
    }
}

/// Axes in the actual local bind frame. A fully mobile swing uses an
/// orthonormal basis; only a constrained swing's instantaneous twist
/// follows its current swung direction. The actual limits are projected
/// independently after the differential solve.
fn axes(intent: &JointIntent, q: Quat) -> Vec<V3> {
    match intent.effective_rotation() {
        Limit::Hinge { axis, .. } if can_turn(intent) => vec![axis],
        Limit::Free => intent.reference_frame().expect("resolved free frame").to_vec(),
        Limit::Swing { axis, cone, twist } => {
            let frame = intent.reference_frame().expect("resolved swing frame");
            if cone > 1e-12 && twist[1] > twist[0] + 1e-12 { return frame.to_vec(); }
            let mut out = if cone > 1e-12 { frame[..2].to_vec() } else { vec![] };
            if twist[1] > twist[0] + 1e-12 { out.push(quat_rotate(q, axis)); }
            out
        }
        _ => vec![],
    }
}

/// Preserve the signed local hinge chart including the authored reference.
/// Fixed/zero joints are never solver variables or rewritten by a bend seed.
fn projected(intent: &JointIntent, q: Quat, prior: Quat) -> Quat {
    let limit = intent.effective_rotation();
    match limit {
        Limit::Zero | Limit::Fixed => prior,
        Limit::Hinge { axis, min, max, .. } => {
            let near = hinge_angle(prior, axis, min, max, None);
            project(&limit, q, hinge_angle(q, axis, min, max, Some(near))).0
        }
        _ => project(&limit, quat_normalize(q), 0.).0,
    }
}

/// Reusable local-chain solve for agent-authored/procedural goals. Uses the
/// same projected constraints as holds, and returns the actual point miss.
#[allow(clippy::too_many_arguments)]
pub(super) fn solve_local(q: &mut Vec<Quat>, t: &mut Vec<V3>, s: &[V3],
    parents: &[Option<usize>], bones: &[usize], start: &[Quat], intents: &[&JointIntent],
    aim: V3, grip: V3, wrist: Option<Quat>, length: f64, prefer_seed:bool, orient_goal:bool) -> (f64,bool) {
    let mut pose = PoseMut { q, t, s };
    let fallback=solve_goals(&mut pose,parents,bones,start,intents,aim,grip,wrist,length,prefer_seed,orient_goal);
    (len(sub(point(&pose.world(parents,*bones.last().unwrap()),grip),aim)),fallback)
}

/// A requested wrist/stay orientation is a real objective, not a terminal
/// quaternion overwrite after a point-only solve. Keep the point-only
/// answer if the second bounded solve cannot retain the point accuracy.
#[allow(clippy::too_many_arguments)]
fn solve(pose:&mut PoseMut,parents:&[Option<usize>],bones:&[usize],start:&[Quat],intents:&[&JointIntent],
    aim:V3,grip:V3,wrist:Option<Quat>,length:f64){
    let _=solve_goals(pose,parents,bones,start,intents,aim,grip,wrist,length,false,wrist.is_some());
}
#[allow(clippy::too_many_arguments)]
fn solve_goals(pose:&mut PoseMut,parents:&[Option<usize>],bones:&[usize],start:&[Quat],intents:&[&JointIntent],
    aim:V3,grip:V3,wrist:Option<Quat>,length:f64,prefer_seed:bool,orient_goal:bool)->bool{
    let original=prefer_seed.then(||bones.iter().map(|&b|pose.q[b]).collect::<Vec<_>>());
    solve_inner(pose,parents,bones,start,intents,aim,grip,wrist,length,prefer_seed,false);
    let end=*bones.last().unwrap();
    let point_gap=|pose:&PoseMut|len(sub(point(&pose.world(parents,end),grip),aim));
    let mut fallback=false;
    if let Some(original)=original{
        let preferred=point_gap(pose);
        if preferred>1e-4*length{
            let saved:Vec<_>=bones.iter().map(|&b|pose.q[b]).collect();
            for (&b,&q) in bones.iter().zip(&original){pose.q[b]=q;}
            solve_inner(pose,parents,bones,&vec![QID;bones.len()],intents,aim,grip,wrist,length,false,false);
            if point_gap(pose)+1e-12*length<preferred {fallback=true;}
            else{for (&b,&q) in bones.iter().zip(&saved){pose.q[b]=q;}}
        }
    }
    if !orient_goal{return fallback;}
    let Some(want)=wrist else{return fallback;};
    let error=|pose:&PoseMut|{
        let w=pose.world(parents,end);
        (len(sub(point(&w,grip),aim)),len(orientation_error(w.1,want)))
    };
    let (gap,angle)=error(pose);
    if angle<=1e-5{return fallback;} // ordinary unconstrained exact wrist path is unchanged
    let saved:Vec<_>=bones.iter().map(|&b|pose.q[b]).collect();
    solve_inner(pose,parents,bones,&vec![QID;bones.len()],intents,aim,grip,wrist,length,false,true);
    let (new_gap,new_angle)=error(pose);
    // Position retains its existing stay accuracy; orientation feasibility
    // is a separate measured residual when a constrained wrist cannot turn.
    if new_gap>gap.max(1e-4*length)||new_angle>=angle {
        for (&b,&q) in bones.iter().zip(&saved){pose.q[b]=q;}
    }
    fallback
}
/// Shortest world angular error as a rotation vector (radians).
fn orientation_error(actual:Quat,wanted:Quat)->V3{
    let q=quat_normalize(quat_mul(actual,quat_conj(wanted)));
    let q=if q[3]<0.{q.map(|v|-v)}else{q};
    let v=[q[0],q[1],q[2]];let n=len(v);
    if n<1e-12{scale(v,2.)}else{scale(v,2.*n.atan2(q[3])/n)}
}
/// Small positive-damped task-space system, only for the requested
/// orientation goal. The original 3D point-only solve stays unchanged.
fn solve_six(mut a:[[f64;6];6],mut b:[f64;6])->[f64;6]{
    for k in 0..6{
        let p=(k..6).max_by(|&i,&j|a[i][k].abs().total_cmp(&a[j][k].abs())).unwrap();
        a.swap(k,p);b.swap(k,p);
        let d=a[k][k];if !d.is_finite()||d.abs()<1e-30{return [0.;6];}
        for j in k..6{a[k][j]/=d;}b[k]/=d;
        for i in 0..6{
            if i==k{continue;}let m=a[i][k];
            for j in k..6{a[i][j]-=m*a[k][j];}b[i]-=m*b[k];
        }
    }
    b
}
/// Damped least squares on the actual parent-local rotations and actual
/// scaled FK. Finite differences include the projected limit and the grip
/// offset (including the wrist's constrained response), not an assumed
/// spherical joint or a world-axis derivative under nonuniform scale.
#[allow(clippy::too_many_arguments)]
fn solve_inner(pose: &mut PoseMut, parents: &[Option<usize>], bones: &[usize], start: &[Quat], intents: &[&JointIntent], aim: V3, grip: V3, wrist: Option<Quat>, length: f64, prefer_seed:bool, orient:bool) {
    solve_inner_mode(pose, parents, bones, start, intents, aim, grip, wrist, length, prefer_seed, orient, false);
}

#[allow(clippy::too_many_arguments)]
fn solve_inner_mode(pose: &mut PoseMut, parents: &[Option<usize>], bones: &[usize], start: &[Quat], intents: &[&JointIntent], aim: V3, grip: V3, wrist: Option<Quat>, length: f64, prefer_seed:bool, orient:bool, explicit_terminal:bool) {
    solve_inner_bounded(pose,parents,bones,start,intents,aim,grip,wrist,length,prefer_seed,orient,explicit_terminal,None);
}

/// A local geodesic cap relative to the current adjacent keys. The current
/// trajectory starts legal and every accepted projected trial must remain
/// inside the actual limit and both neighboring balls.
#[derive(Clone,Copy)]
struct StepBound { before: Option<Quat>, after: Option<Quat>, cap: f64, arc: bool }
impl StepBound {
    fn distance(a:Quat,b:Quat)->f64 {
        gb_rig::joint_limits::quat_angle(quat_normalize(quat_mul(quat_conj(a),b)))
    }
    fn allows(self, intent:&JointIntent, q:Quat)->bool {
        intent.effective_rotation().past(q)<=1e-6 &&
            [self.before,self.after].into_iter().flatten().all(|n|Self::distance(n,q)<=self.cap+1e-6 &&
                (!self.arc || intent.effective_rotation().past(quat_slerp(n,q,0.5))<=1e-6))
    }
    fn project(self,intent:&JointIntent,want:Quat,prior:Quat)->Quat {
        let mut q=projected(intent,want,prior);
        if self.allows(intent,q){return q;}
        // A short alternating projection is only a proposal. The final
        // independent intersection check is mandatory; retain the known
        // legal prior if the approximation does not enter the intersection.
        for _ in 0..3 {
            for n in [self.before,self.after].into_iter().flatten() {
                let d=Self::distance(n,q);
                if d>self.cap {q=quat_slerp(n,q,self.cap/d);}
            }
            q=projected(intent,q,prior);
            if self.allows(intent,q){return q;}
        }
        if self.arc && self.allows(intent,prior) {
            // The known legal starting point lies in the intersection.
            // Find a usable legal part of the proposed step. Never change
            // the authored limit; each tested interpolant must obey it.
            let mut lo=0.;let mut hi=1.;let mut best=prior;
            for _ in 0..12 {
                let mid=(lo+hi)*0.5;
                let trial=projected(intent,quat_slerp(prior,q,mid),prior);
                if self.allows(intent,trial){lo=mid;best=trial;}else{hi=mid;}
            }
            return best;
        }
        prior
    }
}
#[allow(clippy::too_many_arguments)]
fn solve_inner_bounded(pose: &mut PoseMut, parents: &[Option<usize>], bones: &[usize], start: &[Quat], intents: &[&JointIntent], aim: V3, grip: V3, wrist: Option<Quat>, length: f64, prefer_seed:bool, orient:bool, explicit_terminal:bool, bounds:Option<&[StepBound]>) {
    let end = *bones.last().unwrap();
    let n = bones.len();
    let free = if (wrist.is_some() && !explicit_terminal) || (len(grip) < 1e-9 && !orient) { n - 1 } else { n };
    let prior: Vec<_> = bones.iter().map(|&b| pose.q[b]).collect();
    let project_at=|k:usize,q:Quat,p:Quat| {
        if let Some(c)=bounds {c[k].project(intents[k],q,p)} else {projected(intents[k],q,p)}
    };
    let set = |pose: &mut PoseMut, qs: &[Quat]| {
        for (&b, &q) in bones.iter().zip(qs) { pose.q[b] = q; }
        if let Some(want) = wrist.filter(|_| !explicit_terminal) {
            let up = parents[end].map_or(QID, |p| pose.world(parents, p).1);
            let q = quat_mul(quat_conj(up), want);
            pose.q[end] = project_at(n-1,q,prior[n-1]);
        }
        let w=pose.world(parents,end);
        let p=point(&w,grip);
        let r=if orient{scale(orientation_error(w.1,wrist.unwrap()),0.25*length)}else{[0.;3]};
        [p[0],p[1],p[2],r[0],r[1],r[2]]
    };
    let target=[aim[0],aim[1],aim[2],0.,0.,0.];
    let diff=|a:[f64;6],b:[f64;6]|std::array::from_fn::<_,6,_>(|k|a[k]-b[k]);
    let norm6=|v:[f64;6]|v.iter().map(|v|v*v).sum::<f64>().sqrt();
    let gap=|v:[f64;6]|if orient{norm6(diff(target,v))}else{len(sub(aim,[v[0],v[1],v[2]]))};
    let mut qs: Vec<_> = prior.iter().zip(start).enumerate()
        .map(|(k,(&q,&d))| project_at(k,quat_mul(q,d),q)).collect();
    let mut at = set(pose, &qs);
    // Keep the prior as a competing seed, especially where the first firm
    // bend is inappropriate for a later pose.
    if !prefer_seed {
        let unseeded: Vec<_> = prior.iter().enumerate().map(|(k,&q)| project_at(k,q,q)).collect();
        let before = set(pose, &unseeded);
        if gap(before)<gap(at) {
            qs = unseeded;
            at = before;
        }
    }
    let mut nudged = false;
    const H: f64 = 1e-4;
    for _ in 0..100 {
        let mut e = diff(target,at);
        let miss = gap(at);
        if miss < 1e-7 * length { break; }
        if miss > 0.2 * length { e=e.map(|v|v*(0.2*length/miss)); }
        let ways: Vec<_> = (0..free).flat_map(|k| axes(intents[k], qs[k]).into_iter().map(move |a| (k,a))).collect();
        if ways.is_empty() { break; }
        let mut derivatives = Vec::with_capacity(ways.len());
        for &(k, axis) in &ways {
            let mut trial = qs.clone();
            let turn = |d| project_at(k,quat_mul(quat_axis_angle(axis,d),qs[k]),qs[k]);
            trial[k] = turn(H);
            let a = set(pose, &trial);
            trial[k] = turn(-H);
            let b = set(pose, &trial);
            // At a half-turn the shortest log switches sign. For the
            // derivative only, lift nearby samples into the baseline chart;
            // the accepted trial still uses the shortest-angle objective.
            let chart=|mut v:[f64;6]|{
                if orient{
                    let r=[v[3],v[4],v[5]];let base=[at[3],at[4],at[5]];let n=len(r);
                    if n>1e-12 {
                        let other=scale(r,1.-std::f64::consts::TAU*0.25*length/n);
                        if len(sub(other,base))<len(sub(r,base)){v[3..].copy_from_slice(&other);}
                    }
                }
                v
            };
            derivatives.push(diff(chart(a),chart(b)).map(|v|v*(0.5/H)));
        }
        let damp = (miss / length).powi(2) * 0.1 * length * length + 1e-10 * length * length;
        let by:Vec<f64>=if orient{
            let mut m=[[0.;6];6];for (i,row) in m.iter_mut().enumerate(){row[i]=damp;}
            for v in &derivatives{for i in 0..6{for j in 0..6{m[i][j]+=v[i]*v[j];}}}
            let y=solve_six(m,e);
            derivatives.iter().map(|v|v.iter().zip(y).map(|(a,b)|a*b).sum()).collect()
        }else{
            let ds:Vec<V3>=derivatives.iter().map(|v|[v[0],v[1],v[2]]).collect();
            let e=[e[0],e[1],e[2]];
            let mut m = [[damp, 0., 0.], [0., damp, 0.], [0., 0., damp]];
            for v in &ds { for a in 0..3 { for b in 0..3 { m[a][b] += v[a] * v[b]; } } }
            let det = dot(m[0], cross(m[1], m[2]));
            let y = [dot(e, cross(m[1], m[2])) / det, dot(e, cross(m[2], m[0])) / det, dot(e, cross(m[0], m[1])) / det];
            ds.iter().map(|v|dot(*v,y)).collect()
        };
        let largest = by.iter().fold(0f64, |a,b| a.max(b.abs()));
        let ease = (0.5 / largest.max(1e-12)).min(1.);
        let mut accepted = false;
        // Projection can change the unconstrained least-squares step. Keep
        // only a real improvement, rather than oscillating along a limit.
        for j in 0..8 {
            let mut trial = qs.clone();
            let fraction = ease * 0.5f64.powi(j);
            for (&(k,axis), &step) in ways.iter().zip(&by) {
                trial[k] = project_at(k,quat_mul(quat_axis_angle(axis,step*fraction),trial[k]),trial[k]);
            }
            let p = set(pose, &trial);
            if gap(p)<miss - 1e-12*length {
                qs = trial; at = p; accepted = true; break;
            }
        }
        if accepted { continue; }
        // Exactly straight chains can have a zero first-order derivative
        // along their length. Try a small legal bend in the declared axes,
        // never an inferred bend plane, and only keep genuine improvement.
        if !nudged {
            nudged = true;
            let mut best = miss;
            let mut seed = qs.clone();
            for &(k,axis) in &ways {
                for d in [2f64.to_radians(), -2f64.to_radians()] {
                    let mut trial = qs.clone();
                    trial[k] = project_at(k,quat_mul(quat_axis_angle(axis,d),qs[k]),qs[k]);
                    let p = set(pose,&trial);
                    let miss = gap(p);
                    if miss < best - 1e-12*length { best=miss; seed=trial; at=p; }
                }
            }
            if best < miss { qs=seed; continue; }
        }
        break;
    }
    set(pose, &qs);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn periodic_way_requires_matching_full_path_and_uses_only_seam_tangent() {
        let make = |rows: Value, periodic, linear| Way::new(&rows, linear, 1., None, periodic,"/test").unwrap();
        let rows = json!([[0,0,0,0],[0.2,0.2,0.1,0],[0.7,0.2,0.1,0],[1,0.5,0,0]]);
        let mut scene = make(rows.clone(), true, false);
        scene.prepare_seam(1., [0.5,0.,0.], 0.004);
        assert!((scene.seam[0] - 1.).abs() < 1e-12 && scene.seam[1] == 0.);
        let step = 1e-6;
        let before = scale(sub(scene.written(1.), scene.written(1.-step)), 1./step);
        let after = scale(sub(scene.written(step), scene.written(0.)), 1./step);
        assert!(len(sub(before, after)) < 1e-4);
        let old = make(rows.clone(), false, false);
        for i in 2..=7 { let t=i as f64/10.; assert_eq!(scene.written(t),old.written(t)); }
        // The same points in bone/skin space cannot use a scene displacement.
        scene.prepare_seam(1., ZERO, 0.004);
        for i in 0..=100 { let t=i as f64/100.; assert_eq!(scene.written(t),old.written(t)); }
        let mut short = make(json!([[0.1,0,0,0],[0.3,0.2,0,0],[1,0.5,0,0]]), true, false);
        short.prepare_seam(1., [0.5,0.,0.], 0.004);
        assert_eq!(short.seam,ZERO);
        // Explicit ease never gets an implicit seam.
        let mut explicit = make(rows.clone(),false,true);
        explicit.prepare_seam(1.,[0.5,0.,0.], 0.004);assert_eq!(explicit.seam,ZERO);
        // Matching local loop with movement through the restart; a planted
        // join has one zero adjacent secant and must retain exact old output.
        let local = json!([[0,0,0,0],[0.25,0.2,0,0],[0.75,-0.2,0,0],[1,0,0,0]]);
        let mut way = make(local, true, false);
        way.prepare_seam(1., ZERO, 0.004);assert!((way.seam[0]-0.8).abs()<1e-12);
        let planted = json!([[0,0,0,0],[0.6,0,0,0],[0.8,0.1,0,0],[1,0.2,0,0]]);
        let mut way = make(planted.clone(),true,false);
        way.prepare_seam(1.,[0.2,0.,0.], 0.004);assert_eq!(way.seam,ZERO);
        let old=make(planted,false,false);
        for i in 0..=100 {let t=i as f64/100.;assert_eq!(way.written(t),old.written(t));}

        // A physical 1%-of-length tolerance accepts ordinary rounding but
        // leaves even a small *authored* endpoint discrepancy intact.
        let rounded = json!([[0,0,0,0],[0.2,0.2,0,0],[0.7,0.2,0,0],[1,0.500001,0,0]]);
        let mut way=make(rounded,true,false);
        way.prepare_seam(1.,[0.5,0.,0.],0.004);
        assert!(way.seam[0]>0.9);
        assert_eq!(way.written(1.),[0.500001,0.,0.]);
        // Same physical error on a shorter limb is not eligible.
        way.prepare_seam(1.,[0.5,0.,0.],0.0000005);
        assert_eq!(way.seam,ZERO);
        way.prepare_seam(1.,[0.49,0.,0.],0.004);
        assert_eq!(way.seam,ZERO);
    }

    #[test]
    fn full_swing_and_free_use_the_same_orthogonal_solver_basis(){
        let frame=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]];
        let intent=|limit| {
            let mut a=JointIntent::default();
            a.rotation=gb_rig::joint_limits::RotationIntent::Declared{
                source:"test".into(),limit,reference_frame:Some(frame)};
            a
        };
        let pi=std::f64::consts::PI;
        let free=intent(Limit::Free);
        let swing=intent(Limit::Swing{axis:frame[2],cone:pi,twist:[-pi,pi]});
        let cone_only=intent(Limit::Swing{axis:frame[2],cone:pi,twist:[0.,0.]});
        let twist_only=intent(Limit::Swing{axis:frame[2],cone:0.,twist:[-pi,pi]});
        let q=quat_axis_angle(frame[0],0.7);
        assert_eq!(axes(&free,q),axes(&swing,q));
        assert_eq!(axes(&cone_only,q),frame[..2].to_vec());
        assert_eq!(axes(&twist_only,q),vec![quat_rotate(q,frame[2])]);

        // These two declarations span the same feasible rotational space.
        // Compare actual solved point and local pose from a swung posture.
        let parents=[None,Some(0),Some(1)];
        let mut qa=vec![QID,q,QID];let mut qb=qa.clone();
        let mut ta=vec![[0.;3],[0.;3],[0.3,0.,0.]];let mut tb=ta.clone();
        let scales=vec![[1.;3];3];
        let z=JointIntent::default();
        let aim=scale(norm([0.24,0.10,0.14]),0.3);
        let (a,_)=solve_local(&mut qa,&mut ta,&scales,&parents,&[1,2],&[QID;2],&[&free,&z],aim,[0.;3],None,0.3,true,false);
        let (b,_)=solve_local(&mut qb,&mut tb,&scales,&parents,&[1,2],&[QID;2],&[&swing,&z],aim,[0.;3],None,0.3,true,false);
        assert!(a<1e-5&&b<1e-5,"{a} {b}");
        assert!(len(orientation_error(qa[1],qb[1]))<1e-5);
        assert!(swing.effective_rotation().past(qb[1])<1e-6);
    }

    #[test]
    fn requested_wrist_orientation_uses_upstream_declared_axis_without_moving_point(){
        let parents=[None,Some(0),Some(1),Some(2)];
        let mut q=vec![QID;4];let mut t=vec![[0.;3],[0.;3],[0.3,0.,0.],[0.3,0.,0.]];
        let s=vec![[1.;3];4];
        let mut a=JointIntent::default();
        a.rotation=gb_rig::joint_limits::RotationIntent::Declared{source:"test signed hinge".into(),
            limit:Limit::Hinge{axis:[1.,0.,0.],min:-std::f64::consts::PI,max:std::f64::consts::PI,reference:0.},reference_frame:None};
        let zero=JointIntent::default();
        let mut pose=PoseMut{q:&mut q,t:&mut t,s:&s};
        let aim=pose.world(&parents,3).2;
        let want=quat_axis_angle([1.,0.,0.],0.4);
        solve(&mut pose,&parents,&[1,2,3],&[QID;3],&[&a,&zero,&zero],aim,[0.;3],Some(want),0.6);
        let w=pose.world(&parents,3);
        assert!(len(sub(w.2,aim))<1e-7);
        assert!(len(orientation_error(w.1,want))<1e-5);
        assert_eq!(pose.q[2],QID);assert_eq!(pose.q[3],QID);
        assert!(a.effective_rotation().past(pose.q[1])<1e-7);
        pose.q[1]=QID;
        let half=quat_axis_angle([1.,0.,0.],std::f64::consts::PI);
        solve(&mut pose,&parents,&[1,2,3],&[QID;3],&[&a,&zero,&zero],aim,[0.;3],Some(half),0.6);
        let w=pose.world(&parents,3);
        assert!(len(sub(w.2,aim))<1e-7);
        assert!(len(orientation_error(w.1,half))<1e-5);
    }

    /// A body scaled unevenly, with a limb of three bones, and a carried bone.
    fn scaled() -> (Vec<Option<usize>>, Vec<Quat>, Vec<V3>, Vec<V3>) {
        let q = quat_axis_angle(norm([1., 2., 0.5]), 0.4);
        (vec![None, Some(0), Some(1), Some(2), Some(0)], vec![q, QID, q, QID, q],
            vec![[0.1, 0.2, 0.], [0.2, 0., 0.], [0.3, 0., 0.02], [0.3, 0.02, 0.], [0., 0.5, 0.]],
            vec![[1.2, 0.85, 1.1], [1.; 3], [1.05, 1., 0.95], [1.1; 3], [0.8, 1.3, 1.]])
    }

    #[test]
    fn an_off_center_grip_lands_under_an_uneven_scale() {
        let (parents, mut q, mut t, s) = scaled();
        let grip = [0.08, 0.05, -0.03];
        let turned = quat_axis_angle(norm([0., 1., 1.]), 1.);
        let mut pose = PoseMut { q: &mut q, t: &mut t, s: &s };
        let mut free = JointIntent::default();
        free.rotation = gb_rig::joint_limits::RotationIntent::Declared{
            source:"test".into(),limit:Limit::Free,reference_frame:Some([[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]])};
        for (aim, wrist) in [([0.6, 0.4, 0.2], None), ([0.5, 0.3, -0.2], Some(turned))] {
            solve(&mut pose, &parents, &[1, 2, 3], &[QID; 3], &[&free; 3], aim, grip, wrist, 0.7);
            let off = len(sub(point(&pose.world(&parents, 3), grip), aim));
            assert!(off < 1e-5, "{off}");
        }
        assert_eq!(pose.t[2], scaled().2[2], "a limb never stretches to reach");
        carry(&mut pose, &parents, 4, turned, [0.4, 0.1, 0.3], grip);
        let w = pose.world(&parents, 4);
        assert!(len(sub(point(&w, grip), [0.4, 0.1, 0.3])) < 1e-9);
        assert!((0..4).map(|i| w.1[i] * turned[i]).sum::<f64>().abs() > 1. - 1e-9);
    }
}
