//! Against what a formula says, and not against an earlier run.
use super::*;
use std::f64::consts::TAU;

/// A thin even rod of this length and mass, which hangs from one end.
fn rod(on: Option<usize>, long: f64, mass: f64, freq: f64, damping: f64) -> Link {
    let (i, small) = (mass * long * long / 12.0, 1e-3 * mass * long * long);
    Link { on, joint: if on.is_some() { [0.0, -long, 0.0] } else { [0.0; 3] }, mass, centre: [0.0, -long / 2.0, 0.0], inertia: [i, small, i, 0.0, 0.0, 0.0], freq, damping, axis: None, hinge: false }
}
const OPEN: [[f64; 2]; 3] = [[-4.0, 4.0]; 3];
/// A body that goes where it is told, with the pieces' own pose left as it is at rest.
fn drive(links: usize, seconds: f64, fps: f64, round: bool, to: impl Fn(f64) -> (Quat, V3)) -> Drive {
    let n = (seconds * fps).round() as usize + 1;
    let body: Vec<_> = (0..n).map(|f| to(f as f64 / fps)).collect();
    Drive { body: vec![body; links], aim: vec![vec![QID; n]; links], room: vec![vec![OPEN; n]; links], fps, round }
}
fn about_z(d: f64) -> Quat { quat_axis_angle([0.0, 0.0, 1.0], d) }
fn angle(q: Quat) -> f64 { turn_of(q)[2] }
fn near(a: f64, b: f64, by: f64) { assert!((a - b).abs() <= by, "{a} is not {b}"); }

/// When it passes through its rest, one way.
fn crossings(a: &[f64], fps: f64) -> Vec<f64> { a.windows(2).enumerate().filter(|(_, w)| w[0] < 0.0 && w[1] >= 0.0).map(|(i, w)| (i as f64 - w[0] / (w[1] - w[0])) / fps).collect() }

/// A body that jumps aside and stops leaves the rod swinging: as often as a rod does, whatever it weighs.
#[test]
fn a_limp_rod_swings_as_often_as_a_rod_does() {
    for (long, mass) in [(0.3, 0.2), (0.3, 40.0), (1.2, 3.0)] {
        let w = (1.5 * GRAVITY / long).sqrt();
        let d = drive(1, 0.05 + 6.0 * TAU / w, 240.0, false, |t| (QID, [0.004 * long * (t / 0.05).min(1.0), 0.0, 0.0]));
        let s = swing(&[rod(None, long, mass, 0.0, 0.0)], &d, RATE).unwrap();
        let a: Vec<f64> = s.turns[0].iter().map(|q| angle(*q)).skip(14).collect();
        let c = crossings(&a, 240.0);
        near((c[c.len() - 1] - c[0]) / (c.len() - 1) as f64, TAU / w, 0.004 * TAU / w);
        // Nothing damps it, so it goes on as far as it did.
        let most = |a: &[f64]| a.iter().fold(0f64, |m, x| m.max(x.abs()));
        near(most(&a[a.len() / 2..]) / most(&a[..a.len() / 2]), 1.0, 0.02);
    }
}

/// A steady push tips it by the push over the weight. A spring takes its share.
#[test]
fn a_steady_push_tips_it_as_far_as_the_forces_say() {
    let (long, mass, push) = (0.5, 2.0, 4.0);
    // Eased in, and long enough to come to rest.
    let at = |t: f64| (QID, [-0.5 * push * t * t, 0.0, 0.0]);
    let end = |freq: f64| { let s = swing(&[rod(None, long, mass, freq, 0.7)], &drive(1, 6.0, 60.0, false, at), RATE).unwrap(); angle(s.turns[0][340]) };
    near(end(0.0), (push / GRAVITY).atan(), 0.002);
    let freq = 0.8;
    let k = mass * long * long / 3.0 * (TAU * freq).powi(2);
    // What the spring and the weight hold against the push.
    let (mut lo, mut hi) = (0.0, 1.5);
    for _ in 0..60 { let a: f64 = 0.5 * (lo + hi); if mass * long / 2.0 * (push * a.cos() - GRAVITY * a.sin()) > k * a { lo = a } else { hi = a } }
    near(end(freq), lo, 0.002);
}

