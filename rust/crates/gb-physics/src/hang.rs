//! A body that hangs from what it holds, or stands on it.
//!
//! Here a heavy body hangs on light wrists. Rapier goes from joint to joint and back until all agree, which takes it hundreds of
//! rounds with such weights, and until then the wrists give way far too much. So the joints' own turns are solved for, all at once:
//! no joint can come apart, and the springs count as they will be at the end of the step, so none is too stiff for it.
use super::*;

/// How stiff a limit is, in swings in a second of what it stops.
const STOP: f64 = 40.0;
/// How fast it loses its speed before the clip begins, as a share in a second.
const THICK: f64 = 5.0;
/// How much of what a further hand is off is put right in a step.
const BACK: f64 = 0.2;
/// The most work: steps, times the sums that each takes. That is about 20 seconds. It is counted and not timed, so the answer is the
/// same everywhere.
const LONG: f64 = 2e10;
/// The sums of a step for `ways` to turn, `pieces`, and `rows` that hold the other hands.
fn sums(ways: usize, pieces: usize, rows: usize) -> f64 {
    let (n, p, m) = (ways as f64, pieces as f64, rows as f64);
    n * n * n / 6.0 + 60.0 * p * p + m * n * n / 2.0 + m * m * n / 2.0 + m * m * m / 6.0
}

type M3 = [V3; 3];
fn times(m: &M3, v: V3) -> V3 { [dot(m[0], v), dot(m[1], v), dot(m[2], v)] }
fn world(i: &[f64; 6], q: Quat) -> M3 {
    let [xx, yy, zz, xy, yz, zx] = *i;
    let own = [[xx, xy, zx], [xy, yy, yz], [zx, yz, zz]];
    let r = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|a| quat_rotate(quat_conj(q), a));
    [0, 1, 2].map(|a| [0, 1, 2].map(|b| dot(r[a], times(&own, r[b]))))
}
/// What a mass that far off adds.
fn far(m: f64, a: V3, b: V3) -> M3 { let d = dot(a, b); [0, 1, 2].map(|i| [0, 1, 2].map(|j| m * (if i == j { d } else { 0.0 } - b[i] * a[j]))) }
fn plus(a: &M3, b: &M3) -> M3 { [0, 1, 2].map(|i| add(a[i], b[i])) }
fn turned(v: V3) -> Quat { let a = len(v); if a < 1e-15 { QID } else { quat_axis_angle(scale(v, 1.0 / a), a) } }

/// A square matrix, taken apart so that it can be divided by. Only its lower half is read.
struct Parted { n: usize, m: Vec<f64> }
impl Parted {
    fn new(n: usize, mut m: Vec<f64>) -> Option<Parted> {
        for i in 0..n {
            let (before, row) = m.split_at_mut(i * n);
            for j in 0..i {
                let up = &before[j * n..j * n + j + 1];
                let s: f64 = row[..j].iter().zip(up).map(|(a, b)| a * b).sum();
                row[j] = (row[j] - s) / up[j];
            }
            let s: f64 = row[..i].iter().map(|x| x * x).sum();
            let d = row[i] - s;
            if d.is_nan() || d <= 0.0 { return None; }
            row[i] = d.sqrt();
        }
        Some(Parted { n, m })
    }
    fn half(&self, b: &mut [f64]) { for i in 0..self.n { let s: f64 = self.m[i * self.n..i * self.n + i].iter().zip(&*b).map(|(a, b)| a * b).sum(); b[i] = (b[i] - s) / self.m[i * self.n + i]; } }
    fn rest(&self, b: &mut [f64]) { for i in (0..self.n).rev() { b[i] /= self.m[i * self.n + i]; let x = b[i]; for (b, m) in b[..i].iter_mut().zip(&self.m[i * self.n..]) { *b -= m * x; } } }
}

