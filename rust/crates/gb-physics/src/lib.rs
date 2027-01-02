//! Bones that hang on a posed body, as solid pieces with real weight. Rapier solves them; nothing else in
//! Globberator knows of it.
//!
//! The body is moved as its clip says, whatever that costs. What hangs on it is held at each joint by a damped
//! spring that pulls towards the clip's own pose, and by as much steady pull as it takes to hold that pose up while
//! the body stands as it does at rest. So a clip that is still stays as it is, and one that tips or shakes doesn't.
//! Or some pieces are held, and the body hangs from them in its turn.
//! Everything is in kilograms, metres, seconds and radians, with y up.
use gb_core::{diagnostic::Diagnostic, math::*};
use serde_json::{json, Value};
use rapier3d_f64::prelude::*;
use std::f64::consts::{PI, TAU};

mod hang;
pub mod share;
pub mod fluid;

pub const GRAVITY: f64 = 9.81;
/// Steps in a second. Three pieces that swing 13 degrees are then within a fifth of a degree of steps 16 times as short, and
/// twice as many steps halve that.
pub const RATE: f64 = 1920.0;
/// The most pieces, rounds of a loop, seconds of settling, and steps times pieces.
pub const PIECES: usize = 64;
const ROUNDS: usize = 60;
const SETTLE: f64 = 12.0;
const MOST: usize = 12_000_000;
/// The most work where there is anything to hit: for each step, the pieces, the pairs of shapes near each other, and for each pair
/// that pushes as much again as this many of those. That is about 20 seconds, as each takes a third of a microsecond. It is counted
/// and not timed, so the answer is the same everywhere.
const MEETS: usize = if cfg!(test) { 3_000_000 } else { 60_000_000 };
const PUSH: usize = 15;
/// Two rounds of a loop are the same if no piece is turned further than this from one to the other, nor would be in all the rounds
/// to come, and none turns so much faster that it would be off by as much a frame later.
const SAME: f64 = 0.05 * std::f64::consts::PI / 180.0;

/// Something that lies on something else never quite repeats: it slips a little each round, another way each time. That much is
/// still a loop if it has come no further than so many times that in as many rounds.
const NEARLY: f64 = 0.5 * std::f64::consts::PI / 180.0;
const LATELY: usize = 4;

/// One piece, which turns about the joint it hangs on.
#[derive(Clone, Debug)]
pub struct Link {
    /// The piece it hangs on, which comes before it. None hangs on the body.
    pub on: Option<usize>,
    /// Its joint, from the joint of what it hangs on, along the axes that has at rest. It doesn't move there.
    pub joint: V3,
    pub mass: f64,
    /// Where its weight is, from its own joint, and how hard it is to turn about that: xx, yy, zz, xy, yz, zx.
    pub centre: V3,
    pub inertia: [f64; 6],
    /// Swings in a second that the springs give to all that hangs together from the body, without weight. 0 is limp.
    /// The first piece on the body says it for those that hang on it.
    pub freq: f64,
    /// 1 comes to rest without passing it. It is of that swing; quicker ones die sooner.
    pub damping: f64,
    /// The axis of its limits, along the axes it has at rest.
    pub axis: Option<V3>,
    /// It only turns about that, as an elbow does. About the others it stays as the clip has it.
    pub hinge: bool,
}

/// What the clip asks for, at each frame.
#[derive(Clone, Debug, Default)]
pub struct Drive {
    /// For each piece on the body, by its index: the turn and place of the bone that carries it, and for the others nothing.
    pub body: Vec<Vec<(Quat, V3)>>,
    /// The turn of each piece from what it hangs on.
    pub aim: Vec<Vec<Quat>>,
    /// How far each may turn from there.
    pub room: Vec<Vec<Room>>,
    pub fps: f64,
    pub round: bool,
    /// Where one round of a loop takes the body: the next starts from there. It has nothing to say about a clip that plays once.
    pub lap: (Quat, V3),
    /// How fast a clip that plays once is under way as it begins, in metres a second. It was so before, and hangs as that has it.
    pub start: V3,
    /// Pieces that stay where they are put, by the turn and place of their joints at each frame. If there are any, everything hangs on
    /// them, and nothing on the body: its way is then only what the turn of the first piece is told from.
    pub held: Vec<(usize, Vec<(Quat, V3)>)>,
    /// What pushes back. Nothing does unless it is given.
    pub touch: Touch,
    /// Optional frozen, world-space external wrench per interval and selected
    /// rigid piece. Force acts at that piece's COM, moment is about that COM.
    /// A repeating drive must have a repeating world wrench, not a rotated lap.
    pub fluid: Vec<Vec<Wrench>>,
    /// Known upward rest-volume buoyancy for powered gravity compensation,
    /// in the same upright reference as ordinary weight. The force is
    /// already in the fluid trace, so this must never apply another force.
    pub buoyancy: Vec<Buoyancy>,
}

/// Rest-volume force and its centre in the rigid link's rest axes, relative
/// to its joint (not necessarily its mass centre). Force is upward in N.
#[derive(Clone, Copy, Debug, Default)]
pub struct Buoyancy { pub force: f64, pub centre: V3 }

/// A prescribed external force in N and a free moment in Nm about its COM.
#[derive(Clone, Copy, Debug, Default)]
pub struct Wrench { pub force: V3, pub moment: V3 }
impl Wrench {
    pub fn finite(self) -> bool { self.force.iter().chain(&self.moment).all(|x| x.is_finite()) }
    /// Move the reference point of a wrench without changing the represented
    /// force system. 'from' and 'to' are world points in metres.
    pub fn about(self, from: V3, to: V3) -> Self {
        Self { force: self.force, moment: add(self.moment, cross(sub(from, to), self.force)) }
    }
    pub fn plus(self, other: Self) -> Self {
        Self { force: add(self.force, other.force), moment: add(self.moment, other.moment) }
    }
}

/// What a solid shape goes along with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On { Piece(usize), Mover(usize) }

/// A shape without hollows, by its corners, from the joint of what it is on and along the axes that has at rest.
#[derive(Clone, Debug)]
pub struct Solid { pub on: On, pub corners: Vec<V3>,
    /// Whether the floor pushes on it, if it is a piece's. Only one of two shapes for the same skin may say so, or it counts twice.
    pub floor: bool }

/// The most shapes to simulate together.
pub const SOLIDS: usize = 256;

/// The shapes that push back, and which on which.
#[derive(Clone, Debug, Default)]
pub struct Touch {
    /// What the clip moves, however hard anything pushes on it: its turn and place at each frame, along the body's way.
    pub movers: Vec<Vec<(Quat, V3)>>,
    pub solids: Vec<Solid>,
    /// Two solids that push on each other, and how deep they may lie in each other before they do.
    pub pairs: Vec<(usize, usize, f64)>,
    /// When the floor, at height 0, is there: from and to, in seconds of the clip. No time is too short.
    pub ground: Vec<[f64; 2]>,
    /// Room to leave between them. Less than nothing lets them sink in.
    pub gap: f64,
    /// Nothing bounces: Rapier's own bounce leaves a piece on a joint with about half the speed it is asked for.
    pub friction: f64,
}

