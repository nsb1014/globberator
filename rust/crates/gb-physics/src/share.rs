//! What holds a body up: how the push it needs is shared out among the places that can give it.
//!
//! Many ways to share the same load are possible when a body stands on more than one thing, as the feet of a table that
//! is a little too long on one side show. This takes the one with the least push in all (the squares added up), and each
//! place counts once however many points it touches with.
use gb_core::math::*;

/// Something that stands still and can push on a body.
#[derive(Clone, Debug)]
pub enum Rest {
    /// Points on level ground. They push up, and rub up to the friction. The number is how many points the whole foot has, which may
    /// be more than these if other bones have some of them: a foot counts once.
    Floor(Vec<V3>, usize),
    /// A grip. It holds, pulls and twists any way.
    Grip(V3),
    /// Contact points with outward unit normals, friction-limited push only.
    Surface(Vec<(V3,V3)>, usize),
}

/// What one of them gives: a push, and a twist about the origin.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Push { pub force: V3, pub turn: V3 }
impl Push {
    fn of(six: [f64; 6]) -> Push { Push { force: [six[0], six[1], six[2]], turn: [six[3], six[4], six[5]] } }
    /// The same push told about another place.
    pub fn about(&self, p: V3) -> Push { Push { force: self.force, turn: sub(self.turn, cross(p, self.force)) } }
    pub fn plus(&self, o: &Push) -> Push { Push { force: add(self.force, o.force), turn: add(self.turn, o.turn) } }
}

/// The sides that stand for the cone of friction. The rubbing may be 2% too small between two of them.
const SIDES: usize = 16;
/// How little the size of the pushes counts beside what is left over, squared.
const LIGHT: f64 = 1e-6;

/// Shares out a push about the origin. `mid` is near the body's middle, and `size` about how big it is. Returns what each gives and
/// what none of them can.
pub fn share(need: Push, rests: &[Rest], friction: f64, mid: V3, size: f64) -> (Vec<Push>, Push) {
    // About the middle, and with twists as pushes at arm's length, so that both count alike.
    let six = |p: Push| { let p = p.about(mid); [p.force[0], p.force[1], p.force[2], p.turn[0] / size, p.turn[1] / size, p.turn[2] / size] };
    let b = six(need);
    let whole = b.iter().map(|x| x * x).sum::<f64>().sqrt();
    if whole <= 0.0 || rests.is_empty() { return (vec![Push::default(); rests.len()], need); }
    // Ways to push: whose it is, the way, and whether it may pull as well.
    let mut ways: Vec<(usize, [f64; 6], bool)> = vec![];
    for (i, r) in rests.iter().enumerate() {
        match r {
            Rest::Floor(at, of) => {
                let k = 1.0 / (*of as f64).sqrt();
                for p in at {
                    let n = if friction > 0.0 { SIDES } else { 1 };
                    for s in 0..n {
                        let a = std::f64::consts::TAU * s as f64 / n as f64;
                        let f = scale([friction * a.cos(), 1.0, friction * a.sin()], k);
                        ways.push((i, six(Push { force: f, turn: cross(*p, f) }), false));
                    }
                }
            }
            Rest::Surface(at, of) => {
                let k=1.0/(*of as f64).sqrt();
                for (p,n) in at {
                    let tangent=norm(cross(*n,if n[2].abs()<0.9 {[0.,0.,1.]} else {[1.,0.,0.]}));
                    let across=cross(tangent,*n);
                    let sides=if friction>0. {SIDES} else {1};
                    for j in 0..sides {
                        let a=std::f64::consts::TAU*j as f64/sides as f64;
                        let f=scale(add(*n,scale(add(scale(tangent,a.cos()),scale(across,a.sin())),friction)),k);
                        ways.push((i,six(Push{force:f,turn:cross(*p,f)}),false));
                    }
                }
            }
            Rest::Grip(p) => for k in 0..3 {
                let mut e = [0.0; 3];
                e[k] = 1.0;
                ways.push((i, six(Push { force: e, turn: cross(*p, e) }), true));
                ways.push((i, six(Push { force: [0.0; 3], turn: scale(e, size) }), true));
            },
        }
    }
    // Least squares with pushes that can't pull. It has six unknowns, what is left over, however many ways there are: each way
    // is then used by as much as what is left asks of it. Newton's method, as the slope is made of straight pieces.
    let much = |y: &[f64; 6], w: &(usize, [f64; 6], bool)| { let x: f64 = (0..6).map(|k| y[k] * w.1[k]).sum::<f64>() / LIGHT; if w.2 { x } else { x.max(0.0) } };
    let worth = |y: &[f64; 6]| 0.5 * y.iter().map(|x| x * x).sum::<f64>() + 0.5 * LIGHT * ways.iter().map(|w| much(y, w).powi(2)).sum::<f64>() - (0..6).map(|k| y[k] * b[k]).sum::<f64>();
    let mut y = [0.0; 6];
    let mut now = 0.0;
    for _ in 0..200 {
        let mut slope = [0.0; 6];
        let mut bend = [[0.0; 6]; 6];
        for k in 0..6 { slope[k] = y[k] - b[k]; bend[k][k] = 1.0; }
        for w in &ways {
            let x = much(&y, w);
            // At nothing at all every way may still be used.
            if !w.2 && (0..6).map(|k| y[k] * w.1[k]).sum::<f64>() < 0.0 { continue; }
            for i in 0..6 { slope[i] += x * w.1[i]; for j in 0..6 { bend[i][j] += w.1[i] * w.1[j] / LIGHT; } }
        }
        if slope.iter().map(|x| x * x).sum::<f64>().sqrt() < 1e-10 * whole { break; }
        let step = solve(bend, slope);
        let down: f64 = (0..6).map(|k| step[k] * slope[k]).sum();
        let mut t = 1.0;
        loop {
            let next: [f64; 6] = std::array::from_fn(|k| y[k] - t * step[k]);
            let v = worth(&next);
            if v <= now - 1e-4 * t * down || t < 1e-12 { y = next; now = v; break; }
            t *= 0.5;
        }
    }
    let mut gives = vec![[0.0; 6]; rests.len()];
    for w in &ways { let x = much(&y, w); for k in 0..6 { gives[w.0][k] += x * w.1[k]; } }
    let back = |g: [f64; 6]| { let p = Push::of([g[0], g[1], g[2], g[3] * size, g[4] * size, g[5] * size]); p.about(scale(mid, -1.0)) };
    let gives: Vec<Push> = gives.into_iter().map(back).collect();
    let all = gives.iter().fold(Push::default(), |s, p| s.plus(p));
    (gives, Push { force: sub(need.force, all.force), turn: sub(need.turn, all.turn) })
}