/// The same where hands hold a body that hangs free, with each piece where the clip has it. The hands push and pull and don't twist.
/// What that can't hold up lets the body turn about them in one piece, and what that takes of each joint is told here.
fn hanging(links: &[Link], held: &[bool], at: &[(Quat, V3)]) -> Vec<V3> {
    let mut out = vec![[0.0; 3]; links.len()];
    let spot = |i: usize| add(at[i].1, quat_rotate(at[i].0, links[i].centre));
    let turn = |i: usize, v: V3| { let [xx, yy, zz, xy, yz, zx] = links[i].inertia; let v = quat_rotate(quat_conj(at[i].0), v); quat_rotate(at[i].0, [xx * v[0] + xy * v[1] + zx * v[2], xy * v[0] + yy * v[1] + yz * v[2], zx * v[0] + yz * v[1] + zz * v[2]]) };
    for top in 0..links.len() {
        if held[top] || links[top].on.is_some_and(|o| !held[o]) { continue; }
        let all = free(links, held, top);
        let hands: Vec<usize> = if links[top].on.is_some() { vec![] } else { (0..links.len()).filter(|g| held[*g] && links[*g].on.is_some_and(|o| all.contains(&o))).collect() };
        // What hangs on a held piece is held up as it is on a body: by what that takes while the piece stands upright.
        let down = links[top].on.map_or([0.0, -1.0, 0.0], |o| quat_rotate(at[o].0, [0.0, -1.0, 0.0]));
        let weight = |i: usize| scale(down, GRAVITY * links[i].mass);
        // The force on each piece, the turn on it, and the force of each hand.
        let (mut on, mut twist) = (vec![[0.0; 3]; links.len()], vec![[0.0; 3]; links.len()]);
        for &i in &all { on[i] = weight(i); }
        let mut force = vec![[0.0; 3]; hands.len()];
        if !hands.is_empty() {
            let many = hands.len() as f64;
            let mid = scale(hands.iter().fold([0.0; 3], |s, g| add(s, at[*g].1)), 1.0 / many);
            let moment = |on: &[V3]| all.iter().fold([0.0; 3], |s, i| add(s, cross(sub(spot(*i), mid), on[*i])));
            // The least that they can push against each other to hold it from turning.
            let need = scale(moment(&on), -1.0);
            let out: Vec<V3> = hands.iter().map(|g| sub(at[*g].1, mid)).collect();
            let wide: f64 = out.iter().map(|r| dot(*r, *r)).sum();
            let mut left = need;
            if wide > 1e-12 {
                let m = [0, 1, 2].map(|a| [0, 1, 2].map(|b| (if a == b { wide * (1.0 + 1e-6) } else { 0.0 }) - out.iter().map(|r| r[a] * r[b]).sum::<f64>()));
                let det = |m: &[V3; 3]| dot(m[0], cross(m[1], m[2]));
                let whole = det(&m);
                let by = [0, 1, 2].map(|k| { let mut c = m; for a in 0..3 { c[a][k] = need[a]; } det(&c) / whole });
                for (f, r) in force.iter_mut().zip(&out) { *f = cross(by, *r); left = sub(left, cross(*r, *f)); }
            }
            // It turns about them as one with what is left.
            let much = len(left);
            if much > 1e-9 {
                let u = scale(left, 1.0 / much);
                let by = |i: usize| { let r = sub(spot(i), mid); (scale(cross(u, r), links[i].mass), turn(i, u), r) };
                let hard: f64 = all.iter().map(|i| { let (f, t, r) = by(*i); dot(u, add(cross(r, f), t)) }).sum();
                for &i in &all { let (f, t, _) = by(i); on[i] = add(on[i], scale(f, much / hard)); twist[i] = scale(t, much / hard); }
            }
            let sum = scale(all.iter().fold([0.0; 3], |s, i| add(s, on[*i])), -1.0 / many);
            for f in &mut force { *f = add(*f, sum); }
        }
        for &j in &all {
            let Some(o) = links[j].on else { continue };
            let own = free(links, held, j);
            let mut t = own.iter().fold([0.0; 3], |t, i| add(t, add(twist[*i], cross(sub(spot(*i), at[j].1), on[*i]))));
            for (g, f) in hands.iter().zip(&force) { if own.contains(&links[*g].on.unwrap()) { t = add(t, cross(sub(at[*g].1, at[j].1), *f)); } }
            out[j] = quat_rotate(quat_conj(at[o].0), t);
        }
    }
    out
}

/// How everything is at one time.
#[derive(Clone)]
struct State { t: f64,
    /// How far each joint is turned from the clip, along the axes of what the piece hangs on.
    off: Vec<Quat>,
    /// How fast each piece turns, and goes at its middle.
    speed: Vec<(V3, V3)> }

