//! Moves the recipe's loose areas in a finished clip.
//!
//! Each area is a weight on a damped spring. The body throws it as it speeds up
//! and stops, it hangs lower when the body turns over, and other parts of the
//! body push it out of the way. A loop is run until it repeats. A clip that
//! doesn't loop starts at rest and is left to settle. The patches of an area
//! that runs `along` the body also pull on their neighbours, so a jolt travels.
use crate::clip::{Channel, Clip, Track};
use crate::contact::{Around, Contact};
use crate::skinning::{pose_at, posed_point};
use gb_core::math::*;
use gb_rig::{loose::SHARE, Asset};
use rayon::prelude::*;
use serde_json::{json, Map, Value};
use std::f64::consts::TAU;

/// Meters per second, per second.
const G: f64 = 9.81;

fn turn(m: &[f64; 9], v: V3) -> V3 { [0, 1, 2].map(|r| m[r] * v[0] + m[3 + r] * v[1] + m[6 + r] * v[2]) }

/// Solve m x = v by its columns.
fn back(m: &[f64; 9], v: V3) -> V3 {
    let c = [[m[0], m[1], m[2]], [m[3], m[4], m[5]], [m[6], m[7], m[8]]];
    let d = dot(c[0], cross(c[1], c[2]));
    if d.abs() < 1e-12 { return [0.0; 3]; }
    [dot(v, cross(c[1], c[2])) / d, dot(c[0], cross(v, c[2])) / d, dot(c[0], cross(c[1], v)) / d]
}

/// The way across a clip that doesn't loop, per frame: where the body stands
/// and which way it faces.
pub fn journey(clip: &Clip, looped: bool) -> Vec<(Quat, V3)> {
    let rows: Vec<[f64; 4]> = if looped { vec![] } else { gb_core::json::arr(&clip.report, "travel").iter().filter_map(|r| gb_core::json::nums(r).try_into().ok()).collect() };
    let times = gb_core::json::nums(&clip.report["travelTimes"]);
    clip.times.iter().enumerate().map(|(i, &t)| if rows.len() < 2 { (QID, [0.0; 3]) } else {
        // A time kept as f32 is a hair off the row it stands for.
        let x = if rows.len() == clip.times.len() { rows[i] } else { crate::reuse::along(&rows, &times, t as f64, clip.duration) };
        (quat_axis_angle([0.0, 1.0, 0.0], x[3].to_radians()), [x[0], x[1], x[2]])
    }).collect()
}

/// The explicit authored scene journey, for consumers that need world poses.
/// All ordinary clip tracks remain local. Interpolate the baked samples just
/// as the exported root channel does; yaw steps are shorter than 180 degrees.
pub fn authored_root_at(clip: &Clip, t: f64) -> Option<(Quat, V3)> {
    if clip.report["authoredRootMotion"] != true { return None; }
    let rows = clip.report["travel"].as_array()?;
    if rows.len() < 2 { return None; }
    let times = clip.report["travelTimes"].as_array();
    let last = rows.len() - 1;
    let time = |i: usize| if rows.len() == clip.times.len() { clip.times[i] as f64 }
        else if let Some(times) = times.filter(|t| t.len() == rows.len()) { times[i].as_f64().unwrap_or(0.) }
        else { clip.duration * i as f64 / last as f64 };
    let mut lo = 0; let mut hi = last;
    while hi - lo > 1 { let mid = (hi + lo) / 2; if time(mid) <= t { lo = mid; } else { hi = mid; } }
    let u = ((t - time(lo)) / (time(hi) - time(lo)).max(1e-12)).clamp(0.,1.);
    let row = |i: usize| -> Option<[f64; 4]> { let a = rows[i].as_array()?; if a.len() != 4 { return None; } Some([a[0].as_f64()?,a[1].as_f64()?,a[2].as_f64()?,a[3].as_f64()?]) };
    let (a,b) = (row(lo)?,row(hi)?);
    Some((quat_axis_angle([0.,1.,0.], (a[3] + (b[3]-a[3])*u).to_radians()),
        [0,1,2].map(|k| a[k]+(b[k]-a[k])*u)))
}