/// Two solids that met.
#[derive(Clone, Debug)]
pub struct Hit {
    pub a: usize,
    /// None is the floor.
    pub b: Option<usize>,
    /// How hard they pushed on each other from a frame to the next, for each where they did. It is the mean over that time, in
    /// newtons and without friction, so a knock is harder for a moment than this says.
    pub force: Vec<(usize, f64)>,
}
impl Hit {
    pub fn at(&self, frame: usize) -> f64 { self.force.iter().find(|f| f.0 == frame).map_or(0.0, |f| f.1) }
}

/// How deep two solids lie in each other in these poses, or how far apart they are, which is less than nothing. It isn't
/// known how far apart when that is more than `look`.
pub fn depth(a: (&Solid, Quat, V3), b: (&Solid, Quat, V3), look: f64) -> Option<f64> {
    let shape = |s: &Solid| SharedShape::convex_hull(&s.corners.iter().map(|p| vec(*p)).collect::<Vec<_>>());
    let (x, y) = (shape(a.0)?, shape(b.0)?);
    let at = |q: Quat, p: V3| Pose::from_parts(vec(p), rot(q));
    rapier3d_f64::parry::query::contact(&at(a.1, a.2), &*x, &at(b.1, b.2), &*y, look).ok().flatten().map(|c| -c.dist)
}

/// The corners and sides of a shape without hollows round these points, or nothing if they lie flat.
pub fn shell(corners: &[V3]) -> Option<(Vec<V3>, Vec<[u32; 3]>)> {
    if corners.len() < 4 { return None; }
    let points: Vec<_> = corners.iter().map(|p| vec(*p)).collect();
    SharedShape::convex_hull(&points)?;
    rapier3d_f64::parry::transformation::try_convex_hull(&points).ok().map(|(v, t)| (v.into_iter().map(arr).collect(), t))
}

/// The floor's number among the colliders.
const FLOOR: u128 = u128::MAX;
/// How fast two things that lie in each other are pushed apart, in metres a second. Without an end to it they would fly apart.
const PART: f64 = 3.0;

/// Which solids push on each other, and from how deep.
struct Rules { floor: Vec<bool>, deep: std::collections::HashMap<(u128, u128), f64>, gap: f64, deepest: f64 }
impl Rules {
    fn of(&self, a: u128, b: u128) -> Option<f64> { if a == FLOOR || b == FLOOR { self.floor[a.min(b) as usize].then_some(0.0) } else { self.deep.get(&(a.min(b), a.max(b))).copied() } }
}
impl PhysicsHooks for Rules {
    fn filter_contact_pair(&self, c: &PairFilterContext) -> Option<SolverFlags> {
        self.of(c.colliders[c.collider1].user_data, c.colliders[c.collider2].user_data).map(|_| SolverFlags::COMPUTE_RIGID_IMPULSES)
    }
    fn modify_solver_contacts(&self, c: &mut ContactModificationContext) {
        let Some(deep) = self.of(c.colliders[c.collider1].user_data, c.colliders[c.collider2].user_data) else { return };
        if let Some(m) = c.rigid_mut() { for p in m.solver_contacts.iter_mut() { p.dist = (p.dist + deep - self.gap).max(-self.deepest); } }
    }
}

/// How far a piece may turn at a frame.
#[derive(Clone, Copy, Debug)]
pub struct Room {
    /// All in all from the clip's own turn, about any axis.
    pub most: f64,
    /// A hinge's least and most from the clip's own turn.
    pub hinge: [f64; 2],
    /// For what isn't a hinge, from its pose at rest and not from the clip's: how far its axis may lean, and the least and most it may
    /// twist about it.
    pub cone: Option<(f64, [f64; 2])>,
}
impl Room {
    fn between(a: &Room, b: &Room, s: f64) -> Room { let m = |x: f64, y: f64| x + s * (y - x); Room { most: m(a.most, b.most), hinge: [0, 1].map(|k| m(a.hinge[k], b.hinge[k])), cone: match (a.cone, b.cone) { (Some(a), Some(b)) => Some((m(a.0, b.0), [0, 1].map(|k| m(a.1[k], b.1[k])))), (a, b) => a.or(b) } } }
}
impl Default for Room { fn default() -> Self { Room { most: PI, hinge: [-PI, PI], cone: None } } }

/// A turn as a lean of the axis, and before that a twist about it.
fn lean(q: Quat, axis: V3) -> (Quat, f64) {
    let twist = 2.0 * dot([q[0], q[1], q[2]], axis).atan2(q[3]);
    let twist = twist - TAU * (twist / TAU).round();
    (quat_mul(q, quat_axis_angle(axis, -twist)), twist)
}
fn no_more(q: Quat, most: f64) -> Quat { let v = turn_of(q); let a = len(v); if a > most { quat_axis_angle(scale(v, 1.0 / a), most) } else { q } }

/// The nearest turn that keeps to the room. A limit stops a piece within a step or two, and this takes back what is left.
fn keep(l: &Link, r: &Room, aim: Quat, q: Quat) -> Quat {
    let mut q = q;
    if l.hinge {
        let axis = norm(l.axis.unwrap());
        let a = dot(turn_of(quat_mul(quat_conj(aim), q)), axis);
        let to = a.clamp(r.hinge[0].max(-r.most), r.hinge[1].min(r.most));
        return quat_normalize(quat_mul(aim, quat_axis_angle(axis, to)));
    }
    // Each may undo a little of the other.
    for _ in 0..4 {
        if let (Some((cone, [low, high])), Some(axis)) = (r.cone, l.axis) {
            let axis = norm(axis);
            let (off, twist) = lean(q, axis);
            if twist < low || twist > high || len(turn_of(off)) > cone { q = quat_mul(no_more(off, cone), quat_axis_angle(axis, twist.clamp(low, high))); }
        }
        let dev = quat_mul(quat_conj(aim), q);
        if len(turn_of(dev)) > r.most { q = quat_mul(aim, no_more(dev, r.most)); }
    }
    quat_normalize(q)
}

#[derive(Clone, Debug)]
pub struct Swung {
    /// The turn of each piece from what it hangs on, at each frame.
    pub turns: Vec<Vec<Quat>>,
    /// For a clip that plays once, how fast the fastest piece still swung at the end, in radians in a second.
    pub left: f64,
    /// Rounds of a loop until it repeated.
    pub rounds: usize,
    /// The most that a turn was past its room before it was put back, in radians.
    pub over: f64,
    /// Before a clip that plays once: whether it hung still.
    pub still: bool,
    /// The most pull on the body in newtons, with the weight, and when.
    pub pull: (f64, f64),
    /// Signed linear external fluid impulse over the last simulated round, Ns.
    pub fluid_impulse: V3,
    pub hits: Vec<Hit>,
    /// Whether a loop came to repeat by itself. One that is thrown a little otherwise each round is only closed.
    pub settled: bool,
    /// How far apart the last two rounds of a loop were at the most, how much faster anything turned at the end than at the start,
    /// and how much its end was turned to meet its start.
    pub apart: f64,
    pub faster: f64,
    pub closed: f64,
    /// The same as `faster` for how fast the middle of any piece goes, in metres in a second. Only a body that is held can differ.
    pub ahead: f64,
}