struct Body<'a> { links: &'a [Link], drive: &'a Drive, way: Smooth<'a>, h: f64,
    /// The hand that everything is reckoned from, and the others.
    first: usize, more: Vec<usize>,
    /// How fast each was under way as the clip began.
    starts: Vec<(usize, V3)>,
    /// The joints, whether what turns with each is its own side or the other, and what that is.
    joints: Vec<usize>, sign: Vec<f64>, moved: Vec<Vec<usize>>,
    /// Of two joints, the one with less that turns with it, if that turns with the other too.
    inner: Vec<Vec<Option<usize>>>,
    /// Where each joint's ways to turn begin, and how many there are.
    dof: Vec<usize>, all: usize,
    firm: Vec<(f64, f64, f64)>, heft: Vec<f64>, holds: Vec<Vec<V3>> }

impl Body<'_> {
    fn hand(&self, i: usize, t: f64) -> (Quat, V3) { self.way.from(&self.drive.held.iter().find(|h| h.0 == i).unwrap().1, t, self.starts.iter().find(|s| s.0 == i).unwrap().1) }

    /// Where every piece is, from the first hand on.
    fn stand(&self, s: &State) -> Vec<(Quat, V3)> {
        let own: Vec<Quat> = (0..self.links.len()).map(|i| if self.links[i].on.is_none() { QID } else { quat_mul(s.off[i], self.way.aim(i, s.t)) }).collect();
        let at = stand(self.links, |i| own[i]);
        let (q, p) = self.hand(self.first, s.t);
        let turn = quat_mul(q, quat_conj(at[self.first].0));
        at.iter().map(|(r, x)| (quat_normalize(quat_mul(turn, *r)), add(p, quat_rotate(turn, sub(*x, at[self.first].1))))).collect()
    }

    /// One step on, with the clip going on or not.
    fn step(&self, s: &mut State, going: bool) -> Option<()> {
        let (h, links, n) = (self.h, self.links, self.links.len());
        let next = if going { s.t + h } else { s.t };
        let at = self.stand(s);
        let mid: Vec<V3> = (0..n).map(|i| add(at[i].1, quat_rotate(at[i].0, links[i].centre))).collect();
        let hard: Vec<M3> = (0..n).map(|i| world(&links[i].inertia, at[i].0)).collect();
        // How fast the clip itself moves it all: the hand, and each joint.
        let rate = |a: (Quat, V3), b: (Quat, V3)| (scale(turn_of(quat_mul(b.0, quat_conj(a.0))), 1.0 / h), scale(sub(b.1, a.1), 1.0 / h));
        let hand = if going { rate(self.hand(self.first, s.t), self.hand(self.first, next)) } else { ([0.0; 3], [0.0; 3]) };
        let from = at[self.first].1;
        let mut was: Vec<(V3, V3)> = (0..n).map(|i| (hand.0, add(hand.1, cross(hand.0, sub(mid[i], from))))).collect();
        let mut asked = vec![[0.0; 3]; self.joints.len()];
        for (e, &j) in self.joints.iter().enumerate() {
            if !going { break; }
            let q = at[links[j].on.unwrap()].0;
            let v = scale(turn_of(quat_mul(self.way.aim(j, next), quat_conj(self.way.aim(j, s.t)))), 1.0 / h);
            let v = quat_rotate(q, if links[j].hinge { v } else { quat_rotate(s.off[j], v) });
            asked[e] = v;
            let v = scale(v, self.sign[e]);
            for &i in &self.moved[e] { was[i] = (add(was[i].0, v), add(was[i].1, cross(v, sub(mid[i], at[j].1)))); }
        }
        // The ways each joint may turn.
        let ways: Vec<Vec<V3>> = self.joints.iter().map(|&j| if links[j].hinge { vec![quat_rotate(at[j].0, norm(links[j].axis.unwrap()))] } else { vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] }).collect();
        // What turns with each, as one.
        let lumps: Vec<(f64, V3, M3)> = self.moved.iter().map(|set| {
            let m: f64 = set.iter().map(|i| links[*i].mass).sum();
            let c = scale(set.iter().fold([0.0; 3], |c, i| add(c, scale(mid[*i], links[*i].mass))), 1.0 / m);
            (m, c, set.iter().fold([[0.0; 3]; 3], |t, &i| { let r = sub(mid[i], c); plus(&plus(&t, &hard[i]), &far(links[i].mass, r, r)) }))
        }).collect();
        let size = self.all;
        let (mut m, mut b) = (vec![0.0; size * size], vec![0.0; size]);
        for e in 0..self.joints.len() {
            for f in 0..=e {
                let Some(k) = self.inner[e][f] else { continue };
                let (mass, c, turns) = &lumps[k];
                let both = plus(turns, &far(*mass, sub(*c, at[self.joints[e]].1), sub(*c, at[self.joints[f]].1)));
                for (x, u) in ways[e].iter().enumerate() { for (y, v) in ways[f].iter().enumerate() { m[(self.dof[e] + x) * size + self.dof[f] + y] = self.sign[e] * self.sign[f] * dot(*u, times(&both, *v)); } }
            }
        }
        // What each piece has kept of its speed, with its weight.
        let push: Vec<(V3, V3)> = (0..n).map(|i| {
            let (w, v) = s.speed[i];
            (sub(times(&hard[i], sub(w, was[i].0)), scale(cross(w, times(&hard[i], w)), h)), scale(add(sub(v, was[i].1), [0.0, -GRAVITY * h, 0.0]), links[i].mass))
        }).collect();
        let (f0, f1, part) = self.way.between(s.t);
        let aims: Vec<Quat> = self.joints.iter().map(|&j| self.way.aim(j, next)).collect();
        for (e, &j) in self.joints.iter().enumerate() {
            let kept = self.moved[e].iter().fold([0.0; 3], |t, &i| add(t, add(push[i].0, cross(sub(mid[i], at[j].1), push[i].1))));
            let mut turn = scale(kept, self.sign[e]);
            let q = at[links[j].on.unwrap()].0;
            let mut stiff = [[0.0; 3]; 3];
            // A spring that is off by so much already, along this way. It counts as it will be after the step.
            let mut spring = |k: f64, d: f64, over: f64, u: V3, extra: f64| { turn = sub(turn, scale(u, h * (k * over + (d + h * k) * extra))); let by = h * d + h * h * k; for a in 0..3 { for b in 0..3 { stiff[a][b] += by * u[a] * u[b]; } } };
            let (k, d, twist) = self.firm[j];
            let dev = turn_of(s.off[j]);
            let away = quat_rotate(q, dev);
            for (a, u) in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].into_iter().enumerate() { spring(k, d, away[a], u, 0.0); }
            let aim = self.way.aim(j, s.t);
            // The same turn along the piece's own axes, before the clip's.
            let own = quat_mul(quat_conj(aim), quat_mul(s.off[j], aim));
            // A twist about its length. A piece may hang right over from the clip's pose, where a twist can't be told from a lean, so this
            // is twice the sine of half of it, less the further it leans. That pulls no harder one way round than the other.
            if twist > 0.0 && len(links[j].centre) > 1e-9 {
                let (long, d) = (quat_rotate(aim, norm(links[j].centre)), s.off[j]);
                let v = [d[0], d[1], d[2]];
                spring(twist, 0.0, 2.0 * dot(v, long), quat_rotate(q, add(scale(long, d[3]), cross(v, long))), 0.0);
            }
            let room = Room::between(&self.drive.room[j][f0], &self.drive.room[j][f1], part);
            let (stop, slow) = { let w = TAU * STOP; (self.heft[j] * w * w, 2.0 * self.heft[j] * w) };
            // A limit pushes back once it is passed, or will be in this step.
            let fast = { let on = links[j].on.unwrap(); sub(s.speed[j].0, s.speed[on].0) };
            // `whole` is for limits from the rest and not from the clip, which feel the clip's own turning too.
            let mut limit = |over: f64, u: V3, whole: bool| { let extra = if whole { dot(u, asked[e]) } else { 0.0 }; let rate = dot(u, fast) - if whole { 0.0 } else { dot(u, asked[e]) }; if over + h * rate > 0.0 { spring(stop, slow, over, u, extra); } };
            if links[j].hinge {
                let (u, a) = (ways[e][0], dot(turn_of(own), norm(links[j].axis.unwrap())));
                let (low, high) = (room.hinge[0].max(-room.most), room.hinge[1].min(room.most));
                limit(a - high, u, false);
                limit(low - a, scale(u, -1.0), false);
            } else {
                let a = len(dev);
                if room.most < PI && a > 1e-9 { limit(a - room.most, quat_rotate(q, scale(dev, 1.0 / a)), false); }
                if let (Some((cone, [low, high])), Some(axis)) = (room.cone, links[j].axis) {
                    let axis = norm(axis);
                    let (leans, by) = lean(quat_mul(s.off[j], aim), axis);
                    let v = turn_of(leans);
                    let a = len(v);
                    if a > 1e-9 { limit(a - cone, quat_rotate(q, scale(v, 1.0 / a)), true); }
                    let u = quat_rotate(at[j].0, axis);
                    limit(by - high, u, true);
                    limit(low - by, scale(u, -1.0), true);
                }
            }
            if links[j].freq > 0.0 { turn = add(turn, scale(quat_rotate(q, add(scale(self.holds[f0][j], part - 1.0), scale(self.holds[f1][j], -part))), h)); }
            for (x, u) in ways[e].iter().enumerate() {
                let r = self.dof[e] + x;
                b[r] = dot(*u, turn);
                for (y, v) in ways[e].iter().enumerate() { m[r * size + self.dof[e] + y] += dot(*u, times(&stiff, *v)); }
                m[r * size + r] *= 1.0 + 1e-12;
            }
        }
        let parted = Parted::new(size, m)?;
        parted.half(&mut b);
        if !self.more.is_empty() {
            // The other hands: as fast as each is asked to go and turn, and a little faster if it is behind.
            let rows = 6 * self.more.len();
            let (mut c, mut want) = (vec![vec![0.0; size]; rows], vec![0.0; rows]);
            for (g, &i) in self.more.iter().enumerate() {
                let (now, to) = (self.hand(i, s.t), self.hand(i, next));
                let (w, v) = if going { rate(now, to) } else { ([0.0; 3], [0.0; 3]) };
                let (w, v) = (add(w, scale(turn_of(quat_mul(now.0, quat_conj(at[i].0))), BACK / h)), add(v, scale(sub(now.1, at[i].1), BACK / h)));
                // By its joint, and not its middle.
                let has = (was[i].0, add(was[i].1, cross(was[i].0, sub(at[i].1, mid[i]))));
                for a in 0..3 { want[6 * g + a] = w[a] - has.0[a]; want[6 * g + 3 + a] = v[a] - has.1[a]; }
                for (e, &j) in self.joints.iter().enumerate().filter(|(e, _)| self.moved[*e].contains(&i)) {
                    for (x, u) in ways[e].iter().enumerate() {
                        let u = scale(*u, self.sign[e]);
                        let go = cross(u, sub(at[i].1, at[j].1));
                        for a in 0..3 { c[6 * g + a][self.dof[e] + x] = u[a]; c[6 * g + 3 + a][self.dof[e] + x] = go[a]; }
                    }
                }
            }
            for row in &mut c { parted.half(row); }
            let mut k = vec![0.0; rows * rows];
            for x in 0..rows { for y in 0..=x { k[x * rows + y] = c[x].iter().zip(&c[y]).map(|(a, b)| a * b).sum(); } want[x] -= c[x].iter().zip(&b).map(|(a, b)| a * b).sum::<f64>(); }
            // Where the joints can't turn a hand as it is asked, its place counts first.
            for g in 0..self.more.len() { for (a, soft) in [(0, 1e-5), (3, 1e-9)] { let most = (0..3).map(|x| k[(6 * g + a + x) * (rows + 1)]).fold(1e-30, f64::max); for x in 0..3 { k[(6 * g + a + x) * (rows + 1)] += soft * most; } } }
            let k = Parted::new(rows, k)?;
            k.half(&mut want);
            k.rest(&mut want);
            for (row, w) in c.iter().zip(&want) { for (b, r) in b.iter_mut().zip(row) { *b += w * r; } }
        }
        parted.rest(&mut b);
        for (e, &j) in self.joints.iter().enumerate() {
            let v = ways[e].iter().enumerate().fold([0.0; 3], |v, (x, u)| add(v, scale(*u, b[self.dof[e] + x])));
            let q = at[links[j].on.unwrap()].0;
            if links[j].hinge {
                // It only turns about its axis, wherever the clip has that now.
                let axis = norm(links[j].axis.unwrap());
                let aim = self.way.aim(j, s.t);
                let a = dot(turn_of(quat_mul(quat_conj(aim), quat_mul(s.off[j], aim))), axis) + h * b[self.dof[e]];
                s.off[j] = quat_mul(aims[e], quat_mul(quat_axis_angle(axis, a), quat_conj(aims[e])));
            } else { s.off[j] = quat_normalize(quat_mul(turned(scale(quat_rotate(quat_conj(q), v), h)), s.off[j])); }
            let v = scale(v, self.sign[e]);
            for &i in &self.moved[e] { was[i] = (add(was[i].0, v), add(was[i].1, cross(v, sub(mid[i], at[j].1)))); }
        }
        s.speed = was;
        s.t = next;
        Some(())
    }

    fn look(&self, s: &State) -> Vec<Quat> {
        let at = self.stand(s);
        (0..self.links.len()).map(|i| { let on = self.links[i].on.map_or_else(|| self.way.body(&self.drive.body[i], s.t).0, |o| at[o].0); quat_normalize(quat_mul(quat_conj(on), at[i].0)) }).collect()
    }
}