/// How long the skin takes to come to rest before a grip, and to swing again after.
const EASE: f64 = 0.2;

/// When a `hold` in the clip is firm on `bone`, or by it.
fn grips(clip: &Clip, bone: &str) -> Vec<(f64, f64)> {
    clip.report["holds"].as_array().into_iter().flatten().filter(|h| h["holds"] == bone || h["by"] == bone || h["rides"].as_array().is_some_and(|r| r.iter().any(|b| b == bone)))
        .flat_map(|h| h["firmKeys"].as_array().into_iter().flatten().filter_map(|k| Some((k[0].as_f64()?, k[1].as_f64()?)))).collect()
}

/// How firmly the area is gripped at `t`: 1 in a grip, and easing either side.
fn grip(held: &[(f64, f64)], t: f64, duration: f64, looped: bool) -> f64 {
    let away = |t: f64| held.iter().map(|&(a, b)| (a - t).max(t - b).max(0.0)).fold(f64::INFINITY, f64::min);
    let away = if looped { away(t).min(away(t - duration)).min(away(t + duration)) } else { away(t) };
    1.0 - smoothstep(0.0, EASE, away)
}

/// Steps of one patch that a clip's area may take: about a second of work.
const STEPS: f64 = 1e7;

/// Steps per frame, and times round a loop. The fastest swing is neighbours
/// going opposite ways.
fn effort(a: &gb_rig::loose::Area, dt: f64, frames: usize, looped: bool) -> (f64, f64) {
    let (w, pull) = (TAU * a.freq, a.link.as_ref().map_or(0.0, |l| l.pull));
    let subs = (dt * (w * w + 4.0 * pull).sqrt() / 0.15).ceil().max(8.0);
    (subs, if looped { (7.0 / (a.damping.min(1.0) * w * dt * frames as f64)).ceil().clamp(2.0, 60.0) } else { 1.0 })
}

/// Refuse a linked area too stiff to work out in reasonable time, before any of
/// it is. Bigger steps would be quicker but the skin would fly off.
pub(crate) fn affordable(asset: &Asset, clip: &Clip) -> anyhow::Result<()> {
    let n = clip.times.len();
    if n < 4 { return Ok(()); }
    let looped = clip.report["loop"].as_bool() != Some(false);
    let (dt, frames) = (clip.duration / (n - 1) as f64, if looped { n - 1 } else { n });
    for a in &asset.layout.loose {
        let Some(l) = a.link.as_ref().filter(|l| l.index == 0) else { continue };
        let (subs, cycles) = effort(a, dt, frames, looped);
        let steps = subs * cycles * frames as f64 * l.count as f64;
        if steps <= STEPS { continue; }
        let spaced = l.step();
        return Err(gb_core::diagnostic::Diagnostic::error(
            "motion.looseBudget",&a.source_name,format!("/loose/{}",gb_core::diagnostic::pointer(&a.source_name)),
            format!("clip {}: linked area {} estimated steps {steps:.0}; limit {STEPS:.0}; speed {}; links {}; patch spacing {spaced:.4}; duration {} seconds",
                clip.name,a.name,round_dp(l.pull.sqrt()*spaced,3),l.count,clip.duration),
            Some(serde_json::json!({"steps":steps,"links":l.count,"duration":clip.duration})),serde_json::json!({"type":"object","properties":{"steps":{"type":"number","maximum":STEPS}}})).into());
    }
    Ok(())
}

pub struct Loose<'a> { asset: &'a Asset, contacts: Vec<Contact>, gravity: f64 }