/// Six equations that have one answer.
fn solve(mut a: [[f64; 6]; 6], mut b: [f64; 6]) -> [f64; 6] {
    for i in 0..6 {
        let p = (i..6).max_by(|x, y| a[*x][i].abs().total_cmp(&a[*y][i].abs())).unwrap();
        a.swap(i, p);
        b.swap(i, p);
        for r in i + 1..6 {
            let k = a[r][i] / a[i][i];
            for c in i..6 { a[r][c] -= k * a[i][c]; }
            b[r] -= k * b[i];
        }
    }
    for i in (0..6).rev() { for c in i + 1..6 { b[i] -= a[i][c] * b[c]; } b[i] /= a[i][i]; }
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    fn weight(kg: f64, at: V3) -> Push { let f = [0.0, 9.81 * kg, 0.0]; Push { force: f, turn: cross(at, f) } }
    fn near(a: f64, b: f64, by: f64) { assert!((a - b).abs() <= by, "{a} is not {b}"); }

    /// Two trestles share a beam as the lever says, far from the origin too, and a foot with more points gets no more for it.
    #[test]
    fn a_beam_is_shared_as_the_lever_says() {
        for x in [0.0, 50.0] {
            let feet = [Rest::Floor(vec![[x, 0.0, 0.0]], 1), Rest::Floor(vec![[x + 2.0, 0.0, -0.1], [x + 2.0, 0.0, 0.0], [x + 2.0, 0.0, 0.1]], 3)];
            let (g, left) = share(weight(10.0, [x + 0.5, 1.0, 0.0]), &feet, 0.5, [x + 0.5, 1.0, 0.0], 1.0);
            near(g[0].force[1], 0.75 * 98.1, 1e-2);
            near(g[1].force[1], 0.25 * 98.1, 1e-2);
            assert!(len(left.force) < 1e-2 && len(left.about([x, 0.0, 0.0]).turn) < 1e-2, "{left:?}");
        }
        // Where the lever doesn't say, it is even.
        let square: Vec<Rest> = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].iter().enumerate().map(|(i, p)| Rest::Floor(vec![[p[0], 0.0, p[1]]; 1 + 3 * i], 1 + 3 * i)).collect();
        let (g, _) = share(weight(4.0, [0.0, 1.0, 0.0]), &square, 0.5, [0.0, 1.0, 0.0], 1.0);
        for p in &g { near(p.force[1], 9.81, 1e-3); }
    }

    /// Ground can't pull, so weight that is past the edge tips, by as much as it is past. A slope of push is held only up to the friction.
    #[test]
    fn ground_only_pushes_and_rubs_so_far() {
        let foot = [Rest::Floor(vec![[-0.1, 0.0, -0.1], [0.1, 0.0, -0.1], [0.1, 0.0, 0.1], [-0.1, 0.0, 0.1]], 4)];
        // With twists as dear as this, the push stays the whole weight.
        let (g, left) = share(weight(1.0, [0.3, 0.5, 0.0]), &foot, 0.5, [0.3, 0.5, 0.0], 100.0);
        near(g[0].force[1], 9.81, 0.02);
        near(left.about([0.3, 0.5, 0.0]).turn[2].abs(), 0.2 * 9.81, 0.02);
        let need = |side: f64| { let f = [side, 10.0, 0.0]; Push { force: f, turn: cross([0.0, 0.0, 0.0], f) } };
        assert!(len(share(need(4.9), &foot, 0.5, [0.0; 3], 1.0).1.force) < 0.01);
        assert!(len(share(need(7.0), &foot, 0.5, [0.0; 3], 1.0).1.force) > 1.0);
        // Nor does it hold anything down.
        let down = Push { force: [0.0, -5.0, 0.0], turn: [0.0; 3] };
        let (g, left) = share(down, &foot, 0.5, [0.0; 3], 1.0);
        assert!(g[0].force[1].abs() < 1e-6 && (left.force[1] + 5.0).abs() < 1e-6);
    }

    #[test]
    fn slope_contact_respects_normal_friction_and_never_pulls() {
        let a=20f64.to_radians();let n=[a.sin(),a.cos(),0.];
        let need=weight(1.,[0.;3]);
        let floor=[Rest::Surface(vec![([0.;3],n)],1)];
        let (g,left)=share(need,&floor,a.tan()+0.02,[0.;3],1.);
        assert!(len(left.force)<0.001);
        assert!(dot(g[0].force,n)>0.);
        let (_,left)=share(need,&floor,a.tan()-0.05,[0.;3],1.);
        assert!(len(left.force)>0.1);
        let pull=Push{force:scale(n,-10.),turn:[0.;3]};
        let (g,left)=share(pull,&floor,0.8,[0.;3],1.);
        assert!(len(g[0].force)<1e-6 && len(sub(left.force,pull.force))<1e-6);
    }

    /// A grip holds whatever is asked, and nothing holds nothing.
    #[test]
    fn a_grip_holds_any_way() {
        let need = weight(3.0, [0.4, -0.5, 0.2]).plus(&Push { force: [2.0, 0.0, -1.0], turn: [0.3, 0.2, 0.1] });
        let (g, left) = share(need, &[Rest::Grip([0.0, 1.0, 0.0])], 0.5, [0.4, -0.5, 0.2], 1.0);
        assert!(len(left.force) < 1e-3 && len(left.turn) < 1e-3, "{left:?}");
        near(len(sub(g[0].force, need.force)), 0.0, 1e-3);
        assert_eq!(share(need, &[], 0.5, [0.0; 3], 1.0), (vec![], need));
    }

    /// Against a slow and simple search on pushes that no one chose.
    #[test]
    fn it_finds_the_least_that_is_left() {
        let mut seed = 7u64;
        let mut any = || { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) as f64 / (1u64 << 31) as f64 * 2.0 - 1.0 };
        for _ in 0..40 {
            let foot: Vec<V3> = (0..3).map(|_| [any(), 0.0, any()]).collect();
            let need = Push { force: [6.0 * any(), 5.0 + 5.0 * any(), 6.0 * any()], turn: [4.0 * any(), 4.0 * any(), 4.0 * any()] };
            let much = |p: &Push| (dot(p.force, p.force) + dot(p.turn, p.turn)).sqrt();
            let least = much(&share(need, &[Rest::Floor(foot.clone(), 3)], 0.6, [0.0; 3], 1.0).1);
            // Downhill, a little at a time, with each push put back into its cone.
            let mut f = vec![[0.0f64; 3]; 3];
            for _ in 0..6000 {
                let all = f.iter().zip(&foot).fold(Push::default(), |s, (f, p)| s.plus(&Push { force: *f, turn: cross(*p, *f) }));
                let left = Push { force: sub(need.force, all.force), turn: sub(need.turn, all.turn) };
                for (f, p) in f.iter_mut().zip(&foot) {
                    *f = add(*f, scale(add(left.force, cross(left.turn, *p)), 0.1));
                    let side = f[0].hypot(f[2]);
                    if side > 0.6 * f[1] { let up = ((f[1] + 0.6 * side) / 1.36).max(0.0); let k = if side > 0.0 { 0.6 * up / side } else { 0.0 }; *f = [f[0] * k, up, f[2] * k]; }
                }
            }
            let all = f.iter().zip(&foot).fold(Push::default(), |s, (f, p)| s.plus(&Push { force: *f, turn: cross(*p, *f) }));
            let slow = much(&Push { force: sub(need.force, all.force), turn: sub(need.turn, all.turn) });
            assert!((least - slow).abs() < 0.03 * much(&need), "{least} {slow}");
        }
    }
}
