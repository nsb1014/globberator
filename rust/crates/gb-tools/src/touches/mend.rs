//! `motion mend`: make a shape that puts right what a pose spoils in the skin, round one
//! joint that bends far or where two parts press together.
//!
//! `gb_motion::mend` works out where the skin should lie in the posed skin. Here that is taken
//! back through the bones to the skin at rest, shared out over as few shapes as it takes, and
//! written as places that anyone can edit. Round a joint they `follow` its bend, in every clip.
//! Two that meet do so in this clip only, as the same bend elsewhere may meet nothing, so their
//! shapes get a track in it. The answer is built from the recipe as it is saved, and measured.
use super::clear::{ranges, whole_name};
use super::*;
use gb_motion::mend::{self, around_joint, meeting, places, settle, steps, wear, Patch, Wear, Without};
use gb_motion::{Clip, Poser};
use gb_rig::Asset;

pub const USAGE: &str = "motion mend RECIPE --clip NAME (--bone BONE | --between A,B) [--out DIR] [--from S] [--to S] [--shapes N] [--id NAME] [--voxel V]";

pub struct Args { pub clip: String, pub bone: Option<String>, pub between: Option<String>, pub from: Option<f64>, pub to: Option<f64>, pub shapes: usize, pub id: Option<String>, pub voxel: Option<f64> }

/// How finely a bend is gone through.
const STEPS: usize = 12;
/// The most places in one shape.
const PLACES: usize = 160;
/// The most poses of two parts that meet.
const POSES: usize = 48;
/// Skin pulled out by more than this is as bad as skin that is pressed flat.
const PULLED: f64 = 1.7;

/// A shape and, unless it follows a bend, its track.
struct Made { value: Value, track: Option<Vec<[f64; 2]>>, reach: f64, off: f64, places: usize }

/// All that a pose shows of the skin there, in the units of the recipe.
fn told(w: &Wear, unit: f64) -> Value { json!({"pressedTo": round_dp(w.pressed, 3), "pulledTo": round_dp(w.pulled, 3), "intoM": r(w.into * unit), "turnedOver": round_dp(w.folded, 4), "volume": round_dp(w.volume, 3)}) }
/// Whether there is anything to put right.
fn spoiled(w: &Wear, enough: f64) -> bool { w.pressed < 0.5 || w.pulled > PULLED || w.into > enough || w.volume < 0.9 }
/// How bad it is in all. 0 is sound.
fn score(w: &Wear, enough: f64) -> f64 { (0.5 - w.pressed).max(0.0) * 2.0 + (w.pulled / PULLED - 1.0).max(0.0) + w.into / (10.0 * enough) + (0.9 - w.volume).max(0.0) * 2.0 + 20.0 * w.folded }
/// Whether `b` is as good as `a` in every way.
fn no_worse(a: &Wear, b: &Wear, enough: f64) -> bool { b.pressed >= (0.9 * a.pressed).min(0.5) && b.pulled <= PULLED.max(1.1 * a.pulled) && b.into <= a.into + enough && b.folded <= a.folded + 1e-3 && (b.volume - 1.0).abs() <= 0.08f64.max((a.volume - 1.0).abs()) }

fn turn(q: Quat) -> V3 { let q = if q[3] < 0.0 { q.map(|x| -x) } else { q }; let s = len([q[0], q[1], q[2]]); if s < 1e-12 { [0.0; 3] } else { scale([q[0], q[1], q[2]], 2.0 * s.atan2(q[3]) / s) } }

/// The skin at rest where the recipe has it, and the way it faces: the patch, and then what is
/// near it and must not move.
fn flat(asset: &Asset, patch: &Patch, free: &[f64]) -> Vec<(V3, V3)> {
    let skin = |v: usize| { let at = |a: &[f32]| [0, 1, 2].map(|k| a[3 * v + k] as f64); (sub(at(&asset.positions), [0.0, asset.ground, 0.0]), at(&asset.normals)) };
    let mut out: Vec<(V3, V3)> = patch.points.iter().map(|vs| skin(vs[0])).collect();
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for (p, _) in &out { for k in 0..3 { lo[k] = lo[k].min(p[k]); hi[k] = hi[k].max(p[k]); } }
    let more = 0.25 * len(sub(hi, lo));
    out.extend((0..free.len()).filter(|v| free[*v] <= 0.0).map(skin).filter(|(p, _)| (0..3).all(|k| p[k] > lo[k] - more && p[k] < hi[k] + more)));
    out
}

/// A shape for these moves of the patch. On the right side it is written as it is on the left.
fn written(skin: &[(V3, V3)], mut moves: Vec<V3>, within: f64, right: bool) -> Made {
    moves.resize(skin.len(), [0.0; 3]);
    let (m, off) = places(skin, &moves, within, PLACES);
    let side = if right { [-1.0, 1.0, 1.0] } else { [1.0; 3] };
    let rows: Vec<Value> = m.at.iter().map(|[p, d]| json!([p, d].iter().flat_map(|v| (0..3).map(|k| round_dp(v[k] * side[k], 5))).collect::<Vec<_>>())).collect();
    Made { places: rows.len(), value: json!({"moves": {"reach": m.reach, "at": rows}}), track: None, reach: m.reach, off }
}