impl<'a> Loose<'a> {
    pub fn new(asset: &'a Asset, meters_per_unit: f64) -> Self {
        let contacts = asset.layout.loose.iter().map(|a| {
            let bone = asset.bone_index[&a.bone];
            Contact::new(asset, |v| (0..4).filter(|k| asset.skin_index[4 * v + k] as usize == bone).map(|k| asset.skin_weight[4 * v + k] as f64).sum::<f64>() / SHARE)
        }).collect();
        Loose { asset, contacts, gravity: G / meters_per_unit }
    }

    pub fn apply(&self, clip: &mut Clip) {
        let n = clip.times.len();
        if self.contacts.is_empty(){return;}
        if n<4{
            clip.report["loose"]=json!(self.asset.layout.loose.iter().map(|a|(a.name.clone(),json!({"status":"unsimulatedInsufficientKeys"}))).collect::<std::collections::BTreeMap<_,_>>());
            return;
        }
        let looped = clip.report["loop"].as_bool() != Some(false);
        // The swing is worked out over even steps. A copy's keys may be anywhere.
        let step = clip.duration / (n - 1) as f64;
        if clip.times.iter().enumerate().any(|(i, t)| (*t as f64 - step * i as f64).abs() > 0.01 * step) {
            let times = (0..n).map(|i| step * i as f64);
            let mut even = crate::reuse::sampled(self.asset, clip, times.clone());
            even.times = times.map(|t| t as f32).collect();
            self.apply(&mut even);
            clip.report["loose"] = even.report["loose"].take();
            let (mut q, mut p, mut sc) = (vec![QID; self.asset.bones.len()], vec![[0.0; 3]; self.asset.bones.len()], vec![[1.0; 3]; self.asset.bones.len()]);
            let at: Vec<Vec<V3>> = clip.times.iter().map(|t| { even.sample(*t as f64, &mut q, &mut p, &mut sc); p.clone() }).collect();
            for area in &self.asset.layout.loose {
                let bone = self.asset.bone_index[&area.bone];
                let slides = |t: &Track| t.bone == bone && matches!(t.channel, Channel::Translation(_));
                if !even.tracks.iter().any(slides) { continue; }
                clip.tracks.retain(|t| !slides(t));
                clip.tracks.push(Track { bone, channel: Channel::Translation(at.iter().map(|p| p[bone].map(|x| x as f32)).collect()) });
            }
            return;
        }
        let poses: Vec<_> = clip.times.iter().map(|t| pose_at(self.asset, Some(clip), *t as f64)).collect();
        let way = journey(clip, looped);
        let mut report = Map::new();
        let all: Vec<_> = self.asset.layout.loose.iter().zip(&self.contacts).collect();
        for row in gb_rig::loose::rows(&all, |a| a.0) {
            let patches: Vec<Patch> = row.iter().map(|(area, contact)| self.patch(area, contact, clip, &poses, &way, looped)).collect();
            let swung = swing(&patches, &way, clip.duration, looped);
            for (p, (out, full, touched)) in patches.iter().zip(swung) {
                let (values, row) = p.finish(out, full, touched, clip, &poses, &way, looped);
                report.insert(p.a.name.clone(), row);
                let Some(values) = values else { continue };
                clip.tracks.retain(|t| !(t.bone == p.bone && matches!(t.channel, Channel::Translation(_))));
                clip.tracks.push(Track { bone: p.bone, channel: Channel::Translation(values) });
            }
        }
        clip.report["loose"] = Value::Object(report);
    }

