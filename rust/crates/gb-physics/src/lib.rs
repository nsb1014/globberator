//! Bones that hang on a posed body, as solid pieces with real weight. Rapier solves them; nothing else in
//! Globberator knows of it.
//!
//! The body is moved as its clip says, whatever that costs. What hangs on it is held at each joint by a damped
//! spring that pulls towards the clip's own pose, and by as much steady pull as it takes to hold that pose up while
//! the body stands as it does at rest. So a clip that is still stays as it is, and one that tips or shakes doesn't.
//! Everything is in kilograms, metres, seconds and radians, with y up.
use gb_core::math::*;
use rapier3d_f64::prelude::*;

pub const GRAVITY: f64 = 9.81;
/// Steps in a second. Three pieces that swing 13 degrees are then within a fifth of a degree of steps 16 times as short, and
/// twice as many steps halve that.
pub const RATE: f64 = 1920.0;
/// The most rounds of a loop, seconds of settling, and steps times pieces.
const ROUNDS: usize = 60;
const SETTLE: f64 = 12.0;
const MOST: usize = 12_000_000;
/// Two rounds of a loop are the same if no piece is turned further than this from one to the other.
const SAME: f64 = 0.05 * std::f64::consts::PI / 180.0;

/// One piece, which turns about the joint it hangs on.
#[derive(Clone, Debug)]
pub struct Link {
    /// The piece it hangs on, which comes before it. None hangs on the body.
    pub on: Option<usize>,
    /// Its joint, from the joint of what it hangs on, along the axes that has at rest.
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
    /// The first of its joint's own three axes, along the axes it has at rest.
    pub axis: Option<V3>,
    /// It only turns about that one, as an elbow does. About the others it stays as the clip has it.
    pub hinge: bool,
}

/// What the clip asks for, at each frame.
#[derive(Clone, Debug, Default)]
pub struct Drive {
    /// For each piece on the body, by its index: the turn and place of the bone that carries it, and for the others nothing.
    pub body: Vec<Vec<(Quat, V3)>>,
    /// The turn of each piece from what it hangs on.
    pub aim: Vec<Vec<Quat>>,
    /// How far each may turn from there about its own three axes, least and most.
    pub room: Vec<Vec<[[f64; 2]; 3]>>,
    pub fps: f64,
    pub round: bool,
}

