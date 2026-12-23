//! `motion clear`: turn a few joints of a clip a little, for a while, so that
//! parts which go into each other no longer do.
//!
//! It measures the posed skin as `motion touch` does, works out which turns move
//! the two apart there, and finds the smallest smooth change that clears them
//! (see `gb_motion::refine`). Joint limits, the most each joint may turn, planted
//! feet, holds, the ground and every other pair of parts are kept. The answer is a
//! row of `motion.corrections` in a copy of the recipe: the clip itself, and the
//! recipe it was given, stay as they were.
use super::*;
use crate::reach::{Body, Limit};
use gb_motion::anim::bend_about;
use gb_motion::correct::{self, Curve};
use gb_motion::refine::{refine, Ask, Kind as Of, Plan, Want};
use gb_motion::{pose_at, posed_skin, Clip, Poser};
use gb_rig::Asset;
use std::collections::{BTreeSet, HashSet};

pub const USAGE: &str = "motion clear RECIPE --clip NAME [--between A,B ...] [--out DIR [--video]] [--from S] [--to S] [--joints BONE[.xyz][=DEG][*COST],...] [--keep BONE,...] [--most DEG] [--gap U] [--ease S] [--ends keep|free] [--id ID] [--voxel V]";

pub struct Args {
    pub clip: String,
    pub between: Vec<String>,
    pub from: Option<f64>,
    pub to: Option<f64>,
    /// `BONE[.xyz][=DEG][*COST]`: the only joints that may turn, about which axes, how far, and how dear.
    pub joints: Vec<String>,
    pub keep: Vec<String>,
    pub most: Option<f64>,
    pub gap: Option<f64>,
    pub ease: Option<f64>,
    pub free_ends: bool,
    pub id: Option<String>,
    pub voxel: Option<f64>,
    pub video: bool,
}

/// The most a joint turns unless it is told otherwise, in degrees.
const MOST: f64 = 25.0;
/// How long before the first touch, and after the last, a change may start and end.
const EASE: f64 = 0.3;
/// How many places of an overlap are looked at. They move by different amounts with the same joint.
const PLACES: usize = 6;
/// What is close enough for a joint limit, in degrees.
const LIMIT: f64 = 0.05;

/// How a joint's limit reads a turn from rest.
enum Range { None, Turn(Limit), /// The bend from the bone above to the one below, in degrees.
    Bend { axis: V3, above: V3, below: V3, low: f64, high: f64 } }

impl Range {
    /// How far past each side of it a turn is, in degrees. Less than 0 is within.
    fn past(&self, q: Quat) -> Vec<f64> {
        let split = |a: V3| {
            let about = (2.0 * dot([q[0], q[1], q[2]], a).atan2(q[3]).to_degrees() + 180.0).rem_euclid(360.0) - 180.0;
            let rest = quat_mul(q, quat_axis_angle(a, -about.to_radians()));
            (about, (2.0 * len([rest[0], rest[1], rest[2]]).atan2(rest[3].abs())).to_degrees())
        };
        match self {
            Range::Turn(Limit::Hinge { axis, min, max, .. }) => { let (t, _) = split(*axis); vec![min.to_degrees() - t, t - max.to_degrees()] }
            Range::Turn(Limit::Swing { axis, cone, twist }) => { let (t, off) = split(*axis); vec![twist[0].to_degrees() - t, t - twist[1].to_degrees(), off - cone.to_degrees()] }
            Range::Bend { axis, above, below, low, high } => { let b = bend_about(*axis, *above, quat_rotate(q, *below)).to_degrees(); vec![low - b, b - high] }
            _ => vec![],
        }
    }
}

/// A joint that may turn: about which axes, in its parent's frame, and how far.
struct Joint { bone: usize, name: String, axes: Vec<V3>, most: f64, dear: f64, range: Range, said: &'static str }

/// A point that must stay where it is: on the ground, or on what a bone holds.
struct Still { t: usize, label: usize, on: On, to: Option<usize>, at: V3 }
enum On { Skin(usize), Bone(usize, V3) }

struct Case<'a> {
    asset: &'a Asset,
    recipe: &'a Recipe,
    /// The clip as it is posed, before what answers to it.
    raw: &'a Clip,
    down: Vec<Vec<bool>>,
    joints: Vec<Joint>,
}

impl Case<'_> {
    fn dofs(&self) -> Vec<(usize, V3)> { self.joints.iter().enumerate().flat_map(|(j, x)| x.axes.iter().map(move |a| (j, *a))).collect() }

    fn curves(&self, plan: &Plan, keys: &[Vec<f64>]) -> Vec<(usize, Curve)> {
        let mut out: Vec<(usize, Curve)> = self.joints.iter().map(|j| (j.bone, Curve { times: plan.times.clone(), keys: vec![[0.0; 3]; plan.times.len()], round: plan.round })).collect();
        for ((j, axis), row) in self.dofs().into_iter().zip(keys) { for (k, x) in row.iter().enumerate() { out[j].1.keys[k] = add(out[j].1.keys[k], scale(axis, *x)); } }
        out
    }

    fn clip(&self, curves: &[(usize, Curve)]) -> Result<Clip> {
        let mut c = self.raw.clone();
        correct::turn(self.asset, &mut c, curves);
        let mut c = [c];
        gb_motion::finish_clips(self.asset, self.recipe, &mut c)?;
        let [c] = c;
        Ok(c)
    }

    /// Each joint's turn in its parent, before any change.
    fn turns(&self, t: f64) -> Vec<Quat> {
        let mut p = Poser::new(self.asset);
        let mut s = vec![[1.0; 3]; p.len()];
        self.raw.sample(t, &mut p.q, &mut p.t, &mut s);
        p.q
    }
}

/// One look at the creature in a clip.
struct Pose { wm: Vec<[f64; 9]>, wp: Vec<V3>, skin: Posed }

fn pose(asset: &Asset, clip: &Clip, t: f64) -> Pose {
    let (wm, wp) = pose_at(asset, Some(clip), t);
    let (p, n) = posed_skin(asset, Some(clip), t);
    Pose { wm, wp, skin: Posed::new(p, n) }
}

/// Where a corner of the skin is, from the bones alone. The feet have no shapes on.
fn point(asset: &Asset, p: &Pose, v: usize) -> V3 {
    let rest = corner(&asset.positions, v);
    (0..4).fold([0.0; 3], |at, k| { let (b, w) = (asset.skin_index[4 * v + k] as usize, asset.skin_weight[4 * v + k] as f64); if w == 0.0 { at } else { add(at, scale(add(p.wp[b], mv(&p.wm[b], sub(rest, asset.bones[b].rest))), w)) } })
}

fn mv(m: &[f64; 9], v: V3) -> V3 { [0, 1, 2].map(|r| m[r] * v[0] + m[3 + r] * v[1] + m[6 + r] * v[2]) }
/// The way a bone sees a direction in the world.
fn back(m: &[f64; 9], v: V3) -> V3 {
    let c = [[m[0], m[1], m[2]], [m[3], m[4], m[5]], [m[6], m[7], m[8]]];
    let d = dot(c[0], cross(c[1], c[2]));
    [dot(cross(c[1], c[2]), v) / d, dot(cross(c[2], c[0]), v) / d, dot(cross(c[0], c[1]), v) / d]
}
fn corner(p: &[f32], v: usize) -> V3 { [0, 1, 2].map(|k| p[3 * v + k] as f64) }

/// Which way each joint's axes turn it in a pose, and how a place moves with each.
struct Moves { axes: Vec<V3>, joints: Vec<V3> }