pub fn hang(links: &[Link], drive: &Drive, rate: f64) -> Result<Swung, Diagnostic> {
    let n = drive.aim[0].len();
    let (frames, count) = (n - 1, links.len());
    let per = (rate / drive.fps).ceil().max(1.0) as usize;
    let h = 1.0 / (drive.fps * per as f64);
    let mut held = vec![false; count];
    for (i, _) in &drive.held { held[*i] = true; }
    let first = drive.held[0].0;
    let up = |i: usize| std::iter::successors(Some(i), |i| links[*i].on);
    let joints: Vec<usize> = (0..count).filter(|i| links[*i].on.is_some()).collect();
    // Seen from the first hand, a joint between it and the body turns the body.
    let path: Vec<bool> = joints.iter().map(|j| up(first).any(|x| x == *j)).collect();
    let moved: Vec<Vec<usize>> = joints.iter().zip(&path).map(|(j, p)| (0..count).filter(|i| up(*i).any(|x| x == *j) != *p).collect()).collect();
    let inner = (0..joints.len()).map(|e| (0..joints.len()).map(|f| { let (a, b) = if moved[e].len() <= moved[f].len() { (e, f) } else { (f, e) }; moved[a].iter().all(|i| moved[b].contains(i)).then_some(a) }).collect()).collect();
    let (mut dof, mut all) = (vec![], 0);
    for j in &joints { dof.push(all); all += if links[*j].hinge { 1 } else { 3 }; }
    let before = if drive.round { 0 } else { (SETTLE / h) as usize };
    let work = |rounds: usize| (before + rounds * frames * per) as f64 * sums(all, count, 6 * (drive.held.len() - 1));
    let estimated_work = work(if drive.round { 4 } else { 1 });
    if estimated_work > LONG { return Err(refusal("physics.heldWorkBudget","/drive/held","estimated held simulation work exceeds limit",json!({"estimatedWork":estimated_work,"seconds":frames as f64/drive.fps,"pieces":count,"held":drive.held.len()}),json!({"type":"object","properties":{"estimatedWork":{"type":"number","maximum":LONG}}}))); }
    let way = Smooth { fps: drive.fps, round: drive.round, n, drive };
    let holds = (0..n).map(|f| hanging(links, &held, &stand(links, |i| if links[i].on.is_none() { quat_mul(drive.body[i][f].0, drive.aim[i][f]) } else { drive.aim[i][f] }))).collect();
    // By the clip's first three frames, so that one that sets off from rest does so.
    let starts: Vec<(usize, V3)> = drive.held.iter().map(|(i, w)| { let p = |k: usize| w[k.min(frames)].1; (*i, if frames < 2 { scale(sub(p(1), p(0)), drive.fps) } else { scale(sub(scale(sub(p(1), p(0)), 4.0), sub(p(2), p(0))), 0.5 * drive.fps) }) }).collect();
    let under_way = scale(starts.iter().fold([0.0; 3], |s, v| add(s, v.1)), 1.0 / starts.len() as f64);
    let reach = { let rest = stand(links, |_| QID); (0..count).map(|i| len(sub(add(rest[i].1, links[i].centre), rest[first].1))).fold(0.0, f64::max) };
    let body = Body { links, drive, way, h, first, starts, more: drive.held[1..].iter().map(|h| h.0).collect(), sign: path.iter().map(|p| if *p { -1.0 } else { 1.0 }).collect(), moved, inner, dof, all, firm: firmness(links, &held), heft: loads(links, &held).iter().map(|l| l[1]).collect(), holds, joints };
    let mut s = State { t: 0.0, off: vec![QID; count], speed: vec![([0.0; 3], [0.0; 3]); count] };
    let lost = || Diagnostic::error("physics.nonfinite","swing","/drive/held","held simulation did not stay finite",None,json!({"description":"Finite simulated rotations"}));
    let mut still = true;
    if !drive.round {
        still = false;
        let mut then = body.look(&s);
        for k in 1..before {
            body.step(&mut s, false).ok_or_else(lost)?;
            // As if in thick water: that brings it to rest sooner, and in the same place.
            for v in &mut s.speed { let k = 1.0 - THICK * h; *v = (scale(v.0, k), scale(v.1, k)); }
            if k % 64 == 0 { let now = body.look(&s); still = then.iter().zip(&now).all(|(a, b)| apart(*a, *b) < 1e-4); then = now; if still { break; } }
        }
        // It hung so on the way here as well, going along with its hands and not turning. What went at one speed feels nothing of it.
        s.speed = vec![([0.0; 3], under_way); count];
    }
    let whole: f64 = links.iter().map(|l| l.mass).sum();
    let sum = |s: &State| s.speed.iter().zip(links).fold([0.0; 3], |t, (v, l)| add(t, scale(v.1, l.mass)));
    let (mut out, mut last): (Vec<Vec<Quat>>, Option<Vec<Vec<Quat>>>) = (vec![], None);
    let (mut rounds, mut left, mut pull, mut was, mut gap, mut closed, mut ahead) = (0, 0.0, (0.0, 0.0), f64::INFINITY, (0.0, 0.0), 0f64, 0f64);
    let mut done = !drive.round;
    for k in 0..if drive.round { ROUNDS } else { 1 } {
        if k > 3 && work(k + 1) > LONG { break; }
        rounds = k + 1;
        out = vec![body.look(&s)];
        pull = (0.0, 0.0);
        let (began, mut had) = (s.speed.clone(), sum(&s));
        for f in 0..frames {
            for x in 0..per { s.t = ((k * frames + f) as f64 + x as f64 / per as f64) / drive.fps; body.step(&mut s, true).ok_or_else(lost)?; }
            out.push(body.look(&s));
            if out[f + 1].iter().flatten().any(|x| !x.is_finite()) { return Err(lost()); }
            let now = sum(&s);
            let force = len(add(scale(sub(now, had), drive.fps), [0.0, GRAVITY * whole, 0.0]));
            if force > pull.0 { pull = (force, (f as f64 + 0.5) / drive.fps); }
            had = now;
        }
        if !drive.round {
            let dev = |i: usize, f: usize| quat_mul(quat_conj(drive.aim[i][f]), out[f][i]);
            // At rest is what follows the clip, and what hangs still while the clip goes on.
            left = (0..count).map(|i| apart(dev(i, frames - 1), dev(i, frames)).min(apart(out[frames - 1][i], out[frames][i])) * drive.fps).fold(0.0, f64::max);
            break;
        }
        let far = last.as_ref().map_or(f64::INFINITY, |l| l.iter().flatten().zip(out.iter().flatten()).map(|(a, b)| apart(*a, *b)).fold(0.0, f64::max));
        let share = far / was;
        let rest = if far == 0.0 { 0.0 } else if share < 1.0 { far * share / (1.0 - share) } else { f64::INFINITY };
        let turn = quat_conj(drive.lap.0);
        let back = |v: V3| (0..=k).fold(v, |v, _| quat_rotate(turn, v));
        let forth = |v: V3| (0..k).fold(v, |v, _| quat_rotate(turn, v));
        let faster = began.iter().zip(&s.speed).map(|(a, b)| len(sub(forth(a.0), back(b.0)))).fold(0.0, f64::max);
        ahead = began.iter().zip(&s.speed).map(|(a, b)| len(sub(forth(a.1), back(b.1)))).fold(0.0, f64::max);
        gap = (far.min(PI), faster);
        if far < SAME && rest < SAME && faster < SAME * drive.fps && ahead < SAME * drive.fps * reach { done = true; break; }
        (last, was) = (Some(out.clone()), far);
    }
    if !done { return Err(unsettled(rounds, gap, false, drive.fps)); }
    if drive.round { closed = close(&mut out); }
    let over = kept(links, drive, &mut out);
    Ok(Swung { turns: (0..count).map(|i| out.iter().map(|o| o[i]).collect()).collect(), left, rounds, over, still, pull, fluid_impulse: [0.0; 3], settled: drive.round, apart: gap.0, faster: gap.1, closed, ahead, hits: vec![] })
}