fn build(recipe: &Recipe, a: &Args) -> Result<(Recipe, Asset, Clip)> {
    let whole = recipe.expanded()?.into_owned();
    let asset = gb_rig::assemble(&whole, &gb_rig::AssembleOptions { voxel: a.voxel, ..Default::default() })?;
    let clip = gb_motion::build_clips(&asset, &whole, Some(std::slice::from_ref(&a.clip)))?.into_iter().next().with_context(|| format!("no clip is called {:?}", a.clip))?;
    Ok((whole, asset, clip))
}

/// Every area that the recipe keeps as it is, for whatever reason. A mend keeps them too.
fn protected(recipe: &Value) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    let under = |k: &str| recipe[k].as_object().into_iter().flat_map(|o| o.values()).collect::<Vec<_>>();
    for owner in [&recipe["sculpt"]].into_iter().chain(["soft", "pads", "loose", "shapes"].into_iter().flat_map(under)) {
        for p in owner["protect"].as_array().into_iter().flatten() { if !out.contains(p) { out.push(p.clone()); } }
    }
    out
}

/// Less free where the recipe protects the skin, and where an eye, a claw or a plate sits on
/// it, or skin would come off its seat. Those parts keep their own shape.
fn hold(asset: &Asset, free: &mut [f64], enough: f64) {
    let lay = &asset.layout;
    let firm: Vec<_> = lay.soft.iter().flat_map(|s| &s.firm).chain(lay.pads.iter().flat_map(|p| &p.firm)).chain(lay.loose.iter().flat_map(|l| &l.firm))
        .chain(lay.shapes.iter().flat_map(|s| s.ops.iter().flat_map(|o| &o.protect).chain(s.moves.iter().flat_map(|m| &m.firm)))).chain(lay.sculpt.iter().flat_map(|o| &o.op.protect)).collect();
    let clay = asset.mesh_start.first().copied().unwrap_or(asset.vertex_count());
    let parts: Vec<u32> = asset.indices.chunks_exact(3).filter(|f| f.iter().any(|v| *v as usize >= clay)).flatten().copied().collect();
    let parts = (!parts.is_empty()).then(|| gb_core::bvh::Bvh::new(&asset.positions, &parts));
    let (near, far) = (2.0 * enough, 15.0 * enough);
    free.par_iter_mut().enumerate().filter(|x| *x.1 > 0.0).for_each(|(v, free)| {
        if v >= clay { *free = 0.0; return; }
        let at = [0, 1, 2].map(|k| asset.positions[3 * v + k] as f64);
        if let Some(h) = parts.as_ref().and_then(|p| p.closest(at, far, |_, _| true)) { *free *= smoothstep(near, far, h.t); }
        let p = asset.rests.get(v).copied().unwrap_or(sub(at, [0.0, asset.ground, 0.0]));
        for (m, band) in &firm { *free *= 1.0 - gb_clay::sculpt::weight(m.distance(p), *band); }
    });
}

/// The recipe without what an earlier run with this name wrote.
fn without(given: &mut Value, id: &str, clip: &str) {
    let own = |n: &str| n == id || n.strip_prefix(id).and_then(|n| n.strip_prefix('_')).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    if let Some(s) = given.get_mut("shapes").and_then(Value::as_object_mut) { s.retain(|k, v| !(own(k) && v.get("moves").is_some())); if s.is_empty() { given.as_object_mut().unwrap().remove("shapes"); } }
    for f in ["tracks", "overlay"] { if let Some(t) = given.pointer_mut(&format!("/motion/clips/{}/{f}", gb_core::diagnostic::pointer(clip))).and_then(Value::as_object_mut) { t.retain(|k, _| !k.strip_prefix("shape:").is_some_and(own)); } }
}