fn vec(v: V3) -> Vector { Vector::new(v[0], v[1], v[2]) }
fn arr(v: Vector) -> V3 { [v.x, v.y, v.z] }
fn rot(q: Quat) -> Rotation { Rotation::from_xyzw(q[0], q[1], q[2], q[3]) }
fn quat(q: Rotation) -> Quat { [q.x, q.y, q.z, q.w] }
/// The turn as a vector along its axis, the short way round.
pub fn turn_of(q: Quat) -> V3 {
    let q = if q[3] < 0.0 { q.map(|x| -x) } else { q };
    let s = len([q[0], q[1], q[2]]);
    if s < 1e-12 { scale([q[0], q[1], q[2]], 2.0) } else { scale([q[0], q[1], q[2]], 2.0 * s.atan2(q[3]) / s) }
}
fn apart(a: Quat, b: Quat) -> f64 { len(turn_of(quat_mul(quat_conj(a), b))) }

/// A smooth way through frames, so that a body that speeds up between two pulls evenly and not with a knock at each frame.
/// A clip that plays once goes on at the end as it went.
struct Smooth<'a> { fps: f64, round: bool, n: usize, drive: &'a Drive }
impl Smooth<'_> {
    fn at<const N: usize>(&self, t: f64, get: impl Fn(usize) -> [f64; N], turn: bool) -> [f64; N] {
        let x = t * self.fps;
        let last = self.n - 1;
        let x = if self.round { x.rem_euclid(last as f64) } else { x.clamp(0.0, last as f64) };
        let i = (x.floor() as usize).min(last - 1);
        let u = x - i as f64;
        let (a, mut b) = (get(i), get(i + 1));
        let flip = |v: [f64; N], to: &[f64; N]| if turn && v.iter().zip(to).map(|(x, y)| x * y).sum::<f64>() < 0.0 { v.map(|x| -x) } else { v };
        b = flip(b, &a);
        let before = if i > 0 { Some(flip(get(i - 1), &a)) } else if self.round { Some(flip(get(last - 1), &a)) } else { None };
        let after = if i + 2 <= last { Some(flip(get(i + 2), &b)) } else if self.round { Some(flip(get(1), &b)) } else { None };
        std::array::from_fn(|k| {
            let m0 = before.map_or(0.0, |p| 0.5 * (b[k] - p[k]));
            let m1 = after.map_or(0.0, |q| 0.5 * (q[k] - a[k]));
            let (u2, u3) = (u * u, u * u * u);
            (2.0 * u3 - 3.0 * u2 + 1.0) * a[k] + (u3 - 2.0 * u2 + u) * m0 + (3.0 * u2 - 2.0 * u3) * b[k] + (u3 - u2) * m1
        })
    }
    /// Each round of a loop goes on from where the last one ended.
    fn body(&self, f: &[(Quat, V3)], t: f64) -> (Quat, V3) { self.from(f, t, self.drive.start) }
    /// The same for something that was under way at another speed.
    fn from(&self, f: &[(Quat, V3)], t: f64, start: V3) -> (Quat, V3) {
        let last = self.n - 1;
        if !self.round {
            // With a frame more at either end, so that it comes in and goes out at speed.
            let x = (t * self.fps).clamp(0.0, last as f64);
            let first = |k: usize| f[k.min(last)];
            let get = |k: usize| if k == 0 { (f[0].0, sub(f[0].1, scale(start, 1.0 / self.fps))) } else if k > last + 1 { (f[last].0, add(f[last].1, sub(f[last].1, f[last - 1].1))) } else { first(k - 1) };
            let own = Smooth { fps: 1.0, round: false, n: self.n + 2, drive: self.drive };
            return (quat_normalize(self.at(t, |i| f[i].0, true)), own.at(x + 1.0, |k| get(k).1, false));
        }
        let x = t * self.fps;
        // Along the way as this round has it, with the frame before it and the one after.
        let lap = (x / last as f64).floor();
        let x = x - lap * last as f64;
        let i = (x.floor() as usize).min(last - 1);
        let (lq, lp) = self.drive.lap;
        let on = |b: (Quat, V3)| (quat_mul(lq, b.0), add(lp, quat_rotate(lq, b.1)));
        let back = |b: (Quat, V3)| (quat_mul(quat_conj(lq), b.0), quat_rotate(quat_conj(lq), sub(b.1, lp)));
        let four = [if i > 0 { f[i - 1] } else { back(f[last - 1]) }, f[i], f[i + 1], if i + 2 <= last { f[i + 2] } else { on(f[1]) }];
        let own = Smooth { fps: 1.0, round: false, n: 4, drive: self.drive };
        let u = 1.0 + (x - i as f64);
        let mut b = (quat_normalize(own.at(u, |i| four[i].0, true)), own.at(u, |i| four[i].1, false));
        for _ in 0..lap.max(0.0) as usize { b = on(b); }
        for _ in 0..(-lap).max(0.0) as usize { b = back(b); }
        b
    }
    fn aim(&self, l: usize, t: f64) -> Quat { let f = &self.drive.aim[l]; quat_normalize(self.at(t, |i| f[i], true)) }
    /// Between two frames, for what need not be smooth.
    fn between(&self, t: f64) -> (usize, usize, f64) {
        let last = self.n - 1;
        let x = if self.round { (t * self.fps).rem_euclid(last as f64) } else { (t * self.fps).clamp(0.0, last as f64) };
        let i = (x.floor() as usize).min(last - 1);
        (i, i + 1, x - i as f64)
    }
}

/// Everything that hangs on a piece, itself too, with the body upright: where each joint is and how each is turned.
fn stand(links: &[Link], turns: impl Fn(usize) -> Quat) -> Vec<(Quat, V3)> {
    let mut out: Vec<(Quat, V3)> = vec![];
    for (i, l) in links.iter().enumerate() {
        let (q, p) = l.on.map_or((QID, [0.0; 3]), |o| out[o]);
        out.push((quat_mul(q, turns(i)), add(p, quat_rotate(q, l.joint))));
    }
    out
}
fn below(links: &[Link], top: usize) -> Vec<usize> { (top..links.len()).filter(|i| std::iter::successors(Some(*i), |i| links[*i].on).any(|x| x == top)).collect() }

/// How hard these are to turn together about a joint, at rest, about the axis that is hardest.
fn heft(links: &[Link], joint: usize, set: &[usize]) -> f64 {
    let rest = stand(links, |_| QID);
    let mut m = [[0.0; 3]; 3];
    for &i in set {
        let r = sub(add(rest[i].1, links[i].centre), rest[joint].1);
        let [xx, yy, zz, xy, yz, zx] = links[i].inertia;
        let own = [[xx, xy, zx], [xy, yy, yz], [zx, yz, zz]];
        for a in 0..3 { for b in 0..3 { m[a][b] += own[a][b] + links[i].mass * (if a == b { dot(r, r) } else { 0.0 } - r[a] * r[b]); } }
    }
    let by = |v: V3| [0, 1, 2].map(|a| dot(m[a], v));
    if let Some(h) = links[joint].axis.filter(|_| links[joint].hinge) { let h = norm(h); return dot(h, by(h)); }
    let mut v = norm([1.0, 0.7, 0.4]);
    for _ in 0..60 { v = norm(by(v)); }
    dot(v, by(v))
}

