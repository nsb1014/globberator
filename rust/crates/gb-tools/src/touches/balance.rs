//! `motion balance`: what holds a creature up in a clip, whether that is enough, and what each foot and joint carries.
//!
//! It works backwards. The weights of `rig mass` move as the finished clip says, and Newton's laws say what push that takes. The
//! skin that is on the ground, and what is said to be held, can give some push. What they can't give is what the clip owes to
//! nothing. No clip is changed, and none has to be in balance: a swimmer is carried by water, and a cartoon by nothing at all.
use super::swing::{named, pose, turned};
use super::*;
use crate::behavior::ground::{hull, margin};
use anyhow::anyhow;
use gb_physics::share::{share, Push, Rest};
use gb_physics::{turn_of, GRAVITY};
use gb_rig::Asset;
use gb_rig::mass::{masses, COLUMNS};

pub struct Args { pub clip: String,
    /// What something outside the creature holds, for all of the clip or from one second to another.
    pub held: Vec<String>, pub friction: Option<f64>, pub over: Option<f64>, pub voxel: Option<f64> }

const FRICTION: f64 = 0.5;
/// Skin this near the ground stands on it, as a share of the creature's height. Soles sink or hover by a little less.
const NEAR: f64 = 0.01;
/// What is missing counts from this share of the weight, or of the weight at the creature's height for a twist, and how far past
/// its feet it leans from this share of the height. Weights and soles aren't known better.
const SOME: f64 = 0.05;
const LEANS: f64 = 0.02;
/// It leans or slips only where it presses on the ground by this share of its weight. With less, missing says it better.
const PRESSES: f64 = 0.5;

/// Everything at one frame, in metres and where the clip has taken it.
#[derive(Clone)]
struct Frame { bones: Vec<(Quat, V3)>, middles: Vec<V3>, stands: Vec<(usize, Vec<V3>)> }
impl Frame {
    /// The same a whole loop later or earlier.
    fn moved(&self, q: Quat, by: V3) -> Frame {
        let to = |p: &V3| add(quat_rotate(q, *p), by);
        Frame { bones: self.bones.iter().map(|(r, p)| (quat_mul(q, *r), to(p))).collect(), middles: self.middles.iter().map(to).collect(), stands: self.stands.iter().map(|(g, v)| (*g, v.iter().map(to).collect())).collect() }
    }
}

/// `NAME` or `NAME@FROM-TO`.
fn holding(asset: &Asset, recipe: &Recipe, text: &str, d: f64) -> Result<Vec<(usize, [f64; 2])>> {
    let (name, when) = match text.split_once('@') {
        None => (text, [0.0, d]),
        Some((n, w)) => {
            let t: Vec<f64> = w.split('-').filter_map(|x| x.parse().ok()).collect();
            ensure!(t.len() == 2 && t[0] < t[1] && t[0] >= 0.0 && t[1] <= d + 1e-6, "--held: {text} gives no time in the clip. Write NAME@0.2-0.8, in seconds up to {}", round_dp(d, 3));
            (n, [t[0], t[1]])
        }
    };
    let bones = named(asset, recipe, name).map_err(|e| anyhow!("{}", e.to_string().replacen("--part", "--held", 1)))?;
    // A limb is held by its end.
    let ends: Vec<usize> = bones.iter().copied().filter(|b| !bones.iter().any(|x| asset.bones[*x].parent == Some(*b))).collect();
    Ok(ends.into_iter().map(|b| (b, when)).collect())
}

