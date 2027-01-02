//! Against what a formula says, and not against an earlier run.
use super::*;
use std::f64::consts::TAU;

/// A thin even rod of this length and mass, which hangs from one end.
fn rod(on: Option<usize>, long: f64, mass: f64, freq: f64, damping: f64) -> Link {
    let (i, small) = (mass * long * long / 12.0, 1e-3 * mass * long * long);
    Link { on, joint: if on.is_some() { [0.0, -long, 0.0] } else { [0.0; 3] }, mass, centre: [0.0, -long / 2.0, 0.0], inertia: [i, small, i, 0.0, 0.0, 0.0], freq, damping, axis: None, hinge: false }
}
/// A body that goes where it is told, with the pieces' own pose left as it is at rest.
fn drive(links: usize, seconds: f64, fps: f64, round: bool, to: impl Fn(f64) -> (Quat, V3)) -> Drive {
    let n = (seconds * fps).round() as usize + 1;
    let body: Vec<_> = (0..n).map(|f| to(f as f64 / fps)).collect();
    Drive { body: vec![body; links], aim: vec![vec![QID; n]; links], room: vec![vec![Room::default(); n]; links], fps, round, lap: (QID, [0.0; 3]), start: [0.0; 3], held: vec![], touch: Touch::default(), fluid: vec![], buoyancy: vec![] }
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
        assert!(s.rounds > 1);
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
    // Its least and most are not the same.
    d.room = vec![vec![Room { hinge: [-0.1, 0.25], ..Default::default() }; 121]];
    let a: Vec<f64> = swing(&[one], &d, RATE).unwrap().turns[0].iter().map(|q| angle(*q)).collect();
    let (low, high) = a.iter().fold((0f64, 0f64), |m, x| (m.0.min(*x), m.1.max(*x)));
    near(low, -0.1, 1e-6);
    near(high, 0.25, 1e-6);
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

/// A cone is as wide in every direction, and so is the most it may leave the clip. Told to keep to limits that change, it
/// is free again when they are gone.
#[test]
fn a_ball_joint_keeps_to_its_cone_in_every_direction() {
    // Shaken round and round, so that it leans every way, between any two axes too.
    let round = |t: f64| (QID, [0.12 * (TAU * 1.6 * t).sin(), 0.0, 0.12 * (TAU * 1.6 * t).cos()]);
    let mut one = rod(None, 0.3, 1.0, 1.5, 0.2);
    one.axis = Some([0.0, -1.0, 0.0]);
    let run = |d: &Drive| swing(std::slice::from_ref(&one), d, RATE).unwrap();
    let mut d = drive(1, 1.25, 60.0, true, round);
    let far = |s: &Swung| s.turns[0].iter().map(|q| len(turn_of(lean(*q, [0.0, -1.0, 0.0]).0))).collect::<Vec<_>>();
    let max = |a: &[f64]| a.iter().copied().fold(0.0, f64::max);
    assert!(max(&far(&run(&d))) > 0.5);
    let cone = Room { cone: Some((0.3, [-0.1, 0.1])), ..Default::default() };
    d.room[0].fill(cone);
    let s = run(&d);
    let a = far(&s);
    // Before anything was put back, too.
    assert!(max(&a) < 0.3 + 1e-6 && a.iter().copied().fold(9.0, f64::min) > 0.29 && s.over < 0.02, "{a:?} {}", s.over);
    d.room[0].fill(Room { most: 0.2, ..Default::default() });
    let s = run(&d);
    let a: Vec<f64> = s.turns[0].iter().map(|q| apart(QID, *q)).collect();
    assert!(max(&a) < 0.2 + 1e-6 && max(&a) > 0.199 && s.over < 0.02, "{a:?} {}", s.over);
    // A cone that the clip itself is not in the middle of: it is measured from rest.
    d.room[0].fill(cone);
    d.aim[0].fill(quat_axis_angle([1.0, 0.0, 0.0], 0.25));
    let s = run(&d);
    let back = s.turns[0].iter().map(|q| turn_of(*q)[0]).fold(9.0, f64::min);
    assert!(max(&far(&s)) < 0.3 + 1e-6 && back < -0.1, "{back}");
    // Held for a time and then let go.
    let mut d = drive(1, 3.75, 60.0, false, round);
    for r in &mut d.room[0][..90] { *r = Room { most: 0.1, ..Default::default() }; }
    let s = run(&d);
    let a: Vec<f64> = s.turns[0].iter().map(|q| apart(QID, *q)).collect();
    assert!(max(&a[..89]) < 0.1 + 1e-6 && max(&a[120..]) > 0.4, "{a:?}");
}

/// The most it may leave the clip goes round with the clip. A quick beat, 30 radians in a second at its fastest, doesn't leave the piece behind.
#[test]
fn a_quick_clip_keeps_its_piece_within_the_most() {
    let mut d = drive(1, 0.4, 60.0, true, |_| (QID, [0.0; 3]));
    let n = d.aim[0].len();
    for (f, a) in d.aim[0].iter_mut().enumerate() { *a = quat_axis_angle([1.0, 0.0, 0.0], 1.9 * (TAU * f as f64 / (n - 1) as f64).sin()); }
    d.room[0].fill(Room { most: 0.35, ..Default::default() });
    let s = swing(&[rod(None, 0.3, 0.5, 2.0, 1.0)], &d, RATE).unwrap();
    let far = s.turns[0].iter().zip(&d.aim[0]).map(|(q, a)| apart(*q, *a)).fold(0.0, f64::max);
    assert!(far > 0.34 && far < 0.35 + 1e-6 && s.over < 0.005, "{far} {}", s.over);
}

/// A loop that goes round a bend throws the rod outwards, steadily. Going straight on or round on the spot about itself doesn't.
#[test]
fn a_loop_that_turns_throws_it_outwards() {
    let (long, mass, wide, pace) = (0.4, 1.0, 2.0, 1.5);
    let (n, time) = (31, 0.5);
    let run = |at: &dyn Fn(f64) -> (Quat, V3)| {
        let mut d = drive(1, time, (n - 1) as f64 / time, true, at);
        d.lap = at(time);
        swing(&[rod(None, long, mass, 0.0, 0.7)], &d, RATE).unwrap()
    };
    // On a circle, facing along it, from the origin.
    let s = run(&|t| { let q = quat_axis_angle([0.0, 1.0, 0.0], pace * t); (q, sub(quat_rotate(q, [-wide, 0.0, 0.0]), [-wide, 0.0, 0.0])) });
    // Further out where it leans: the push over the weight, for the rod's own spread along the way out.
    let way = quat_rotate(s.turns[0][7], [0.0, -1.0, 0.0]);
    let a = way[0].hypot(way[2]).atan2(-way[1]) * -way[0].signum();
    let (mut lo, mut hi) = (0.0, 1.5);
    for _ in 0..60 {
        let a: f64 = 0.5 * (lo + hi);
        // w^2 times the sum of m x y, with x from the middle and y down.
        let throw = pace * pace * mass * (wide * long / 2.0 * a.cos() + long * long / 3.0 * a.sin() * a.cos());
        if throw > mass * GRAVITY * long / 2.0 * a.sin() { lo = a } else { hi = a }
    }
    near(a, lo, 0.002);
    assert!(lo > 0.4 && way[2].abs() < 0.002);
    let still = run(&|t| (QID, [0.0, 0.0, 3.0 * t]));
    assert!(still.turns[0].iter().all(|q| apart(QID, *q) < 1e-3));
}

/// What never comes to repeat itself is not passed off as a loop, and too much work is refused before it is begun.
#[test]
fn it_says_when_it_has_no_answer() {
    // In step with its own pace, and next to nothing to stop it.
    let long = 0.4;
    let w = (1.5 * GRAVITY / long).sqrt();
    let at = |t: f64| (QID, [0.004 * (w * t).sin(), 0.0, 0.0]);
    let e = swing(&[rod(None, long, 1.0, 0.0, 0.001)], &drive(1, TAU / w, 24.0 / (TAU / w), true, at), RATE).unwrap_err();
    assert_eq!((e.code,e.path.as_str()),("physics.unsettled","/drive/round"));
    let received=e.received.unwrap();
    assert!(received["rounds"].as_u64().unwrap()>0 && received["rotationDegrees"].is_number() && received["angularVelocityDegreesPerSecond"].is_number());
    let many = |n: usize| -> Vec<Link> { (0..n).map(|i| rod(i.checked_sub(1), 0.02, 0.01, 2.0, 0.5)).collect() };
    let began = std::time::Instant::now();
    let e = swing(&many(400), &drive(400, 0.2, 30.0, false, |_| (QID, [0.0; 3])), RATE).unwrap_err();
    assert_eq!((e.code,e.path.as_str()),("physics.pieceBudget","/links"));
    assert_eq!(e.received,Some(json!(400))); assert_eq!(e.allowed["maximum"],64);
    let e = swing(&many(20), &drive(20, 400.0, 30.0, true, |_| (QID, [0.0; 3])), RATE).unwrap_err();
    assert_eq!((e.code,e.path.as_str()),("physics.workBudget","/drive"));
    assert!(e.received.unwrap()["estimatedWork"].as_u64().unwrap()>12_000_000 && began.elapsed().as_secs_f64()<0.5);
    assert_eq!(e.allowed["properties"]["estimatedWork"]["maximum"],12_000_000);
    assert!(swing(&many(PIECES), &drive(PIECES, 0.2, 30.0, false, |_| (QID, [0.0; 3])), RATE).is_ok());
    println!("the most pieces: {:?}", began.elapsed());
}

/// A thin square bar along a rod of this length, from its joint down.
fn bar(on: On, long: f64) -> Solid { let r = 0.002; Solid { on, floor: true, corners: [0.0, -long].iter().flat_map(|y| [[-r, *y, -r], [r, *y, -r], [r, *y, r], [-r, *y, r]]).collect() } }
fn block(on: On, at: V3, half: V3) -> Solid { Solid { on, floor: true, corners: (0..8).map(|k| [0, 1, 2].map(|a| at[a] + if k >> a & 1 == 1 { half[a] } else { -half[a] })).collect() } }

/// A rod whose end lies on the floor. The floor carries half of it, as the lever says, and less where it drags behind.
#[test]
fn the_floor_carries_its_share_and_rubs() {
    let (long, mass, high) = (0.5, 2.0, 0.4);
    let lean = (high / long as f64).acos();
    let run = |rub: f64, pace: f64| {
        // It is held out behind the joint, which moves on at one speed.
        let mut d = drive(1, 4.0, 60.0, false, |t| (QID, [pace * t, high, 0.0]));
        d.start = [pace, 0.0, 0.0];
        d.aim[0].fill(about_z(-lean));
        d.touch = Touch { solids: vec![bar(On::Piece(0), long)], ground: vec![[0.0, 4.0]], friction: rub, ..Default::default() };
        let s = swing(&[rod(None, long, mass, 0.0, 0.7)], &d, RATE).unwrap();
        let hit = s.hits.iter().find(|h| h.b.is_none()).unwrap();
        ((200..240).map(|f| hit.at(f)).sum::<f64>() / 40.0, angle(s.turns[0][230]), s)
    };
    let (still, a, s) = run(0.0, 0.0);
    near(still, 0.5 * mass * GRAVITY, 0.01 * mass * GRAVITY);
    near(a.abs(), lean, 0.01);
    // The joint holds the other half.
    near(s.pull.0, 0.5 * mass * GRAVITY, 0.03 * mass * GRAVITY);
    let (drags, a, s) = run(0.5, 0.4);
    near(a, -lean, 0.01);
    let floor = 0.5 * mass * GRAVITY * lean.sin() / (lean.sin() + 0.5 * lean.cos());
    near(drags, floor, 0.02 * mass * GRAVITY);
    // It holds what the floor doesn't, and drags the rod against the rubbing.
    near(s.pull.0, (mass * GRAVITY - floor).hypot(0.5 * floor), 0.03 * mass * GRAVITY);
}

/// A rod that swings into a block stops there, and the push has as much in it as the rod had.
#[test]
fn it_stops_where_it_hits() {
    let (long, mass) = (0.4, 0.5);
    // Thrown at it by a joint that moves aside and stops.
    let mut d = drive(1, 0.5, 480.0, false, |t| (QID, [0.12 * (t / 0.05).min(1.0) - 0.12, 0.0, 0.0]));
    let n = d.body[0].len();
    d.touch = Touch { movers: vec![vec![(QID, [0.0; 3]); n]], solids: vec![bar(On::Piece(0), long), block(On::Mover(0), [0.052, -0.38, 0.0], [0.05, 0.02, 0.05])], pairs: vec![(0, 1, 0.0)], ..Default::default() };
    let s = swing(&[rod(None, long, mass, 0.0, 0.0)], &d, RATE).unwrap();
    let a: Vec<f64> = s.turns[0].iter().map(|q| angle(*q)).collect();
    let hit = s.hits[0].force[0].0;
    let pace = |f: usize| (a[f + 2] - a[f]) * 240.0;
    assert!(pace(hit - 3) > 2.0 && pace(hit + 2).abs() < 0.04 * pace(hit - 3) && a.iter().all(|x| *x < 2e-4));
    let much = (hit..hit + 6).map(|f| s.hits[0].at(f)).sum::<f64>() / 480.0;
    // Somewhere on the block's edge, from 0.36 to 0.4 below the joint.
    let turn = mass * long * long / 3.0 * pace(hit - 3);
    assert!(much > 0.97 * turn / 0.4 && much < 1.05 * turn / 0.36, "{much} {turn}");
}

/// Two that lie in each other at rest are left there, and pushed on only from there. Without a pair they don't meet at all.
#[test]
fn what_is_in_each_other_at_rest_stays_and_goes_no_deeper() {
    let long = 0.4;
    let solids = vec![bar(On::Piece(0), long), block(On::Mover(0), [0.04, -0.3, 0.0], [0.05, 0.05, 0.05])];
    let deep = depth((&solids[0], QID, [0.0; 3]), (&solids[1], QID, [0.0; 3]), 1.0).unwrap();
    near(deep, 0.012, 1e-6);
    // Pressed into the block by a body that speeds up away from it.
    let run = |pairs: Vec<(usize, usize, f64)>, push: f64| {
        let to = move |t: f64| (QID, [-0.5 * push * t * t, 0.0, 0.0]);
        let mut d = drive(1, 1.5, 60.0, false, to);
        d.touch = Touch { movers: vec![d.body[0].clone()], solids: solids.clone(), pairs, ..Default::default() };
        let s = swing(&[rod(None, long, 0.5, 0.0, 0.5)], &d, RATE).unwrap();
        (angle(s.turns[0][90]), s)
    };
    near(run(vec![(0, 1, deep)], 0.0).0, 0.0, 1e-3);
    let (a, s) = run(vec![(0, 1, deep)], 4.0);
    near(a, 0.0, 0.004);
    // About the joint: the push on the rod's middle against the block's on its edge.
    let force = s.hits[0].at(80);
    assert!(force > 0.5 * 4.0 * 0.2 / 0.35 * 0.95 && force < 0.5 * 4.0 * 0.2 / 0.25 * 1.05, "{force}");
    assert!(run(vec![], 4.0).0 > 0.3);
    assert!(run(vec![(0, 1, 0.0)], 0.0).0 < -0.02);
}

/// The floor is there only while the clip says so.
#[test]
fn the_floor_comes_and_goes_with_the_clip() {
    let mut d = drive(1, 2.0, 60.0, false, |_| (QID, [0.0, 0.4, 0.0]));
    d.touch = Touch { solids: vec![bar(On::Piece(0), 0.5)], ground: vec![[1.0, 2.0]], ..Default::default() };
    let s = swing(&[rod(None, 0.5, 1.0, 0.0, 0.7)], &d, RATE).unwrap();
    assert!(s.hits.iter().all(|h| h.force.iter().all(|f| f.0 >= 59)));
    assert!(angle(s.turns[0][58]).abs() < 1e-6);
}

/// A clip that is cut from the middle of a journey begins and ends on the way. That throws nothing, and a stop does.
#[test]
fn a_clip_that_begins_and_ends_on_the_way_throws_nothing() {
    let mut d = drive(1, 1.0, 60.0, false, |t| (QID, [0.0, 0.0, 3.0 * t]));
    d.start = [0.0, 0.0, 3.0];
    let link = [rod(None, 0.4, 0.5, 2.0, 0.3)];
    let far = |d: &Drive| swing(&link, d, RATE).unwrap().turns[0].iter().map(|q| apart(QID, *q)).fold(0.0, f64::max);
    assert!(far(&d) < 2e-4, "{}", far(&d));
    d.start = [0.0; 3];
    assert!(far(&d) > 0.1);
}

/// The room it is told to keep is what is left, at any size, though it is more than Rapier looks ahead by itself. Less than none
/// lets it sink in as deep.
#[test]
fn it_keeps_the_room_it_is_told_to() {
    let (long, high) = (0.5, 0.35);
    let solids = vec![bar(On::Piece(0), long), block(On::Mover(0), [0.0, -high - 0.05, 0.0], [1.0, 0.05, 1.0])];
    for gap in [0.1, 0.03, 0.0, -0.01, -0.05] {
        for floor in [true, false] {
            let mut d = drive(1, 3.0, 60.0, false, |_| (QID, [0.0, if floor { high } else { 0.0 }, 0.0]));
            d.aim[0].fill(about_z(1.2));
            d.touch = Touch { solids: solids.clone(), gap, ..Default::default() };
            if floor { d.touch.solids.truncate(1); d.touch.ground = vec![[0.0, 3.0]]; } else { d.touch.movers = vec![d.body[0].clone()]; d.touch.pairs = vec![(0, 1, 0.0)]; }
            let s = swing(&[rod(None, long, 0.5, 0.0, 0.7)], &d, RATE).unwrap();
            // The lowest corner of the bar's end.
            let a = angle(s.turns[0][170]).abs();
            near(high - long * a.cos() - 0.002 * a.sin(), gap, 0.002);
        }
    }
}

/// A floor that is there for less than a frame, between two frames, is met then and not at another time. In a loop too.
#[test]
fn a_short_floor_is_met_between_two_frames() {
    for round in [false, true] {
        let mut d = drive(1, 1.0, 30.0, round, |_| (QID, [0.0, 0.49, 0.0]));
        for (spans, want) in [(vec![[0.505, 0.525]], Some(15)), (vec![], None), (vec![[0.0, 0.01]], Some(0))] {
            d.touch = Touch { solids: vec![bar(On::Piece(0), 0.5)], ground: spans, ..Default::default() };
            let s = swing(&[rod(None, 0.5, 1.0, 0.0, 1.0)], &d, RATE).unwrap();
            let when: Vec<usize> = s.hits.iter().flat_map(|h| h.force.iter().map(|f| f.0)).collect();
            assert!(when.iter().all(|f| Some(*f) == want) && when.is_empty() == want.is_none(), "{round} {want:?} {when:?}");
        }
    }
}

/// A second shape for the same skin, for what it may not hit near a join, adds nothing to what the floor carries.
#[test]
fn the_floor_counts_the_same_skin_once() {
    let run = |more: bool| {
        let mut d = drive(1, 2.0, 60.0, false, |_| (QID, [0.0, 0.4, 0.0]));
        d.aim[0].fill(about_z(0.6));
        let mut solids = vec![bar(On::Piece(0), 0.5)];
        if more { solids.push(Solid { floor: false, ..bar(On::Piece(0), 0.5) }); solids.push(block(On::Mover(0), [5.0, 0.0, 0.0], [0.1; 3])); }
        d.touch = Touch { movers: if more { vec![d.body[0].clone()] } else { vec![] }, pairs: if more { vec![(1, 2, 0.0)] } else { vec![] }, solids, ground: vec![[0.0, 2.0]], friction: 0.5, ..Default::default() };
        let s = swing(&[rod(None, 0.5, 1.0, 0.0, 0.7)], &d, RATE).unwrap();
        assert_eq!(s.hits.len(), 1);
        (s.hits[0].at(100), angle(s.turns[0][100]))
    };
    assert_eq!(run(false), run(true));
}

/// A crowd that keeps meeting is given up in good time, and more shapes than can be held aren't begun.
#[test]
fn a_crowd_is_given_up_in_good_time() {
    let n = 40;
    let mut d = drive(n, 6.0, 30.0, true, |t| (QID, [0.02 * (TAU * t / 6.0 * 9.0).sin(), 0.0, 0.0]));
    let links: Vec<Link> = (0..n).map(|_| rod(None, 0.3, 0.1, 0.0, 0.05)).collect();
    d.touch = Touch { solids: (0..n).map(|i| bar(On::Piece(i), 0.3)).collect(), pairs: (0..n).flat_map(|a| (a + 1..n).map(move |b| (a, b, 0.001))).collect(), ..Default::default() };
    let began = std::time::Instant::now();
    let e = swing(&links, &d, RATE).map(|s| s.rounds).unwrap_err();
    assert_eq!((e.code,e.path.as_str()),("physics.contactBudget","/drive/touch"));
    let r=e.received.unwrap(); assert_eq!(r["stage"],"clip"); assert!(r["work"].as_u64().unwrap()>3_000_000 && began.elapsed().as_secs_f64()<10.0);
    assert_eq!(e.allowed["properties"]["work"]["maximum"],3_000_000);
    // Before a clip that plays once it first has to hang still, and that counts too.
    let once = Drive { touch: d.touch.clone(), ..drive(n, 0.1, 30.0, false, |_| (QID, [0.0; 3])) };
    let began = std::time::Instant::now();
    let loose: Vec<Link> = (0..n).map(|_| rod(None, 0.3, 0.1, 0.0, 0.0)).collect();
    let e = swing(&loose, &once, RATE).map(|s| s.still).unwrap_err();
    assert_eq!((e.code,e.path.as_str()),("physics.contactBudget","/drive/touch"));
    let r=e.received.unwrap(); assert_eq!(r["stage"],"settling"); assert!(r["work"].as_u64().unwrap()>3_000_000 && began.elapsed().as_secs_f64()<10.0);
    assert_eq!(e.allowed["properties"]["work"]["maximum"],3_000_000);
    d.touch.solids = (0..=SOLIDS).map(|_| bar(On::Piece(0), 0.3)).collect();
    let e=swing(&links,&d,RATE).unwrap_err(); assert_eq!((e.code,e.path.as_str()),("physics.solidBudget","/drive/touch/solids")); assert_eq!(e.received,Some(json!(257))); assert_eq!(e.allowed["maximum"],256);
}

/// A long body whose hand is held up: the body comes first and the hand hangs on it, as in a skeleton.
fn hung(long: f64, mass: f64, freq: f64, damping: f64) -> [Link; 2] {
    let i = mass * long * long / 12.0;
    let hand = 0.05 * mass;
    [Link { on: None, joint: [0.0; 3], mass, centre: [0.0; 3], inertia: [i, 1e-3 * mass * long * long, i, 0.0, 0.0, 0.0], freq, damping, axis: None, hinge: false },
     Link { on: Some(0), joint: [0.0, 0.5 * long, 0.0], mass: hand, centre: [0.0, 0.05 * long, 0.0], inertia: [1e-3 * hand; 6].map(|x| x * long * long), freq, damping, axis: None, hinge: false }]
}
/// The body leans by this and the hand is where that puts it, turned as the body is.
fn hang(lean: f64, long: f64, seconds: f64) -> Drive {
    let mut d = drive(2, seconds, 120.0, false, |_| (about_z(lean), [0.0; 3]));
    let at = quat_rotate(about_z(lean), [0.0, 0.5 * long, 0.0]);
    d.held = vec![(1, vec![(about_z(lean), at); d.aim[0].len()])];
    d.body[1] = vec![];
    d
}

/// Limp, a body that hangs from its hand swings as a rod does, and hangs straight down in the end.
#[test]
fn a_body_hangs_from_its_hand_as_a_rod_does() {
    let (long, mass) = (1.1, 30.0);
    let w = (1.5 * GRAVITY / long).sqrt();
    // The hand moves aside a little and stops.
    let mut d = hang(0.0, long, 0.05 + 5.0 * TAU / w);
    for (f, h) in d.held[0].1.iter_mut().enumerate() { h.1[0] = 0.005 * (f as f64 / 6.0).min(1.0); }
    let s = swing(&hung(long, mass, 0.0, 0.0), &d, RATE).unwrap();
    let c = crossings(&s.turns[0].iter().map(|q| angle(*q)).skip(8).collect::<Vec<_>>(), 120.0);
    near((c[c.len() - 1] - c[0]) / (c.len() - 1) as f64, TAU / w, 0.006 * TAU / w);
    let s = swing(&hung(long, mass, 0.0, 0.5), &hang(0.6, long, 1.0), RATE).unwrap();
    near(angle(s.turns[0][60]) + 0.6, 0.0, 0.01);
}

/// With springs it keeps some of the lean: as much as they can hold. One that hangs straight stays.
#[test]
fn springs_hold_some_of_a_lean() {
    let (long, mass, freq) = (0.9, 12.0, 1.0);
    let end = |lean: f64| { let s = swing(&hung(long, mass, freq, 0.7), &hang(lean, long, 1.0), RATE).unwrap(); angle(s.turns[0][60]) };
    near(end(0.0), 0.0, 1e-4);
    let k = mass * long * long / 3.0 * (TAU * freq).powi(2);
    let (mut lo, mut hi) = (0.0, 0.5);
    for _ in 0..60 { let a: f64 = 0.5 * (lo + hi); if mass * GRAVITY * long / 2.0 * (0.5 - a).sin() > k * a { lo = a } else { hi = a } }
    near(-end(0.5), lo, 0.01);
}

/// Two hands hold a beam level, wherever along it they are, and it doesn't fall between them.
#[test]
fn two_hands_hold_a_beam_where_the_clip_has_it() {
    let arm = |x: f64| Link { on: Some(0), joint: [x, 0.0, 0.0], mass: 0.5, centre: [0.0, 0.1, 0.0], inertia: [2e-3, 1e-3, 2e-3, 0.0, 0.0, 0.0], freq: 1.5, damping: 0.5, axis: None, hinge: false };
    let hand = |on: usize| Link { on: Some(on), joint: [0.0, 0.2, 0.0], ..arm(0.0) };
    let beam = Link { on: None, joint: [0.0; 3], mass: 8.0, centre: [0.0; 3], inertia: [0.05, 0.7, 0.7, 0.0, 0.0, 0.0], ..arm(0.0) };
    let mut d = drive(5, 1.0, 60.0, false, |_| (QID, [0.0; 3]));
    for i in 1..5 { d.body[i] = vec![]; }
    d.held = [(2, -0.4), (4, 0.2)].map(|(i, x)| (i, vec![(QID, [x, 0.2, 0.0]); 61])).to_vec();
    let s = swing(&[beam, arm(-0.4), hand(1), arm(0.2), hand(3)], &d, RATE).unwrap();
    for q in s.turns.iter().flatten() { assert!(len(turn_of(*q)) < 0.002, "{q:?}"); }
}

/// Two solvers that share nothing but the question: a tail that Rapier swings on a body, and the same tail on the same body, held.
#[test]
fn both_solvers_swing_a_tail_the_same() {
    for (freq, damping, hinge) in [(0.0, 0.2, false), (1.5, 0.3, false), (1.5, 0.3, true)] {
        let tail = |on, long, mass| Link { axis: Some([0.0, 0.0, 1.0]), hinge, ..rod(on, long, mass, freq, damping) };
        // It sets off from rest.
        let sway = |rate: f64, t: f64| 1.0 - (rate * t).cos();
        let to = |t: f64| (quat_axis_angle(norm([0.3, 0.2, 1.0]), 0.1 * sway(3.0, t)), [0.1 * sway(4.0, t), 0.0, 0.05 * sway(5.0, t)]);
        let parts = [tail(None, 0.4, 2.0), tail(Some(0), 0.3, 1.0), tail(Some(1), 0.2, 0.4)];
        let own = drive(3, 2.0, 60.0, false, to);
        let a = swing(&parts, &own, 4.0 * RATE).unwrap();
        // With the body as a piece before them.
        let mut all = vec![Link { on: None, ..rod(None, 1.0, 5.0, freq, damping) }];
        all.extend(parts.iter().map(|p| Link { on: Some(p.on.map_or(0, |o| o + 1)), ..p.clone() }));
        let mut d = drive(4, 2.0, 60.0, false, to);
        d.held = vec![(0, d.body[0].clone())];
        let b = swing(&all, &d, RATE).unwrap();
        let worst = (0..3).flat_map(|i| a.turns[i].iter().zip(&b.turns[i + 1])).map(|(a, b)| apart(*a, *b)).fold(0.0, f64::max).to_degrees();
        let most = a.turns[2].iter().map(|q| len(turn_of(*q))).fold(0.0, f64::max).to_degrees();
        // What keeps a limp piece from spinning is not the same in both, on purpose: see hang.rs.
        assert!(most > 2.0 && worst < if freq > 0.0 { 0.01 } else { 0.03 } * most, "{freq} {hinge}: {worst} degrees apart, of {most}");
    }
}

/// A clip that carries everything along at one speed, up and aside too, is the same as one that stays: nothing starts with a jerk.
#[test]
fn a_hand_that_goes_at_one_speed_throws_nothing() {
    let (long, mass) = (0.8, 9.0);
    let run = |v: V3| { let mut d = hang(0.4, long, 1.5); for (f, h) in d.held[0].1.iter_mut().enumerate() { h.1 = add(h.1, scale(v, f as f64 / 120.0)); } swing(&hung(long, mass, 1.0, 0.3), &d, RATE).unwrap() };
    let (still, goes) = (run([0.0; 3]), run([1.3, 0.8, -0.6]));
    let far = still.turns.iter().flatten().zip(goes.turns.iter().flatten()).map(|(a, b)| apart(*a, *b)).fold(0.0, f64::max);
    assert!(far < 1e-4, "{far}");
    near(goes.pull.0 / still.pull.0, 1.0, 0.002);
}

/// Hands count as well as joints, so a crowd of them is refused before it begins.
#[test]
fn a_crowd_of_hands_is_refused_at_once() {
    let hand = Link { on: Some(0), joint: [0.0; 3], ..rod(None, 0.2, 0.5, 2.0, 0.3) };
    let run = |hands: usize, seconds: f64| {
        let links: Vec<Link> = std::iter::once(rod(None, 1.0, 20.0, 2.0, 0.3)).chain((0..hands).map(|i| Link { joint: [0.05 * i as f64, 0.0, 0.0], ..hand.clone() })).collect();
        let mut d = drive(hands + 1, seconds, 30.0, false, |_| (QID, [0.0; 3]));
        d.held = (0..hands).map(|i| (i + 1, vec![(QID, [0.05 * i as f64, 0.0, 0.0]); d.aim[0].len()])).collect();
        let began = std::time::Instant::now();
        (swing(&links, &d, RATE).map(|_| ()), began.elapsed().as_secs_f64())
    };
    let (a, t) = run(60, 20.0);
    let e=a.unwrap_err(); assert_eq!((e.code,e.path.as_str()),("physics.heldWorkBudget","/drive/held"));
    assert!(e.received.unwrap()["estimatedWork"].as_f64().unwrap()>2e10 && t<1.0); assert_eq!(e.allowed["properties"]["estimatedWork"]["maximum"].as_f64(),Some(2e10));
    run(6, 0.5).0.unwrap();
}

/// Hands that are asked to part further than the arms reach can't both be where they are asked. It stays whole, and the turns show it.
#[test]
fn hands_that_pull_apart_too_far_are_not_said_to_reach() {
    let arm = |x: f64| Link { on: Some(0), joint: [x, 0.0, 0.0], mass: 0.5, centre: [0.0, 0.1, 0.0], inertia: [2e-3, 1e-3, 2e-3, 0.0, 0.0, 0.0], freq: 1.5, damping: 0.5, axis: None, hinge: false };
    let hand = |on: usize| Link { on: Some(on), joint: [0.0, 0.2, 0.0], ..arm(0.0) };
    let links = [Link { on: None, joint: [0.0; 3], mass: 8.0, centre: [0.0; 3], inertia: [0.05, 0.7, 0.7, 0.0, 0.0, 0.0], ..arm(0.0) }, arm(-0.3), hand(1), arm(0.3), hand(3)];
    for (apart, most, reaches) in [(0.2, PI, true), (0.2, 0.2, false), (0.9, PI, false)] {
        let mut d = drive(5, 1.0, 60.0, false, |_| (QID, [0.0; 3]));
        for r in d.room.iter_mut().skip(1).flatten() { r.most = most; }
        d.held = [(2, -1.0), (4, 1.0)].map(|(i, side)| (i, (0..61).map(|f| (QID, [side * (0.3 + 0.5 * apart * (f as f64 / 30.0).min(1.0)), 0.2, 0.0])).collect())).to_vec();
        let s = swing(&links, &d, RATE).unwrap();
        let at = stand(&links, |i| s.turns[i][60]);
        let off = (len(sub(at[4].1, at[2].1)) - 0.6 - apart).abs();
        assert!(if reaches { off < 2e-3 } else { off > 0.05 }, "{apart} {most}: {off}");
    }
}

/// A prescribed external force acts at COM, with an independently specified
/// free moment. Re-reference it and the physical torque is unchanged.
#[test]
fn a_fluid_wrench_has_the_right_origin_and_spring_equilibrium() {
    let (long,mass,freq)=(0.5,2.0,1.1);
    let mut l=rod(None,long,mass,freq,0.7);
    l.axis=Some([0.0,0.0,1.0]);
    l.hinge=true;
    let (force,torque)=(3.0,0.15);
    let k=mass*long*long/3.0*(TAU*freq).powi(2);
    let mut lo=0.0f64;
    let mut hi=1.0f64;
    for _ in 0..60 {
        let a=0.5*(lo+hi);
        if force*long*0.5*a.cos()+torque > mass*GRAVITY*long*0.5*a.sin()+k*a {lo=a;}else{hi=a;}
    }
    let run=|sign:f64,rate:f64| {
        let mut d=drive(1,1.0,60.0,true,|_|(QID,[0.0;3]));
        let w=Wrench{force:[sign*force,0.0,0.0],moment:[0.0,0.0,sign*torque]};
        let shifted=w.about([0.0,-long*0.5,0.0],[0.1,0.2,0.3]).about([0.1,0.2,0.3],[0.0,-long*0.5,0.0]);
        assert!(len(sub(shifted.moment,w.moment))<1e-12);
        d.fluid=vec![vec![shifted];d.aim[0].len()-1];
        let answer=swing(&[l.clone()],&d,rate).unwrap();
        assert!(answer.settled);
        near(answer.fluid_impulse[0],sign*force,1e-9);
        // Static carrier reaction is opposite to weight plus fluid force.
        near(answer.pull.0,(mass*GRAVITY).hypot(force),0.04);
        near(angle(answer.turns[0][30]),sign*lo,0.003);
        angle(answer.turns[0][30])
    };
    let a=run(1.0,RATE);
    let b=run(1.0,RATE*0.5);
    near(a,b,0.001);
    near(a,-run(-1.0,RATE),0.001);
}

/// A varying reference load must not be replaced by its zero mean or its peak.
#[test]
fn fluid_load_trace_is_sampled_by_interval_and_rotating_laps_refuse() {
    let link=[rod(None,0.5,2.0,1.5,0.7)];
    let mut d=drive(1,1.0,60.0,true,|_|(QID,[0.0;3]));
    d.fluid=(0..60).map(|f|vec![Wrench{force:[3.0*(TAU*(f as f64+0.5)/60.0).sin(),0.0,0.0],moment:[0.0;3]}]).collect();
    let out=swing(&link,&d,RATE).unwrap();
    assert!(out.settled&&len(out.fluid_impulse)<1e-9);
    assert!(out.turns[0].iter().map(|q|angle(*q).abs()).fold(0.0,f64::max)>0.01);
    assert!(apart(out.turns[0][0],*out.turns[0].last().unwrap())<1e-6);
    let short=swing(&link,&d,RATE*0.5).unwrap();
    assert!(out.turns[0].iter().zip(&short.turns[0]).all(|(a,b)|apart(*a,*b)<0.002));
    d.lap.0=quat_axis_angle([0.0,1.0,0.0],0.2);
    let e=swing(&link,&d,RATE).unwrap_err(); assert_eq!((e.code,e.path.as_str()),("physics.fluidRotatingLap","/drive/lap/0")); near(e.received.unwrap().as_f64().unwrap(),0.2,1e-9); assert_eq!(e.allowed["maximum"],1e-6);
    d.lap.0=QID;d.fluid.pop();
    let e=swing(&link,&d,RATE).unwrap_err(); assert_eq!((e.code,e.path.as_str()),("physics.fluidWrenches","/drive/fluid")); assert_eq!(e.received.unwrap()["intervals"],59); assert_eq!(e.allowed["properties"]["intervals"]["const"],60);
}

/// The effective weight is evaluated in the same upright reference as the
/// normal gravity motor, including children's moments. Equal forces at
/// different centres still make a couple; mass alone does not tell it.
#[test]
fn neutral_buoyancy_and_unequal_centres_on_nested_links() {
    let mut l=[rod(None,0.5,2.0,2.0,0.5),rod(Some(0),0.3,1.0,2.0,0.5)];
    l[0].centre=[0.25,0.0,0.0];l[1].joint=[0.5,0.0,0.0];l[1].centre=[0.15,0.0,0.0];
    let mut b=[0,1].map(|i|Buoyancy{force:l[i].mass*GRAVITY,centre:l[i].centre});
    let effective=weight(&l,|_|QID,&b);
    assert!(effective.iter().all(|t|len(*t)<1e-12));
    b[1].centre[0]+=0.04;
    let couple=weight(&l,|_|QID,&b);
    near(couple[0][2],0.04*GRAVITY,1e-12);
    near(couple[1][2],0.04*GRAVITY,1e-12);
}

/// Neutral and half-buoyant powered horizontal links hold their authored
/// pose; limp still responds to the real external force and weight.
#[test]
fn buoyancy_only_changes_the_powered_effective_weight_counter_torque() {
    let link=|freq:f64|{
        let mut l=rod(None,0.5,2.0,freq,0.7);
        l.centre=[0.25,0.0,0.0];l.axis=Some([0.0,0.0,1.0]);l.hinge=true;l
    };
    let make=|share:f64|{
        let mut d=drive(1,1.0,60.0,false,|_|(QID,[0.0;3]));
        d.fluid=vec![vec![Wrench{force:[0.0,share*2.0*GRAVITY,0.0],moment:[0.0;3]}];d.aim[0].len()-1];
        d.buoyancy=vec![Buoyancy{force:share*2.0*GRAVITY,centre:[0.25,0.0,0.0]}];d
    };
    for freq in [1.5,5.0] {
        for share in [0.5,1.0] {
            let d=make(share);let s=swing(&[link(freq)],&d,RATE).unwrap();
            assert!(s.turns[0].iter().all(|q|angle(*q).abs()<1e-4),"{freq} {share}");
            near(s.fluid_impulse[1],share*2.0*GRAVITY,1e-9);
            near(s.pull.0,(1.0-share)*2.0*GRAVITY,0.03);
        }
    }
    // Same buoyancy and gravity magnitude, distinct physical centres: the
    // powered motor cancels the couple in its upright aim; limp does not.
    let mut couple=make(1.0);
    couple.buoyancy[0].centre[0]+=0.04;
    for row in &mut couple.fluid { row[0].moment[2]=0.04*2.0*GRAVITY; }
    let a=swing(&[link(2.0)],&couple,RATE).unwrap();
    assert!(a.turns[0].iter().all(|q|angle(*q).abs()<1e-4));
    let b=swing(&[link(0.0)],&couple,RATE).unwrap();
    assert!(angle(*b.turns[0].last().unwrap())>0.1);
    let mut neutral=make(1.0);
    let no=make(0.5);
    let a=swing(&[link(0.0)],&neutral,RATE).unwrap();
    assert!(a.turns[0].iter().all(|q|angle(*q).abs()<1e-4));
    let b=swing(&[link(0.0)],&no,RATE).unwrap();
    assert!(angle(*b.turns[0].last().unwrap()) < -0.5);
    neutral.buoyancy.clear();
    let c=swing(&[link(0.0)],&neutral,RATE).unwrap();
    assert_eq!(a.turns,c.turns,"limp must not use the compensation");
    let mut no_trim=no.clone();no_trim.buoyancy.clear();
    assert_eq!(b.turns,swing(&[link(0.0)],&no_trim,RATE).unwrap().turns);
    let original=drive(1,1.0,60.0,false,|_|(QID,[0.0;3]));
    assert_eq!(swing(&[link(2.0)],&original,RATE).unwrap().turns,swing(&[link(2.0)],&make(0.0),RATE).unwrap().turns);
}

#[test]
fn held_rejects_any_fluid_drive_before_dispatch() {
    let links = hung(1.0, 2.0, 1.0, 0.5);
    let mut d = hang(0.0, 1.0, 0.1);
    d.fluid = vec![vec![Wrench::default(); links.len()]; d.aim[0].len()-1];
    let e=swing(&links,&d,RATE).unwrap_err(); assert_eq!((e.code,e.path.as_str()),("physics.heldFluid","/drive/held")); let r=e.received.unwrap(); assert!(r["held"].as_u64().unwrap()>0 && (r["fluidIntervals"].as_u64().unwrap()>0 || r["buoyancyPieces"].as_u64().unwrap()>0)); assert_eq!(e.allowed["anyOf"][0]["properties"]["held"]["const"],0);
    d.fluid.clear();
    d.buoyancy = vec![Buoyancy::default(); links.len()];
    let e=swing(&links,&d,RATE).unwrap_err(); assert_eq!((e.code,e.path.as_str()),("physics.heldFluid","/drive/held")); let r=e.received.unwrap(); assert!(r["held"].as_u64().unwrap()>0 && (r["fluidIntervals"].as_u64().unwrap()>0 || r["buoyancyPieces"].as_u64().unwrap()>0)); assert_eq!(e.allowed["anyOf"][0]["properties"]["held"]["const"],0);
}