/// Joints that swing together, and what moves as each turns.
type Together = Vec<(usize, Vec<usize>)>;

/// Everything that hangs on a piece, itself too, as far as the next one that is held.
fn free(links: &[Link], held: &[bool], top: usize) -> Vec<usize> {
    (top..links.len()).filter(|i| std::iter::successors(Some(*i), |i| links[*i].on).take_while(|x| *x == top || !held[*x]).any(|x| x == top)).collect()
}

/// What swings together. Each piece hangs on what holds it, so where the body hangs from a hand, the arm carries the body and not
/// the hand. A body with several hands hangs from each in turn, and what a joint needs is the mean of that.
fn groups(links: &[Link], held: &[bool]) -> Vec<Together> {
    let mut out = vec![];
    let hangs = held.iter().any(|h| *h);
    for top in 0..links.len() {
        if held[top] || links[top].on.is_some_and(|o| !held[o]) { continue; }
        let all = free(links, held, top);
        if links[top].on.is_some() || !hangs { out.push(all.iter().map(|&j| (j, free(links, held, j))).collect()); continue; }
        for g in (0..links.len()).filter(|g| held[*g] && links[*g].on.is_some_and(|o| all.contains(&o))) {
            let mut one: Together = all.iter().filter(|j| **j != top).map(|&j| {
                let own = free(links, held, j);
                let on_the_way = std::iter::successors(links[g].on, |i| links[*i].on).any(|x| x == j);
                (j, if on_the_way { all.iter().copied().filter(|i| !own.contains(i)).collect() } else { own })
            }).collect();
            one.push((g, all.clone()));
            out.push(one);
        }
    }
    out
}

/// How stiff each joint's spring is, so that what hangs from each root swings at a radian in a second. It goes by the weight
/// below a joint and how far off that is, so a jerk bends every joint about as much, and a thin tip doesn't flick by itself.
/// Springs in a row are softer together than any of them is alone, so they are weighed together.
fn springs(links: &[Link], tree: &Together) -> Vec<f64> {
    let rest = stand(links, |_| QID);
    let share: Vec<f64> = tree.iter().map(|(j, set)| set.iter().map(|&i| links[i].mass * len(sub(add(rest[i].1, links[i].centre), rest[*j].1))).sum::<f64>().max(1e-12)).collect();
    // Every way that a joint may turn, and how hard each is to turn together with each other.
    let ways: Vec<(usize, V3)> = tree.iter().enumerate().flat_map(|(k, (j, _))| match links[*j].axis { Some(a) if links[*j].hinge => vec![(k, norm(a))], _ => vec![(k, [1.0, 0.0, 0.0]), (k, [0.0, 1.0, 0.0]), (k, [0.0, 0.0, 1.0])] }).collect();
    let mass: Vec<Vec<f64>> = ways.iter().map(|(a, u)| ways.iter().map(|(b, v)| tree[*a].1.iter().filter(|i| tree[*b].1.contains(i)).map(|&i| {
        let c = add(rest[i].1, links[i].centre);
        let [xx, yy, zz, xy, yz, zx] = links[i].inertia;
        let turned = [xx * v[0] + xy * v[1] + zx * v[2], xy * v[0] + yy * v[1] + yz * v[2], zx * v[0] + yz * v[1] + zz * v[2]];
        dot(*u, turned) + links[i].mass * dot(cross(*u, sub(c, rest[tree[*a].0].1)), cross(*v, sub(c, rest[tree[*b].0].1)))
    }).sum()).collect()).collect();
    // The slowest swing: the largest of mass over stiffness.
    let mut x: Vec<f64> = (0..ways.len()).map(|k| 1.0 + 0.1 * k as f64).collect();
    let mut slow = 1.0;
    for _ in 0..500 {
        let y: Vec<f64> = mass.iter().zip(&ways).map(|(row, w)| row.iter().zip(&x).map(|(m, x)| m * x).sum::<f64>() / share[w.0]).collect();
        slow = y.iter().map(|y| y * y).sum::<f64>().sqrt();
        x = y.into_iter().map(|y| y / slow).collect();
    }
    share.into_iter().map(|s| s * slow).collect()
}

/// For each joint: the stiffness that swings at a radian in a second, how hard it is to turn, and how fast its own weight swings it.
fn loads(links: &[Link], held: &[bool]) -> Vec<[f64; 3]> {
    let rest = stand(links, |_| QID);
    let mut out = vec![([0.0; 3], 0usize); links.len()];
    for g in groups(links, held) {
        for ((j, set), one) in g.iter().zip(springs(links, &g)) {
            let turns = heft(links, *j, set);
            let m: f64 = set.iter().map(|x| links[*x].mass).sum();
            let c = scale(set.iter().fold([0.0; 3], |s, x| add(s, scale(sub(add(rest[*x].1, links[*x].centre), rest[*j].1), links[*x].mass))), 1.0 / m);
            let (sum, many) = &mut out[*j];
            for (s, x) in sum.iter_mut().zip([one, turns, (m * GRAVITY * len(c) / turns).sqrt()]) { *s += x; }
            *many += 1;
        }
    }
    // Several hands share the body.
    let hands = |j: usize| if held[j] { let top = |j: usize| std::iter::successors(links[j].on, |i| if held[*i] { None } else { links[*i].on }).last(); (0..links.len()).filter(|g| held[*g] && top(*g) == top(j)).count() } else { 1 };
    out.into_iter().enumerate().map(|(j, (sum, many))| { let k = (many * hands(j)).max(1) as f64; [sum[0] / k, sum[1] / k, if many > 0 { sum[2] / many as f64 } else { 0.0 }] }).collect()
}

/// The moment of effective weight of all that hangs on each joint, in
/// the axes of what it hangs on, with the body upright. A powered tracker
/// counters known gravity and rest-volume buoyancy alike, but never drag.
/// Different mass and volume centres retain their force couple.
fn weight(links: &[Link], turns: impl Fn(usize) -> Quat, buoyancy: &[Buoyancy]) -> Vec<V3> {
    let at = stand(links, turns);
    (0..links.len()).map(|j| {
        let t = below(links, j).into_iter().fold([0.0; 3], |t, i| {
            let r = sub(add(at[i].1, quat_rotate(at[i].0, links[i].centre)), at[j].1);
            let gravity = add(t, cross(r, [0.0, -GRAVITY * links[i].mass, 0.0]));
            if let Some(b) = buoyancy.get(i).filter(|b| b.force != 0.0) {
                let volume = sub(add(at[i].1, quat_rotate(at[i].0, b.centre)), at[j].1);
                add(gravity, cross(volume, [0.0, b.force, 0.0]))
            } else { gravity } // exact ordinary path, including density zero
        });
        quat_rotate(quat_conj(links[j].on.map_or(QID, |o| at[o].0)), t)
    }).collect()
}

