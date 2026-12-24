//! `hold` ops: keep a limb's grip, or a carried bone, on something that moves.
//! They run last, after tracks, other ops and springs, so nothing moves the
//! grip afterward. Lengths never change: what is out of reach is reported.
use gb_rig::asset::Felt;
use super::ops::{bends, Compiled};
use super::rig::AnimRig;
use super::skin::{Patch, Posed, Spot};
use anyhow::{ensure, Context, Result};
use gb_core::math::*;
use serde_json::{json, Value};

pub struct Hold {
    /// What moves: a limb by its joints, or one bone carried rigidly.
    pub limb: Option<usize>,
    pub bones: Vec<usize>,
    /// The bone held onto. None is the scene, or the skin.
    pub to: Option<usize>,
    /// `skin` or `skin:PART` as written, and the skin itself once there is one.
    pub skin: Option<String>,
    pub patch: Option<Patch>,
    /// The place held, in the rest frame. None keeps the place at the start.
    pub at: Option<Way>,
    /// The gripping point, in the rest frame. None is the last bone's own place.
    pub point: Option<V3>,
    /// Keep the end's direction on the thing held, as it was at the start.
    pub turn: bool,
}

/// Where a grip is over time: one place, or several it slides between.
pub struct Way { rows: Vec<[f64; 4]>, linear: bool, reshape: Option<gb_rig::cage::Reshape> }

impl Way {
    /// `reshape` is for a place on the creature, which moves with its cages.
    pub fn new(v: &Value, linear: bool, full: f64, reshape: Option<gb_rig::cage::Reshape>) -> Result<Way> {
        if let Ok([x, y, z]) = serde_json::from_value::<V3>(v.clone()) { return Ok(Way { rows: vec![[0., x, y, z]], linear, reshape }); }
        let rows: Vec<[f64; 4]> = serde_json::from_value(v.clone()).ok().filter(|r: &Vec<_>| !r.is_empty())
            .with_context(|| "expected [x, y, z] in rest-frame recipe units, or [[time, x, y, z], ...] to slide")?;
        ensure!(rows.windows(2).all(|w| w[1][0] > w[0][0]), "the times must increase");
        ensure!(rows[0][0] >= 0. && rows[rows.len() - 1][0] <= full + 1e-9, "the times must be within 0..{full}");
        Ok(Way { rows, linear, reshape })
    }

    fn slides(&self) -> bool { self.rows.len() > 1 }

    /// The place at `t`, on the creature as it is now.
    fn at(&self, t: f64) -> V3 { let p = self.written(t); self.reshape.as_ref().map_or(p, |r| r.carry(p)) }