    /// What moves one area in this clip, before its spring.
    fn patch(&'a self, a: &'a gb_rig::loose::Area, contact: &'a Contact, clip: &Clip, poses: &[(Vec<[f64; 9]>, Vec<V3>)], way: &[(Quat, V3)], looped: bool) -> Patch<'a> {
        let bones = &self.asset.bones;
        let b = self.asset.bone_index[&a.bone];
        let host = bones[b].parent.expect("a loose area hangs on a bone");
        let rest: Vec<V3> = bones.iter().map(|b| b.rest).collect();
        let arm = sub(rest[b], rest[host]);
        let keys = poses.len();
        let dt = clip.duration / (keys - 1) as f64;
        // Frames to run: a loop's last one is its first.
        let n = if looped { keys - 1 } else { keys };
        let at = |i: isize| if looped { i.rem_euclid(n as isize) as usize } else { i.clamp(0, n as isize - 1) as usize };
        // Where the area hangs from, how far the clip itself moves it, and the
        // extra weight it feels when its host has turned.
        let seat: Vec<V3> = (0..n).map(|i| { let (wm, wp) = &poses[i]; add(quat_rotate(way[i].0, add(wp[host], turn(&wm[host], arm))), way[i].1) }).collect();
        let own: Vec<V3> = (0..n).map(|i| { let (wm, wp) = &poses[i]; scale(quat_rotate(way[i].0, sub(sub(wp[b], wp[host]), turn(&wm[host], arm))), SHARE) }).collect();
        let hang: Vec<V3> = (0..n).map(|i| {
            let down = quat_rotate(way[i].0, norm(turn(&poses[i].0[host], [0.0, -1.0, 0.0])));
            scale(sub([0.0, -1.0, 0.0], down), self.gravity * a.gravity)
        }).collect();
        let thrown: Vec<V3> = (0..n as isize).map(|i| scale(add(sub(seat[at(i + 1)], scale(seat[at(i)], 2.0)), seat[at(i - 1)]), -a.inertia / (dt * dt))).collect();
        // The moving skin and the body near it, facing the way the body faces.
        // The skin as the clip's shapes leave it.
        let shape = |i: usize, v: usize| clip.shapes.iter().filter(|(_, on)| on[i] != 0.0)
            .fold([0.0; 3], |d, (s, on)| add(d, scale(self.asset.shapes[*s].moves[v].map(|x| x as f64), on[i] as f64)));
        let skin: Vec<Vec<V3>> = (0..n).map(|i| contact.moving.iter().map(|p| posed_point(&crate::contact::Point { rest: add(p.rest, shape(i, p.vertex)), ..p.clone() }, &poses[i].0, &poses[i].1, &rest).0).collect()).collect();
        let near: Vec<Around> = (0..n).into_par_iter().map(|i| contact.around(&skin[i], 1.25 * a.max, &poses[i].0, &poses[i].1, &rest, |v| shape(i, v))).collect();
        let held = grips(clip, &a.bone);
        Patch { a, contact, bone: b, host, arm, own, hang, thrown, skin, near, held }
    }
}

/// One area in one clip: for each frame, where the clip itself moves it, the
/// extra weight it feels, how the body throws it, and what is near.
struct Patch<'a> { a: &'a gb_rig::loose::Area, contact: &'a Contact, bone: usize, host: usize, arm: V3, own: Vec<V3>, hang: Vec<V3>, thrown: Vec<V3>, skin: Vec<Vec<V3>>, near: Vec<Around>, held: Vec<(f64, f64)> }

impl Patch<'_> {
    fn w(&self) -> f64 { TAU * self.a.freq }
    fn target(&self, i: usize) -> V3 { add(self.own[i], scale(self.hang[i], 1.0 / (self.w() * self.w()))) }