pub fn command(path: &Path, a: &Args, out: Option<&Path>) -> Result<Value> {
    let began = std::time::Instant::now();
    ensure!(path.extension().is_none_or(|e| e != "glb"), "motion mend changes a recipe, and {} is an exported file. Give it the recipe that made this", path.display());
    ensure!(a.bone.is_some() != a.between.is_some(), "{USAGE}\nName the joint that bends, or the two parts that press together");
    let source = Recipe::load(path)?;
    let what = a.bone.clone().unwrap_or_else(|| a.between.clone().unwrap().replace(',', "_"));
    let plain = what.strip_suffix("_L").or(what.strip_suffix("_R")).filter(|_| a.bone.is_some()).unwrap_or(&what);
    let id = a.id.clone().unwrap_or_else(|| format!("mend_{}", plain.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect::<String>()));
    ensure!(!id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'), "--id is letters, digits and _");
    let mut given = source.0.clone();
    without(&mut given, &id, &a.clip);
    for k in 0..=a.shapes { let n = if k == 0 { id.clone() } else { format!("{id}_{k}") }; ensure!(given["shapes"].get(&n).is_none(), "the recipe has a shape {n} of its own; name this one with --id"); }
    let base = Recipe::from_value(given.clone())?;
    let (recipe, asset, clip) = build(&base, a)?;
    let unit = gb_game::resolve_scale(&asset, &recipe, None)?.meters_per_unit;
    let height = { let (lo, hi) = asset.bounds(); hi[1] - lo[1] };
    let enough = 2e-3 * height;
    let span = (a.from.unwrap_or(0.0).max(0.0), a.to.unwrap_or(clip.duration).min(clip.duration));
    ensure!(span.0 < span.1, "{} is {:.3} s long, which leaves nothing between --from and --to", a.clip, clip.duration);
    let keys: Vec<f64> = clip.times.iter().map(|t| *t as f64).filter(|t| *t >= span.0 - 1e-6 && *t <= span.1 + 1e-6).collect();
    let mut times: Vec<f64> = keys.iter().copied().chain(keys.windows(2).map(|w| 0.5 * (w[0] + w[1]))).collect();
    times.sort_by(f64::total_cmp);
    let start = json!({"recipe": path, "clip": a.clip, "id": id, "fits": false});
    let case = Case { a, asset: &asset, clip: &clip, recipe: &recipe, times: &times, enough, unit };
    // A shape that does harm at a deep bend may be right up to a lesser one.
    let mut most = STEPS;
    let clean = given;
    let (mut report, given, next, played, f, fits, half, worst) = loop {
        let (mut given, mut report) = (clean.clone(), start.clone());
        let Some(f) = (match &a.bone { Some(b) => case.bend(b, most, &mut report)?, None => case.meet(a.between.as_ref().unwrap(), &base, &mut report)? }) else { report["seconds"] = json!(round_dp(began.elapsed().as_secs_f64(), 2)); return Ok(report); };

        // As it is saved, built again and measured in the clip.
        let shapes = given.as_object_mut().unwrap().entry("shapes").or_insert(json!({}));
        let names: Vec<String> = (0..f.made.len()).map(|k| if f.made.len() == 1 { id.clone() } else { format!("{id}_{}", k + 1) }).collect();
        let firm = protected(&source.0);
        for (n, m) in names.iter().zip(&f.made) { shapes[n] = m.value.clone(); if !firm.is_empty() { shapes[n]["protect"] = json!(firm); } }
        if f.made.iter().any(|m| m.track.is_some()) {
            let spec = given.pointer_mut("/motion/clips").and_then(Value::as_object_mut);
            let clips = match spec { Some(c) => c, None => { given["motion"]["clips"] = json!({}); given["motion"]["clips"].as_object_mut().unwrap() } };
            let spec = clips.entry(a.clip.clone()).or_insert(json!({}));
            // An overlay counts in shares of the clip, and tracks in seconds.
            let (field, by) = if spec.get("tracks").is_some() { ("tracks", 1.0) } else { ("overlay", 1.0 / clip.duration) };
            if spec.get(field).is_none() { spec[field] = json!({}); }
            if field == "overlay" && spec.get("base").is_none() { spec["base"] = json!(a.clip); }
            for (n, m) in names.iter().zip(&f.made) { spec[field][format!("shape:{n}")] = json!(m.track.iter().flatten().map(|[t, w]| json!([round_dp(t * by, 5), round_dp(*w, 4)])).collect::<Vec<_>>()); }
        }
        let (_, next, played) = build(&Recipe::from_value(given.clone())?, a)?;
        // What other joints do to this skin is not for this shape to put right.
        let without = |t: f64| -> Without {
            let Some(b) = f.bone else { return Without { faces: vec![false; f.patch.faces.len()], points: f.patch.inside(&asset.positions) } };
            let mut p = case.pose(t);
            p.q[b] = [0.0, 0.0, 0.0, 1.0];
            let (q, at) = p.world_all();
            Without::new(&f.patch, &asset, &mend::Posed::on(&asset, asset.positions.clone(), q.into_iter().map(quat_to_mat3).collect(), at).skin)
        };
        // Everything can be in the way of the new skin, and not only what it was made for.
        let all = Patch::new(&asset, &f.free, |_, _| true);
        let look = |t: f64| -> (f64, Wear, Wear, f64, f64) {
            let (was, now) = (mend::Posed::new(&asset, Some(&clip), t), mend::Posed::new(&next, Some(&played), t));
            let without = without(t);
            let joint = |p: &mend::Posed| f.bone.map(|b| (asset.bones[b].rest, p.at[b]));
            let of = |p: &Patch, x: &mend::Posed| wear(p, &mend::Posed { flat: was.flat.clone(), skin: x.skin.clone(), maps: vec![], at: vec![] }, &p.take(&x.skin), joint(&was), &without);
            (t, of(&f.patch, &was), of(&f.patch, &now), of(&all, &was).into, of(&all, &now).into)
        };
        let looks: Vec<_> = f.looks.par_iter().map(|t| look(*t)).collect();
        // Past where it holds it stays on, and must do no harm there either.
        let peak = f.peak.map(look);
        // The same joint of the other side is put right with it.
        let twin = f.twin.map(|b| around_joint(&asset, b).0);
        let own = |v: usize| f.free[v] > 0.0 || twin.as_ref().is_some_and(|t| t[v] > 0.0);
        let far = f.looks.par_iter().map(|&t| {
            let (a, b) = (gb_motion::posed_skin(&asset, Some(&clip), t).0, gb_motion::posed_skin(&next, Some(&played), t).0);
            (0..f.free.len()).filter(|v| !own(*v)).map(|v| len([0, 1, 2].map(|k| (a[3 * v + k] - b[3 * v + k]) as f64))).fold(0.0, f64::max)
        }).reduce(|| 0.0, f64::max);
        let bad = |w: &Wear| score(w, enough);
        let worst = looks.iter().max_by(|a, b| bad(&a.1).total_cmp(&bad(&b.1))).unwrap();
        // What this joint's skin is still in is the doing of others too, and is told of below.
        let left = |l: &(f64, Wear, Wear, f64, f64)| if f.bone.is_some() { l.1.into.min(l.2.into) / (10.0 * enough) } else { 0.0 };
        let (sum_was, sum_now) = looks.iter().fold((0.0, 0.0), |s, l| (s.0 + bad(&l.1) - left(l), s.1 + bad(&l.2) - left(l)));
        let astray = looks.iter().filter(|l| !no_worse(&l.1, &l.2, enough)).chain(peak.iter().filter(|l| l.2.pressed < 0.9 * l.1.pressed || l.2.into > l.1.into + enough || l.2.folded > l.1.folded + 5e-3)).max_by(|a, b| bad(&a.2).total_cmp(&bad(&b.2)));
        let met = a.bone.is_some() || looks.iter().all(|l| l.2.into <= enough.max(0.5 * l.1.into));
        let into = looks.iter().filter(|l| l.4 > l.3 + enough && l.4 > l.2.into + enough).max_by(|a, b| a.4.total_cmp(&b.4));
        if let Some(l) = into { report["nowInto"] = json!({"byM": r(l.4 * unit), "time": r(l.0), "was": r(l.3 * unit)}); }
        // A shape that is far from what was asked is another shape, and only good by luck.
        let close = f.made.iter().all(|m| m.off <= (0.35 * f.most).max(enough));
        let fits = met && close && into.is_none() && astray.is_none() && sum_now < 0.6 * sum_was && far <= enough + 0.1 * f.most;
        report["time"] = json!(r(worst.0));
        report["before"] = told(&worst.1, unit);
        report["after"] = told(&worst.2, unit);
        if let Some(l) = &peak { report["pastIt"] = json!({"time": r(l.0), "before": told(&l.1, unit), "after": told(&l.2, unit)}); }
        report["shapes"] = json!(names.iter().zip(&f.made).map(|(n, m)| json!({"shape": n, "places": m.places, "reachM": r(m.reach * unit), "offM": r(m.off * unit), "follow": m.value.get("follow"), "keys": m.track.as_ref().map(Vec::len)})).map(|mut v| { v.as_object_mut().unwrap().retain(|_, v| !v.is_null()); v }).collect::<Vec<_>>());
        report["mostM"] = json!(r(f.most * unit));
        report["checked"] = json!({"times": looks.len(), "elsewhereM": r(far * unit)});
        if !fits {
            if let Some(l) = astray { report["worseAt"] = json!({"time": r(l.0), "before": told(&l.1, unit), "after": told(&l.2, unit)}); }
            report["next"] = json!(format!("No shape of at most {PLACES} places puts this right, so nothing was written. {} Allow more steps with --shapes, look at a shorter part with --from and --to, or draw a shape by hand: globberator guide shapes.", f.instead));
        } else {
            if let Some(l) = looks.iter().filter(|l| l.2.into > 2.0 * enough).max_by(|a, b| a.2.into.total_cmp(&b.2.into)) {
                report["stillInto"] = json!({"byM": r(l.2.into * unit), "time": r(l.0), "look": if f.bone.is_some() { "Other joints press this skin into other skin in this clip. See motion touch, then motion clear, or motion mend with --between" } else { "The rest is too much for a shape. Turn the joints a little with motion clear" }});
            }
            report["fits"] = json!(true);
            report["next"] = json!(if out.is_some() { "Look at the pictures, then draw the clip with try. The shape is in the candidate's shapes: move, remove or add places, or change how it comes on." } else { "Add --out DIR to save this as a copy of the recipe with pictures of both." });
        }
        if !fits && f.held > STEPS / 3 + 1 { most = f.held - 2; continue; }
        break (report, given, next, played, f.look, fits, f.half, worst.0);
    };
    if let (true, Some(dir)) = (fits, out) {
        std::fs::create_dir_all(dir)?;
        let write = |name: &str, v: &Value| -> Result<std::path::PathBuf> { let p = dir.join(name); std::fs::write(&p, crate::jsfmt::pretty(v) + "\n")?; Ok(p) };
        report["candidate"] = json!(write("recipe.json", &given)?);
        let mut ops = vec![json!({"op": "set", "path": "shapes", "value": given["shapes"]})];
        if a.between.is_some() { ops.push(json!({"op": "set", "path": format!("motion.clips.{}", a.clip), "value": given["motion"]["clips"][&a.clip]})); }
        report["ops"] = json!(write("ops.json", &json!(ops))?);
        let cam = crate::render::joint_camera(&asset, &f)?;
        let draw = |asset: &Asset, clip: &Clip, t: f64| -> Result<Image> { let src = crate::render::Source::Asset { asset: asset.clone(), clips: vec![clip.clone()] }; crate::render::render_at(&src, &cam, Some(&a.clip), t, &crate::render::RenderArgs { width: 700, height: 600, ..Default::default() }) };
        let mut tiles = vec![];
        for t in [half, worst] { for (name, a, c) in [("before", &asset, &clip), ("after", &next, &played)] { tiles.push((format!("{name} {t:.3}s"), draw(a, c, t)?)); } }
        let sheet = dir.join("mend.png");
        contact_sheet(&tiles, 2, None).save(&sheet)?;
        report["sheet"] = json!(sheet);
        write("mend.json", &report)?;
    }
    report["seconds"] = json!(round_dp(began.elapsed().as_secs_f64(), 2));
    Ok(report)
}

/// What was worked out, before it is built.
struct Found { held: usize, made: Vec<Made>, patch: Patch, free: Vec<f64>, bone: Option<usize>, twin: Option<usize>, peak: Option<f64>, looks: Vec<f64>, half: f64, most: f64, look: String, instead: &'static str }

struct Case<'a> { a: &'a Args, asset: &'a Asset, clip: &'a Clip, recipe: &'a Recipe, times: &'a [f64], enough: f64, unit: f64 }

impl Case<'_> {
    fn pose(&self, t: f64) -> Poser { let mut p = Poser::new(self.asset); let mut s = vec![[1.0; 3]; p.len()]; self.clip.sample(t, &mut p.q, &mut p.t, &mut s); p }

    /// What the skin round `b` needs as that joint alone bends, a step at a time for as long as it
    /// can be put right; how each step was and is; and how little of a move the bones leave.
    fn gone_through(&self, name: &str, b: usize, whole: Quat, most: usize, patch: &Patch) -> (Vec<Vec<V3>>, Vec<(Wear, Wear)>, f64) {
        let asset = self.asset;
        let without = Without { faces: vec![false; patch.faces.len()], points: patch.inside(&asset.positions) };
        let (mut carry, mut needs, mut seen) = (vec![[0.0; 3]; patch.points.len()], vec![vec![[0.0; 3]; patch.points.len()]], vec![]);
        let mut left: f64 = 1.0;
        for k in 1..=most {
            let x = k as f64 / STEPS as f64;
            // This joint alone bends. The shape comes on with it in every clip, so it must not
            // answer to how the others stand in this one.
            let mut p = Poser::new(asset);
            p.q[b] = quat_slerp([0.0, 0.0, 0.0, 1.0], whole, x);
            let (q, at) = p.world_all();
            // What already comes on with this bend is there by as much as it would be now.
            let share = |i: usize| -> f64 {
                let Some(f) = asset.layout.shapes[i].follow.as_ref().filter(|f| f.bones.iter().any(|n| n == name)) else { return 0.0 };
                ((dot(turn(p.q[b]), f.by) / dot(f.by, f.by) - f.from) / (1.0 - f.from)).clamp(0.0, 1.0)
            };
            let mut flat = asset.positions.clone();
            for i in 0..asset.layout.shapes.len().min(asset.shapes.len()) { let w = share(i) as f32; if w != 0.0 { for (p, d) in flat.iter_mut().zip(asset.shapes[i].moves.iter().flatten()) { *p += d * w; } } }
            let pose = mend::Posed::on(asset, flat, q.into_iter().map(quat_to_mat3).collect(), at);
            let joint = Some((asset.bones[b].rest, pose.at[b]));
            let moved = |carry: &[V3]| { let mut flat = pose.flat.clone(); for (vs, d) in patch.points.iter().zip(carry) { for v in vs { for k in 0..3 { flat[3 * v + k] += d[k] as f32; } } } patch.take(&pose.on_bones(asset, &flat)) };
            let was = patch.take(&pose.skin);
            let to = settle(patch, &pose, joint, moved(&carry));
            let back: Vec<(V3, f64)> = (0..to.len()).map(|i| pose.back(asset, patch.points[i][0], sub(to[i], was[i]))).collect();
            let next: Vec<V3> = back.iter().map(|b| b.0).collect();
            let (before, after) = (wear(patch, &pose, &was, joint, &without), wear(patch, &pose, &moved(&next), joint, &without));
            if !no_worse(&before, &after, self.enough) || (spoiled(&before, self.enough) && score(&after, self.enough) > 0.6 * score(&before, self.enough)) { break; }
            left = back.iter().zip(&patch.free).filter(|x| *x.1 > 0.5).map(|b| b.0.1).fold(left, f64::min);
            carry = next;
            needs.push(carry.clone());
            seen.push((before, after));
        }
        (needs, seen, left)
    }

    /// The skin round a joint, from a little of its worst bend to all of it.
    fn bend(&self, name: &str, most: usize, report: &mut Value) -> Result<Option<Found>> {
        let (a, asset) = (self.a, self.asset);
        let b = *asset.bone_index.get(name).with_context(|| format!("no bone is called {name:?}. There are {}", asset.bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>().join(", ")))?;
        ensure!(asset.bones[b].parent.is_some(), "{name} is the root, which has no joint above it");
        report["bone"] = json!(name);
        let turns: Vec<V3> = self.times.iter().map(|t| turn(self.pose(*t).q[b])).collect();
        let far = (0..turns.len()).max_by(|x, y| len(turns[*x]).total_cmp(&len(turns[*y])).then(y.cmp(x))).unwrap();
        let (t, by) = (self.times[far], turns[far]);
        report["bends"] = json!({"deg": round_dp(len(by).to_degrees(), 2), "time": r(t)});
        ensure!(len(by) >= 5f64.to_radians(), "{name} turns {:.1} degrees at most in {}, which spoils no skin. Name the joint that bends, or the time with --from and --to", len(by).to_degrees(), a.clip);
        let past = ranges(self.recipe, asset)?.0[b].past(self.pose(t).q[b]).into_iter().fold(0.0, f64::max);
        if past > 0.5 { report["first"] = json!(format!("{name} is bent {past:.1} degrees past its limit at {t:.3}s. Put the clip right first: a shape would only hide it.")); }
        let (mut free, two) = around_joint(asset, b);
        hold(asset, &mut free, self.enough);
        let whole = self.pose(t).q[b];
        let share = |v: &V3| dot(*v, by) / dot(by, by);
        // Up to where it holds, and evenly through the bend.
        let looks = |limit: f64| -> Vec<usize> {
            let mut l: Vec<usize> = (1..=9).filter_map(|k| { let x = limit * k as f64 / 9.0; (0..turns.len()).filter(|i| share(&turns[*i]) <= limit + 0.02).min_by(|p, q| (share(&turns[*p]) - x).abs().total_cmp(&(share(&turns[*q]) - x).abs())) }).collect();
            l.sort_unstable();
            l.dedup();
            l
        };
        let mut again = 0;
        let (patch, needs, seen, left) = loop {
            let own: Vec<bool> = two.iter().map(|x| *x > 0.5).collect();
            let patch = Patch::new(asset, &free, move |a, b| own[a] && own[b]);
            ensure!(patch.points.len() > 8, "no skin bends at {name}: every place near it goes with one bone, is protected, or carries a part");
            let (needs, seen, left) = self.gone_through(name, b, whole, most, &patch);
            again += 1;
            if again > 3 || seen.is_empty() { break (patch, needs, seen, left); }
            // In the clip this skin may lie against something that isn't there when the joint bends
            // alone. What the shape would push further into it is held, and it is worked out again.
            let all = Patch::new(asset, &free, |_, _| true);
            let deeper: Vec<usize> = looks(seen.len() as f64 / STEPS as f64).into_par_iter().flat_map_iter(|i| {
                let pose = mend::Posed::new(asset, Some(self.clip), self.times[i]);
                let x = (share(&turns[i]).max(0.0) * STEPS as f64).min(seen.len() as f64);
                let k = (x as usize).min(seen.len() - 1);
                let mut flat = pose.flat.clone();
                for (p, vs) in patch.points.iter().enumerate() { let d = lerp3(needs[k][p], needs[k + 1][p], x - k as f64); for v in vs { for c in 0..3 { flat[3 * v + c] += d[c] as f32; } } }
                let (was, now) = (all.depths(&pose.skin, &patch.take(&pose.skin)), all.depths(&pose.skin, &patch.take(&pose.on_bones(asset, &flat))));
                (0..was.len()).filter(|p| now[*p] > was[*p].max(self.enough) + 0.5 * self.enough).flat_map(|p| patch.points[p].iter().copied()).collect::<Vec<_>>()
            }).collect();
            if deeper.is_empty() { break (patch, needs, seen, left); }
            let reach = 40.0 * self.enough;
            for (f, d) in free.iter_mut().zip(mend::along(asset, &deeper, reach)) { *f *= smoothstep(0.0, reach, d); }
        };
        if again > 1 { report["heldBack"] = json!("Some of this skin lies against other skin in this clip, so the shape is held back there."); }
        let good = seen.len();
        let bent = |k: usize| scale(by, k as f64 / STEPS as f64);
        if let Some((w, _)) = seen.last().filter(|_| good == STEPS) { if !spoiled(w, self.enough) { report["before"] = told(w, self.unit); report["next"] = json!(format!("The skin round {name} is sound at its furthest bend, so there is nothing to put right.")); return Ok(None); } }
        if good < STEPS { report["holdsTo"] = json!({"deg": round_dp(len(bent(good)).to_degrees(), 1), "of": round_dp(len(by).to_degrees(), 1)}); }
        if good < STEPS / 3 || !spoiled(&seen[good - 1].0, self.enough) {
            report["next"] = json!(format!("Past {:.0} degrees the two sides of {name} have no room for each other, and no shape can make it. Bend it less, share the bend with the joints beside it, make the limb thinner there or its blend wider, or set the joint nearer the middle of the bend.", len(bent(good)).to_degrees()));
            return Ok(None);
        }
        if left < 0.2 { report["flattened"] = json!({"left": round_dp(left, 3), "look": "the bones all but flatten some of this skin, so a small move at rest is a large one here. A wider weight blend is a better cure"}); }
        let most = needs.iter().flatten().map(|v| len(*v)).fold(0.0, f64::max);
        let (knots, off) = steps(&needs, (0.12 * most).max(0.5 * self.enough), a.shapes);
        report["betweenM"] = json!(r(off * self.unit));
        let (right, paired) = match name.strip_suffix("_L").map(|n| (n, "_R")).or(name.strip_suffix("_R").map(|n| (n, "_L"))) { Some((n, o)) if asset.bone_index.contains_key(&format!("{n}{o}")) => (o == "_L", Some(n)), _ => (false, None) };
        let twin = paired.and_then(|n| asset.bone_index.get(&format!("{n}{}", if right { "_L" } else { "_R" })).copied());
        let skin = flat(asset, &patch, &free);
        let made = knots.windows(2).enumerate().map(|(i, w)| {
            let goal: Vec<V3> = (0..needs[0].len()).map(|p| if i == 0 { needs[w[1]][p] } else { sub(needs[w[1]][p], needs[w[0]][p]) }).collect();
            let mut m = written(&skin, goal, (0.08 * most).max(0.5 * self.enough), right);
            let by = bent(w[1]).map(|x| round_dp(x.to_degrees(), 3));
            let mut f = json!({"bones": [paired.unwrap_or(name)], "by": if right { [by[0], -by[1], -by[2]] } else { by }});
            if w[0] > 0 { f["from"] = json!(round_dp(w[0] as f64 / w[1] as f64, 4)); }
            m.value["follow"] = f;
            if paired.is_some() { m.value["pair"] = json!(true); }
            m
        }).collect();
        let limit = good as f64 / STEPS as f64;
        let looks = looks(limit).into_iter().map(|i| self.times[i]).collect();
        let half = (0..turns.len()).min_by(|p, q| (share(&turns[*p]) - 0.5 * limit).abs().total_cmp(&(share(&turns[*q]) - 0.5 * limit).abs())).map(|i| self.times[i]).unwrap();
        Ok(Some(Found { held: good, made, patch, free, bone: Some(b), twin, peak: (good < STEPS).then_some(t), looks, half, most, look: name.into(), instead: "Bend the joint less, or share the bend with the ones beside it." }))
    }

    /// The skin of two parts where they press together in this clip.
    fn meet(&self, names: &str, base: &Recipe, report: &mut Value) -> Result<Option<Found>> {
        let (a, asset) = (self.a, self.asset);
        let (x, y) = names.split_once(',').with_context(|| format!("--between is two parts, A,B: got {names:?}"))?;
        let shown = Shown { from: From::Clay(Box::new(asset.clone()), vec![self.clip.clone()]), built: Built { carriers: Default::default(), rows: rows(base), onto: Some(onto(&asset.layout, self.recipe).into_iter().map(|p| (asset.regions[p[0]].clone(), asset.regions[p[1]].clone())).collect()) }, bones: asset.bones.iter().map(|b| Bone { name: b.name.clone(), parent: b.parent }).collect(), unit: 1.0 };
        let l = shown.level(0)?;
        let found = pairs(&l, x.trim(), y.trim())?;
        ensure!(found.len() == 1, "{names} is {} pairs. Mend one at a time: {}", found.len(), found.iter().map(|p| format!("{},{}", whole_name(&p[0]), whole_name(&p[1]))).collect::<Vec<_>>().join(" or "));
        let [one, two] = &found[0];
        report["between"] = json!([whole_name(one), whole_name(two)]);
        let of = |v: usize| { let lead = lead(&l.joints[v], &l.weights[v]) as u32; let has = |s: &Side| s.parts.contains(&asset.region[v]) || s.bones.contains(&lead); if has(one) { 1u8 } else if has(two) { 2 } else { 0 } };
        let side: Vec<u8> = (0..asset.vertex_count()).map(of).collect();
        let keys: Vec<f64> = self.clip.times.iter().map(|t| *t as f64).filter(|t| *t >= self.times[0] - 1e-6 && *t <= self.times[self.times.len() - 1] + 1e-6).collect();
        // Where any skin of one is in the other, a few poses at a time.
        let deep: Vec<(Vec<usize>, f64)> = meeting(asset, self.clip, &keys, &side, 0.5 * self.enough);
        let bad: Vec<usize> = (0..keys.len()).filter(|i| deep[*i].1 > self.enough).collect();
        let Some(&worst) = bad.iter().max_by(|x, y| deep[**x].1.total_cmp(&deep[**y].1)) else { report["next"] = json!("They don't go into each other then, so there is nothing to put right."); return Ok(None) };
        let deepest = deep[worst].1;
        let mut from: Vec<usize> = bad.iter().flat_map(|i| deep[*i].0.iter().copied()).collect();
        from.sort_unstable();
        from.dedup();
        let reach = (4.0 * deepest).max(8.0 * self.enough);
        let mut free: Vec<f64> = mend::along(asset, &from, reach).into_iter().zip(&side).map(|(d, s)| if *s == 0 { 0.0 } else { 1.0 - smoothstep(0.1 * reach, reach, d) }).collect();
        hold(asset, &mut free, self.enough);
        ensure!(free.iter().any(|f| *f > 0.5), "all of the skin where they meet is protected or carries a part, so no shape may move it. Turn the joints with motion clear");
        let sides = side.clone();
        let patch = Patch::new(asset, &free, move |a, b| sides[a] != 0 && sides[b] != 0 && sides[a] != sides[b]);
        let every = bad.len().div_ceil(POSES);
        let mut some: Vec<usize> = bad.iter().copied().step_by(every).chain([worst]).collect();
        some.sort_unstable();
        some.dedup();
        let needs: Vec<Vec<f32>> = some.par_iter().map(|i| {
            let pose = mend::Posed::new(asset, Some(self.clip), keys[*i]);
            let was = patch.take(&pose.skin);
            let to = settle(&patch, &pose, None, was.clone());
            (0..to.len()).flat_map(|i| pose.back(asset, patch.points[i][0], sub(to[i], was[i])).0).map(|x| x as f32).collect()
        }).collect();
        let most = needs.iter().flat_map(|n| n.chunks_exact(3)).map(|v| len([v[0] as f64, v[1] as f64, v[2] as f64])).fold(0.0, f64::max);
        let rows: Vec<Vec<(u32, f32)>> = needs.iter().map(|n| n.iter().enumerate().filter(|x| *x.1 != 0.0).map(|(i, x)| (i as u32, *x)).collect()).collect();
        let (picked, mix) = mend::basis(&rows.iter().collect::<Vec<_>>(), needs[0].len(), (0.12 * most).max(0.5 * self.enough), a.shapes);
        // Every time at which they press, as stretches of the clip.
        let gap = self.clip.times.windows(2).map(|w| (w[1] - w[0]) as f64).fold(0.0, f64::max) * 1.01;
        let mut pressed: Vec<(f64, f64)> = vec![];
        for i in &bad { match pressed.last_mut() { Some(p) if keys[*i] - p.1 <= gap => p.1 = keys[*i], _ => pressed.push((keys[*i], keys[*i])) } }
        let skin = flat(asset, &patch, &free);
        let made = picked.iter().map(|k| &needs[*k]).enumerate().map(|(k, p)| {
            // A shape is all on where it is needed most.
            let top = mix.iter().map(|w| w[k]).fold(1e-9, f64::max);
            let goal: Vec<V3> = p.chunks_exact(3).map(|v| [v[0] as f64 * top, v[1] as f64 * top, v[2] as f64 * top]).collect();
            let mut m = written(&skin, goal, (0.08 * most).max(0.5 * self.enough), false);
            let given: Vec<(f64, f64)> = some.iter().zip(&mix).map(|(i, w)| (keys[*i], (w[k] / top).min(1.0))).collect();
            let track: Vec<[f64; 2]> = self.clip.times.iter().map(|t| { let t = *t as f64; [t, eased(t, &given, &pressed, self.clip)] }).collect();
            m.track = Some(thin(&track));
            m
        }).collect();
        let step = bad.len().div_ceil(9);
        let mut looks: Vec<f64> = bad.iter().step_by(step).map(|i| keys[*i]).chain([keys[worst]]).chain(self.times.iter().copied().filter(|t| *t > keys[bad[0]] && *t < keys[bad[bad.len() - 1]]).step_by(2 * step + 1)).collect();
        // And while it comes on and goes off.
        for p in &pressed { looks.extend([p.0 - 0.5 * EASE, p.1 + 0.5 * EASE].into_iter().filter(|t| *t > 0.0 && *t < self.clip.duration)); }
        looks.sort_by(f64::total_cmp);
        looks.dedup();
        let spot = *deep[worst].0.first().unwrap();
        let look = l.names[lead(&l.joints[spot], &l.weights[spot])].clone();
        Ok(Some(Found { held: 0, made, patch, free, bone: None, twin: None, peak: None, looks, half: keys[bad[0]], most, look, instead: "Turn the joints a little first with motion clear, or let the skin of one give with soft." }))
    }
}