    /// The place as written. It eases out of the first row and into the last, and
    /// passes the others without stopping or going past them.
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
                if k == 0 || k + 1 == r.len() { return 0.; }
                let (x, y) = (slope(k - 1), slope(k));
                if x * y <= 0. { 0. } else { 2. * x * y / (x + y) }
            };
            let (u2, u3) = (u * u, u * u * u);
            (2. * u3 - 3. * u2 + 1.) * a[c] + (u3 - 2. * u2 + u) * h * pass(i - 1) + (3. * u2 - 2. * u3) * b[c] + (u3 - u2) * h * pass(i)
        })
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
    /// The region of what holds.
    fn own<'a>(&self, rig: &'a AnimRig) -> &'a str { self.limb.map_or_else(|| rig.names[*self.bones.last().unwrap()].as_str(), |l| rig.limbs[l].key.as_str()) }

    /// The gripping point, from the last bone. On skin, a leg stands on its sole.
    fn grip(&self, rig: &AnimRig) -> V3 {
        let end = *self.bones.last().unwrap();
        match (self.point, self.limb) {
            (Some(p), _) => sub(p, rig.rest[end]),
            (None, Some(li)) if self.skin.is_some() && rig.limbs[li].role == "leg" => rig.limbs[li].sole_local,
            _ => [0.; 3],
        }
    }

    /// Where the grip belongs at `t`, in the op's own time, and how what it is on has turned.
    /// `path` has the places on the skin already looked up. False when the skin has no clear side there.
    #[allow(clippy::too_many_arguments)]
    fn goal(&self, rig: &AnimRig, place: Place, from: Option<&Spot>, path: &[(f64, Spot)], pose: &PoseMut, parents: &[Option<usize>], t: f64, shapes: &[(usize, f64)]) -> (V3, Quat, bool) {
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
fn order(rig: &AnimRig, ops: &Compiled, parents: &[Option<usize>], rides: &[Vec<usize>]) -> Result<Vec<usize>> {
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
        ensure!(next.is_some(), "motion.holdCycle: {} hold onto each other; let one of them move freely", left.iter().map(|&i| format!("{:?}", ops.ops[i].id)).collect::<Vec<_>>().join(" and "));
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
pub struct Solved { op: usize, place: Place, from: Option<Spot>, path: Vec<(f64, Spot)>, rides: Vec<usize>, jump: Option<(f64, f64)>, grip: V3, length: f64, spans: Vec<(f64, f64)>, baked: Vec<[f64; 2]> }

/// The largest miss of a hold on the clip as it will play, and when: at both
/// ends of each firm span, on every key in it and between the keys.
fn measure(rig: &AnimRig, h: &Hold, s: &Solved, parents: &[Option<usize>], duration: f64, period: f64, quats: &[Vec<Quat>], trans: &[Vec<V3>], scales: &[Vec<V3>], shapes: &Shapes) -> (f64, f64, usize, Option<f64>) {
    let frames = quats.len() - 1;
    let (mut off, mut when, mut keys, mut unsure) = (0f64, 0., 0, None);
    for &(a, b) in &s.spans {
        let mut times = vec![a, b];
        for f in 0..=2 * frames {
            let t = duration * f as f64 / (2 * frames) as f64;
            if t >= a - 1e-9 && t <= b + 1e-9 { times.push(t); keys += usize::from(f % 2 == 0); }
        }
        for t in times {
            let x = (t / duration * frames as f64).clamp(0., frames as f64);
            let k = (x as usize).min(frames.max(1) - 1);
            let (u, n) = (x - k as f64, (k + 1).min(frames));
            let mix = |v: &[Vec<V3>]| -> Vec<V3> { v[k].iter().zip(&v[n]).map(|(p, q)| lerp3(*p, *q, u)).collect() };
            let mut q: Vec<Quat> = quats[k].iter().zip(&quats[n]).map(|(p, q)| quat_slerp(*p, *q, u)).collect();
            let (mut t3, s3) = (mix(trans), mix(scales));
            let pose = PoseMut { q: &mut q, t: &mut t3, s: &s3 };
            let (goal, _, clear) = h.goal(rig, s.place, s.from.as_ref(), &s.path, &pose, parents, t / duration * period, &shapes_at(shapes, x));
            if !clear && unsure.is_none() { unsure = Some(t); }
            let miss = len(sub(point(&pose.world(parents, *h.bones.last().unwrap()), s.grip), goal));
            if miss > off { (off, when) = (miss, t); }
        }
    }
    (off, when, keys, unsure)
}

/// Solve every hold on the finished clip.
pub fn apply(rig: &AnimRig, parents: &[Option<usize>], ops: &Compiled, duration: f64, looped: bool, quats: &mut [Vec<Quat>], trans: &mut [Vec<V3>], scales: &[Vec<V3>], shapes: &Shapes, felt: &[Felt]) -> Result<Vec<Solved>> {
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
    for i in order(rig, ops, parents, &rides)? {
        let op = &ops.ops[i];
        let h = op.hold.as_ref().unwrap();
        let end = *h.bones.last().unwrap();
        let grip = h.grip(rig);
        let shapes = &under(h, rig, shapes, felt, spots[i].as_ref(), frames + 1);
        // Where it takes hold, from the clip itself.
        let first = ((op.start / period * frames as f64).round() as usize).min(frames);
        let (place, facing) = {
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
            (place, quat_mul(quat_conj(held), hand.1))
        };
        let length = h.limb.map_or(rig.body_len, |li| rig.limbs[li].joints.windows(2).map(|w| len(sub(w[1], w[0]))).sum()).max(1e-9);
        let limits = h.limb.map(|li| bends(rig, li)).unwrap_or_default();
        // A tail or tentacle bends any way it likes unless the recipe says otherwise.
        let hinged = h.limb.is_some_and(|li| ["leg", "arm", "wing", "fin"].contains(&rig.limbs[li].role.as_str()));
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
            } else {
                let aim = lerp3(point(&hand, grip), goal, w);
                let wrist = h.turn.then(|| quat_slerp(hand.1, turned, w));
                let clip: Vec<Quat> = h.bones.iter().map(|&b| pose.q[b]).collect();
                let start: Vec<Quat> = bend.iter().map(|b| quat_slerp(QID, *b, w)).collect();
                solve(&mut pose, parents, &h.bones, &start, &limits, hinged, aim, grip, wrist, length);
                if f == firm { bend = clip.iter().zip(&h.bones).map(|(c, &b)| quat_normalize(quat_mul(quat_conj(*c), pose.q[b]))).collect(); }
            }
        }
        if looped { quats[frames] = quats[0].clone(); trans[frames] = trans[0].clone(); }
        // A loop it drives closes before the next hold looks for its grip.
        if !rig.links.led_by(&h.bones).is_empty() { rig.links.apply(quats, trans, scales); }
        let baked = keys.iter().filter_map(|&(a, b)| {
            let mut on = (a..=b).filter(|&f| strength(f) >= 1. - 1e-9);
            let first = on.next()?;
            Some([first, on.next_back().unwrap_or(first)].map(|f| round_dp(key * f as f64, 6)))
        }).collect();
        solved.push(Solved { op: i, place, from: spots[i], path: std::mem::take(&mut paths[i]), rides: std::mem::take(&mut rides[i]), jump: jumps[i], grip, length, spans, baked });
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
        let (off, when, keys, unsure) = measure(rig, h, s, parents, duration, period, quats, trans, scales, &under(h, rig, shapes, felt, s.from.as_ref(), quats.len()));
        let mut row = json!({"id": op.id, "holds": h.skin.as_deref().unwrap_or(h.to.map_or("scene", |b| &rig.names[b])), "start": op.start, "end": op.end,
            "by": &rig.names[*h.bones.last().unwrap()], "keysHeld": keys});
        if ops.phase { row["phase"] = json!(true); }
        if h.patch.is_some() { row["rides"] = json!(s.rides.iter().map(|&b| &rig.names[b]).collect::<Vec<_>>()); }
        if let Some((far, t)) = s.jump {
            row["jumps"] = json!({"by": round_dp(far, 5), "at": round_dp(t / period * duration, 4),
                "reason": "the nearest skin moved far more than the path did, as across a hollow or round an edge; add rows closer to the skin there"});
        }
        if let Some(t) = unsure.filter(|_| h.turn || h.limb.is_none() || h.patch.as_ref().is_some_and(|p| p.gap != 0.)) {
            row["noClearSide"] = json!({"at": round_dp(t, 4), "reason": "the skin there is squeezed flat or turned inside out, so the bones say which way it faces; look at the grip"});
        }
        let Some(&(firm, _)) = s.spans.first() else {
            row["partial"] = json!(true);
            row["reached"] = Value::Null;
            row["code"] = json!("motion.holdPartial");
            row["reason"] = json!("the hold is never at full strength, so its grip was not measured; use weight 1 and a ramp under half its length for a firm grip");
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
            _ if h.patch.is_some() => vec![],
            Place::Fixed(p) => vec![(0., p)],
            _ => { let n = 2 * (quats.len() - 1); (0..=n).map(|f| { let t = f as f64 / n as f64; let p = h.at.as_ref().unwrap().at(t * period); (t * duration, h.to.map_or(p, |b| sub(p, rig.rest[b]))) }).collect() }
        };
        row[crate::follow::SKIN] = json!({"length": s.length, "path": path, "from": s.from.map(|p| p.corners), "gap": h.patch.as_ref().map_or(0., |p| p.gap), "aim": aim,
            "to": h.to.map(|b| &rig.names[b]), "spans": s.spans, "own": h.own(rig), "grip": s.grip, "turn": h.turn});
        // Seconds, also where the op's own times are phases of a base clip.
        row["firmAt"] = json!(round_dp(firm, 6));
        row["firmKeys"] = json!(s.baked);
        row["maxError"] = json!(round_dp(off, 6));
        row["maxErrorOfLength"] = json!(round_dp(off / s.length, 5));
        row["worstAt"] = json!(round_dp(when, 4));
        row["reached"] = json!(off <= OFF * s.length);
        if off > OFF * s.length {
            row["code"] = json!("motion.holdOutOfReach");
            let last = looped && when > duration * (1. - 1.01 / (quats.len() - 1) as f64);
            let seam = last && !s.spans.iter().any(|s| s.0 < 1e-9);
            let open = last && h.at.as_ref().is_some_and(|w| len(sub(w.at(0.), w.at(period))) > OFF * s.length);
            row["reason"] = json!(if h.bones.iter().any(|b| rig.links.moves(*b)) { "it moves a bar that a link places, and the link has the last word; hold or key the bar that drives it" }
                else if open { "the clip loops, and the slide does not end where it began; bring it back, or set \"loop\": false" }
                else if seam { "the clip loops, and its first pose does not have this grip; hold it at the start as well, or let go before the end" }
                else { "the grip is beyond the limb's reach or joint limits there; move the body or the thing held closer, or end the hold sooner" });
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
    let limits: Vec<_> = bends(rig, li).into_iter().filter(|b| bones.contains(&b.0)).collect();
    let hinged = ["leg", "arm", "wing", "fin"].contains(&rig.limbs[li].role.as_str());
    let own: Vec<Quat> = bones.iter().map(|b| pose.q[*b]).collect();
    let along = pose.world(parents, bones[k]);
    let root = pose.world(parents, bones[0]).2;
    let mut stays = |aim: V3, x: f64| {
        for (b, q) in bones.iter().zip(&own) { pose.q[*b] = *q; }
        solve(&mut pose, parents, &bones[..=k], &vec![QID; k + 1], &limits, hinged, aim, [0.; 3], Some(quat_slerp(along.1, was.0, x)), length);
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

/// Turn a limb's joints until its grip is at `aim`, starting from its pose in
/// the clip with each joint turned by `start`. Nothing moves when it is there.
#[allow(clippy::too_many_arguments)]
fn solve(pose: &mut PoseMut, parents: &[Option<usize>], bones: &[usize], start: &[Quat], limits: &[super::ops::Bend], hinged: bool, aim: V3, grip: V3, wrist: Option<Quat>, length: f64) {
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
    let base = parents[bones[0]].map_or(([[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]], QID, [0.; 3]), |p| pose.world(parents, p));
    let above = base.1;
    // The joints and then the grip, where these turns put them, scale included.
    let place = |turn: &[Quat]| -> Vec<V3> {
        let (mut w, mut out) = (base, vec![]);
        for (&b, q) in bones.iter().zip(turn) {
            let own = quat_mul(quat_conj(w.1), *q);
            let go = |v: V3| sub(point(&w, v), w.2);
            let axes = [[pose.s[b][0], 0., 0.], [0., pose.s[b][1], 0.], [0., 0., pose.s[b][2]]].map(|v| go(quat_rotate(own, v)));
            w = (axes, *q, point(&w, pose.t[b]));
            out.push(w.2);
        }
        out.push(point(&w, grip));
        out
    };
    // With the end's direction set, only the joints above it bring the grip in.
    let tip = if let Some(q) = wrist { turn[n - 1] = q; n - 1 } else { n };
    let mut joint = place(&turn);
    let free = if tip == n && len(grip) < 1e-9 { n - 1 } else { tip };
    // Damped least squares: each pass makes the smallest set of turns that
    // brings the grip closer. Starting from the clip's pose, neighbouring
    // frames get neighbouring answers. Solving joint by joint does not: the
    // limb can jump to another pose when one joint meets its limit.
    let rotate = |r: Quat, k: usize, turn: &mut [Quat]| {
        for q in turn[..tip].iter_mut().skip(k) { *q = quat_normalize(quat_mul(r, *q)); }
    };
    let mut nudged = false;
    for _ in 0..200 {
        let mut e = sub(aim, joint[n]);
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
                rotate(quat_axis_angle(quat_rotate(up, axis), a.to_radians()), k, &mut turn);
            }
            joint = place(&turn);
            continue;
        }
        if largest < 1e-12 { break; }
        let ease = (0.5 / largest).min(1.);
        for (w, a) in ways.iter().zip(&by).rev() {
            rotate(quat_axis_angle(w.1, (a * ease).clamp(w.2, w.3)), w.0, &mut turn);
        }
        joint = place(&turn);
    }
    for k in 0..n {
        let up = if k > 0 { turn[k - 1] } else { above };
        pose.q[bones[k]] = quat_normalize(quat_mul(quat_conj(up), turn[k]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        for (aim, wrist) in [([0.6, 0.4, 0.2], None), ([0.5, 0.3, -0.2], Some(turned))] {
            solve(&mut pose, &parents, &[1, 2, 3], &[QID; 3], &[], false, aim, grip, wrist, 0.7);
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