/// The spring's stiffness and damping at each joint, and what holds it from twisting. One that is limp is damped as if by its own
/// weight's swing. It bends freely, but flesh and rope don't spin about their own length, and if they did a loop would never repeat.
fn firmness(links: &[Link], held: &[bool]) -> Vec<(f64, f64, f64)> {
    loads(links, held).into_iter().enumerate().map(|(i, [one, heft, hang])| {
        let l = &links[std::iter::successors(Some(i), |i| links[*i].on).last().unwrap()];
        let own = TAU * l.freq;
        (one * own * own, 2.0 * l.damping * if own > 0.0 { one * own } else { heft * hang }, if own > 0.0 { 0.0 } else { heft * hang * hang })
    }).collect()
}

fn refusal(code: &'static str, path: &str, message: impl Into<String>, received: Value, allowed: Value) -> Diagnostic {
    Diagnostic::error(code, "swing", path, message, Some(received), allowed)
}

fn unsettled(rounds: usize, gap: (f64, f64), hits: bool, fps: f64) -> Diagnostic {
    refusal("physics.unsettled", "/drive/round",
        format!("after {rounds} rounds the simulation did not converge: rotation difference {:.3} degrees, angular velocity difference {:.3} degrees per second", gap.0.to_degrees(), gap.1.to_degrees()),
        json!({"rounds":rounds,"rotationDegrees":gap.0.to_degrees(),"angularVelocityDegreesPerSecond":gap.1.to_degrees(),"contact":hits}),
        json!({"type":"object","description":"Repeating simulation: rotation and angular velocity must converge (contact convergence permits a separate bound)","x-noContactRotationDegrees":SAME.to_degrees(),"x-noContactAngularVelocityDegreesPerSecond":(SAME*fps).to_degrees()}))
}

/// Very little is left between the ends of a loop. It is shared out along the way, and the answer is the most that was.
fn close(out: &mut [Vec<Quat>]) -> f64 {
    let frames = out.len() - 1;
    let mut closed = 0f64;
    for i in 0..out[0].len() {
        let gap = turn_of(quat_mul(out[0][i], quat_conj(out[frames][i])));
        closed = closed.max(len(gap));
        for (f, o) in out.iter_mut().enumerate() { let by = scale(gap, f as f64 / frames as f64); let a = len(by); if a > 1e-12 { o[i] = quat_normalize(quat_mul(quat_axis_angle(scale(by, 1.0 / a), a), o[i])); } }
    }
    closed
}

/// Put every turn back in its room. The answer is the most that one was past it.
fn kept(links: &[Link], drive: &Drive, out: &mut [Vec<Quat>]) -> f64 {
    let mut over = 0f64;
    for (f, o) in out.iter_mut().enumerate() { for (i, q) in o.iter_mut().enumerate() { let to = keep(&links[i], &drive.room[i][f], drive.aim[i][f], *q); over = over.max(apart(*q, to)); *q = to; } }
    over
}

