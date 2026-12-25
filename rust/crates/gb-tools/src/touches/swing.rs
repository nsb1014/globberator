//! `motion swing`: let chosen parts swing in a clip as solid pieces of their real weight, and write what they do as
//! an ordinary row of `motion.corrections`.
//!
//! The rest of the creature does what the clip says, whatever that costs, so this is not a creature that balances
//! itself. The weights are those of `rig mass`, the joints keep the recipe's limits, and Rapier solves them (see
//! `gb_physics`). Where the clip already has a spring on the part, the answer takes its place.
use super::clear::{ranges, Range};
use super::*;
use gb_motion::correct::{self, Curve};
use gb_motion::dynamics::{still_inside, Chain, DynParams};
use gb_motion::{Clip, Poser};
use gb_physics::{Drive, Link};
use anyhow::anyhow;
use gb_rig::Asset;
use gb_rig::mass::{masses, together, Mass, COLUMNS};

pub struct Args { pub clip: String, pub parts: Vec<String>, pub freq: Option<f64>, pub damping: Option<f64>, pub most: Option<f64>, pub limp: bool, pub id: Option<String>, pub voxel: Option<f64> }

/// The most a joint turns away from the clip unless it is told otherwise, in degrees.
const MOST: f64 = 60.0;
/// How far the keys that are written may be from what was simulated, in degrees.
const NEAR: f64 = 0.1;

/// The bones that a name means: a limb's, those of a part with a chain, or one bone and its mirror.
fn named(asset: &Asset, recipe: &Recipe, name: &str) -> Result<Vec<usize>> {
    let mut out = vec![];
    for part in recipe.parts() {
        let uid = j::s(part, "uid").unwrap_or("");
        let n = j::rows(part["params"].get("chain").unwrap_or(&Value::Null)).len();
        if uid.is_empty() || n < 2 { continue; }
        for side in ["", "_L", "_R"].iter().filter(|s| uid == name || format!("{uid}{s}") == name) { out.extend(gb_parts::prims::chain_bone_names(uid, side, n).iter().filter_map(|b| asset.bone_index.get(b).copied())); }
    }
    if out.is_empty() { out = asset.named(name); }
    ensure!(!out.is_empty(), "--part: nothing is called {name:?}. Give a limb, a part with a chain, or a bone: {}", asset.bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>().join(", "));
    Ok(out)
}

/// The recipe without the springs on these bones, or nothing if they have none, and what those are called.
fn unsprung(asset: &Asset, recipe: &Recipe, bones: &[usize]) -> Result<Option<(Recipe, Vec<String>)>> {
    let chains: Vec<Chain> = gb_motion::dynamic_chains(asset, recipe, &Poser::new(asset))?.into_iter().filter(|c| c.bones.iter().any(|b| bones.contains(b))).collect();
    if chains.is_empty() { return Ok(None); }
    let is = |uid: &Value| chains.iter().any(|c| uid.as_str().is_some_and(|u| ["", "_L", "_R"].iter().any(|s| c.name == format!("{u}{s}"))));
    let mut v = recipe.0.clone();
    for l in v["limbs"].as_array_mut().into_iter().flatten() { if is(&l["uid"]) || chains.iter().any(|c| asset.layout.limbs.iter().any(|(k, e)| *k == c.name && l["uid"] == e.uid.as_str())) { l["dynamics"] = json!(false); } }
    for p in v["parts"].as_array_mut().into_iter().flatten() { if is(&p["uid"]) { if let Some(o) = p["params"].as_object_mut() { o.remove("dynamics"); } } }
    Ok(Some((Recipe::from_value(v)?, chains.into_iter().map(|c| c.name).collect())))
}

/// The bones' own turns and places at a time.
fn pose(asset: &Asset, clip: &Clip, t: f64) -> (Poser, Vec<V3>) { let mut p = Poser::new(asset); let mut s = vec![[1.0; 3]; p.len()]; clip.sample(t, &mut p.q, &mut p.t, &mut s); (p, s) }
fn off(a: Quat, b: Quat) -> f64 { len(gb_physics::turn_of(quat_mul(b, quat_conj(a)))).to_degrees() }
fn by(v: V3) -> Quat { let a = len(v); if a < 1e-12 { QID } else { quat_axis_angle(scale(v, 1.0 / a), a) } }