impl Moves {
    fn new(case: &Case, dofs: &[(usize, V3)], p: &Pose, turned: &[V3]) -> Moves {
        let bone = |j: usize| case.joints[j].bone;
        Moves {
            axes: dofs.iter().map(|&(j, a)| { let v = bent(turned[j], a); case.asset.bones[bone(j)].parent.map_or(v, |q| { let w = mv(&p.wm[q], v); scale(norm(w), len(v)) }) }).collect(),
            joints: dofs.iter().map(|d| p.wp[bone(d.0)]).collect(),
        }
    }
    /// How a place moves with one axis, where `on` is how much of it goes with the joint.
    fn of(&self, k: usize, on: f64, at: V3) -> V3 { scale(cross(self.axes[k], sub(at, self.joints[k])), on) }
}

/// How much of a corner of the skin goes with a joint.
fn goes(case: &Case, l: &Level, v: usize, joint: usize) -> f64 { (0..4).filter(|&c| case.down[joint][l.joints[v][c]]).map(|c| l.weights[v][c]).sum() }

/// How the second place comes away from the first with each axis.
fn parting(case: &Case, l: &Level, dofs: &[(usize, V3)], m: &Moves, spots: [Spot; 2], points: [V3; 2]) -> Vec<V3> {
    (0..dofs.len()).map(|k| {
        let j = case.joints[dofs[k].0].bone;
        let go = |s: Spot, at: V3| (0..3).fold([0.0; 3], |v, c| add(v, scale(m.of(k, goes(case, l, l.mesh.indices[3 * s.face + c] as usize, j), at), s.share[c])));
        sub(go(spots[0], points[0]), go(spots[1], points[1]))
    }).collect()
}

/// Where a place that must stay is, where it should be, and how one goes from the other with each axis.
fn strays(case: &Case, l: &Level, dofs: &[(usize, V3)], m: &Moves, p: &Pose, s: &Still) -> (V3, Vec<V3>) {
    let rides = |b: usize, at: V3| -> Vec<V3> { (0..dofs.len()).map(|k| m.of(k, case.down[case.joints[dofs[k].0].bone][b] as u8 as f64, at)).collect() };
    let (at, own) = match s.on {
        On::Skin(v) => { let at = point(case.asset, p, v); (at, (0..dofs.len()).map(|k| m.of(k, goes(case, l, v, case.joints[dofs[k].0].bone), at)).collect()) }
        On::Bone(b, o) => { let at = add(p.wp[b], mv(&p.wm[b], o)); (at, rides(b, at)) }
    };
    let (goal, other) = match s.to { None => (s.at, vec![[0.0; 3]; dofs.len()]), Some(b) => { let g = add(p.wp[b], mv(&p.wm[b], s.at)); (g, rides(b, g)) } };
    (sub(at, goal), own.iter().zip(&other).map(|(a, b)| sub(*a, *b)).collect())
}

/// The part of `rows` that is left when nothing along `fixed` may change.
fn loose(mut rows: [Vec<f64>; 3], fixed: Vec<Vec<f64>>) -> [Vec<f64>; 3] {
    let along = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let off = |v: &mut Vec<f64>, u: &[f64]| { let s = along(v, u); for (x, y) in v.iter_mut().zip(u) { *x -= s * y; } };
    let most = fixed.iter().map(|f| along(f, f).sqrt()).fold(0.0, f64::max);
    let mut held: Vec<Vec<f64>> = vec![];
    for mut f in fixed {
        for _ in 0..2 { for h in &held { off(&mut f, h); } }
        let a = along(&f, &f).sqrt();
        // What is hardly new is only rounding.
        if a > 0.02 * most { for x in &mut f { *x /= a; } held.push(f); }
    }
    for r in &mut rows { for h in &held { off(r, h); } }
    rows
}

/// How the axis a joint turns about moves with a small change of the turn it already has.
fn bent(v: V3, d: V3) -> V3 {
    let a = len(v);
    if a < 1e-6 { return d; }
    let c = cross(v, d);
    add(d, add(scale(c, (1.0 - a.cos()) / (a * a)), scale(cross(v, c), (a - a.sin()) / (a * a * a))))
}

/// One way of measuring a pair, and what it must be at each look.
struct Watched<'a> { pair: &'a Pair, /// The least room at each look, less than 0 where one may be in the other.
    room: Vec<f64>, /// They touch then, and must go on touching.
    meet: Vec<bool>, kind: Of, label: usize }

/// How far apart a reading says they are, less than 0 when one is in the other.
fn apart(r: &Reading) -> Option<f64> { if r.depth > 0.0 { Some(-r.depth) } else { r.gap } }

/// The joints `--joints` names, with what it says of each.
fn asked(text: &str, asset: &Asset) -> Result<(usize, Option<String>, Option<f64>, f64)> {
    let (text, dear) = match text.split_once('*') { Some((a, b)) => (a, b.parse::<f64>().ok().filter(|x| *x > 0.0 && x.is_finite()).with_context(|| format!("--joints {text}: the cost after * is a number above 0"))?), None => (text, 1.0) };
    let (text, most) = match text.split_once('=') { Some((a, b)) => (a, Some(b.parse::<f64>().ok().filter(|x| *x > 0.0 && *x <= 90.0).with_context(|| format!("--joints {text}: the degrees after = go up to 90"))?)), None => (text, None) };
    let (name, axes) = match text.rsplit_once('.') { Some((a, b)) if !b.is_empty() && b.chars().all(|c| "xyz".contains(c)) => (a, Some(b.to_string())), _ => (text, None) };
    let bone = *asset.bone_index.get(name).with_context(|| format!("no bone is called {name:?}. There are {}", asset.bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>().join(", ")))?;
    Ok((bone, axes, most, dear))
}

/// What each limb says of its inner joints: the bend it allows, or only the way it bends.
fn ranges(recipe: &Recipe, asset: &Asset) -> Result<(Vec<Range>, Vec<Option<V3>>)> {
    let body = Body::new(recipe, asset)?;
    let (mut out, mut hinge): (Vec<Range>, Vec<Option<V3>>) = (body.limits.iter().map(|l| match l { Limit::Free => Range::None, l => Range::Turn(l.clone()) }).collect(), vec![None; asset.bones.len()]);
    if asset.layout.spine.is_none() || asset.layout.limbs.is_empty() { return Ok((out, hinge)); }
    let rig = gb_motion::anim::AnimRig::from_asset(asset, recipe)?;
    for l in &rig.limbs {
        for k in 1..l.joints.len().saturating_sub(1) {
            let Some(&bone) = l.bones.get(k) else { continue };
            let (above, below) = (sub(l.joints[k], l.joints[k - 1]), sub(l.joints[k + 1], l.joints[k]));
            if let (Range::Turn(Limit::Hinge { axis, min, max, reference }), "bendLimits") = (&out[bone], body.sources[bone]) {
                out[bone] = Range::Bend { axis: *axis, above, below, low: (min + reference).to_degrees(), high: (max + reference).to_degrees() };
            } else if matches!(out[bone], Range::None) && !l.joint_any.get(k - 1).copied().unwrap_or(false) {
                let a = cross(above, below);
                if len(a) > 0.05 * len(above) * len(below) { hinge[bone] = Some(norm(a)); }
            }
        }
    }
    Ok((out, hinge))
}

fn whole(l: &Level, k: usize) -> Side { Side { name: l.groups[k].0.clone(), parts: l.groups[k].1.clone(), bones: vec![] } }