/// Let the pieces swing. The answer is the turns at the frames that were given.
pub fn swing(links: &[Link], drive: &Drive, rate: f64) -> Result<Swung, Diagnostic> {
    let n = drive.aim.first().map_or(0, Vec::len);
    if n < 2 || drive.aim.len() != links.len() { return Err(refusal("physics.aimFrames","/drive/aim","at least two frames and one aim track per piece are required",json!({"frames":n,"tracks":drive.aim.len()}),json!({"type":"object","properties":{"frames":{"type":"integer","minimum":2},"tracks":{"const":links.len()}}}))); }
    if !drive.held.is_empty() && (!drive.fluid.is_empty() || !drive.buoyancy.is_empty()) { return Err(refusal("physics.heldFluid","/drive/held","held and fluid drives cannot be combined",json!({"held":drive.held.len(),"fluidIntervals":drive.fluid.len(),"buoyancyPieces":drive.buoyancy.len()}),json!({"anyOf":[{"properties":{"held":{"const":0}}},{"properties":{"fluidIntervals":{"const":0},"buoyancyPieces":{"const":0}}}]}))); }
    if !drive.held.is_empty() { return hang::hang(links, drive, rate); }
    let per = (rate / drive.fps).ceil().max(1.0) as usize;
    let h = 1.0 / (drive.fps * per as f64);
    let frames = n - 1;
    let has_fluid = !drive.fluid.is_empty();
    if !drive.buoyancy.is_empty() && (!has_fluid || drive.buoyancy.len() != links.len() ||
        drive.buoyancy.iter().any(|b| !b.force.is_finite() || b.force < 0.0 || b.centre.iter().any(|x|!x.is_finite()))) {
        return Err(refusal("physics.buoyancy","/drive/buoyancy","buoyancy compensation requires a fluid trace and one nonnegative finite force and finite centre per piece",json!({"fluidIntervals":drive.fluid.len(),"buoyancyPieces":drive.buoyancy.len(),"firstInvalidPiece":drive.buoyancy.iter().position(|b|!b.force.is_finite()||b.force<0.0||b.centre.iter().any(|v|!v.is_finite()))}),json!({"type":"object","properties":{"fluidIntervals":{"minimum":1},"buoyancyPieces":{"const":links.len()},"firstInvalidPiece":{"const":null}},"description":"Each piece has nonnegative finite force and finite centre"})));
    }
    if has_fluid {
        if drive.fluid.len() != frames || drive.fluid.iter().any(|row| row.len() != links.len() || row.iter().any(|w| !w.finite())) {
            return Err(refusal("physics.fluidWrenches","/drive/fluid","fluid drive needs one finite COM wrench per piece per interval",json!({"intervals":drive.fluid.len(),"invalidInterval":drive.fluid.iter().position(|row|row.len()!=links.len()||row.iter().any(|w|!w.finite()))}),json!({"type":"object","properties":{"intervals":{"const":frames},"invalidInterval":{"const":null}},"description":format!("Each interval contains {} finite wrenches",links.len())})));
        }
        if drive.round && apart(drive.lap.0, QID) > 1e-6 {
            return Err(refusal("physics.fluidRotatingLap","/drive/lap/0","fluid drive needs a repeating world orientation",json!(apart(drive.lap.0,QID)),json!({"type":"number","maximum":1e-6,"description":"Angular difference from identity, radians"})));
        }
    }
    if drive.touch.solids.len() > SOLIDS { return Err(refusal("physics.solidBudget","/drive/touch/solids","solid count exceeds simulation limit",json!(drive.touch.solids.len()),json!({"type":"integer","maximum":SOLIDS}))); }
    if links.len() > PIECES { return Err(refusal("physics.pieceBudget","/links","piece count exceeds simulation limit",json!(links.len()),json!({"type":"integer","maximum":PIECES}))); }
    // What comes before the clip counts too.
    let before = if drive.round { 0 } else { (SETTLE / h) as usize };
    // A solid takes about as long as a piece.
    let work = |rounds: usize| (before + rounds * frames * per) * (links.len() + drive.touch.solids.len());
    let estimated_work = work(if drive.round { 4 } else { 1 });
    if estimated_work > MOST { return Err(refusal("physics.workBudget","/drive","estimated simulation work exceeds limit",json!({"estimatedWork":estimated_work,"seconds":frames as f64/drive.fps,"pieces":links.len(),"solids":drive.touch.solids.len()}),json!({"type":"object","properties":{"estimatedWork":{"type":"integer","maximum":MOST}}}))); }
    let way = Smooth { fps: drive.fps, round: drive.round, n, drive };
    // What holds the clip's pose against effective weight while the body
    // stands upright. Actual buoyancy is already applied through the fluid
    // wrench; here it changes only the motor's counter-torque.
    let holds: Vec<Vec<V3>> = (0..n).map(|f| weight(links, |i| drive.aim[i][f], &drive.buoyancy)).collect();
    let firm = firmness(links, &vec![false; links.len()]);
    let axes: Vec<Quat> = links.iter().map(|l| l.axis.map_or(QID, |a| quat_from_unit_vectors([1.0, 0.0, 0.0], norm(a)))).collect();

    let mut w = PhysicsWorld::new();
    w.gravity = Vector::new(0.0, -GRAVITY, 0.0);
    w.integration_parameters.dt = h;
    // The most a joint may turn from the clip goes round with the clip, and a fast wing turns quicker than the 3 radians in a second
    // that Rapier puts right at most. A limit that lags lets the piece far past it.
    w.integration_parameters.normalized_max_corrective_velocity = 1e4;
    // Rapier only looks for contacts this near. Room to keep has to be seen before it is gone.
    w.integration_parameters.normalized_prediction_distance += drive.touch.gap.max(0.0);
    let mut at: Vec<(Quat, V3)> = vec![];
    let (mut body, mut piece, mut joint, mut stops) = (vec![], vec![], vec![], vec![]);
    for (i, l) in links.iter().enumerate() {
        let carrier = if l.on.is_none() { way.body(&drive.body[i], 0.0) } else { at[l.on.unwrap()] };
        let q = quat_mul(carrier.0, way.aim(i, 0.0));
        let p = add(carrier.1, quat_rotate(carrier.0, l.joint));
        at.push((q, p));
        let [xx, yy, zz, xy, yz, zx] = l.inertia;
        let inertia = Matrix::from_cols(vec([xx, xy, zx]), vec([xy, yy, yz]), vec([zx, yz, zz]));
        let pose = Pose::from_parts(vec(p), rot(q));
        let b = w.insert_body(RigidBodyBuilder::dynamic().pose(pose).can_sleep(false).gyroscopic_forces_enabled(true).additional_mass_properties(MassProperties::with_inertia_matrix(vec(l.centre), l.mass, inertia)));
        body.push(l.on.is_none().then(|| w.insert_body(RigidBodyBuilder::kinematic_position_based().pose(Pose::from_parts(vec(carrier.1), rot(carrier.0))))));
        let mut j = SphericalJointBuilder::new().build().data;
        for a in [JointAxis::AngX, JointAxis::AngY, JointAxis::AngZ] { j.set_motor_model(a, MotorModel::ForceBased); }
        if l.hinge { j.lock_axes(JointAxesMask::ANG_Y | JointAxesMask::ANG_Z); }
        let on = l.on.map_or_else(|| body[i].unwrap(), |o| piece[o]);
        joint.push(w.insert_impulse_joint(on, b, j));
        // Limits have joints of their own that hold nothing else, each turned at every step so that the angle it reads is the one that
        // is limited: how far it is from the clip in all, how far its axis leans, and the twist about that. Limits on three fixed
        // axes would let it lean further between them.
        let any = |f: fn(&Room) -> bool| drive.room[i].iter().any(f);
        let mut stop = |on_it: bool| on_it.then(|| w.insert_impulse_joint(on, b, GenericJointBuilder::new(JointAxesMask::empty()).build()));
        stops.push([stop(!l.hinge && any(|r| r.most < PI)), stop(!l.hinge && l.axis.is_some() && any(|r| r.cone.is_some())), stop(!l.hinge && l.axis.is_some() && any(|r| r.cone.is_some())), stop(!l.hinge && firm[i].2 > 0.0 && len(l.centre) > 1e-9)]);
        piece.push(b);
    }
    let touch = &drive.touch;
    let mover: Vec<_> = touch.movers.iter().map(|m| { let (q, p) = way.body(m, 0.0); w.insert_body(RigidBodyBuilder::kinematic_position_based().pose(Pose::from_parts(vec(p), rot(q)))) }).collect();
    let pushes = |c: ColliderBuilder, id: u128| c.density(0.0).friction(touch.friction).restitution(0.0).active_hooks(ActiveHooks::FILTER_CONTACT_PAIRS | ActiveHooks::MODIFY_SOLVER_CONTACTS)
        .active_collision_types(ActiveCollisionTypes::all()).user_data(id);
    for (k, s) in touch.solids.iter().enumerate() {
        let c = ColliderBuilder::convex_hull(&s.corners.iter().map(|p| vec(*p)).collect::<Vec<_>>()).ok_or_else(|| refusal("physics.degenerateSolid", &format!("/solids/{k}/corners"), "a solid needs four corners that do not lie in a plane", json!({"count":s.corners.len()}), json!({"type":"array","minItems":4,"nonCoplanar":true})))?;
        w.insert_collider(pushes(c, k as u128), Some(match s.on { On::Piece(i) => piece[i], On::Mover(m) => mover[m] }));
    }
    let floor = (!touch.ground.is_empty()).then(|| w.insert_collider(pushes(ColliderBuilder::new(SharedShape::halfspace(Vector::Y)), FLOOR), None));
    let rules = Rules { floor: touch.solids.iter().map(|s| s.floor && matches!(s.on, On::Piece(_))).collect(), deep: touch.pairs.iter().map(|(a, b, d)| ((*a.min(b) as u128, *a.max(b) as u128), *d)).collect(), gap: touch.gap, deepest: PART * h };
    let look = |w: &PhysicsWorld| -> Vec<Quat> {
        links.iter().enumerate().map(|(i, l)| {
            let on = l.on.map_or_else(|| body[i].unwrap(), |o| piece[o]);
            quat_normalize(quat_mul(quat_conj(quat(*w.bodies[on].rotation())), quat(*w.bodies[piece[i]].rotation())))
        }).collect()
    };
    // The way from one direction to another, for a joint whose x axis is to lie along it.
    let along = |v: V3| if len(v) < 1e-9 { QID } else { quat_from_unit_vectors([1.0, 0.0, 0.0], norm(v)) };
    // One step, to time t of the clip.
    let step = |w: &mut PhysicsWorld, t: f64, moving: bool, on: V3| {
        let (f0, f1, s) = way.between(t);
        let now = look(w);
        for (i, l) in links.iter().enumerate() {
            if let Some(b) = body[i] { let (q, p) = way.body(&drive.body[i], t); w.bodies[b].set_next_kinematic_position(Pose::from_parts(vec(add(p, on)), rot(q))); }
            let aim = way.aim(i, t);
            let frame = quat_mul(aim, axes[i]);
            // As fast as the clip itself turns it, along the joint's own axes.
            let turning = if moving { quat_rotate(quat_conj(frame), scale(turn_of(quat_mul(aim, quat_conj(way.aim(i, t - h)))), 1.0 / h)) } else { [0.0; 3] };
            let j = &mut w.impulse_joints.get_mut(joint[i], true).unwrap().data;
            j.set_local_frame1(Pose::from_parts(vec(l.joint), rot(frame)));
            j.set_local_frame2(Pose::from_parts(vec([0.0; 3]), rot(axes[i])));
            for (a, axis) in [JointAxis::AngX, JointAxis::AngY, JointAxis::AngZ].into_iter().enumerate().take(if l.hinge { 1 } else { 3 }) {
                // Without a spring or damping there is no motor: Rapier takes one of no strength for one that never gives.
                if firm[i].0 + firm[i].1 > 0.0 { j.set_motor(axis, 0.0, turning[a], firm[i].0, firm[i].1); }
            }
            let room = Room::between(&drive.room[i][f0], &drive.room[i][f1], s);
            // A limit that is a whole turn is none, so one that was set before doesn't stay.
            if l.hinge { j.set_limits(JointAxis::AngX, [room.hinge[0].max(-room.most), room.hinge[1].min(room.most)]); }
            let set = |w: &mut PhysicsWorld, at: Option<ImpulseJointHandle>, one: Quat, other: Quat, [low, high]: [f64; 2]| if let Some(at) = at {
                let j = &mut w.impulse_joints.get_mut(at, true).unwrap().data;
                j.set_local_frame1(Pose::from_parts(vec(l.joint), rot(one)));
                j.set_local_frame2(Pose::from_parts(vec([0.0; 3]), rot(other)));
                j.set_limits(JointAxis::AngX, [low, high]);
            };
            let dev = quat_mul(quat_conj(aim), now[i]);
            let e = along(turn_of(dev));
            set(w, stops[i][0], quat_mul(aim, e), e, [-room.most, room.most]);
            if let Some(at) = stops[i][3] {
                let long = norm(l.centre);
                let x = along(long);
                set(w, Some(at), quat_mul(aim, quat_mul(lean(dev, long).0, x)), x, [-PI, PI]);
                let j = &mut w.impulse_joints.get_mut(at, true).unwrap().data;
                j.set_motor_model(JointAxis::AngX, MotorModel::ForceBased);
                j.set_motor(JointAxis::AngX, 0.0, 0.0, firm[i].2, 0.0);
            }
            if let Some(axis) = l.axis.filter(|_| stops[i][1].is_some()) {
                let axis = norm(axis);
                let (cone, twist) = room.cone.unwrap_or((PI, [-PI, PI]));
                let (off, by) = lean(now[i], axis);
                let e = along(turn_of(off));
                set(w, stops[i][1], e, quat_mul(quat_axis_angle(axis, -by), e), [-cone, cone]);
                let x = along(axis);
                set(w, stops[i][2], quat_mul(off, x), x, twist);
            }
        }
        let mut impulse = [0.0; 3];
        for b in &piece {
            w.bodies[*b].reset_torques(false);
            if has_fluid { w.bodies[*b].reset_forces(false); }
        }
        if has_fluid {
            // Midstep chooses an interval, not an averaged or peak wrench.
            // Freeze the initial load during pre-settling. The caller has
            // already verified the effective forces are periodic for a lap.
            let clock = if moving { ((t - 0.5 * h) * drive.fps).max(0.0) } else { 0.0 };
            let f = if drive.round { clock.floor() as usize % frames } else { (clock.floor() as usize).min(frames - 1) };
            for (b, load) in piece.iter().zip(&drive.fluid[f]) {
                w.bodies[*b].add_force(vec(load.force), true);
                w.bodies[*b].add_torque(vec(load.moment), true);
                impulse = add(impulse, scale(load.force, h));
            }
        }
        for (i, l) in links.iter().enumerate() {
            if l.freq <= 0.0 { continue; }
            let hold = scale(add(scale(holds[f0][i], 1.0 - s), scale(holds[f1][i], s)), -1.0);
            let on = l.on.map_or_else(|| body[i].unwrap(), |o| piece[o]);
            let pull = quat_rotate(quat(*w.bodies[on].rotation()), hold);
            w.bodies[piece[i]].add_torque(vec(pull), true);
            if l.on.is_some() { w.bodies[on].add_torque(vec(scale(pull, -1.0)), true); }
        }
        for (m, b) in touch.movers.iter().zip(&mover) { let (q, p) = way.body(m, t); w.bodies[*b].set_next_kinematic_position(Pose::from_parts(vec(add(p, on)), rot(q))); }
        if let Some(c) = floor {
            // Any part of this step will do. A loop's end is its beginning.
            let d = frames as f64 / drive.fps;
            let to = if drive.round && t > 0.0 { let x = t % d; if x < 0.5 * h { d } else { x } } else { t };
            let on = touch.ground.iter().any(|g| g[0] < to + 1e-9 && g[1] > to - h + 1e-9);
            if w.colliders[c].is_enabled() != on { w.colliders[c].set_enabled(on); }
        }
        w.step_with_events(&rules, &());
        impulse
    };
    // What pushed on what in the last step: along the normal, and all of it on the pieces from outside.
    let pushed = |w: &PhysicsWorld, by: &mut std::collections::BTreeMap<(u128, u128), f64>, out: &mut V3| {
        if touch.solids.is_empty() { return; }
        for p in w.narrow_phase.contact_pairs() {
            let (a, b) = (w.colliders[p.collider1].user_data, w.colliders[p.collider2].user_data);
            // Only the points that were solved: one that Rapier has dropped keeps the push it had last, and its own total counts that.
            // The points of a contact share one friction, which it keeps for the last part of the step only.
            let (mut much, mut push) = (0.0, [0.0; 3]);
            for m in p.solver_manifolds() {
                let solved = |k: usize| m.data.solver_contacts.iter().any(|c| c.contact_indices()[0] as usize == k);
                let on: f64 = m.points.iter().enumerate().filter(|(k, _)| solved(*k)).map(|(_, c)| c.data.impulse).sum();
                if on <= 0.0 { continue; }
                much += on;
                let rubs = (0..m.points.len()).find(|k| solved(*k)).map_or([0.0; 3], |k| arr(m.points[k].data.warmstart_tangent_world));
                push = add(push, add(scale(arr(m.data.normal), on), scale(rubs, w.integration_parameters.num_solver_iterations as f64)));
            }
            if much <= 0.0 { continue; }
            *by.entry((a.min(b), a.max(b))).or_default() += much;
            let own = |x: u128| x != FLOOR && matches!(touch.solids[x as usize].on, On::Piece(_));
            if own(a) == own(b) { continue; }
            // Rapier's normal goes from the first to the second.
            *out = add(*out, scale(push, if own(b) { 1.0 } else { -1.0 }));
        }
    };
    // How fast each turns on what it hangs on, along the axes of that.
    let speeds = |w: &PhysicsWorld| -> Vec<V3> {
        links.iter().enumerate().map(|(i, l)| {
            let on = &w.bodies[l.on.map_or_else(|| body[i].unwrap(), |o| piece[o])];
            quat_rotate(quat_conj(quat(*on.rotation())), sub(arr(w.bodies[piece[i]].angvel()), arr(on.angvel())))
        }).collect()
    };
    let sum = |w: &PhysicsWorld| piece.iter().fold([0.0; 3], |s, b| { let b = &w.bodies[*b]; add(s, scale(arr(b.velocity_at_point(b.center_of_mass())), b.mass())) });
    let whole: f64 = links.iter().map(|l| l.mass).sum();

    // The work of a step, which counts from the first one that settles it.
    let busy = |w: &PhysicsWorld| if touch.solids.is_empty() { 0 } else { links.len() + w.narrow_phase.contact_pairs().map(|p| if p.has_any_active_contact() { PUSH } else { 1 }).sum::<usize>() };
    let mut spent = 0usize;
    let (mut still, mut went) = (true, [0.0; 3]);
    if !drive.round {
        // It first hangs still, on a body that is under way already.
        let along = scale(if has_fluid { drive.start } else { [drive.start[0], 0.0, drive.start[2]] }, h);
        let most = (SETTLE / h) as usize;
        still = false;
        // By its pose: what Rapier says of its speed never quite reaches nothing under a steady pull.
        let mut then = look(&w);
        for k in 1..most {
            went = scale(along, k as f64);
            step(&mut w, 0.0, false, went);
            spent += busy(&w);
            if spent > MEETS {
                return Err(refusal("physics.contactBudget","/drive/touch","contact work budget exceeded before clip start",json!({"work":spent,"stage":"settling","seconds":k as f64*h,"pieces":links.len(),"solids":touch.solids.len()}),json!({"type":"object","properties":{"work":{"type":"integer","maximum":MEETS}}})));
            }
            if k % 64 == 0 { let now = look(&w); still = then.iter().zip(&now).all(|(a, b)| apart(*a, *b) < 1e-5); then = now; if still { break; } }
        }
    }
    let (mut rounds, mut left, mut pull, mut done) = (1, 0.0, (0.0, 0.0), !drive.round);
    // From one round to the next: how far apart at the worst frame, and how much faster at the start.
    let (mut settled, mut closed) = (false, 0f64);
    let (mut apart_was, mut gap) = (f64::INFINITY, (0.0, 0.0));
    let mut lately = std::collections::VecDeque::new();
    let mut out = vec![];
    let mut hits: std::collections::BTreeMap<(u128, u128), Vec<(usize, f64)>> = Default::default();
    let mut fluid_impulse = [0.0; 3];
    for k in 0..if drive.round { ROUNDS } else { 1 } {
        if k > 3 && work(k + 1) > MOST { break; }
        rounds = k + 1;
        out = vec![look(&w)];
        pull = (0.0, 0.0);
        hits.clear();
        fluid_impulse = [0.0; 3];
        let (mut had, began) = (sum(&w), speeds(&w));
        for f in 0..frames {
            let (mut by, mut from) = (Default::default(), [0.0; 3]);
            for s in 0..per {
                let fluid = step(&mut w, (k * frames) as f64 / drive.fps + (f as f64 + (s + 1) as f64 / per as f64) / drive.fps, true, went);
                fluid_impulse = add(fluid_impulse, fluid);
                from = add(from, fluid); // external, not carrier effort
                pushed(&w, &mut by, &mut from); spent += busy(&w);
            }
            if spent > MEETS {
                return Err(refusal("physics.contactBudget","/drive/touch","contact work budget exceeded during clip",json!({"work":spent,"stage":"clip","seconds":(k*frames+f+1) as f64/drive.fps,"pieces":links.len(),"solids":touch.solids.len(),"rounds":k}),json!({"type":"object","properties":{"work":{"type":"integer","maximum":MEETS}}})));
            }
            for (p, much) in by { hits.entry(p).or_default().push((f, much * drive.fps)); }
            out.push(look(&w));
            // What moves it, less what its weight and what it touches do.
            let now = sum(&w);
            let force = len(add(scale(sub(sub(now, had), from), drive.fps), [0.0, GRAVITY * whole, 0.0]));
            if force > pull.0 { pull = (force, (f as f64 + 0.5) / drive.fps); }
            had = now;
            if out[f + 1].iter().flatten().any(|x| !x.is_finite()) { return Err(refusal("physics.nonfinite","/drive","simulation did not stay finite",json!({"frame":f+1,"round":k}),json!({"description":"Finite simulated rotations"}))); }
        }
        if !drive.round {
            let dev = |i: usize, f: usize| quat_mul(quat_conj(drive.aim[i][f]), out[f][i]);
            left = (0..links.len()).map(|i| apart(dev(i, frames - 1), dev(i, frames)) * drive.fps).fold(0.0, f64::max);
            break;
        }
        let far = lately.front().map_or(f64::INFINITY, |l: &Vec<Vec<Quat>>| l.iter().flatten().zip(out.iter().flatten()).map(|(a, b)| apart(*a, *b)).fold(0.0, f64::max));
        // If each round takes off the same share, this is all that is still to come.
        let share = far / apart_was;
        let rest = if far == 0.0 { 0.0 } else if share < 1.0 { far * share / (1.0 - share) } else { f64::INFINITY };
        let faster = began.iter().zip(speeds(&w)).map(|(a, b)| len(sub(*a, b))).fold(0.0, f64::max);
        gap = (far.min(PI), faster);
        if far < SAME && rest < SAME && faster < SAME * drive.fps { (done, settled) = (true, true); break; }
        lately.push_front(out.clone());
        let slips = |l: &Vec<Vec<Quat>>| l.iter().flatten().zip(out.iter().flatten()).map(|(a, b)| apart(*a, *b)).fold(0.0, f64::max);
        if !hits.is_empty() && lately.len() > LATELY && faster < NEARLY * drive.fps && far < NEARLY && lately.iter().all(|l| slips(l) < LATELY as f64 * NEARLY) { done = true; break; }
        lately.truncate(LATELY);
        apart_was = far;
    }
    if !done { return Err(unsettled(rounds, gap, !hits.is_empty(), drive.fps)); }
    if drive.round { closed = close(&mut out); }
    let over = kept(links, drive, &mut out);
    Ok(Swung { turns: (0..links.len()).map(|i| out.iter().map(|o| o[i]).collect()).collect(), left, rounds, over, still, pull, fluid_impulse, settled, apart: gap.0, faster: gap.1, closed, ahead: 0.0,
        hits: hits.into_iter().map(|((a, b), force)| Hit { a: a as usize, b: (b != FLOOR).then_some(b as usize), force }).collect() })
}

#[cfg(test)]
mod tests;
