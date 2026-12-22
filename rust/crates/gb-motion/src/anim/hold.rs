//! `hold` ops: keep a limb's grip, or a carried bone, on something that moves.
//! They run last, after tracks, other ops and springs, so nothing moves the
//! grip afterward. Lengths never change: what is out of reach is reported.
use super::ops::{bends, Compiled};
use super::rig::AnimRig;
use anyhow::{ensure, Result};
use gb_core::math::*;
use serde_json::{json, Value};

pub struct Hold {
    /// What moves: a limb by its joints, or one bone carried rigidly.
    pub limb: Option<usize>,
    pub bones: Vec<usize>,
    /// The bone held onto. None is the scene.
    pub to: Option<usize>,
    /// The place held, in the rest frame. None keeps the place at the start.
    pub at: Option<V3>,
    /// The gripping point, in the rest frame. None is the last bone's own place.
    pub point: Option<V3>,
    /// Keep the end's direction on the thing held, as it was at the start.
    pub turn: bool,
}

/// A grip further off than this share of the limb's length is reported.
pub const OFF: f64 = 0.01;

/// One frame of the clip.
struct Pose<'a> { q: &'a mut Vec<Quat>, t: &'a mut Vec<V3>, s: &'a [V3] }

impl Pose<'_> {
    /// A bone's axes (with scale), direction and place in the scene.
    fn world(&self, parents: &[Option<usize>], bone: usize) -> ([V3; 3], Quat, V3) {
        let (axes, turn, place) = parents[bone].map_or(([[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]], QID, [0.; 3]), |p| self.world(parents, p));
        let go = |v: V3| add(add(scale(axes[0], v[0]), scale(axes[1], v[1])), scale(axes[2], v[2]));
        let own = [[self.s[bone][0], 0., 0.], [0., self.s[bone][1], 0.], [0., 0., self.s[bone][2]]].map(|v| go(quat_rotate(self.q[bone], v)));
        (own, quat_normalize(quat_mul(turn, self.q[bone])), add(place, go(self.t[bone])))
    }
}

fn point(w: &([V3; 3], Quat, V3), v: V3) -> V3 { add(w.2, add(add(scale(w.0[0], v[0]), scale(w.0[1], v[1])), scale(w.0[2], v[2]))) }

/// The place `p` in the axes of `w`.
fn local(w: &([V3; 3], Quat, V3), p: V3) -> V3 {
    let (d, [x, y, z]) = (sub(p, w.2), w.0);
    let det = dot(x, cross(y, z));
    if det.abs() < 1e-12 { return [0.; 3]; }
    [dot(d, cross(y, z)) / det, dot(d, cross(z, x)) / det, dot(d, cross(x, y)) / det]
}

/// The order to solve holds in: by start, but after any hold they depend on.
fn order(ops: &Compiled, parents: &[Option<usize>]) -> Result<Vec<usize>> {
    let above = |b: Option<usize>| { let mut out = vec![]; let mut b = b; while let Some(i) = b { out.push(i); b = parents[i]; } out };
    let mut left: Vec<usize> = (0..ops.ops.len()).filter(|&i| ops.ops[i].hold.is_some()).collect();
    left.sort_by(|&a, &b| ops.ops[a].start.total_cmp(&ops.ops[b].start));
    let needs = |a: usize, b: usize| {
        let (x, y) = (ops.ops[a].hold.as_ref().unwrap(), ops.ops[b].hold.as_ref().unwrap());
        let reads: Vec<usize> = above(x.to).into_iter().chain(above(parents[x.bones[0]])).collect();
        a != b && y.bones.iter().any(|w| reads.contains(w)) && ops.together(a, b)
    };
    let mut out = vec![];
    while !left.is_empty() {
        let next = left.iter().position(|&a| !left.iter().any(|&b| needs(a, b)));
        ensure!(next.is_some(), "motion.holdCycle: {} hold onto each other; let one of them move freely", left.iter().map(|&i| format!("{:?}", ops.ops[i].id)).collect::<Vec<_>>().join(" and "));
        out.push(left.remove(next.unwrap()));
    }
    Ok(out)
}