    /// Keep it within its reach and out of the body. Whether it had to be.
    fn limit(&self, x: &mut V3, v: &mut V3, i: usize, way: &[(Quat, V3)]) -> (bool, bool) {
        let (a, contact) = (self.a, self.contact);
        let (own, skin, near) = (&self.own, &self.skin, &self.near);
            let (mut full, mut touched) = (false, false);
            for _ in 0..6 {
                let off = len(*x);
                if off > a.max {
                    let d = scale(*x, 1.0 / off);
                    *x = scale(d, a.max);
                    *v = sub(*v, scale(d, dot(*v, d).max(0.0)));
                    full = true;
                }
                let local = quat_rotate(quat_conj(way[i].0), sub(*x, own[i]));
                let Some((k, out)) = near[i].deepest(|k| add(skin[i][k], scale(local, contact.moving[k].share))) else { break };
                let out = quat_rotate(way[i].0, out);
                *x = add(*x, scale(out, 1.0 / contact.moving[k].share));
                let d = norm(out);
                *v = sub(*v, scale(d, dot(*v, d).min(0.0)));
                touched = true;
            }
            // The limit has the last word, or the skin would fold.
            let off = len(*x);
            if off > a.max { *x = scale(*x, a.max / off); full = true; }
            (full, touched)
    }
    /// The track of its bone, and its row in the report.
    #[allow(clippy::type_complexity)]
    fn finish(&self, mut out: Vec<V3>, full: usize, touched: usize, clip: &Clip, poses: &[(Vec<[f64; 9]>, Vec<V3>)], way: &[(Quat, V3)], looped: bool) -> (Option<Vec<[f32; 3]>>, Value) {
        let (a, contact, host, arm, w) = (self.a, self.contact, self.host, self.arm, self.w());
        let (own, skin, near, held) = (&self.own, &self.skin, &self.near, &self.held);
        let target = |i: usize| self.target(i);
        let (keys, n) = (poses.len(), out.len());
        let dt = clip.duration / (keys - 1) as f64;
        // Still where the clip puts it while something grips it.
        // Linked patches were held as they swung.
        if !held.is_empty() && a.link.is_none() { for i in 0..n { out[i] = lerp3(out[i], own[i], grip(held, clip.times[i] as f64, clip.duration, looped)); } }
        // What neither the spring nor the push could keep apart.
        let inside = (0..n).filter_map(|i| {
            let local = quat_rotate(quat_conj(way[i].0), sub(out[i], own[i]));
            near[i].deepest(|k| add(skin[i][k], scale(local, contact.moving[k].share))).map(|(_, out)| (len(out), i))
        }).max_by(|a, b| a.0.total_cmp(&b.0)).filter(|x| x.0 > contact.enough());
        let moved: Vec<f64> = (0..n).map(|i| len(sub(out[i], own[i]))).collect();
        let (when, most) = moved.iter().copied().enumerate().fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
        let mut row = json!({"moves": round_dp(most, 5), "time": round_dp(when as f64 * dt, 4)});
        if full > 0 { row["atLimit"] = json!(round_dp(full as f64 / n as f64, 3)); }
        if touched > 0 { row["pushedOut"] = json!(round_dp(touched as f64 / n as f64, 3)); }
        if let Some((deep, i)) = inside { row["stillInside"] = json!({"by": round_dp(deep, 5), "time": round_dp(i as f64 * dt, 4)}); }
        if !held.is_empty() { row["held"] = json!(held.iter().map(|(a, b)| [round_dp(*a, 4), round_dp(*b, 4)]).collect::<Vec<_>>()); }
        if !looped {
            // How far it would still swing after the last key.
            let left = len(sub(out[n - 1], target(n - 1))).hypot(len(sub(out[n - 1], out[n - 2])) / dt / w);
            if left > 0.1 * most && left > 0.1 * a.falloff.min(a.max) { row["stillMoving"] = json!(round_dp(left, 5)); }
        }
        if out.iter().all(|x| len(*x) < 1e-6) { return (None, row); }
        let local = (0..keys).map(|i| {
            let i = if looped { i % n } else { i };
            let off = quat_rotate(quat_conj(way[i].0), scale(out[i], 1.0 / SHARE));
            add(arm, back(&poses[i].0[host], off)).map(|x| x as f32)
        }).collect();
        (Some(local), row)
    }
}