pub fn command(path: &Path, a: &Args, out: Option<&Path>) -> Result<Value> {
    let began = std::time::Instant::now();
    ensure!(path.extension().is_none_or(|e| e != "glb"), "motion balance needs the weights, which are in the recipe and not in an exported file such as {}. Give it the recipe that made this", path.display());
    let source = Recipe::load(path)?;
    let recipe = source.clone().expanded()?.into_owned();
    let asset = gb_rig::assemble(&recipe, &gb_rig::AssembleOptions { voxel: a.voxel, ..Default::default() })?;
    let s = gb_game::resolve_scale(&asset, &recipe, None)?.meters_per_unit;
    let name = |b: usize| asset.bones[b].name.as_str();
    let r = |x: f64| round_sig(x, 3);
    let one = |c: Vec<gb_motion::Clip>| c.into_iter().next().with_context(|| format!("no clip is called {:?}", a.clip));
    let only = std::slice::from_ref(&a.clip);
    let clip = one(gb_motion::build_clips(&asset, &recipe, Some(only))?)?;
    let posed = one(gb_motion::posed_clips(&asset, &recipe, Some(only))?)?;
    let (n, d) = (clip.times.len(), *clip.times.last().unwrap() as f64);
    ensure!(n > 3 && d > 0.0, "{} has too few frames to say how it moves", a.clip);
    let steps = n - 1;
    let fps = steps as f64 / d;
    let times: Vec<f64> = (0..n).map(|f| d * f as f64 / steps as f64).collect();
    let looped = posed.report["loop"] != json!(false);

    let weights = masses(&asset, &recipe, s, COLUMNS)?;
    let heavy: Vec<usize> = (0..asset.bones.len()).filter(|b| weights.bones[*b].mass > 0.0).collect();
    let whole: f64 = heavy.iter().map(|b| weights.bones[*b].mass).sum();
    ensure!(whole > 0.0, "nothing in {} has a weight. globberator rig mass {} says why", recipe.name(), path.display());
    let (load, high) = (whole * GRAVITY, { let (lo, hi) = asset.bounds(); (hi[1] - lo[1]) * s });

    // Where the clip takes it. On a treadmill the ground slides back, which is the same as going on over ground that stands still.
    let mut way: Vec<(Quat, V3)> = gb_motion::loose::journey(&posed, false).into_iter().map(|(q, p)| (q, scale(p, s))).collect();
    let speed = posed.report["speed"].as_f64().unwrap_or(0.0);
    if looped && way.iter().all(|w| len(sub(w.1, way[0].1)) < 1e-6 && w.0 == way[0].0) { for (w, t) in way.iter_mut().zip(&times) { w.1 = [0.0, 0.0, speed * s * t]; } }

    // What stands: for each foot, or whatever else is down, its skin near the ground.
    let spans: Vec<(f64, f64)> = j::rows(&clip.report["groundTimes"]).into_iter().filter(|s| s.len() == 2).map(|s| (s[0], s[1])).collect();
    // A gait that doesn't say is on the ground, as for the checks.
    let grounded = clip.report["grounded"] != json!(false);
    let there = |t: f64| grounded && (spans.is_empty() || spans.iter().any(|s| t >= s.0 - 1e-6 && t <= s.1 + 1e-6));
    let shown = Shown::clay(asset.clone(), vec![clip.clone()], &recipe, rows(&source))?;
    let level = shown.level(0)?;
    let limb_of = |b: usize| std::iter::successors(Some(b), |b| asset.bones[*b].parent).find_map(|x| asset.layout.limbs.iter().find(|(_, l)| l.bones.iter().any(|n| *n == asset.bones[x].name)).map(|(k, _)| k.clone()));
    let mut kinds: Vec<(String, usize)> = vec![];
    // A limb stands as one, and other skin by its bone. The first bone of a kind says where it belongs.
    let kind: Vec<usize> = (0..asset.bones.len()).map(|b| { let k = limb_of(b).unwrap_or_else(|| name(b).to_string()); kinds.iter().position(|x| x.0 == k).unwrap_or_else(|| { kinds.push((k, b)); kinds.len() - 1 }) }).collect();
    let lead: Vec<usize> = level.joints.iter().zip(&level.weights).map(|(j, w)| j[(0..4).max_by(|a, b| w[*a].total_cmp(&w[*b]).then(b.cmp(a))).unwrap()]).collect();
    let frames: Vec<Frame> = (0..n).into_par_iter().map(|f| {
        let (q, p) = pose(&asset, &clip, times[f]).0.world_all();
        let (turn, to) = way[f];
        let bones: Vec<(Quat, V3)> = q.iter().zip(&p).map(|(q, p)| (quat_mul(turn, *q), add(quat_rotate(turn, scale(*p, s)), to))).collect();
        let middles = bones.iter().enumerate().map(|(b, (q, p))| add(*p, quat_rotate(*q, sub(weights.bones[b].at, scale(asset.bones[b].rest, s))))).collect();
        let mut stands = vec![];
        if there(times[f]) {
            let skin = shown.pose(0, Some((&a.clip, times[f])))?;
            let mut by: BTreeMap<usize, Vec<[f64; 2]>> = BTreeMap::new();
            for (v, c) in skin.p.chunks_exact(3).enumerate() {
                let p = add(quat_rotate(turn, [c[0] as f64, c[1] as f64, c[2] as f64]), to);
                if p[1] < NEAR * high { by.entry(kind[lead[v]]).or_default().push([p[0], p[2]]); }
            }
            stands = by.into_iter().map(|(k, v)| (k, hull(v).into_iter().map(|p| [p[0], 0.0, p[1]]).collect())).collect();
        }
        Ok(Frame { bones, middles, stands })
    }).collect::<Result<_>>()?;
    let lap = { let ((q0, p0), (q1, p1)) = (way[0], way[n - 1]); let q = quat_mul(q1, quat_conj(q0)); (q, sub(p1, quat_rotate(q, p0))) };

    // How long each answer is a mean over: about as long as the body takes to fall a twentieth of its height, so that a mouse is
    // looked at more closely than an elephant. A pose that is a hair off from one frame to the next is no blow.
    let over = a.over.unwrap_or(0.3 * (high / GRAVITY).sqrt());
    let half = (((over * fps + 1.0) / 2.0).round() as usize).clamp(1, (steps / 2).max(1));
    // A loop goes on before and after. A clip that plays once is only known while it lasts.
    let pad = if looped { half + 1 } else { 0 };
    let back = { let q = quat_conj(lap.0); (q, scale(quat_rotate(q, lap.1), -1.0)) };
    let all: Vec<Frame> = (0..n + 2 * pad).map(|k| if k < pad { frames[k + steps - pad].moved(back.0, back.1) } else if k >= pad + n { frames[k - pad - steps].moved(lap.0, lap.1) } else { frames[k - pad].clone() }).collect();
    // The push and the twist, about one fixed place, that each bone has in it between every two frames.
    let has: Vec<Vec<Push>> = all.windows(2).map(|w| heavy.iter().map(|b| {
        let m = &weights.bones[*b];
        let (at, to) = (w[0].middles[*b], w[1].middles[*b]);
        let force = scale(sub(to, at), fps * m.mass);
        let (q0, q1) = (w[0].bones[*b].0, w[1].bones[*b].0);
        let spin = scale(turn_of(quat_mul(q1, quat_conj(q0))), fps);
        let (i, k) = (turned(m.turn, q0), turned(m.turn, q1));
        let [xx, yy, zz, xy, yz, zx]: [f64; 6] = std::array::from_fn(|x| 0.5 * (i[x] + k[x]));
        let own = [xx * spin[0] + xy * spin[1] + zx * spin[2], xy * spin[0] + yy * spin[1] + yz * spin[2], zx * spin[0] + yz * spin[1] + zz * spin[2]];
        Push { force, turn: add(cross(scale(add(at, to), 0.5), force), own) }
    }).collect()).collect();

    let friction = a.friction.unwrap_or(FRICTION);
    let mut held: Vec<(usize, [f64; 2])> = vec![];
    for h in &a.held { held.extend(holding(&asset, &recipe, h, d)?); }
    // A grip on a place that stands still is one the clip already tells of. A foot that is pinned to the ground only stands there,
    // also while its heel comes up.
    let stood = |b: usize, w: [f64; 2]| frames.iter().zip(&times).any(|(x, t)| *t >= w[0] - 1e-6 && *t <= w[1] + 1e-6 && x.stands.iter().any(|s| s.0 == kind[b]));
    for h in j::arr(&clip.report, "holds").iter().filter(|h| h["holds"] == "scene") {
        let Some(b) = h["by"].as_str().and_then(|b| asset.bone_index.get(b).copied()) else { continue };
        for k in j::rows(&h["firmKeys"]) { if k.len() == 2 { if !stood(b, [k[0], k[1]]) && !held.iter().any(|x| x.0 == b && x.1 == [k[0], k[1]]) { held.push((b, [k[0], k[1]])); } } }
    }
    held.sort_by(|a, b| a.0.cmp(&b.0).then(a.1[0].total_cmp(&b.1[0])));

    struct Now { need: Push, middle: V3, who: Vec<(bool, usize)>, grips: Vec<V3>, gives: Vec<Push>, left: Push, feet: Vec<[f64; 2]>, lean: Option<(f64, V3, V3)>, joints: Vec<f64> }
    let below: Vec<Vec<usize>> = (0..asset.bones.len()).map(|b| (0..heavy.len()).filter(|i| std::iter::successors(Some(heavy[*i]), |x| asset.bones[*x].parent).any(|x| x == b)).collect()).collect();
    let on: Vec<Now> = (0..n).into_par_iter().map(|f| {
        let f = f + pad;
        let (from, to) = (f.saturating_sub(half), (f + half - 1).min(all.len() - 2));
        let (from, to) = if to > from { (from, to) } else if from > 0 { (from - 1, to) } else { (from, to + 1) };
        let rate = fps / (to - from) as f64;
        let between = from + 1..=to;
        let mean = |get: &dyn Fn(&Frame) -> V3| scale(between.clone().fold([0.0; 3], |s, k| add(s, get(&all[k]))), 1.0 / (to - from) as f64);
        let needs = |i: usize| {
            let (a, b) = (&has[from][i], &has[to][i]);
            let up = [0.0, GRAVITY * weights.bones[heavy[i]].mass, 0.0];
            Push { force: add(scale(sub(b.force, a.force), rate), up), turn: add(scale(sub(b.turn, a.turn), rate), cross(mean(&|x| x.middles[heavy[i]]), up)) }
        };
        let each: Vec<Push> = (0..heavy.len()).map(needs).collect();
        let need = each.iter().fold(Push::default(), |s, p| s.plus(p));
        let middle = scale(heavy.iter().fold([0.0; 3], |s, b| add(s, scale(mean(&|x| x.middles[*b]), weights.bones[*b].mass))), 1.0 / whole);
        let mut down: BTreeMap<usize, Vec<[f64; 2]>> = BTreeMap::new();
        for k in between.clone() { for (g, v) in &all[k].stands { down.entry(*g).or_default().extend(v.iter().map(|p| [p[0], p[2]])); } }
        let mut who: Vec<(bool, usize)> = vec![];
        let (mut rests, mut grips) = (vec![], vec![]);
        for (g, v) in &down { who.push((true, *g)); grips.push([0.0; 3]); rests.push(Rest::Floor(hull(v.clone()).into_iter().map(|p| [p[0], 0.0, p[1]]).collect())); }
        let t = times[f - pad];
        for (b, w) in &held { if t >= w[0] - 1e-6 && t <= w[1] + 1e-6 { who.push((false, *b)); let p = mean(&|x| x.bones[*b].1); grips.push(p); rests.push(Rest::Grip(p)); } }
        let (gives, left) = share(need, &rests, friction, middle, high);
        // Where one push from level ground would have to be, and how far that is inside or outside of what stands.
        let feet = hull(down.values().flatten().copied().collect());
        let lean = (need.force[1] > PRESSES * load && !feet.is_empty() && who.iter().all(|w| w.0)).then(|| {
            let p = [need.turn[2] / need.force[1], -need.turn[0] / need.force[1]];
            let edge = (0..feet.len()).map(|i| { let (a, b) = (feet[i], feet[(i + 1) % feet.len()]); let v = [b[0] - a[0], b[1] - a[1]]; let k = if v == [0.0; 2] { 0.0 } else { (((p[0] - a[0]) * v[0] + (p[1] - a[1]) * v[1]) / (v[0] * v[0] + v[1] * v[1])).clamp(0.0, 1.0) }; [a[0] + k * v[0], 0.0, a[1] + k * v[1]] }).min_by(|a, b| (a[0] - p[0]).hypot(a[2] - p[1]).total_cmp(&(b[0] - p[0]).hypot(b[2] - p[1]))).unwrap();
            (margin(p, &feet).unwrap(), [p[0], 0.0, p[1]], edge)
        });
        // What passes through each joint: what all below it needs, less what holds that up.
        let joints = (0..asset.bones.len()).map(|b| {
            if below[b].is_empty() || asset.bones[b].parent.is_none() { return 0.0; }
            let mut p = below[b].iter().fold(Push::default(), |s, i| s.plus(&each[*i]));
            for ((floor, w), g) in who.iter().zip(&gives) {
                let at = if *floor { kinds[*w].1 } else { *w };
                if std::iter::successors(Some(at), |x| asset.bones[*x].parent).any(|x| x == b) || *floor && kind[b] == *w { p = p.plus(&Push { force: scale(g.force, -1.0), turn: scale(g.turn, -1.0) }); }
            }
            len(p.about(mean(&|x| x.bones[b].1)).turn)
        }).collect();
        Now { need, middle, who, grips, gives, left, feet, lean, joints }
    }).collect();

    // Around a loop the last frame is the first.
    let count = if looped { steps } else { n };
    let told = &on[..count];
    let up = |x: f64| round_dp(x / (count as f64 * load), 3) + 0.0;
    let sum = |floor: bool| told.iter().flat_map(|x| x.who.iter().zip(&x.gives)).filter(|(w, _)| w.0 == floor).map(|(_, g)| g.force[1]).sum::<f64>();
    let runs = |yes: &dyn Fn(usize) -> bool| -> Vec<[f64; 2]> {
        let mut v: Vec<[f64; 2]> = vec![];
        let mut last = usize::MAX;
        for f in (0..n).filter(|f| yes(*f)) { match v.last_mut() { Some(s) if last + 1 == f => s[1] = round_dp(times[f], 3), _ => v.push([round_dp(times[f], 3); 2]) } last = f; }
        v
    };
    let most = |get: &dyn Fn(&Now) -> f64| (0..count).fold((f64::NEG_INFINITY, 0), |m, f| { let x = get(&on[f]); if x > m.0 { (x, f) } else { m } });
    let twist = |x: &Now| len(x.left.about(x.middle).turn);
    let mut report = json!({"recipe": path, "clip": a.clip, "units": {"mass": "kg", "time": "s", "force": "N", "turn": "Nm"}, "kg": r(whole), "weightN": r(load), "heightM": r(high),
        "overS": round_dp((2 * half - 1) as f64 / fps, 3), "friction": friction, "metersPerUnit": s});
    let mut next: Vec<String> = vec![];
    report["heldUpBy"] = json!({"ground": up(sum(true)), "held": up(sum(false)), "nothing": up(told.iter().map(|x| x.left.force[1]).sum())});

    // Which way, as the creature faces then.
    let toward = |v: V3, f: usize| { let v = quat_rotate(quat_conj(way[f].0), v); if v[2].abs() > v[0].abs() { if v[2] > 0.0 { "front" } else { "back" } } else if v[0] > 0.0 { "left" } else { "right" } };
    let opposite = |s: &str| match s { "front" => "back", "back" => "front", "left" => "right", _ => "left" };
    let short = |x: &Now| len(x.left.force) > SOME * load || twist(x) > SOME * load * high;
    let lacking = runs(&|f| short(&on[f]));
    if !lacking.is_empty() {
        let (f, at) = most(&|x| len(x.left.force));
        let (t, when) = most(&twist);
        report["missing"] = json!({"mostN": r(f), "timesItsWeight": r(f / load), "way": quat_rotate(quat_conj(way[at].0), on[at].left.force).map(r), "time": round_dp(times[at], 3), "mostNm": r(t), "timeNm": round_dp(times[when], 3), "spans": lacking.iter().take(12).collect::<Vec<_>>()});
        if lacking.len() > 12 { report["missing"]["moreSpans"] = json!(lacking.len() - 12); }
    }
    let leans: Vec<(f64, usize)> = (0..count).filter_map(|f| on[f].lean.map(|l| (l.0, f))).collect();
    if let Some((least, f)) = leans.iter().copied().min_by(|a, b| a.0.total_cmp(&b.0)) {
        let (_, p, edge) = on[f].lean.unwrap();
        let past = |f: usize| on[f].lean.is_some_and(|l| l.0 < -LEANS * high);
        let side = toward(if least < 0.0 { sub(p, edge) } else { sub(edge, p) }, f);
        report["footing"] = json!({"leastInsideM": r(least), "time": round_dp(times[f], 3), "toward": side, "pastItsFeet": runs(&past).iter().take(12).collect::<Vec<_>>()});
        if past(f) { next.push(format!("At {} s it would tip to the {side}: its weight, with how it moves, presses {} m past what stands. Shift the body to the {} by that, slow it there, or put a foot down on that side.", round_dp(times[f], 3), r(-least), opposite(side))); }
    }
    let rub = |x: &Now| if x.need.force[1] > PRESSES * load && !x.who.is_empty() && x.who.iter().all(|w| w.0) { x.need.force[0].hypot(x.need.force[2]) / x.need.force[1] } else { f64::NEG_INFINITY };
    let (slides, at) = most(&rub);
    if slides > f64::NEG_INFINITY {
        report["gripNeeded"] = json!({"friction": r(slides), "time": round_dp(times[at], 3), "toward": toward(on[at].need.force, at)});
        if slides > friction { next.push(format!("At {} s its feet would slip: it needs a friction of {}, and has {friction}. Let it speed up or stop over a longer time, or give --friction for a rougher ground.", round_dp(times[at], 3), r(slides))); }
    }
    // In the air only weight acts, so it has to rise and fall as a ball does.
    let at_time = |t: f64| ((t * fps).round() as usize).min(steps);
    let loose = |x: &Now| x.who.is_empty();
    let floats = runs(&|f| loose(&on[f]) && short(&on[f]));
    if let Some(s) = floats.first() {
        next.push(if floats.len() == 1 && s[0] == 0.0 && s[1] >= round_dp(d, 3) { "Nothing touches the ground or is held. That is right for something that swims, flies or hangs from what isn't in the recipe: missing says what the water, the air or the rope gives. Name what is held with --held.".into() }
            else { format!("From {} to {} s nothing holds it, and it doesn't fall as a thrown ball does, which gains 9.81 m/s downward each second. {}Or change how long it is up. If it holds on to something, name that with --held.", s[0], s[1],
                // As high as a ball goes that is up for so long, from the first frame off the ground to the last.
                if s[1] > s[0] && s[0] > 0.0 && s[1] < round_dp(d, 3) { let (a, b) = (at_time(s[0]), at_time(s[1])); let rose = (a..=b).map(|f| on[f].middle[1]).fold(f64::NEG_INFINITY, f64::max) - 0.5 * (on[a].middle[1] + on[b].middle[1]);
                    format!("Its middle rises {} m there and a ball would rise {}: make that {} times as high. ", r(rose), r(GRAVITY * (s[1] - s[0]).powi(2) / 8.0), r(GRAVITY * (s[1] - s[0]).powi(2) / 8.0 / rose.max(1e-6))) } else { String::new() }) });
    }
    let mut keys: Vec<(bool, usize)> = told.iter().flat_map(|x| x.who.iter().copied()).collect();
    keys.sort_unstable();
    keys.dedup();
    let mut carry: Vec<(f64, Value)> = keys.iter().map(|k| {
        let get = |x: &Now| x.who.iter().position(|w| w == k).map_or([0.0; 3], |i| x.gives[i].force);
        let (n, f) = most(&|x| len(get(x)));
        let mean = told.iter().map(|x| get(x)[1]).sum::<f64>() / count as f64;
        let mut row = json!({"by": if k.0 { kinds[k.1].0.as_str() } else { name(k.1) }, "on": if k.0 { "ground" } else { "held" }, "mostN": r(n), "timesItsWeight": r(n / load), "time": round_dp(times[f], 3), "shareOfWeight": round_dp(mean / load, 3)});
        if !k.0 { row["mostNm"] = json!(r(most(&|x| x.who.iter().position(|w| w == k).map_or(0.0, |i| len(x.gives[i].about(x.grips[i]).turn))).0)); }
        (n, row)
    }).collect();
    carry.sort_by(|a, b| b.0.total_cmp(&a.0));
    report["carries"] = json!(carry.iter().map(|c| &c.1).collect::<Vec<_>>());
    // What nothing gives would pass through some joint too, and which one isn't known.
    let sure = told.iter().filter(|x| !short(x)).count();
    let mut joints: Vec<(f64, Value)> = (0..asset.bones.len()).map(|b| { let (t, f) = most(&|x| if short(x) { 0.0 } else { x.joints[b] }); (t, json!({"bone": name(b), "mostNm": r(t), "time": round_dp(times[f], 3)})) }).filter(|x| x.0 > 0.0).collect();
    joints.sort_by(|a, b| b.0.total_cmp(&a.0));
    report["joints"] = json!(joints.iter().map(|x| &x.1).collect::<Vec<_>>());
    if sure < count { report["jointsAt"] = json!({"shareOfClip": round_dp(sure as f64 / count as f64, 2), "why": "where something is missing, which joints it would load isn't known"}); }
    let unknown: Vec<&str> = (0..asset.bones.len()).filter(|b| weights.known(&asset, *b).is_err()).map(name).collect();
    if !unknown.is_empty() { report["weightNotSure"] = json!(unknown); next.push(format!("The weight of {} isn't sure. globberator rig mass {} says why.", unknown.join(", "), path.display())); }
    if !next.is_empty() { report["next"] = json!(next.join(" ")); }
    report["note"] = json!("Weights are estimates, and pushes are means over overS seconds, so a hard landing is harder for a moment. Several feet can share a load in many ways, and this is the one with the least push. missing is what the clip has and nothing in it gives.");
    if let Some(dir) = out {
        std::fs::create_dir_all(dir)?;
        // The worst of each kind, each time once.
        let mut looks: Vec<(usize, String)> = vec![];
        let mut look = |f: usize, what: &str| if let Some(l) = looks.iter_mut().find(|l| l.0.abs_diff(f) <= half) { l.1 += &format!(" {what}"); } else { looks.push((f, what.into())); };
        if let Some((_, f)) = leans.iter().copied().min_by(|a, b| a.0.total_cmp(&b.0)) { look(f, "edge"); }
        if !lacking.is_empty() { look(most(&|x| len(x.left.force) / load + twist(x) / (load * high)).1, "missing"); }
        look(most(&|x| x.need.force[1]).1, "heaviest");
        let sheet = dir.join("balance.png");
        draw(&level, &shown, &a.clip, &looks, &|f| { let x = &on[f]; Marks { t: times[f], way: way[f], load, high, middle: x.middle, need: x.lean.map(|l| l.1), around: x.feet.clone(), feet: frames[f].stands.iter().map(|s| s.1.clone()).collect(),
            pushes: x.who.iter().zip(&x.gives).zip(&x.grips).filter(|((w, g), _)| !w.0 || g.force[1] > 1e-6 * load)
                .map(|((w, g), grip)| (if w.0 { [g.turn[2] / g.force[1], 0.0, -g.turn[0] / g.force[1]] } else { *grip }, g.force)).collect(), left: x.left.force } })?.save(&sheet)?;
        report["sheet"] = json!(sheet);
        std::fs::write(dir.join("report.json"), serde_json::to_string_pretty(&report)?)?;
    }
    // All of them are in the saved report. The hardest say enough here.
    if joints.len() > 12 { report["joints"].as_array_mut().unwrap().truncate(12); report["moreJoints"] = json!(joints.len() - 12); }
    report["seconds"] = json!(round_dp(began.elapsed().as_secs_f64(), 2));
    Ok(report)
}