#[derive(Clone, Debug)]
pub struct Swung {
    /// The turn of each piece from what it hangs on, at each frame.
    pub turns: Vec<Vec<Quat>>,
    /// How far the end of a loop was from its start, in radians, before it was closed. For a clip that plays once, how fast
    /// the fastest piece still swung at the end, in radians in a second.
    pub left: f64,
    /// Rounds of a loop until it repeated, or none if it never did.
    pub rounds: Option<usize>,
    /// Before a clip that plays once: whether it hung still.
    pub still: bool,
    /// The most pull on the body in newtons, with the weight, and when.
    pub pull: (f64, f64),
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
/// It is still before a clip that plays once, and after it.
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
    fn body(&self, l: usize, t: f64) -> (Quat, V3) {
        let f = &self.drive.body[l];
        (quat_normalize(self.at(t, |i| f[i].0, true)), self.at(t, |i| f[i].1, false))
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

/// How hard each piece and all below it is to turn about its joint, at rest, about the axis that is hardest.
pub fn heft(links: &[Link]) -> Vec<f64> {
    let rest = stand(links, |_| QID);
    (0..links.len()).map(|j| {
        let mut m = [[0.0; 3]; 3];
        for i in below(links, j) {
            let r = sub(add(rest[i].1, links[i].centre), rest[j].1);
            let [xx, yy, zz, xy, yz, zx] = links[i].inertia;
            let own = [[xx, xy, zx], [xy, yy, yz], [zx, yz, zz]];
            for a in 0..3 { for b in 0..3 { m[a][b] += own[a][b] + links[i].mass * (if a == b { dot(r, r) } else { 0.0 } - r[a] * r[b]); } }
        }
        let by = |v: V3| [0, 1, 2].map(|a| dot(m[a], v));
        if let Some(h) = links[j].axis.filter(|_| links[j].hinge) { let h = norm(h); return dot(h, by(h)); }
        let mut v = norm([1.0, 0.7, 0.4]);
        for _ in 0..60 { v = norm(by(v)); }
        dot(v, by(v))
    }).collect()
}

/// How stiff each joint's spring is, so that what hangs from each root swings at a radian in a second. It goes by the weight
/// below a joint and how far off that is, so a jerk bends every joint about as much, and a thin tip doesn't flick by itself.
/// Springs in a row are softer together than any of them is alone, so they are weighed together.
fn springs(links: &[Link]) -> Vec<f64> {
    let rest = stand(links, |_| QID);
    let mut out: Vec<f64> = (0..links.len()).map(|j| below(links, j).into_iter().map(|i| links[i].mass * len(sub(add(rest[i].1, links[i].centre), rest[j].1))).sum::<f64>().max(1e-12)).collect();
    let share = out.clone();
    for top in (0..links.len()).filter(|i| links[*i].on.is_none()) {
        let tree = below(links, top);
        // Every way that a joint may turn, and how hard each is to turn together with each other.
        let ways: Vec<(usize, V3)> = tree.iter().flat_map(|&j| match links[j].axis { Some(a) if links[j].hinge => vec![(j, norm(a))], _ => vec![(j, [1.0, 0.0, 0.0]), (j, [0.0, 1.0, 0.0]), (j, [0.0, 0.0, 1.0])] }).collect();
        let under: Vec<Vec<usize>> = tree.iter().map(|&j| below(links, j)).collect();
        let place = |j: usize| tree.iter().position(|x| *x == j).unwrap();
        let mass: Vec<Vec<f64>> = ways.iter().map(|(a, u)| ways.iter().map(|(b, v)| under[place(*a)].iter().filter(|i| under[place(*b)].contains(i)).map(|&i| {
            let c = add(rest[i].1, links[i].centre);
            let [xx, yy, zz, xy, yz, zx] = links[i].inertia;
            let turned = [xx * v[0] + xy * v[1] + zx * v[2], xy * v[0] + yy * v[1] + yz * v[2], zx * v[0] + yz * v[1] + zz * v[2]];
            dot(*u, turned) + links[i].mass * dot(cross(*u, sub(c, rest[*a].1)), cross(*v, sub(c, rest[*b].1)))
        }).sum()).collect()).collect();
        // The slowest swing: the largest of mass over stiffness.
        let mut x: Vec<f64> = (0..ways.len()).map(|k| 1.0 + 0.1 * k as f64).collect();
        let mut slow = 1.0;
        for _ in 0..500 {
            let y: Vec<f64> = mass.iter().zip(&ways).map(|(row, w)| row.iter().zip(&x).map(|(m, x)| m * x).sum::<f64>() / share[w.0]).collect();
            slow = y.iter().map(|y| y * y).sum::<f64>().sqrt();
            x = y.into_iter().map(|y| y / slow).collect();
        }
        for j in tree { out[j] *= slow; }
    }
    out
}

/// The pull of the weight of all that hangs on each joint, in the axes of what it hangs on.
fn weight(links: &[Link], turns: impl Fn(usize) -> Quat) -> Vec<V3> {
    let at = stand(links, turns);
    (0..links.len()).map(|j| {
        let t = below(links, j).into_iter().fold([0.0; 3], |t, i| {
            let r = sub(add(at[i].1, quat_rotate(at[i].0, links[i].centre)), at[j].1);
            add(t, cross(r, [0.0, -GRAVITY * links[i].mass, 0.0]))
        });
        quat_rotate(quat_conj(links[j].on.map_or(QID, |o| at[o].0)), t)
    }).collect()
}

/// Let the pieces swing. The answer is the turns at the frames that were given.
pub fn swing(links: &[Link], drive: &Drive, rate: f64) -> Result<Swung, String> {
    let n = drive.aim.first().map_or(0, Vec::len);
    if n < 2 || drive.aim.len() != links.len() { return Err("it needs at least two frames".into()); }
    let per = (rate / drive.fps).ceil().max(1.0) as usize;
    let h = 1.0 / (drive.fps * per as f64);
    let frames = n - 1;
    let work = |rounds: usize| rounds * frames * per * links.len();
    if work(4) > MOST { return Err(format!("{} s with {} pieces is too long to simulate. Use a shorter clip or fewer bones", round_dp(frames as f64 / drive.fps, 1), links.len())); }
    let way = Smooth { fps: drive.fps, round: drive.round, n, drive };
    let heft = heft(links);
    // What holds the clip's pose up while the body stands upright.
    let holds: Vec<Vec<V3>> = (0..n).map(|f| weight(links, |i| drive.aim[i][f])).collect();
    // The spring's stiffness and damping at each joint. One that is limp is damped as if by its own weight's swing.
    let firm: Vec<(f64, f64)> = springs(links).into_iter().enumerate().map(|(i, one)| {
        let l = &links[std::iter::successors(Some(i), |i| links[*i].on).last().unwrap()];
        let own = std::f64::consts::TAU * l.freq;
        let hang = { let b = below(links, i); let rest = stand(links, |_| QID); let m: f64 = b.iter().map(|x| links[*x].mass).sum(); let c = scale(b.iter().fold([0.0; 3], |s, x| add(s, scale(sub(add(rest[*x].1, links[*x].centre), rest[i].1), links[*x].mass))), 1.0 / m); (m * GRAVITY * len(c) / heft[i]).sqrt() };
        (one * own * own, 2.0 * l.damping * if own > 0.0 { one * own } else { heft[i] * hang })
    }).collect();
    let axes: Vec<Quat> = links.iter().map(|l| l.axis.map_or(QID, |a| quat_from_unit_vectors([1.0, 0.0, 0.0], norm(a)))).collect();

    let mut w = PhysicsWorld::new();
    w.gravity = Vector::new(0.0, -GRAVITY, 0.0);
    w.integration_parameters.dt = h;
    let mut at: Vec<(Quat, V3)> = vec![];
    let (mut body, mut piece, mut joint) = (vec![], vec![], vec![]);
    for (i, l) in links.iter().enumerate() {
        let carrier = if l.on.is_none() { way.body(i, 0.0) } else { at[l.on.unwrap()] };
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
        joint.push(w.insert_impulse_joint(l.on.map_or_else(|| body[i].unwrap(), |o| piece[o]), b, j));
        piece.push(b);
    }
    // One step, to time t of the clip.
    let step = |w: &mut PhysicsWorld, t: f64, moving: bool| {
        let (f0, f1, s) = way.between(t);
        for (i, l) in links.iter().enumerate() {
            if let Some(b) = body[i] { let (q, p) = way.body(i, t); w.bodies[b].set_next_kinematic_position(Pose::from_parts(vec(p), rot(q))); }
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
                let [low, high] = [0, 1].map(|k| drive.room[i][f0][a][k] + s * (drive.room[i][f1][a][k] - drive.room[i][f0][a][k]));
                if low > -3.1 || high < 3.1 { j.set_limits(axis, [low.min(0.0), high.max(0.0)]); }
            }
        }
        for b in &piece { w.bodies[*b].reset_torques(false); }
        for (i, l) in links.iter().enumerate() {
            if l.freq <= 0.0 { continue; }
            let hold = scale(add(scale(holds[f0][i], 1.0 - s), scale(holds[f1][i], s)), -1.0);
            let on = l.on.map_or_else(|| body[i].unwrap(), |o| piece[o]);
            let pull = quat_rotate(quat(*w.bodies[on].rotation()), hold);
            w.bodies[piece[i]].add_torque(vec(pull), true);
            if l.on.is_some() { w.bodies[on].add_torque(vec(scale(pull, -1.0)), true); }
        }
        w.step();
    };
    let look = |w: &PhysicsWorld| -> Vec<Quat> {
        links.iter().enumerate().map(|(i, l)| {
            let on = l.on.map_or_else(|| body[i].unwrap(), |o| piece[o]);
            quat_normalize(quat_mul(quat_conj(quat(*w.bodies[on].rotation())), quat(*w.bodies[piece[i]].rotation())))
        }).collect()
    };
    let sum = |w: &PhysicsWorld| piece.iter().fold([0.0; 3], |s, b| { let b = &w.bodies[*b]; add(s, scale(arr(b.velocity_at_point(b.center_of_mass())), b.mass())) });
    let whole: f64 = links.iter().map(|l| l.mass).sum();

    let mut still = true;
    if !drive.round {
        // It first hangs still.
        let most = (SETTLE / h) as usize;
        still = false;
        // By its pose: what Rapier says of its speed never quite reaches nothing under a steady pull.
        let mut then = look(&w);
        for k in 1..most {
            step(&mut w, 0.0, false);
            if k % 64 == 0 { let now = look(&w); still = then.iter().zip(&now).all(|(a, b)| apart(*a, *b) < 1e-5); then = now; if still { break; } }
        }
    }
    let mut last: Option<Vec<Vec<Quat>>> = None;
    let (mut rounds, mut left, mut pull) = (None, 0.0, (0.0, 0.0));
    let mut out = vec![];
    for k in 0..if drive.round { ROUNDS } else { 1 } {
        if k > 3 && work(k + 1) > MOST { break; }
        out = vec![look(&w)];
        pull = (0.0, 0.0);
        let mut had = sum(&w);
        for f in 0..frames {
            for s in 0..per { step(&mut w, (f as f64 + (s + 1) as f64 / per as f64) / drive.fps, true); }
            out.push(look(&w));
            // What moves it, less what its weight does.
            let now = sum(&w);
            let force = len(add(scale(sub(now, had), drive.fps), [0.0, GRAVITY * whole, 0.0]));
            if force > pull.0 { pull = (force, (f as f64 + 0.5) / drive.fps); }
            had = now;
            if out[f + 1].iter().flatten().any(|x| !x.is_finite()) { return Err("it did not stay finite".into()); }
        }
        if !drive.round {
            let dev = |i: usize, f: usize| quat_mul(quat_conj(drive.aim[i][f]), out[f][i]);
            left = (0..links.len()).map(|i| apart(dev(i, frames - 1), dev(i, frames)) * drive.fps).fold(0.0, f64::max);
            break;
        }
        left = (0..links.len()).map(|i| apart(out[0][i], out[frames][i])).fold(0.0, f64::max);
        if last.as_ref().is_some_and(|l| l.iter().zip(&out).all(|(a, b)| a.iter().zip(b).all(|(a, b)| apart(*a, *b) < SAME))) { rounds = Some(k + 1); break; }
        last = Some(out.clone());
    }
    if drive.round {
        // What little is left is shared out along the way.
        for i in 0..links.len() {
            let gap = turn_of(quat_mul(out[0][i], quat_conj(out[frames][i])));
            for (f, o) in out.iter_mut().enumerate() { let by = scale(gap, f as f64 / frames as f64); let a = len(by); if a > 1e-12 { o[i] = quat_normalize(quat_mul(quat_axis_angle(scale(by, 1.0 / a), a), o[i])); } }
        }
    }
    Ok(Swung { turns: (0..links.len()).map(|i| out.iter().map(|o| o[i]).collect()).collect(), left, rounds, still, pull })
}

#[cfg(test)]
mod tests;