/// Tipped with its body, it sags by what the spring allows. Upright, the clip's own pose is held up.
#[test]
fn it_hangs_when_the_body_tips_and_not_when_the_clip_raises_it() {
    let (long, mass, freq) = (0.4, 1.5, 2.0);
    let k = mass * long * long / 3.0 * (TAU * freq).powi(2);
    let link = [rod(None, long, mass, freq, 0.7)];
    let tip = 1.0;
    let mut d = drive(1, 5.0, 30.0, false, |t| (about_z(tip * (t / 1.0).min(1.0)), [0.0; 3]));
    let sag = angle(*swing(&link, &d, RATE).unwrap().turns[0].last().unwrap());
    // The spring against the weight, with the rod turned by the tip and the sag.
    near(-k * sag, mass * GRAVITY * long / 2.0 * (tip + sag).sin(), 0.002 * k);
    assert!(sag < -0.05);
    d = drive(1, 3.0, 30.0, false, |_| (QID, [0.0; 3]));
    for (f, a) in d.aim[0].iter_mut().enumerate() { *a = about_z(tip * smooth(f as f64 / 30.0)); }
    let s = swing(&link, &d, RATE).unwrap();
    near(angle(*s.turns[0].last().unwrap()), tip, 0.002);
    near(angle(s.turns[0][0]), 0.0, 1e-4);
}
fn smooth(t: f64) -> f64 { let t = t.min(1.0); t * t * (3.0 - 2.0 * t) }

/// A shaken body: the rod answers as a damped spring does, more than it is shaken near its own pace and late.
#[test]
fn a_shaken_rod_answers_as_a_damped_spring_does() {
    let (long, mass, freq, z) = (0.3, 0.7, 3.0, 0.15);
    let (i, w0) = (mass * long * long / 3.0, TAU * freq);
    let hang = (w0 * w0 + mass * GRAVITY * long / 2.0 / i).sqrt();
    for shake in [1.0, 3.0, 4.0] {
        let (w, far) = (TAU * shake, 0.001);
        let s = swing(&[rod(None, long, mass, freq, z)], &drive(1, 1.0, 120.0, true, |t| (QID, [far * (w * t).sin(), 0.0, 0.0])), RATE).unwrap();
        assert!(s.rounds.is_some());
        // I a'' + 2 z w0 I a' + I hang^2 a = m (L/2) far w^2 sin(w t)
        let drive = mass * long / 2.0 * far * w * w / i;
        let (re, im) = (hang * hang - w * w, 2.0 * z * w0 * w);
        let (size, late) = (drive / re.hypot(im), im.atan2(re));
        let n = s.turns[0].len() - 1;
        let part = |g: fn(f64) -> f64| (0..n).map(|f| angle(s.turns[0][f]) * g(w * f as f64 / 120.0)).sum::<f64>() * 2.0 / n as f64;
        let (a, b) = (part(f64::sin), part(f64::cos));
        near(a.hypot(b) / size, 1.0, 0.03);
        near((-b).atan2(a), late, 0.05);
    }
}

/// Three rods on each other come closer to the answer of very short steps as the steps get shorter.
#[test]
fn a_row_of_pieces_settles_on_one_answer_as_steps_get_shorter() {
    let links = [rod(None, 0.2, 0.5, 2.0, 0.3), rod(Some(0), 0.2, 0.3, 2.0, 0.3), rod(Some(1), 0.2, 0.2, 2.0, 0.3)];
    let d = drive(3, 1.0, 30.0, true, |t| (quat_axis_angle([0.6, 0.0, 0.8], 0.4 * (TAU * t).sin()), [0.05 * (TAU * t).cos(), 0.03 * (2.0 * TAU * t).sin(), 0.04 * (TAU * t).sin()]));
    let fine = swing(&links, &d, 16.0 * RATE).unwrap();
    let off = |s: &Swung| s.turns.iter().flatten().zip(fine.turns.iter().flatten()).map(|(a, b)| apart(*a, *b)).fold(0.0, f64::max).to_degrees();
    let (a, b) = (swing(&links, &d, RATE).unwrap(), swing(&links, &d, 2.0 * RATE).unwrap());
    assert!(off(&a) < 0.2 && off(&b) < 0.6 * off(&a), "{} {}", off(&a), off(&b));
    let moves = a.turns.iter().flatten().map(|q| apart(QID, *q)).fold(0.0, f64::max);
    assert!(moves > 0.03, "{moves}");
    // The same input gives the same bits, and a loop ends where it begins.
    let c = swing(&links, &d, RATE).unwrap();
    assert!(a.turns == c.turns);
    for t in &a.turns { assert!(apart(t[0], t[30]) < 1e-9); }
    // The pull is the weight and what it takes to move it.
    assert!(a.pull.0 > GRAVITY && a.pull.0 < 5.0 * GRAVITY, "{:?}", a.pull);
}