struct Marks { t: f64, way: (Quat, V3), load: f64, high: f64, middle: V3, need: Option<V3>, around: Vec<[f64; 2]>, feet: Vec<Vec<V3>>, pushes: Vec<(V3, V3)>, left: V3 }

/// The creature from its side, its front and above, with its middle, what stands, where the push has to be, and each push.
fn draw(l: &Level, shown: &Shown, clip: &str, looks: &[(usize, String)], marks: &dyn Fn(usize) -> Marks) -> Result<Image> {
    let [dark, push, lack, green] = [[30, 30, 30], [30, 90, 200], [215, 40, 90], [40, 140, 90]];
    let (w, h) = (400, 340);
    let mut tiles = vec![];
    for (f, what) in looks {
        let m = marks(*f);
        // As the clip has it in place.
        let home = |p: V3| quat_rotate(quat_conj(m.way.0), sub(p, m.way.1));
        let along = |v: V3| scale(quat_rotate(quat_conj(m.way.0), v), 0.5 * m.high / m.load);
        let skin = shown.pose(0, Some((clip, m.t)))?;
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for c in skin.p.chunks_exact(3) { for k in 0..3 { lo[k] = lo[k].min(c[k] as f64); hi[k] = hi[k].max(c[k] as f64); } }
        for p in [Some(home(m.middle)), m.need.map(home)].into_iter().flatten() { for k in 0..3 { lo[k] = lo[k].min(p[k]); hi[k] = hi[k].max(p[k]); } }
        let scene = dressed(l, &skin, &|_| Some(CLAY));
        for (view, from) in [("side", [1.0, 0.12, 0.0]), ("front", [0.0, 0.12, 1.0]), ("above", [0.001, 1.0, 0.0])] {
            let mid = scale(add(lo, hi), 0.5);
            let d = 0.52 * len(sub(hi, lo)) / 12f64.to_radians().sin();
            let cam = Camera { eye: add(mid, scale(norm(from), d)), target: mid, fov_deg: 24.0, near: 0.05 * d, far: 10.0 * d };
            let mut img = render(&scene, &cam, &Options { width: w, height: h, ground: false, ..Default::default() });
            for v in &m.feet { let mut v: Vec<V3> = v.iter().map(|p| home(*p)).collect(); v.push(v[0]); polyline(&mut img, &cam, &v, green); }
            if m.around.len() > 1 { let mut v: Vec<V3> = m.around.iter().map(|p| home([p[0], 0.0, p[1]])).collect(); v.push(v[0]); polyline(&mut img, &cam, &v, green); }
            for (at, force) in &m.pushes { let a = home(*at); polyline(&mut img, &cam, &[a, add(a, along(*force))], push); dot_at(&mut img, &cam, a, 3, push); }
            let c = home(m.middle);
            polyline(&mut img, &cam, &[c, [c[0], 0.0, c[2]]], dark);
            dot_at(&mut img, &cam, c, 5, dark);
            if len(m.left) > SOME * m.load { polyline(&mut img, &cam, &[c, add(c, along(m.left))], lack); }
            if let Some(p) = m.need { dot_at(&mut img, &cam, home(p), 5, lack); }
            tiles.push((format!("{view} {:.2}s {}", m.t, if view == "side" { what.as_str() } else { "" }), img));
        }
    }
    Ok(contact_sheet(&tiles, 3, Some("Black: middle  Green: what stands  Blue: pushes  Red: where a push is needed")))
}