/// Solve every hold on the finished clip. Returns one report row for each.
pub fn apply(rig: &AnimRig, parents: &[Option<usize>], ops: &Compiled, duration: f64, looped: bool, quats: &mut [Vec<Quat>], trans: &mut [Vec<V3>], scales: &[Vec<V3>]) -> Result<Vec<Value>> {
    let frames = quats.len() - 1;
    let period = if ops.phase { 1. } else { duration };
    let mut rows = vec![];
    for i in order(ops, parents)? {
        let op = &ops.ops[i];
        let h = op.hold.as_ref().unwrap();
        let end = *h.bones.last().unwrap();
        let grip = h.point.map_or([0.; 3], |p| sub(p, rig.rest[end]));
        // Where it takes hold, from the clip itself.
        let first = ((op.start / period * frames as f64).round() as usize).min(frames);
        let (place, facing) = {
            let pose = Pose { q: &mut quats[first], t: &mut trans[first], s: &scales[first] };
            let (hand, held) = (pose.world(parents, end), h.to.map(|b| pose.world(parents, b)));
            let place = match (h.at, h.to) {
                (Some(at), Some(b)) => sub(at, rig.rest[b]),
                (Some(at), None) => at,
                (None, _) => held.as_ref().map_or(point(&hand, grip), |w| local(w, point(&hand, grip))),
            };
            (place, held.map_or(hand.1, |w| quat_mul(quat_conj(w.1), hand.1)))
        };
        let length = h.limb.map_or(rig.body_len, |li| rig.limbs[li].joints.windows(2).map(|w| len(sub(w[1], w[0]))).sum()).max(1e-9);
        let limits = h.limb.map(|li| bends(rig, li)).unwrap_or_default();
        // A tail or tentacle bends any way it likes unless the recipe says otherwise.
        let hinged = h.limb.is_some_and(|li| ["leg", "arm", "wing", "fin"].contains(&rig.limbs[li].role.as_str()));
        let (mut off, mut when, mut held_for) = (0f64, 0., 0usize);
        // The first firm grip decides how the limb bends. Every other frame
        // starts from that bend, so a limb that could go two ways keeps to one.
        let firm = (0..=frames).map(|k| (first + k) % (frames + 1)).max_by(|&a, &b| {
            let w = |f: usize| op.envelope(period * f as f64 / frames as f64, ops.phase);
            w(a).total_cmp(&w(b)).then(std::cmp::Ordering::Greater)
        }).unwrap_or(first);
        let mut bend: Vec<Quat> = vec![QID; h.bones.len()];
        for f in std::iter::once(firm).chain((0..=frames).filter(|&f| f != firm)) {
            let time = period * f as f64 / frames as f64;
            let w = op.envelope(time, ops.phase);
            if w <= 0. { continue; }
            let mut pose = Pose { q: &mut quats[f], t: &mut trans[f], s: &scales[f] };
            let held = h.to.map(|b| pose.world(parents, b));
            let goal = held.as_ref().map_or(place, |t| point(t, place));
            let turned = held.as_ref().map_or(facing, |t| quat_mul(t.1, facing));
            let hand = pose.world(parents, end);
            if h.limb.is_none() {
                // Carried: it moves with what it is held by, turning about the grip.
                let q = quat_slerp(hand.1, turned, w);
                let at = sub(lerp3(point(&hand, grip), goal, w), quat_rotate(q, grip));
                let up = parents[end].map(|p| pose.world(parents, p));
                pose.t[end] = up.as_ref().map_or(at, |u| local(u, at));
                pose.q[end] = quat_normalize(quat_mul(quat_conj(up.map_or(QID, |u| u.1)), q));
            } else {
                let aim = lerp3(point(&hand, grip), goal, w);
                let wrist = h.turn.then(|| quat_slerp(hand.1, turned, w));
                let clip: Vec<Quat> = h.bones.iter().map(|&b| pose.q[b]).collect();
                let start: Vec<Quat> = bend.iter().map(|b| quat_slerp(QID, *b, w)).collect();
                solve(&mut pose, parents, &h.bones, &start, &limits, hinged, aim, grip, wrist, length);
                if f == firm { bend = clip.iter().zip(&h.bones).map(|(c, &b)| quat_normalize(quat_mul(quat_conj(*c), pose.q[b]))).collect(); }
            }
            if w >= 1. - 1e-9 {
                held_for += 1;
                let miss = len(sub(point(&pose.world(parents, end), grip), goal));
                if miss > off { (off, when) = (miss, time); }
            }
        }
        if looped { quats[frames] = quats[0].clone(); trans[frames] = trans[0].clone(); }
        let mut row = json!({"id": op.id, "holds": h.to.map_or("scene", |b| &rig.names[b]), "start": op.start, "end": op.end,
            "by": &rig.names[end], "firmAt": round_dp(period * firm as f64 / frames as f64, 4), "keysHeld": held_for, "maxError": round_dp(off, 6), "maxErrorOfLength": round_dp(off / length, 5), "worstAt": round_dp(when, 4), "reached": off <= OFF * length});
        if off > OFF * length {
            row["code"] = json!("motion.holdOutOfReach");
            row["reason"] = json!("the grip is beyond the limb's reach or joint limits there; move the body or the thing held closer, or end the hold sooner");
        }
        rows.push(row);
    }
    Ok(rows)
}