/// The same thing twice as large, with a body that is alike, swings slower by the root of two.
#[test]
fn size_matters_as_it_does_in_life_and_weight_does_not() {
    let run = |k: f64, mass: f64, time: f64| {
        let links = [rod(None, 0.2 * k, mass, 1.0 / time, 0.2), rod(Some(0), 0.1 * k, 0.4 * mass, 1.0 / time, 0.2)];
        swing(&links, &drive(2, 1.0 * time, 60.0 / time, true, |t| (QID, [0.03 * k * (TAU * t / time).sin(), 0.0, 0.0])), 4.0 * RATE).unwrap().turns
    };
    let same = |a: &[Vec<Quat>], b: &[Vec<Quat>]| a.iter().flatten().zip(b.iter().flatten()).map(|(a, b)| apart(*a, *b)).fold(0.0, f64::max);
    let one = run(1.0, 1.0, 1.0);
    assert!(same(&one, &run(1.0, 50.0, 1.0)) < 1e-3);
    assert!(same(&one, &run(4.0, 1.0, 2.0)) < 4e-3);
    assert!(same(&one, &run(4.0, 1.0, 1.0)) > 0.02);
}

/// A joint that only bends one way only does that, and no joint goes past its room.
#[test]
fn a_hinge_bends_about_its_axis_and_stops_at_its_limit() {
    let shake = |t: f64| (QID, [0.15 * (TAU * 1.5 * t).sin(), 0.0, 0.15 * (TAU * 1.5 * t).cos()]);
    let mut one = rod(None, 0.3, 1.0, 1.5, 0.2);
    (one.axis, one.hinge) = (Some([0.0, 0.0, 1.0]), true);
    let mut d = drive(1, 2.0, 60.0, true, shake);
    let free = swing(std::slice::from_ref(&one), &d, RATE).unwrap();
    let most = |s: &Swung| s.turns[0].iter().map(|q| turn_of(*q)).fold([0f64; 3], |m, v| [0, 1, 2].map(|k| m[k].max(v[k].abs())));
    let m = most(&free);
    assert!(m[2] > 0.4 && m[0] < 0.03 && m[1] < 0.03, "{m:?}");
    // The first axis is the hinge. Its least and most are not the same.
    d.room = vec![vec![[[-0.1, 0.25], [-4.0, 4.0], [-4.0, 4.0]]; 121]];
    let a: Vec<f64> = swing(&[one], &d, RATE).unwrap().turns[0].iter().map(|q| angle(*q)).collect();
    let (low, high) = a.iter().fold((0f64, 0f64), |m, x| (m.0.min(*x), m.1.max(*x)));
    near(low, -0.1, 0.01);
    near(high, 0.25, 0.01);
}


/// However many pieces it is in, it swings as often as was asked, and dies away as it should.
#[test]
fn a_row_of_pieces_swings_as_often_as_was_asked() {
    for n in [1usize, 2, 5] {
        let (freq, z, long) = (8.0, 0.05, 0.3 / n as f64);
        let links: Vec<Link> = (0..n).map(|i: usize| rod(i.checked_sub(1), long, 0.1 / (i + 1) as f64, freq, z)).collect();
        let d = drive(n, 1.6, 480.0, false, |t| (QID, [0.002 * (t / 0.05).min(1.0), 0.0, 0.0]));
        let s = swing(&links, &d, 4.0 * RATE).unwrap();
        // All of it, from the root to the end, once the quicker swings have died.
        let a: Vec<f64> = (0..769).map(|f| s.turns.iter().map(|t| angle(t[f])).sum()).skip(200).collect();
        let c = crossings(&a, 480.0);
        let f = (c.len() - 1) as f64 / (c[c.len() - 1] - c[0]);
        // Its weight adds a little.
        assert!(f > 7.9 && f < 8.35, "{n}: {f}");
        let top = |from: usize| a[from..from + 60].iter().fold(0f64, |m, x| m.max(x.abs()));
        let fell = (top(0) / top(300)).ln() / (300.0 / 480.0 * TAU * f);
        near(fell, z, 0.012);
    }
}