/// As few keys as follow every frame.
fn keyed(times: &[f64], turns: &[V3], round: bool) -> Curve {
    let n = times.len();
    let write = |k: usize| turns[k].map(|x| round_dp(x.to_degrees(), 3).to_radians());
    let mut on = vec![0, n - 1];
    loop {
        let c = Curve { times: on.iter().map(|k| round_dp(times[*k], 5)).collect(), keys: on.iter().map(|k| write(if round && *k == n - 1 { 0 } else { *k })).collect(), round };
        let worst = (0..n).filter(|k| !on.contains(k)).map(|k| (off(by(turns[k]), by(c.at(times[k]))), k)).max_by(|a, b| a.0.total_cmp(&b.0));
        match worst { Some((far, k)) if far > NEAR => { let i = on.partition_point(|x| *x < k); on.insert(i, k); } _ => return c }
    }
}

pub fn command(path: &Path, a: &Args, out: Option<&Path>) -> Result<Value> {
    let began = std::time::Instant::now();
    ensure!(path.extension().is_none_or(|e| e != "glb"), "motion swing changes a recipe, and {} is an exported file. Give it the recipe that made this", path.display());
    let source = Recipe::load(path)?;
    let mut given = source.0.clone();
    let id = a.id.clone().unwrap_or_else(|| format!("{}-swing-{}", a.clip, a.parts.join("-")));
    // An answer to the same question is replaced, not swung again.
    correct::read(&source)?;
    let mut rows: Vec<Value> = j::arr(source.get("motion"), "corrections").to_vec();
    let had = rows.iter().position(|r| r["id"] == id.as_str()).map(|i| rows.remove(i)).is_some();
    if had { given["motion"]["corrections"] = json!(rows); }
    let recipe = Recipe::from_value(given.clone())?.expanded()?.into_owned();
    let asset = gb_rig::assemble(&recipe, &gb_rig::AssembleOptions { voxel: a.voxel, ..Default::default() })?;
    let s = gb_game::resolve_scale(&asset, &recipe, None)?.meters_per_unit;
    let name = |b: usize| asset.bones[b].name.as_str();

    // The pieces: each named bone, with all that hangs on it and isn't named itself.
    let mut bones: Vec<usize> = vec![];
    for p in &a.parts { bones.extend(named(&asset, &recipe, p)?); }
    bones.sort_unstable();
    bones.dedup();
    let up = |b: usize| std::iter::successors(asset.bones[b].parent, |&b| asset.bones[b].parent);
    let weights = masses(&asset, &recipe, s, COLUMNS)?;
    let mut heavy: Vec<(usize, Mass)> = vec![];
    for &b in &bones {
        ensure!(asset.bones[b].parent.is_some(), "--part: {} carries the whole creature, and something has to carry what swings", name(b));
        let mut own = vec![];
        for x in (0..asset.bones.len()).filter(|x| std::iter::once(*x).chain(up(*x)).find(|y| bones.contains(y)) == Some(b) && weights.bones[*x].mass != 0.0) {
            let m = weights.body(&asset, x, s).map_err(|why| anyhow!("{why}. globberator rig mass {} says more, and physics.parts can give it a mass", path.display()))?;
            own.push(Mass { at: add(m.at, scale(asset.bones[x].rest, s)), ..m });
        }
        if !own.is_empty() { heavy.push((b, together(&own))); }
    }
    // A tip has no weight of its own, and nothing hangs on it.
    if let Some(b) = bones.iter().find(|b| !heavy.iter().any(|h| h.0 == **b) && heavy.iter().any(|h| up(h.0).any(|u| u == **b))) { bail!("{} has no weight, and heavier bones hang on it. Give it a mass in physics.parts, or name only the bones below it", name(*b)); }
    ensure!(!heavy.is_empty(), "nothing in {} has a weight. globberator rig mass {} says why", a.parts.join(", "), path.display());
    let at = |b: usize| heavy.iter().position(|h| h.0 == b);
    for (b, _) in &heavy {
        if let Some(u) = up(*b).find(|u| at(*u).is_some()) { let p = asset.bones[*b].parent.unwrap(); ensure!(p == u, "{} is between {} and {}, which swing. Name it too", name(p), name(u), name(*b)); }
    }

    // What the clip asks of them. A spring they already have would be in it twice, so the pose is taken without it.
    let only = std::slice::from_ref(&a.clip);
    let take = |r: &Recipe| -> Result<Clip> { gb_motion::posed_clips(&asset, r, Some(only))?.into_iter().next().with_context(|| format!("no clip is called {:?}", a.clip)) };
    let posed = take(&recipe)?;
    let bare = unsprung(&asset, &recipe, &bones)?;
    let clean = match &bare { Some((r, _)) => take(r)?, None => posed.clone() };
    let looped = posed.report["loop"] != json!(false);
    let n = posed.times.len();
    let d = *posed.times.last().unwrap() as f64;
    ensure!(n > 2 && d > 0.0, "{} has no motion to swing with", a.clip);
    let times: Vec<f64> = (0..n).map(|f| d * f as f64 / (n - 1) as f64).collect();
    let fps = (n - 1) as f64 / d;
    let (range, mut hinge) = ranges(&recipe, &asset)?;
    // A knee or elbow bends one way without being told. A tail, a neck or an ear bends every way unless its limits say otherwise.
    if asset.layout.spine.is_some() && !asset.layout.limbs.is_empty() {
        for l in gb_motion::anim::AnimRig::from_asset(&asset, &recipe)?.limbs { if !matches!(l.role.as_str(), "leg" | "arm") { for b in l.bones { hinge[b] = None; } } }
    }
    let most = a.most.or((!a.limp).then_some(MOST)).unwrap_or(180.0).to_radians();
    let (freq, damping) = (if a.limp { 0.0 } else { a.freq.unwrap_or(2.0) }, a.damping.unwrap_or(0.3));
    let links: Vec<Link> = heavy.iter().map(|(b, m)| {
        let on = asset.bones[*b].parent.and_then(at);
        let rest = scale(asset.bones[*b].rest, s);
        // A joint that says how far it bends, or that only bends one way, is a hinge.
        let (axis, one) = match &range[*b] { Range::Turn(crate::reach::Limit::Hinge { axis, .. }) | Range::Bend { axis, .. } => (Some(*axis), true), Range::Turn(crate::reach::Limit::Swing { axis, .. }) => (Some(*axis), false), _ => (hinge[*b], hinge[*b].is_some()) };
        Link { on, joint: on.map_or([0.0; 3], |o| sub(rest, scale(asset.bones[heavy[o].0].rest, s))), mass: m.mass, centre: sub(m.at, rest), inertia: m.turn, freq, damping, axis, hinge: one }
    }).collect();
    // Where the clip takes the whole creature. A loop goes at one speed, which throws nothing.
    let travel: Vec<Vec<f64>> = if looped { vec![] } else { j::arr(&posed.report, "travel").iter().map(j::nums).filter(|r| r.len() == 4).collect() };
    let mut drive = Drive { body: vec![vec![]; links.len()], aim: vec![vec![]; links.len()], room: vec![vec![]; links.len()], fps, round: looped };
    for (f, t) in times.iter().enumerate() {
        let (p, scales) = pose(&asset, &clean, *t);
        if let Some(b) = heavy.iter().flat_map(|h| std::iter::once(h.0).chain(up(h.0))).find(|b| scales[*b].iter().any(|x| (x - 1.0).abs() > 1e-3)) { bail!("{} scales {}, and the weight of something that changes size isn't known", a.clip, name(b)); }
        let (q, w) = p.world_all();
        let (turn, to) = if travel.len() == n { let r = &travel[f]; (quat_axis_angle([0.0, 1.0, 0.0], r[3].to_radians()), [r[0], r[1], r[2]]) } else { (QID, [0.0; 3]) };
        for (i, (b, _)) in heavy.iter().enumerate() {
            if links[i].on.is_none() { drive.body[i].push((quat_mul(turn, q[asset.bones[*b].parent.unwrap()]), scale(add(quat_rotate(turn, w[*b]), to), s))); }
            drive.aim[i].push(p.q[*b]);
            // A clip that is past a limit already may stay so, but not go further.
            let past: Vec<f64> = range[*b].past(p.q[*b]).iter().map(|x| x.min(0.0).to_radians()).collect();
            let mut room = [[-most, most]; 3];
            if past.len() > 1 { room[0] = [past[0].max(-most), (-past[1]).min(most)]; }
            if past.len() > 2 { for r in &mut room[1..] { *r = [past[2].max(-most), (-past[2]).min(most)]; } }
            drive.room[i].push(room);
        }
    }
    let swung = gb_physics::swing(&links, &drive, gb_physics::RATE).map_err(|why| anyhow!("{}: {why}", a.clip))?;

    // As turns on top of the clip as it is now, with any spring it has.
    let posed_q: Vec<Vec<Quat>> = times.iter().map(|t| pose(&asset, &posed, *t).0.q).collect();
    let mut curves: Vec<(usize, Curve)> = heavy.iter().enumerate().map(|(i, (b, _))| {
        let mut turns: Vec<V3> = vec![];
        for f in 0..n {
            let v = gb_physics::turn_of(quat_mul(swung.turns[i][f], quat_conj(posed_q[f][*b])));
            // The long way round, if that goes on from the frame before.
            let long = if len(v) > 1e-9 { scale(v, 1.0 - std::f64::consts::TAU / len(v)) } else { v };
            turns.push(match turns.last() { Some(l) if len(sub(long, *l)) < len(sub(v, *l)) => long, _ => v });
        }
        (*b, keyed(&times, &turns, looped))
    }).collect();
    curves.retain(|(_, c)| c.keys.iter().any(|k| len(*k) > 1e-9));

    let r = |x: f64, k: i32| round_dp(x, k);
    let mut report = json!({"recipe": path.display().to_string(), "clip": a.clip, "id": id, "units": {"mass": "kg", "time": "s", "turn": "deg", "force": "N"}});
    report["set"] = if a.limp { json!({"limp": true, "damping": damping}) } else { json!({"freq": freq, "damping": damping, "most": r(most.to_degrees(), 2)}) };
    let share = |i: usize| (0..n).filter(|&f| {
        // Next to an edge of its room, about any of its axes.
        let q = quat_mul(quat_conj(drive.aim[i][f]), swung.turns[i][f]);
        let v = links[i].axis.map_or(gb_physics::turn_of(q), |x| quat_rotate(quat_conj(quat_from_unit_vectors([1.0, 0.0, 0.0], norm(x))), gb_physics::turn_of(q)));
        (0..if links[i].hinge { 1 } else { 3 }).any(|k| { let [l, h] = drive.room[i][f][k]; h - l > 0.02 && (v[k] < l + 0.005 || v[k] > h - 0.005) })
    }).count() as f64 / n as f64;
    report["pieces"] = json!(heavy.iter().enumerate().map(|(i, (b, m))| {
        let (far, f) = (0..n).map(|f| (off(drive.aim[i][f], swung.turns[i][f]), f)).fold((0.0, 0), |m, x| if x.0 > m.0 { x } else { m });
        let mut row = json!({"bone": name(*b), "kg": round_sig(m.mass, 4), "mostDeg": r(far, 2), "time": r(times[f], 4)});
        let at = share(i);
        if at > 0.0 { row["atLimit"] = json!(r(at, 3)); }
        if links[i].hinge { row["hinge"] = json!(true); }
        row
    }).collect::<Vec<_>>());
    let whole: f64 = links.iter().map(|l| l.mass).sum();
    report["pull"] = json!({"most": round_sig(swung.pull.0, 4), "time": r(swung.pull.1, 4), "timesItsWeight": r(swung.pull.0 / (whole * gb_physics::GRAVITY), 2)});
    if let Some((_, had)) = &bare { report["insteadOf"] = json!(had); }
    let mut next: Vec<String> = vec![];
    if looped {
        report["repeats"] = json!(swung.rounds.is_some());
        if swung.rounds.is_none() { report["loopGapDeg"] = json!(r(swung.left.to_degrees(), 2)); next.push("It never came to repeat itself, so the end of the loop was drawn to its start. Raise --damping.".into()); }
    } else {
        if !swung.still { next.push("It was still swinging when the clip began. Raise --damping.".into()); }
        if swung.left > 0.2 { report["stillMovingDegPerS"] = json!(r(swung.left.to_degrees(), 1)); next.push("The clip ends before it comes to rest. Make the clip longer, or raise --damping.".into()); }
    }
    if curves.is_empty() {
        report["changed"] = json!(false);
        next.push("The clip doesn't throw it, so there is nothing to change.".into());
        if had { report["removed"] = json!(id); if let Some(dir) = out { super::clear::save(dir, &given, &mut report)?; } }
    } else {
        rows.push(json!({"id": id, "clip": a.clip, "bones": curves.iter().map(|(b, c)| (name(*b).to_string(), json!(c.times.iter().zip(&c.keys).map(|(t, k)| { let k = k.map(|x| r(x.to_degrees(), 3)); json!([t, k[0], k[1], k[2]]) }).collect::<Vec<_>>()))).collect::<serde_json::Map<_, _>>()}));
        given["motion"]["corrections"] = json!(rows);
        report["changed"] = json!(true);
        report["keys"] = json!(curves.iter().map(|c| c.1.keys.len()).sum::<usize>());
        // From here on it is the recipe that is saved that counts, read and posed afresh.
        let saved = Recipe::from_value(given.clone())?.expanded()?.into_owned();
        let clip = gb_motion::build_clips(&asset, &saved, Some(only))?.into_iter().next().context("clip")?;
        let before = gb_motion::build_clips(&asset, &recipe, Some(only))?.into_iter().next().context("clip")?;
        let after: Vec<Poser> = times.iter().map(|t| pose(&asset, &clip, *t).0).collect();
        report["writtenWithinDeg"] = json!(r(heavy.iter().enumerate().flat_map(|(i, h)| after.iter().enumerate().map(move |(f, p)| (i, f, p.q[h.0]))).map(|(i, f, q)| off(swung.turns[i][f], q)).fold(0.0, f64::max), 2));
        // Nothing pushes back, so say where it goes into the body or the ground.
        let trans: Vec<Vec<V3>> = after.iter().map(|p| p.t.clone()).collect();
        let quats: Vec<Vec<Quat>> = after.into_iter().map(|p| p.q).collect();
        let was: Vec<Vec<Quat>> = times.iter().map(|t| pose(&asset, &before, *t).0.q).collect();
        let mut inside = vec![];
        for top in (0..links.len()).filter(|i| links[*i].on.is_none()) {
            let tree: Vec<usize> = (0..links.len()).filter(|i| std::iter::successors(Some(*i), |i| links[*i].on).any(|x| x == top)).map(|i| heavy[i].0).collect();
            let c = Chain { name: name(heavy[top].0).into(), bones: tree, ends: vec![], params: DynParams::appendage(), contacts: vec![] }.asked_for(&asset);
            if let Some((far, f)) = still_inside(&c, &Poser::new(&asset), &trans, &was, &quats) { inside.push(json!({"from": c.name, "byM": round_sig(far * s, 3), "time": r(times[f], 4)})); }
        }
        if !inside.is_empty() { report["goesInside"] = json!(inside); next.push(format!("It goes into the body, which doesn't push back here. Lower --most, or run motion touch on the candidate and then motion clear with an --id other than {id}.")); }
        if posed.report["grounded"] == json!(true) {
            let led: Vec<usize> = (0..asset.vertex_count()).filter(|&v| { let k = (0..4).max_by(|&x, &y| asset.skin_weight[4 * v + x].total_cmp(&asset.skin_weight[4 * v + y])).unwrap(); let b = asset.skin_index[4 * v + k] as usize; std::iter::once(b).chain(up(b)).any(|b| at(b).is_some()) }).collect();
            let low = |c: &Clip| times.par_iter().map(|t| { let p = gb_motion::posed_skin(&asset, Some(c), *t).0; (led.iter().map(|v| p[3 * v + 1] as f64).fold(f64::INFINITY, f64::min), *t) }).reduce(|| (f64::INFINITY, 0.0), |a, b| if b.0 < a.0 { b } else { a });
            let (was, now) = (low(&before), low(&clip));
            if now.0 < was.0.min(0.0) - 1e-3 * (asset.bounds().1[1] - asset.bounds().0[1]) { report["belowGround"] = json!({"byM": round_sig(-now.0 * s, 3), "time": r(now.1, 4)}); next.push("It goes below the ground, which doesn't push back here. Lower --most, or raise --freq.".into()); }
        }
        if let Some(dir) = out { super::clear::save(dir, &given, &mut report)?; } else { next.push("Add --out DIR to save the changed recipe.".into()); }
    }
    if !next.is_empty() { report["next"] = json!(next.join(" ")); }
    report["note"] = json!("The rest of the creature moves as the clip says, however hard that would be. Weights are estimates, and freq is a choice, not a measurement.");
    report["seconds"] = json!(r(began.elapsed().as_secs_f64(), 2));
    if let Some(dir) = out { std::fs::write(dir.join("report.json"), serde_json::to_string_pretty(&report)?)?; }
    Ok(report)
}