/// Seconds in which a shape comes on before two parts meet, and goes off after. All at once it
/// would jump, since the skin about there is put right with it.
const EASE: f64 = 0.25;

/// How much of a shape there is at a time, from what each pose that presses needs.
fn eased(t: f64, given: &[(f64, f64)], pressed: &[(f64, f64)], clip: &Clip) -> f64 {
    let at = |t: f64| -> f64 {
        let i = given.partition_point(|g| g.0 <= t);
        if i == 0 { return given[0].1; }
        if i == given.len() { return given[i - 1].1; }
        lerp(given[i - 1].1, given[i].1, (t - given[i - 1].0) / (given[i].0 - given[i - 1].0))
    };
    let ease = EASE.min(0.25 * clip.duration);
    let turns: &[f64] = if clip.report["loop"] != json!(false) { &[-1.0, 0.0, 1.0] } else { &[0.0] };
    pressed.iter().flat_map(|p| turns.iter().map(move |k| (p.0 + k * clip.duration, p.1 + k * clip.duration, k * clip.duration))).map(|(a, b, by)| {
        if t >= a && t <= b { return at(t - by); }
        let (far, end) = if t < a { (a - t, a) } else { (t - b, b) };
        (1.0 - far / ease).max(0.0) * at(end - by)
    }).fold(0.0, f64::max)
}

/// The keys that matter, so that a track can be read.
fn thin(rows: &[[f64; 2]]) -> Vec<[f64; 2]> {
    if rows.len() < 3 { return rows.to_vec(); }
    let (a, b) = (rows[0], rows[rows.len() - 1]);
    let off = |r: &[f64; 2]| (r[1] - lerp(a[1], b[1], (r[0] - a[0]) / (b[0] - a[0]))).abs();
    let (k, d) = rows.iter().enumerate().skip(1).take(rows.len() - 2).map(|(k, r)| (k, off(r))).max_by(|x, y| x.1.total_cmp(&y.1)).unwrap();
    if d < 0.02 { return vec![a, b]; }
    let mut out = thin(&rows[..=k]);
    out.pop();
    out.extend(thin(&rows[k..]));
    out
}