/// Turn a limb's joints until its grip is at `aim`, starting from its pose in
/// the clip with each joint turned by `start`. Nothing moves when it is there.
#[allow(clippy::too_many_arguments)]
fn solve(pose: &mut Pose, parents: &[Option<usize>], bones: &[usize], start: &[Quat], limits: &[super::ops::Bend], hinged: bool, aim: V3, grip: V3, wrist: Option<Quat>, length: f64) {
    let n = bones.len();
    let twist = |q: Quat, a: V3| { let r = 2. * (q[0] * a[0] + q[1] * a[1] + q[2] * a[2]).atan2(q[3]).to_degrees(); (r + 180.).rem_euclid(360.) - 180. };
    // A clip already past a limit is not snapped back, but goes no further.
    let limits: Vec<super::ops::Bend> = limits.iter().map(|&(b, axis, rest, range)| {
        let now = axis.map(|a| rest + twist(pose.q[b], a));
        (b, axis, rest, range.zip(now).map(|((lo, hi), now)| (lo.min(now), hi.max(now))))
    }).collect();
    for (&b, q) in bones.iter().zip(start) {
        pose.q[b] = quat_normalize(quat_mul(pose.q[b], *q));
        if let Some(&(_, Some(axis), rest, Some((lo, hi)))) = limits.iter().find(|x| x.0 == b) {
            let now = rest + twist(pose.q[b], axis);
            pose.q[b] = quat_mul(quat_axis_angle(axis, (now.clamp(lo, hi) - now).to_radians()), pose.q[b]);
        }
    }
    let at: Vec<_> = bones.iter().map(|&b| pose.world(parents, b)).collect();
    let mut turn: Vec<Quat> = at.iter().map(|w| w.1).collect();
    let above = parents[bones[0]].map_or(QID, |p| pose.world(parents, p).1);
    let mut joint: Vec<V3> = at.iter().map(|w| w.2).collect();
    joint.push(point(&at[n - 1], grip));
    // With the end's direction set, the last joint is what has to arrive.
    let (goal, tip) = match wrist { Some(q) => (sub(aim, quat_rotate(q, grip)), n - 1), None => (aim, n) };
    let free = if tip == n && len(grip) < 1e-9 { n - 1 } else { tip };
    // Damped least squares: each pass makes the smallest set of turns that
    // brings the grip closer. Starting from the clip's pose, neighbouring
    // frames get neighbouring answers. Solving joint by joint does not: the
    // limb can jump to another pose when one joint meets its limit.
    let rotate = |r: Quat, k: usize, joint: &mut [V3], turn: &mut [Quat]| {
        let o = joint[k];
        for p in joint.iter_mut().skip(k + 1) { *p = add(o, quat_rotate(r, sub(*p, o))); }
        for q in turn.iter_mut().skip(k) { *q = quat_normalize(quat_mul(r, *q)); }
    };
    let mut nudged = false;
    for _ in 0..200 {
        let mut e = sub(goal, joint[tip]);
        let miss = len(e);
        if miss < 1e-7 * length { break; }
        if miss > 0.2 * length { e = scale(e, 0.2 * length / miss); }
        // Every way a joint may turn: any axis, or a hinge within its range.
        let mut ways: Vec<(usize, V3, f64, f64)> = vec![];
        for k in 0..free {
            let up = if k > 0 { turn[k - 1] } else { above };
            match limits.iter().find(|x| x.0 == bones[k] && x.1.is_some() && (hinged || x.3.is_some())) {
                Some(&(_, Some(axis), rest, range)) => {
                    let (mut lo, mut hi) = (f64::NEG_INFINITY, f64::INFINITY);
                    if let Some(range) = range {
                        let now = rest + twist(quat_mul(quat_conj(up), turn[k]), axis);
                        (lo, hi) = ((range.0 - now).min(0.).to_radians(), (range.1 - now).max(0.).to_radians());
                    }
                    ways.push((k, quat_rotate(up, axis), lo, hi));
                }
                _ => for a in 0..3 { let mut v = [0.; 3]; v[a] = 1.; ways.push((k, v, f64::NEG_INFINITY, f64::INFINITY)); }
            }
        }
        // A joint against its limit drops out, and the others make up for it.
        let mut by = vec![0.; ways.len()];
        let damp = (miss / length).powi(2) * 0.1 * length * length + 1e-10 * length * length;
        for _ in 0..=ways.len() {
            let moves: Vec<V3> = ways.iter().map(|w| cross(w.1, sub(joint[tip], joint[w.0]))).collect();
            let mut m = [[damp, 0., 0.], [0., damp, 0.], [0., 0., damp]];
            for v in &moves { for a in 0..3 { for b in 0..3 { m[a][b] += v[a] * v[b]; } } }
            let det = dot(m[0], cross(m[1], m[2]));
            let y = [dot(e, cross(m[1], m[2])) / det, dot(e, cross(m[2], m[0])) / det, dot(e, cross(m[0], m[1])) / det];
            by = moves.iter().map(|v| dot(*v, y)).collect();
            let stuck = |i: usize| (by[i] > 0. && ways[i].3 <= 1e-9) || (by[i] < 0. && ways[i].2 >= -1e-9);
            let Some(i) = (0..ways.len()).find(|&i| stuck(i)) else { break };
            ways.remove(i);
            by.remove(i);
        }
        let largest = by.iter().fold(0f64, |a, b| a.max(b.abs()));
        // A straight limb pushed along its own line has nowhere to start: bend it a little.
        if largest < 1e-9 && !nudged {
            nudged = true;
            for x in &limits {
                let (Some(k), Some(axis)) = (bones.iter().position(|b| *b == x.0), x.1) else { continue };
                let up = if k > 0 { turn[k - 1] } else { above };
                let now = x.2 + twist(quat_mul(quat_conj(up), turn[k]), axis);
                let a = match x.3 { Some((lo, hi)) if hi - now < now - lo => -2f64, _ => 2. };
                rotate(quat_axis_angle(quat_rotate(up, axis), a.to_radians()), k, &mut joint, &mut turn);
            }
            continue;
        }
        if largest < 1e-12 { break; }
        let ease = (0.5 / largest).min(1.);
        for (w, a) in ways.iter().zip(&by).rev() {
            rotate(quat_axis_angle(w.1, (a * ease).clamp(w.2, w.3)), w.0, &mut joint, &mut turn);
        }
    }
    if let Some(q) = wrist { turn[n - 1] = q; }
    for k in 0..n {
        let up = if k > 0 { turn[k - 1] } else { above };
        pose.q[bones[k]] = quat_normalize(quat_mul(quat_conj(up), turn[k]));
    }
}