/// Look for a change that clears the pairs, and write it to a copy of the recipe.
pub fn command(path: &Path, a: &Args, out: Option<&Path>) -> Result<Value> {
    let began = std::time::Instant::now();
    ensure!(path.extension().is_none_or(|e| e != "glb"), "motion clear changes a recipe, and {} is an exported file. Give it the recipe that made this", path.display());
    let source = Recipe::load(path)?;
    let mut given = source.0.clone();
    let id = a.id.clone().unwrap_or_else(|| std::iter::once(a.clip.clone()).chain(a.between.iter().map(|b| b.replace(',', "-"))).collect::<Vec<_>>().join("-"));
    // An answer to the same question is replaced, not corrected again.
    correct::read(&source)?;
    let mut rows: Vec<Value> = j::arr(source.get("motion"), "corrections").to_vec();
    let slot = rows.iter().position(|r| r["id"] == id.as_str());
    if let Some(i) = slot { rows.remove(i); given["motion"]["corrections"] = json!(rows); }
    let base = Recipe::from_value(given.clone())?;
    let recipe = base.expanded()?.into_owned();
    let asset = gb_rig::assemble(&recipe, &gb_rig::AssembleOptions { voxel: a.voxel, ..Default::default() })?;
    let metres = gb_game::resolve_scale(&asset, &recipe, None)?.meters_per_unit;
    let raw = gb_motion::posed_clips(&asset, &recipe, Some(std::slice::from_ref(&a.clip)))?.into_iter().next().with_context(|| format!("no clip is called {:?}", a.clip))?;
    let looped = raw.report["loop"] != json!(false);
    let n = asset.bones.len();
    let up = |b: usize| std::iter::successors(Some(b), |&b| asset.bones[b].parent);
    let down: Vec<Vec<bool>> = { let mut d = vec![vec![false; n]; n]; for b in 0..n { for j in up(b) { d[j][b] = true; } } d };
    let mut case = Case { asset: &asset, recipe: &recipe, raw: &raw, down, joints: vec![] };
    let before = case.clip(&[])?;
    let shown = |clip: Clip| Shown { from: From::Clay(Box::new(asset.clone()), vec![clip]), built: Built { rows: super::rows(&base), onto: Some(super::onto(&asset.layout, &recipe).into_iter().map(|p| (asset.regions[p[0]].clone(), asset.regions[p[1]].clone())).collect()) }, bones: asset.bones.iter().map(|b| Bone { name: b.name.clone(), parent: b.parent }).collect(), unit: 1.0 };
    let was = shown(before.clone());
    let l = was.level(0)?;
    let enough = 1e-3 * l.mesh.height();
    let (d, keys, events) = was.times(&a.clip)?;
    let span = (a.from.unwrap_or(0.0).max(0.0), a.to.unwrap_or(d).min(d));
    ensure!(span.0 < span.1, "{} is {d:.3} s long, which leaves nothing between --from and --to", a.clip);
    let (mut meant, _) = held(&recipe, std::slice::from_ref(&a.clip));
    meant.extend(Meant::read(&recipe)?);
    let said: Said = meant.iter().map(|m| Ok((m, pairs(&l, &m.between[0], &m.between[1]).with_context(|| format!("{}/between", m.path))?))).collect::<Result<_>>()?;
    let judge = |s: &[Side; 2], p: &Pair| super::judge(s, Some(p), &said, 1.0, enough);
    let patches = Patches::default();
    let pair_of = |s: &[Side; 2]| pair_up(&l, &patches, s, None);

    // The pairs to clear: those named, or every two parts that overlap.
    let mut todo: Vec<[Side; 2]> = vec![];
    for b in &a.between {
        let (x, y) = b.split_once(',').with_context(|| format!("--between is two parts, A,B: got {b:?}"))?;
        for p in pairs(&l, x.trim(), y.trim())? { if !todo.contains(&p) { todo.push(p); } }
    }
    let named = !todo.is_empty();
    let middles = |k: &[f64]| -> Vec<f64> { k.windows(2).map(|w| 0.5 * (w[0] + w[1])).collect() };
    let mut times: Vec<f64> = keys.iter().copied().chain(middles(&keys)).chain(events).chain([span.0, span.1]).filter(|t| *t >= span.0 && *t <= span.1).collect();
    times.sort_by(f64::total_cmp);
    times.dedup_by(|x, y| (*x - *y).abs() < 1e-6);
    let every: Vec<([Side; 2], Pair)> = (0..l.groups.len()).flat_map(|x| (x + 1..l.groups.len()).map(move |y| (x, y))).collect::<Vec<_>>().into_par_iter()
        .filter_map(|(x, y)| { let s = [whole(&l, x), whole(&l, y)]; let p = pair_of(&s).ok()?; Some((s, p)) }).collect();
    // What every two parts do to each other to begin with, so that nothing else is made worse.
    // How deep they go into each other, how deep in the seat of their join, and how much of that is new.
    let all_depths = |clip: &Clip, times: &[f64]| -> Vec<Vec<[f64; 3]>> { times.par_iter().map(|&t| { let p = pose(&asset, clip, t).skin; p.cross_all(&l.mesh); every.iter().map(|(_, x)| { let m = x.measure_touch(&l.mesh, &p, enough); [m.depth, m.set, m.seat] }).collect() }).collect() };
    let mut depths = all_depths(&before, &times);
    // Two that overlap at rest need a change of shape or place, unless one is a limb, which a
    // clip can hold away. The others are only tried if they are asked for.
    let mut built_in: Vec<[&str; 2]> = vec![];
    if !named {
        let still = was.pose(0, None)?;
        let limbs: Vec<String> = asset.layout.limbs.iter().map(|(_, l)| format!("{}{}", l.uid, l.suffix)).collect();
        for (i, (s, p)) in every.iter().enumerate() {
            let j = judge(s, p);
            let over = |t: usize| depths[t][i][0] - j.on(&a.clip, times[t]).map_or(0.0, |m| j.meant[m].depth);
            if !(0..times.len()).any(|t| over(t) > enough) { continue; }
            if !s.iter().any(|s| limbs.contains(&s.name)) && p.measure_touch(&l.mesh, &still, enough).depth > enough { built_in.push([&s[0].name, &s[1].name]); } else { todo.push(s.clone()); }
        }
    }
    let own: Vec<([Side; 2], Pair, Judge)> = todo.iter().map(|s| { let p = pair_of(s).map_err(anyhow::Error::msg)?; let j = judge(s, &p); Ok((s.clone(), p, j)) }).collect::<Result<_>>()?;
    let gap = a.gap.unwrap_or(0.0);
    let room = |j: &Judge, t: f64| j.on(&a.clip, t).map_or(gap, |m| match j.meant[m].kind { Kind::Clear => j.meant[m].gap.max(gap), _ => -j.meant[m].depth });
    let survey = |clip: &Clip, times: &[f64]| -> Vec<Vec<Reading>> { times.par_iter().map(|&t| { let p = pose(&asset, clip, t).skin; own.iter().map(|(_, x, _)| x.measure(&l.mesh, &p, enough)).collect() }).collect() };
    let first = survey(&before, &times);
    let mm = |x: f64| r(x * metres);
    // What is meant of two parts holds in the seat of their join as well, and there a pair can
    // be too deep though nothing past it is. Turning joints away from skin won't show or mend that.
    let whole_depth = |j: &Judge, t: f64, x: &[f64; 3]| if j.shared || j.on(&a.clip, t).is_none() { x[0] } else { x[0].max(x[1]) };
    let seats = |all: &[Vec<[f64; 3]>], times: &[f64]| -> [Vec<Value>; 2] {
        let mut out = [vec![], vec![]];
        for (i, (s, pair)) in every.iter().enumerate().filter(|(_, (s, _))| !named || own.iter().any(|(o, ..)| same_two(o, s))) {
            let j = judge(s, pair);
            let limit = |t: usize| j.on(&a.clip, times[t]).map(|m| j.meant[m].depth);
            let over = |t: usize| { let x = &all[t][i]; limit(t).map_or(0.0, |most| if x[0] - most > enough { 0.0 } else if j.shared { x[2] - most - super::MILD * j.reach } else { x[1] - most }) };
            let Some((t, by)) = (0..times.len()).map(|t| (t, over(t))).max_by(|x, y| x.1.total_cmp(&y.1).then(y.0.cmp(&x.0))) else { continue };
            if by > enough { out[j.shared as usize].push(json!({"between": [s[0].name, s[1].name], "time": r(times[t]), "depthM": mm(all[t][i][if j.shared { 2 } else { 1 }]), "limitM": mm(limit(t).unwrap_or(0.0)), "path": j.meant[j.on(&a.clip, times[t]).unwrap()].path})); }
        }
        out
    };
    let tell_seats = |report: &mut Value, all: &[Vec<[f64; 3]>], times: &[f64]| {
        let [deep, unsure] = seats(all, times);
        if report["cleared"] == true && !unsure.is_empty() { report["cleared"] = Value::Null; }
        if !deep.is_empty() { report["cleared"] = json!(false); }
        for (key, rows, next) in [("seatTooDeep", deep, "Past the limit in the seat where one is mounted on the other. motion clear can't mend that. Bend the part less, mount it less deep, or allow more depth in motion.touches."),
            ("unmeasured", unsure, "These are one skin, so a deep fold at their join can't be told from a bend. Look at it.")] {
            if !rows.is_empty() { report[key] = json!({"pairs": rows, "next": next}); }
        }
    };
    // Short of its room, by more than what is close enough.
    let short = |i: usize, t: f64, r: &Reading| apart(r).map_or(0.0, |x| room(&own[i].2, t) - x).max(0.0);
    let bad: Vec<(usize, usize)> = (0..times.len()).flat_map(|t| (0..own.len()).map(move |i| (t, i))).filter(|&(t, i)| short(i, times[t], &first[t][i]) > enough).collect();
    let most_short = bad.iter().map(|&(t, i)| short(i, times[t], &first[t][i])).fold(0.0, f64::max);
        let mut report = json!({"recipe": path.display().to_string(), "clip": a.clip, "id": id, "units": {"length": "m", "time": "s", "turn": "deg"}, "toleranceM": mm(enough)});
    if !built_in.is_empty() { report["overlapAtRest"] = json!({"pairs": built_in, "next": "No clip can fix these for certain. Move one part of each in the recipe, or say how they should meet in motion.touches. To try to pose them apart, name them with --between."}); }
    if bad.is_empty() {
        let apart = (0..times.len()).any(|t| (0..own.len()).any(|i| own[i].2.on(&a.clip, times[t]).is_some() && own[i].2.of(&first[t][i], true) == State::Apart && room(&own[i].2, times[t]) <= 0.0));
        report["cleared"] = json!(built_in.is_empty());
        report["changed"] = json!(false);
        report["note"] = json!(if named { "They don't go into each other here, so there is nothing to change." } else { "The clip brings no two parts into each other here, so there is nothing to change in it." });
        if apart { report["next"] = json!("They are meant to touch and are apart. motion clear only moves parts away. Use a hold or reach op to bring them together."); }
        tell_seats(&mut report, &depths, &times);
        report["seconds"] = json!(round_dp(began.elapsed().as_secs_f64(), 2));
        return Ok(report);
    }

    // Which joints may turn.
    let (mut range, hinge) = ranges(&recipe, &asset)?;
    let links = gb_motion::links::Links::new(&asset);
    let trunk: HashSet<usize> = asset.layout.trunk.names.iter().filter_map(|b| asset.bone_index.get(b).copied()).collect();
    let lead_of = |s: Spot| { let v = l.mesh.indices[3 * s.face + (0..3).max_by(|&x, &y| s.share[x].total_cmp(&s.share[y])).unwrap()] as usize; asset.bone_index[&l.names[lead(&l.joints[v], &l.weights[v])]] };
    let mut left_out: BTreeMap<String, &str> = BTreeMap::new();
    let mut free: BTreeSet<usize> = BTreeSet::new();
    for &(t, i) in &bad {
        let Some(spots) = first[t][i].spots else { continue };
        let chains = spots.map(|s| up(lead_of(s)).collect::<Vec<_>>());
        for k in 0..2 { free.extend(chains[k].iter().filter(|b| !chains[1 - k].contains(b))); }
    }
    // Limbs give way before parts that are set into the body.
    let limb: HashSet<usize> = asset.layout.limbs.iter().flat_map(|l| &l.1.bones).filter_map(|b| asset.bone_index.get(b).copied()).collect();
    if free.iter().any(|b| limb.contains(b)) { for b in free.iter().filter(|b| !limb.contains(b) && !trunk.contains(b)) { left_out.insert(asset.bones[*b].name.clone(), "it is not part of a limb. Name it in --joints to let it turn"); } free.retain(|b| limb.contains(b) || trunk.contains(b)); }
    let mut say: BTreeMap<usize, (Option<String>, Option<f64>, f64)> = BTreeMap::new();
    for t in &a.joints { let (b, axes, most, dear) = asked(t, &asset)?; say.insert(b, (axes, most, dear)); }
    let keep: Vec<usize> = a.keep.iter().map(|k| asset.bone_index.get(k).copied().with_context(|| format!("--keep: no bone is called {k:?}"))).collect::<Result<_>>()?;
    let grounded = raw.report["grounded"] == json!(true);
    let floor = |t: f64| grounded && j::on_ground(&raw.report, t);
    let leads: Vec<usize> = (0..asset.vertex_count()).map(|v| lead(&l.joints[v], &l.weights[v])).collect();
    // What stands on the ground: skin next to the floor, where the clip is on it. A gait may carry its feet a little over it.
    let near = 0.01 * l.mesh.height();
    let stands = |p: &[f32], v: usize| (p[3 * v + 1] as f64) <= near;
    if say.is_empty() {
        // A foot that stays put while the leg moves needs the joints below, too.
        let below: Vec<usize> = (0..n).filter(|b| !free.contains(b) && !trunk.contains(b) && free.iter().any(|&j| !trunk.contains(&j) && case.down[j][*b])).collect();
        let on: Vec<Posed> = bad.iter().map(|b| b.0).collect::<BTreeSet<_>>().into_iter().filter(|&t| floor(times[t])).map(|t| pose(&asset, &before, times[t]).skin).collect();
        let feet: HashSet<usize> = (0..asset.vertex_count()).filter(|&v| on.iter().any(|p| stands(&p.p, v))).map(|v| leads[v]).collect();
        let grips: Vec<usize> = j::arr(&before.report, "holds").iter().filter_map(|h| asset.bone_index.get(h["by"].as_str()?).copied()).collect();
        for b in below { if feet.iter().chain(&grips).any(|&f| case.down[b][f]) { free.insert(b); } }
    } else { free = say.keys().copied().collect(); left_out.clear(); }
    let far: Vec<f64> = (0..n).map(|b| (0..asset.vertex_count()).step_by(asset.vertex_count().div_ceil(20000)).filter(|&v| case.down[b][leads[v]]).map(|v| len(sub(corner(&asset.positions, v), asset.bones[b].rest))).fold(0.0, f64::max)).collect();
    let longest = free.iter().filter(|b| !trunk.contains(b)).map(|&b| far[b]).fold(1e-9, f64::max);
    for &b in &free {
        let name = asset.bones[b].name.clone();
        let own = say.get(&b);
        let why = if keep.contains(&b) { Some("--keep") } else if b == 0 { Some("it is the root, which only the clip moves") } else if own.is_none() && trunk.contains(&b) { Some("it is in the trunk. Name it in --joints to let it turn") }
            else if links.moves(b) { Some("a link places it") } else if matches!(range[b], Range::Turn(Limit::Fixed)) { Some("its joint is fixed") } else { None };
        if let Some(why) = why { left_out.insert(name, why); continue; }
        let (axes, most, dear) = own.cloned().unwrap_or((None, None, 1.0));
        let lim = std::mem::replace(&mut range[b], Range::None);
        let (natural, said) = match (&lim, hinge[b]) {
            (Range::Turn(Limit::Hinge { axis, .. }) | Range::Bend { axis, .. }, _) => (vec![*axis], "its limit"),
            (Range::Turn(_), _) => (vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], "its limit"),
            (Range::None, Some(axis)) => (vec![axis], "none is declared: it only bends the way it is bent at rest"),
            _ => (vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], "none is declared"),
        };
        let axes = match axes { Some(a) if natural.len() == 3 => a.chars().map(|c| natural["xyz".find(c).unwrap()]).collect(), Some(_) => bail!("--joints: {name} only bends about its own axis, so it takes no .xyz"), None => natural };
        case.joints.push(Joint { bone: b, name, axes, most: most.or(a.most).unwrap_or(MOST).to_radians(), dear: dear * (0.2 + 0.8 * (far[b] / longest).min(1.0).powi(2)), range: lim, said });
    }

    // While it may change: from a while before the first of it to a while after the last.
    let ease = a.ease.unwrap_or(EASE);
    let (lo, hi) = (times[bad[0].0] - ease, times[bad.last().unwrap().0] + ease);
    let round = looped && (lo < 0.0 || hi > d);
    let window = if round { (0.0, d) } else { (lo.max(0.0), hi.min(d)) };
    // A clip that ends must go on to the next one as before, unless told that it needn't.
    let ends = [!round && !(a.free_ends && lo <= 0.0), !round && !(a.free_ends && hi >= d)];
    // Between the keys it is checked at the end, and looked at too if it has to be.
    let mut looks: Vec<f64> = times.iter().copied().filter(|t| *t >= window.0 && *t <= window.1 && (keys.iter().any(|k| (k - t).abs() < 1e-6) || bad.iter().filter(|b| times[b.0] == *t).any(|b| bad.iter().filter(|c| c.1 == b.1).count() < 4))).collect();
    let dofs = case.dofs();
    let mut labels: Vec<String> = own.iter().map(|(s, ..)| format!("{} against {}", s[0].name, s[1].name)).collect();
    let limit_label = labels.len();
    labels.extend(case.joints.iter().flat_map(|j| [format!("the limit of {}", j.name), format!("the most that {} may turn, {} degrees", j.name, round_dp(j.most.to_degrees(), 2))]));
    let speed_label = labels.len();
    labels.extend(case.joints.iter().map(|j| format!("how fast {} may turn", j.name)));
    let floor_label = labels.len();
    labels.push("the ground".into());

    let moved = |b: usize| case.joints.iter().any(|j| case.down[j.bone][b]);
    let label = |labels: &mut Vec<String>, name: String| labels.iter().position(|x| *x == name).unwrap_or_else(|| { labels.push(name); labels.len() - 1 });
    // What each hold holds with, what it holds, and from when to when.
    let holds: Vec<(usize, Option<usize>, f64, f64, String)> = j::arr(&before.report, "holds").iter().filter_map(|h| {
        let by = *asset.bone_index.get(h["by"].as_str()?)?;
        let to = asset.bone_index.get(h["holds"].as_str().unwrap_or("")).or_else(|| h["rides"][0].as_str().and_then(|b| asset.bone_index.get(b))).copied();
        let per = if h["phase"] == true { d } else { 1.0 };
        Some((by, to, h["start"].as_f64().unwrap_or(0.0) * per - 1e-6, h["end"].as_f64().map_or(d, |e| e * per) + 1e-6, h["id"].as_str().unwrap_or(&asset.bones[by].name).to_string()))
    }).collect();
    // What must not get worse, found when an answer makes it so.
    let mut guards: Vec<usize> = vec![];
    let mut spacing = 0.1f64;
    let finest = (d / (keys.len().max(2) - 1) as f64).max(1e-3);
    let mut answer: Option<(Vec<(usize, Curve)>, Clip, Vec<String>, usize)> = None;
    let mut still_note: Vec<Value> = vec![];
    let mut tries = 0;
    for _ in 0..6 {
        // Where the feet and hands are to begin with.
        let start: Vec<Pose> = looks.par_iter().map(|&t| pose(&asset, &before, t)).collect();
        let mut stills: Vec<Still> = vec![];
        let mut low = vec![f64::NEG_INFINITY; looks.len()];
        for (t, p) in start.iter().enumerate().filter(|(t, _)| floor(looks[*t])) {
            let mut feet: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
            let mut least = 0.0f64;
            // A limb that holds something is kept by its hold, and can't be kept to the ground as well.
            let held = |b: usize| !trunk.contains(&b) && holds.iter().any(|h| looks[t] >= h.2 && looks[t] <= h.3 && (case.down[b][h.0] || case.down[h.0][b]));
            for v in 0..asset.vertex_count() { if moved(leads[v]) { least = least.min(p.skin.p[3 * v + 1] as f64); if stands(&p.skin.p, v) && !held(leads[v]) { feet.entry(asset.region[v]).or_default().push(v); } } }
            low[t] = least;
            for (region, mut vs) in feet {
                let at = |v: usize| corner(&p.skin.p, v);
                let lowest = vs.iter().map(|v| at(*v)[1]).fold(f64::INFINITY, f64::min);
                vs.retain(|v| at(*v)[1] <= lowest + 2.0 * enough);
                // Three places well apart hold a foot flat.
                let a0 = *vs.iter().min_by(|x, y| at(**x)[1].total_cmp(&at(**y)[1])).unwrap();
                let a1 = *vs.iter().max_by(|x, y| len(sub(at(**x), at(a0))).total_cmp(&len(sub(at(**y), at(a0))))).unwrap();
                let a2 = *vs.iter().max_by(|x, y| len(cross(sub(at(**x), at(a0)), sub(at(a1), at(a0)))).total_cmp(&len(cross(sub(at(**y), at(a0)), sub(at(a1), at(a0)))))).unwrap();
                let who = label(&mut labels, format!("the plant of {}", asset.regions[region as usize]));
                for v in BTreeSet::from([a0, a1, a2]) { stills.push(Still { t, label: who, on: On::Skin(v), to: None, at: point(&asset, p, v) }); }
            }
        }
        for &(by, to, from, until, ref name) in &holds {
            if !moved(by) && !to.is_some_and(moved) { continue; }
            let who = label(&mut labels, format!("the hold {name}"));
            for (t, p) in start.iter().enumerate().filter(|(t, _)| looks[*t] >= from && looks[*t] <= until) {
                let arm = 0.03 * l.mesh.height();
                for o in [[0.0; 3], [arm, 0.0, 0.0], [0.0, arm, 0.0]] {
                    let at = add(p.wp[by], mv(&p.wm[by], o));
                    stills.push(Still { t, label: who, on: On::Bone(by, o), to, at: to.map_or(at, |b| back(&p.wm[b], sub(at, p.wp[b]))) });
                }
            }
        }
        // Where two parts rest or press they must go on touching.
        let mut watched: Vec<Watched> = own.iter().enumerate().map(|(i, (_, pair, j))| Watched { pair, kind: Of::Contact, label: i,
            room: looks.iter().map(|t| room(j, *t)).collect(),
            meet: looks.iter().zip(&start).map(|(t, p)| j.on(&a.clip, *t).is_some_and(|m| j.meant[m].kind != Kind::Clear) && j.of(&pair.measure(&l.mesh, &p.skin, enough), true) != State::Apart).collect() }).collect();
        for &i in &guards {
            let (s, pair) = &every[i];
            let j = judge(s, pair);
            let who = label(&mut labels, format!("{} against {}", s[0].name, s[1].name));
            let base: Vec<f64> = start.par_iter().map(|p| pair.measure_touch(&l.mesh, &p.skin, enough).depth).collect();
            watched.push(Watched { pair, kind: Of::Guard, label: who, room: looks.iter().zip(&base).map(|(t, b)| -b.max(-room(&j, *t))).collect(), meet: vec![false; looks.len()] });
        }
        // The nearest way out of a thick part may be one the joints can't go. So each time two
        // parts meet, they come apart the way that takes the least turning, all through it.
        let mut ways: Vec<Vec<Option<(usize, V3)>>> = vec![vec![None; looks.len()]; own.len()];
        for (i, (_, pair, _)) in own.iter().enumerate() {
            let inside: Vec<Option<gb_motion::touch::Inside>> = start.par_iter().enumerate().map(|(t, p)| { let m = pair.measure_touch(&l.mesh, &p.skin, enough); (m.depth > enough && short(i, looks[t], &m) > enough).then(|| pair.inside(&l.mesh, &p.skin)).flatten() }).collect();
            let mut runs: Vec<Vec<usize>> = vec![];
            for t in (0..looks.len()).filter(|t| inside[*t].is_some()) { match runs.last_mut() { Some(r) if *r.last().unwrap() + 1 == t => r.push(t), _ => runs.push(vec![t]) } }
            if round && runs.len() > 1 && runs[0][0] == 0 && *runs.last().unwrap().last().unwrap() + 1 == looks.len() { let first = runs.remove(0); runs.last_mut().unwrap().extend(first); }
            for run in runs {
                // As seen from the bone that carries both.
                let m = pair.measure_touch(&l.mesh, &start[run[run.len() / 2]].skin, enough);
                let Some(spots) = m.spots else { continue };
                let chain: Vec<usize> = up(lead_of(spots[0])).collect();
                let host = up(lead_of(spots[1])).find(|b| chain.contains(b)).unwrap_or(0);
                let some: BTreeSet<usize> = (0..=4).map(|k| run[k * (run.len() - 1) / 4]).collect();
                let mut tried: Vec<V3> = some.iter().map(|&t| back(&start[t].wm[host], pair.measure_touch(&l.mesh, &start[t].skin, enough).out)).collect();
                for x in -2..=2 { for y in -2..=2 { for z in -2i32..=2 { if [x, y, z].iter().any(|c: &i32| c.abs() == 2) { tried.push([x as f64, y as f64, z as f64]); } } } }
                let costs: Vec<(f64, V3)> = tried.into_par_iter().filter(|w| len(*w) > 1e-9).map(|w| {
                    let cost = some.iter().map(|&t| {
                        let p = &start[t];
                        let way = norm(mv(&p.wm[host], w));
                        let Some(places) = pair.escape(&l.mesh, &p.skin, inside[t].as_ref().unwrap(), way, PLACES) else { return f64::INFINITY };
                        let moves = Moves::new(&case, &dofs, p, &vec![[0.0; 3]; case.joints.len()]);
                        let cheap = |v: Vec<V3>| [0, 1, 2].map(|c| v.iter().zip(&dofs).map(|(v, d)| v[c] / case.joints[d.0].dear.sqrt()).collect::<Vec<f64>>());
                        let fixed: Vec<Vec<f64>> = stills.iter().filter(|s| s.t == t).flat_map(|s| cheap(strays(&case, &l, &dofs, &moves, p, s).1)).collect();
                        places.into_iter().map(|(far, spots, points)| {
                            let free = loose(cheap(parting(&case, &l, &dofs, &moves, spots, points)), fixed.clone());
                            let speed = (0..dofs.len()).map(|k| (0..3).map(|c| way[c] * free[c][k]).sum::<f64>().powi(2)).sum::<f64>().sqrt();
                            far / speed.max(1e-9)
                        }).fold(0.0, f64::max)
                    }).fold(0.0, f64::max);
                    (cost, w)
                }).collect();
                if let Some((_, w)) = costs.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).filter(|c| c.0.is_finite()) { for t in run { ways[i][t] = Some((host, norm(w))); } }
            }
        }
        let count = ((window.1 - window.0) / spacing.max(finest)).round().max(4.0) as usize;
        let plan = Plan { times: (0..=count).map(|k| window.0 + (window.1 - window.0) * k as f64 / count as f64).collect(), round, ends, weight: dofs.iter().map(|(j, _)| case.joints[*j].dear).collect(),
            // Twice as fast as it takes to turn all the way in the time there is to ease.
            fast: dofs.iter().map(|(j, _)| (2.0 * case.joints[*j].most / ease.max(0.1), speed_label + j)).collect() };
        // Bones are quick to look at, so they are held between the keys too.
        let mut often: Vec<(f64, Option<usize>)> = looks.iter().enumerate().map(|(i, t)| (*t, Some(i))).chain(plan.times.iter().copied().chain(middles(&plan.times)).filter(|t| looks.iter().all(|x| (x - t).abs() > 1e-6)).map(|t| (t, None))).collect();
        often.sort_by(|a, b| a.0.total_cmp(&b.0));
        let raw_turns: Vec<Vec<Quat>> = often.iter().map(|t| case.turns(t.0)).collect();
        let mut look = |keys: &[Vec<f64>], ask: Ask| -> Result<Vec<Want>> {
            let curves = case.curves(&plan, keys);
            let clip = case.clip(&curves)?;
            let skinned = ask == Ask::Skin;
            let when: Vec<(f64, Option<usize>)> = if skinned { looks.iter().enumerate().map(|(i, t)| (*t, Some(i))).collect() } else { often.clone() };
            Ok(when.par_iter().enumerate().map(|(row, &(t, at))| {
                let i = at.unwrap_or(usize::MAX);
                let p = if skinned { pose(&asset, &clip, t) } else { let (wm, wp) = pose_at(&asset, Some(&clip), t); Pose { wm, wp, skin: Posed::new(vec![], vec![]) } };
                let turned: Vec<V3> = curves.iter().map(|c| c.1.at(t)).collect();
                let moves = Moves::new(&case, &dofs, &p, &turned);
                let mut wants = vec![];
                for w in watched.iter().filter(|_| skinned) {
                    let m = w.pair.measure(&l.mesh, &p.skin, enough);
                    let (Some(x), Some(spots)) = (apart(&m), m.spots) else { continue };
                    let way = if m.depth > 0.0 || len(sub(m.points[0], m.points[1])) < 1e-9 { m.out } else { norm(sub(m.points[0], m.points[1])) };
                    let mut places = vec![(x, spots, m.points)];
                    let mut out = way;
                    if let Some((host, dir)) = (w.kind == Of::Contact && m.depth > 0.0).then(|| ways[w.label][i]).flatten() {
                        let dir = norm(mv(&p.wm[host], dir));
                        if let Some(all) = w.pair.inside(&l.mesh, &p.skin).and_then(|n| w.pair.escape(&l.mesh, &p.skin, &n, dir, PLACES)) {
                            out = dir;
                            places = all.into_iter().map(|(far, s, q)| (-far, s, q)).collect();
                            places[0].0 = places[0].0.min(x);
                        }
                    }
                    let gain = |way: V3, spots: [Spot; 2], points: [V3; 2], by: f64| -> Vec<(usize, f64)> { parting(&case, &l, &dofs, &moves, spots, points).into_iter().enumerate().map(|(k, v)| (k, by * dot(way, v) / enough)).collect() };
                    // Just clear of it, or just on it where they are to touch.
                    let aim = w.room[i] + if w.kind == Of::Guard || w.meet[i] { 0.0 } else { enough };
                    if w.meet[i] { wants.push(Want { t, kind: w.kind, equal: false, have: -x / enough, gain: gain(way, spots, m.points, -1.0), label: w.label }); }
                    for (x, spots, points) in places { wants.push(Want { t, kind: w.kind, equal: false, have: (x - aim) / enough, gain: gain(out, spots, points, 1.0), label: w.label }); }
                }
                if skinned && low[i] > f64::NEG_INFINITY {
                    if let Some(v) = (0..asset.vertex_count()).filter(|&v| moved(leads[v])).min_by(|&x, &y| p.skin.p[3 * x + 1].total_cmp(&p.skin.p[3 * y + 1])) {
                        let at = corner(&p.skin.p, v);
                        wants.push(Want { t, kind: Of::Guard, equal: false, have: (at[1] - low[i]) / enough, gain: (0..dofs.len()).map(|k| (k, moves.of(k, goes(&case, &l, v, case.joints[dofs[k].0].bone), at)[1] / enough)).collect(), label: floor_label });
                    }
                }
                for s in stills.iter().filter(|s| s.t == i && !skinned) {
                    let (off, go) = strays(&case, &l, &dofs, &moves, &p, s);
                    for c in 0..3 { wants.push(Want { t, kind: Of::Guard, equal: true, have: off[c] / enough, gain: go.iter().enumerate().map(|(k, v)| (k, v[c] / enough)).collect(), label: s.label }); }
                }
                for (j, joint) in case.joints.iter().enumerate().filter(|_| !skinned) {
                    let q0 = raw_turns[row][joint.bone];
                    let with = |v: V3| { let a = len(v); if a < 1e-12 { q0 } else { quat_mul(quat_axis_angle(scale(v, 1.0 / a), a), q0) } };
                    let (first, now) = (joint.range.past(q0), joint.range.past(with(turned[j])));
                    let own: Vec<usize> = (0..dofs.len()).filter(|&k| dofs[k].0 == j).collect();
                    let step = 1e-5;
                    let tried: Vec<Vec<f64>> = own.iter().map(|&k| joint.range.past(with(add(turned[j], scale(dofs[k].1, step))))).collect();
                    // A clip that is past a limit already may stay so, but not go further.
                    for c in 0..now.len() {
                        wants.push(Want { t, kind: Of::Guard, equal: false, have: (first[c].max(0.0) - now[c]) / LIMIT, gain: own.iter().zip(&tried).map(|(&k, x)| (k, (now[c] - x[c]) / step / LIMIT)).collect(), label: limit_label + 2 * j });
                    }
                    let size = len(turned[j]);
                    let unit = LIMIT.to_radians();
                    wants.push(Want { t, kind: Of::Guard, equal: false, have: (joint.most - size) / unit, gain: own.iter().map(|&k| (k, if size > 1e-9 { -dot(turned[j], dofs[k].1) / size / unit } else { 0.0 })).collect(), label: limit_label + 2 * j + 1 });
                }
                wants
            }).collect::<Vec<_>>().into_iter().flatten().collect())
        };
        let found = refine(&plan, 14, &mut look)?;
        // Rounded as it will be written, and without joints that hardly turn.
        let curves: Vec<(usize, Curve)> = case.curves(&plan, &found.keys).into_iter().map(|(b, mut c)| { for k in &mut c.keys { *k = k.map(|x| round_dp(x.to_degrees(), 3).to_radians()); } (b, c) }).filter(|(_, c)| c.keys.iter().any(|k| len(*k) > 1e-9)).collect();
        let clip = case.clip(&curves)?;
        // What pushed back where it is still short.
        let left = found.wants.iter().filter(|w| w.kind == Of::Contact).map(|w| w.short()).fold(0.0, f64::max) * enough;
        let still: Option<f64> = found.wants.iter().filter(|w| w.kind == Of::Contact && w.short() > 1.0).max_by(|x, y| x.short().total_cmp(&y.short())).map(|w| w.t);
        let blocks: Vec<String> = still.map(|t| { let mut o: Vec<(f64, usize)> = vec![]; for p in found.push.iter().filter(|p| (p.0 - t).abs() < 0.05 && p.1 >= own.len()) { match o.iter_mut().find(|o| o.1 == p.1) { Some(x) => x.0 += p.2, None => o.push((p.2, p.1)) } } o.sort_by(|a, b| b.0.total_cmp(&a.0)); o.into_iter().take(4).map(|o| labels[o.1].clone()).collect() }).unwrap_or_default();
        still_note = { let mut worst: BTreeMap<usize, f64> = BTreeMap::new(); for w in found.wants.iter().filter(|w| w.equal) { let x = worst.entry(w.label).or_default(); *x = x.max(w.short()); } worst.into_iter().map(|(k, x)| json!({"kept": labels[k], "offM": mm(x * enough)})).collect() };
        let clear = still.is_none();
        answer = Some((curves, clip, blocks, found.rounds));
        let clip = &answer.as_ref().unwrap().1;
        // Did it push something else into the way?
        let now = all_depths(clip, &times);
        let mut worse: Vec<usize> = (0..every.len()).filter(|i| !guards.contains(i) && !own.iter().any(|(s, ..)| same_two(s, &every[*i].0))).filter(|&i| { let j = judge(&every[i].0, &every[i].1); (0..times.len()).any(|t| now[t][i][0] > depths[t][i][0].max(-room(&j, times[t])) + enough) }).collect();
        // Room that isn't there won't be found by asking for more of it.
        let hopeless = left > 0.5 * most_short;
        if !worse.is_empty() { guards.append(&mut worse); tries += 1; if !hopeless || tries < 2 { continue; } }
        // Between the looks, too.
        let more: Vec<f64> = if clear {
            let now = shown(clip.clone());
            let mut more = vec![];
            for (_, pair, j) in &own {
                let some = times.par_iter().map(|&t| Ok(super::look(&l, pair, j, &a.clip, t, &now.pose(0, Some((&a.clip, t)))?, false))).collect::<Result<Vec<_>>>()?;
                more.extend(watch(&now, &l, pair, j, &a.clip, span, some)?.0.iter().filter(|m| apart(&m.r).is_some_and(|x| room(j, m.t) - x > enough)).map(|m| m.t));
            }
            more
        } else { vec![] };
        let fresh: Vec<f64> = more.into_iter().filter(|t| *t > window.0 && *t < window.1 && looks.iter().all(|x| (x - t).abs() > 1e-6)).collect();
        if !fresh.is_empty() { looks.extend(&fresh); looks.sort_by(f64::total_cmp); times.extend(fresh); times.sort_by(f64::total_cmp); depths = all_depths(&before, &times); continue; }
        // Closer keys follow a foot or a hand more exactly.
        if !clear && !stills.is_empty() && spacing > finest * 1.01 && left < 0.3 * most_short { spacing = (0.5 * spacing).max(finest); continue; }
        break;
    }
    let (mut curves, mut clip, mut blocks, rounds) = answer.unwrap();
    // Turning joints for next to nothing isn't an answer.
    let worst_of = |clip: &Clip| survey(clip, &times).iter().zip(&times).flat_map(|(m, t)| m.iter().enumerate().map(|(i, m)| short(i, *t, m)).collect::<Vec<_>>()).fold(0.0, f64::max);
    if !curves.is_empty() && worst_of(&clip) > 0.9 * most_short { curves.clear(); clip = before.clone(); }
    // The depths to begin with are for the times there were then.
    let (first, last) = (survey(&before, &times), survey(&clip, &times));
    let (was_all, now_all) = (all_depths(&before, &times), all_depths(&clip, &times));
    let mut others: Vec<Value> = (0..every.len()).filter(|&i| !own.iter().any(|(s, ..)| same_two(s, &every[i].0))).filter_map(|i| {
        let j = judge(&every[i].0, &every[i].1);
        let (t, by) = (0..times.len()).map(|t| (t, whole_depth(&j, times[t], &now_all[t][i]) - whole_depth(&j, times[t], &was_all[t][i]).max(-room(&j, times[t])))).max_by(|x, y| x.1.total_cmp(&y.1))?;
        (by > 1.5 * enough).then(|| json!({"between": [every[i].0[0].name, every[i].0[1].name], "time": r(times[t]), "beforeM": mm(whole_depth(&j, times[t], &was_all[t][i])), "afterM": mm(whole_depth(&j, times[t], &now_all[t][i]))}))
    }).collect();
    let tell = |all: &[Vec<Reading>], i: usize| {
        let worst = (0..times.len()).max_by(|&x, &y| short(i, times[x], &all[x][i]).total_cmp(&short(i, times[y], &all[y][i])).then(all[x][i].depth.total_cmp(&all[y][i].depth)).then(y.cmp(&x))).unwrap();
        let on: Vec<bool> = (0..times.len()).map(|t| short(i, times[t], &all[t][i]) > enough).collect();
        let long: f64 = (1..times.len()).map(|t| (times[t] - times[t - 1]) * (on[t - 1] as u8 + on[t] as u8) as f64 / 2.0).sum();
        let mut v = json!({"depthM": mm(all[worst][i].depth), "time": r(times[worst]), "wrongFor": r(long)});
        let over = short(i, times[worst], &all[worst][i]);
        if over > enough { v["byM"] = json!(mm(over)); }
        v
    };
    let mut cleared = true;
    report["pairs"] = json!((0..own.len()).map(|i| { let after = tell(&last, i); let ok = after.get("byM").is_none(); cleared &= ok; json!({"between": [own[i].0[0].name, own[i].0[1].name], "cleared": ok, "before": tell(&first, i), "after": after}) }).collect::<Vec<_>>());
    cleared &= others.is_empty();
    report["cleared"] = json!(cleared && built_in.is_empty());
    tell_seats(&mut report, &now_all, &times);
    let folds: Vec<Value> = (0..every.len()).filter_map(|i| {
        let deepest = |all: &[Vec<[f64; 3]>]| (0..times.len()).map(|t| (t, all[t][i][2])).fold((0, 0.0), |m, x| if x.1 > m.1 { x } else { m });
        let ((_, was), (t, now)) = (deepest(&was_all), deepest(&now_all));
        (now - was > enough.max(super::MILD * every[i].1.reach)).then(|| json!({"between": [every[i].0[0].name, every[i].0[1].name], "time": r(times[t]), "beforeM": mm(was), "afterM": mm(now)}))
    }).collect();
    if !folds.is_empty() { report["foldsDeeper"] = json!({"pairs": folds, "next": "The change bends these further, so their skin folds deeper beside their join. Look there. To bend them less, lower that joint's budget in --joints."}); }
    report["changed"] = json!(!curves.is_empty());
    report["window"] = json!({"from": r(window.0), "to": r(window.1), "wholeLoop": round});
    let fine = (0..=240).map(|i| window.0 + (window.1 - window.0) * i as f64 / 240.0).collect::<Vec<_>>();
    report["joints"] = json!(case.joints.iter().map(|jt| {
        let c = curves.iter().find(|c| c.0 == jt.bone);
        let mut v = json!({"bone": jt.name, "mayTurn": round_dp(jt.most.to_degrees(), 2), "limit": jt.said, "turns": 0.0});
        if let Some((_, c)) = c {
            let (t, most) = fine.iter().map(|&t| (t, len(c.at(t)))).max_by(|x, y| x.1.total_cmp(&y.1)).unwrap();
            let fast = fine.windows(2).map(|w| len(sub(c.at(w[1]), c.at(w[0]))) / (w[1] - w[0])).fold(0.0, f64::max);
            v["turns"] = json!(round_dp(most.to_degrees(), 2));
            v["at"] = json!(r(t));
            v["addedDegPerSecond"] = json!(round_dp(fast.to_degrees(), 1));
        }
        v
    }).collect::<Vec<_>>());
    if !left_out.is_empty() { report["leftOut"] = json!(left_out); }
    if !still_note.is_empty() { report["held"] = json!(still_note); }
    if !others.is_empty() { report["madeWorse"] = json!(others.drain(..).collect::<Vec<_>>()); }
    report["search"] = json!({"rounds": rounds, "looks": looks.len()});
    if !cleared {
        let worst = (0..times.len()).flat_map(|t| (0..own.len()).map(move |i| (t, i))).max_by(|x, y| short(x.1, times[x.0], &last[x.0][x.1]).total_cmp(&short(y.1, times[y.0], &last[y.0][y.1]))).unwrap();
        let t = times[worst.0];
        if (ends[0] && t < window.0 + 0.1) || (ends[1] && t > window.1 - 0.1) { blocks.push(if looped { "the poses where the change starts and ends".into() } else { "the clip's first and last pose, which --ends free lets change".to_string() }); }
        if case.joints.is_empty() { blocks.push("no joint between the two may turn".into()); }
        report["residual"] = json!({"between": [own[worst.1].0[0].name, own[worst.1].0[1].name], "time": r(t), "byM": mm(short(worst.1, t, &last[worst.0][worst.1])), "heldBackBy": blocks});
        report["next"] = json!("It isn't clear. What it would take is under residual.heldBackBy. Change the pose or the timing in the clip, let more joints turn or turn further (--joints, --most), give it longer (--ease), change the shape or its skin, or say in motion.touches that they may press.");
    }
    if curves.is_empty() { report["seconds"] = json!(round_dp(began.elapsed().as_secs_f64(), 2)); return Ok(report); }
    // The answer, as a row of the recipe.
    let deg = |v: V3| v.map(|x| round_dp(x.to_degrees(), 3));
    let row = json!({"id": id, "clip": a.clip, "bones": curves.iter().map(|(b, c)| (asset.bones[*b].name.clone(), json!(c.times.iter().zip(&c.keys).map(|(t, k)| { let k = deg(*k); json!([round_dp(*t, 5), k[0], k[1], k[2]]) }).collect::<Vec<_>>()))).collect::<serde_json::Map<_, _>>()});
    rows.insert(slot.unwrap_or(rows.len()), row.clone());
    given["motion"]["corrections"] = json!(rows);
    report["correction"] = row;
    if let Some(dir) = out {
        std::fs::create_dir_all(dir)?;
        let write = |name: &str, v: &Value| -> Result<std::path::PathBuf> { let p = dir.join(name); std::fs::write(&p, crate::jsfmt::pretty(v) + "\n")?; Ok(p) };
        let next = write("recipe.json", &given)?;
        report["candidate"] = json!(next);
        report["ops"] = json!(write("ops.json", &json!([{"op": "set", "path": "motion.corrections", "value": rows}]))?);
        // Drawn and measured again from the files themselves.
        let t = super::Args { between: own.iter().map(|(s, ..)| format!("{},{}", s[0].name, s[1].name)).collect(), clips: Some(vec![a.clip.clone()]), voxel: a.voxel, video: a.video, from: a.from, to: a.to, ..Default::default() };
        let old = write("before.json", &base.0)?;
        let one = super::command(&old, None, &t, None, Some(&dir.join("before")))?;
        let two = super::command(&next, None, &t, Some(&one), Some(&dir.join("after")))?;
        report["pictures"] = json!({"before": one["sheet"], "after": two["sheet"]});
        if a.video { report["videos"] = json!({"before": one["video"], "after": two["video"]}); }
        if cleared { report["next"] = json!(format!("Look at both pictures, then draw the whole clip with try RECIPE {} --clip {} --compare. Keep the candidate if the motion still looks right.", dir.join("ops.json").display(), a.clip)); }
        write("clear.json", &report)?;
    } else if cleared { report["next"] = json!("Add --out DIR to save this as a copy of the recipe with pictures of both, then look at the clip."); }
    report["seconds"] = json!(round_dp(began.elapsed().as_secs_f64(), 2));
    Ok(report)
}