/// Run the springs of one area, or of the linked patches of one, over the clip.
/// Each patch's place in each frame, and how often it was at its limit or pushed.
fn swing(patches: &[Patch], way: &[(Quat, V3)], duration: f64, looped: bool) -> Vec<(Vec<V3>, usize, usize)> {
    let (a, n) = (patches[0].a, patches[0].own.len());
    let dt = duration / if looped { n } else { n - 1 } as f64;
    let next = |i: usize| if looped { (i + 1) % n } else { (i + 1).min(n - 1) };
    let w = patches[0].w();
    let pull = a.link.as_ref().map_or(0.0, |l| l.pull);
    let (subs, cycles) = effort(a, dt, n, looped);
    let (subs, cycles) = (subs as usize, cycles as usize);
    let h = dt / subs as f64;
    // A gripped patch takes its place from the clip while its neighbours swing,
    // so it passes on only what is seen of it. Let go, it starts from there.
    let firm = |p: &Patch, i: usize, t: f64| if pull > 0.0 && !p.held.is_empty() { grip(&p.held, (i as f64 + t) * dt, duration, looped) } else { 0.0 };
    let mut at: Vec<(V3, V3)> = patches.iter().map(|p| (p.target(0), [0.0; 3])).collect();
    let mut out = vec![(vec![[0.0; 3]; n], 0, 0); patches.len()];
    let mut forces = vec![[0.0; 3]; patches.len()];
    for cycle in 0..cycles {
        for i in 0..n {
            for ((p, (x, v)), out) in patches.iter().zip(&mut at).zip(&mut out) {
                let hit = p.limit(x, v, i, way);
                let g = firm(p, i, 0.0);
                if g >= 1.0 { *x = p.own[i]; }
                if cycle + 1 == cycles {
                    out.0[i] = if g > 0.0 { lerp3(*x, p.own[i], g) } else { *x };
                    out.1 += hit.0 as usize;
                    out.2 += hit.1 as usize;
                }
            }
            let j = next(i);
            let ends: Vec<(V3, V3, V3)> = patches.iter().map(|p| { let (from, to) = (p.target(i), p.target(j)); (from, to, if j == i { [0.0; 3] } else { scale(sub(to, from), 1.0 / dt) }) }).collect();
            for s in 0..subs {
                let t = (s as f64 + 0.5) / subs as f64;
                for (k, p) in patches.iter().enumerate() {
                    let (from, to, moving) = ends[k];
                    let (x, v) = at[k];
                    let mut force = add(scale(sub(lerp3(from, to, t), x), w * w), add(scale(sub(moving, v), 2.0 * a.damping * w), lerp3(p.thrown[i], p.thrown[j], t)));
                    // Pulled towards how far its neighbours are from their own rest.
                    if pull > 0.0 {
                        let off = |k: usize| {
                            let g = firm(&patches[k], i, s as f64 / subs as f64);
                            let x = if g > 0.0 { lerp3(at[k].0, lerp3(patches[k].own[i], patches[k].own[j], s as f64 / subs as f64), g) } else { at[k].0 };
                            sub(x, lerp3(ends[k].0, ends[k].1, t))
                        };
                        for o in [k.wrapping_sub(1), k + 1] { if o < patches.len() { force = add(force, scale(sub(off(o), off(k)), pull)); } }
                    }
                    forces[k] = force;
                }
                for ((x, v), force) in at.iter_mut().zip(&forces) {
                    *v = add(*v, scale(*force, h));
                    *x = add(*x, scale(*v, h));
                }
                if pull > 0.0 { for (p, (x, v)) in patches.iter().zip(&mut at) {
                    let (was, g) = (firm(p, i, s as f64 / subs as f64), firm(p, i, (s + 1) as f64 / subs as f64));
                    if g <= 0.0 || g < was { continue; }
                    // It comes to rest as the grip closes.
                    let keep = if was >= 1.0 { 0.0 } else { (1.0 - g) / (1.0 - was) };
                    let own = lerp3(p.own[i], p.own[j], (s + 1) as f64 / subs as f64);
                    let along = if j == i { [0.0; 3] } else { scale(sub(p.own[j], p.own[i]), 1.0 / dt) };
                    *x = lerp3(own, *x, keep);
                    *v = lerp3(along, *v, keep);
                } }
            }
        }
    }
    out
}
