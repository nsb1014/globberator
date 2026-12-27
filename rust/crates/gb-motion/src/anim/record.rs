//! Record animator clips into baked tracks (the Python baker's _record):
//! loops run three cycles to reach their steady state, then one cycle is
//! captured and closed; authored actions start at rest unless an underlay is chosen.
use super::animator::*;
use super::bone_tracks::BoneTrack;
use super::m3::*;
use super::rig::AnimRig;
use anyhow::{bail, ensure, Context, Result};
use gb_core::json as j;
use crate::clip::{Channel, Clip, Track};
use crate::dynamics::{simulate_frames, Chain};
use crate::pose::Poser;
use gb_core::math::*;
use serde_json::{json, Value};

mod secondary;
pub(crate) mod direct;

/// The least that stretches together may leave of a bone's length or thickness.
const LEAST_STRETCH: f64 = 0.15;

/// Minimum keys per locomotion cycle, so linear playback between keys keeps planted feet still.
pub const MIN_CYCLE_KEYS: usize = 64;
/// Enough to show one wingbeat or swimming stroke.
const MIN_BEAT_KEYS: usize = 12;

pub struct Recorded { pub clip: Clip, pub travel: Vec<[f64; 4]> }

/// Bake one clip. `parents` is the asset hierarchy the tracks are written against.
/// A recipe-authored clip (motion.clips.NAME): either a loop on a base clip
/// with its own style and overlay tracks, or a new action from tracks.
fn parse_keys(v: &Value) -> Vec<(f64, f64)> { j::rows(v).iter().filter(|r| r.len() >= 2).map(|r| (r[0], r[1])).collect() }
fn parse_tracks(v: &Value) -> std::collections::HashMap<String, Vec<(f64, f64)>> {
    let mut out = std::collections::HashMap::new();
    for (k, x) in v.as_object().into_iter().flatten() {
        if ["bone:", "driver:", "shape:"].iter().any(|p| k.starts_with(p)) { continue; }
        // `LIMB.hand` keys are [t, x, y, z]: split into hand.x, hand.y, hand.z.
        if k.ends_with(".hand") {
            let rows: Vec<Vec<f64>> = j::rows(x).into_iter().filter(|r| r.len() >= 4).collect();
            for (c, i) in [("x", 1), ("y", 2), ("z", 3)] { out.insert(format!("{k}.{c}"), rows.iter().map(|r| (r[0], r[i])).collect()); }
        } else { out.insert(k.clone(), parse_keys(x)); }
    }
    out
}

/// Track names an authored clip may use.
pub const BODY_TRACKS: &[&str] = &["body_pitch", "body_roll", "body_lift", "spine_arch", "spine_bend", "spine_twist", "tail_lift",
    "crouch", "jump", "head_pitch", "head_yaw", "head_tilt", "mouth", "arms_up", "flap", "wave", "reach", "shake", "coil",
    "grasp", "finger_curl", "hand_to_mouth", "hold", "lift_hand", "release", "spread"];
/// Per-limb channels, written `KEY.channel` (one limb: arm_R) or `UID.channel` (both sides).
pub const LIMB_CHANNELS: &[&str] = &["hand", "weight", "swivel", "hand_pitch", "hand_yaw", "hand_roll"];

/// The actual underlay for a tracks/ops clip. Never turn a misspelled
/// underlay into an idle.
pub(crate) fn underlay<'a>(spec: &'a Value, clip: &str) -> Result<&'a str> {
    match spec.get("from") {
        None => Ok(j::s(spec, "base").unwrap_or("rest")),
        Some(v) => {
            ensure!(spec.get("base").is_none(), "motion.clips.{clip}.from: use from with authored tracks or ops, not base");
            let from = v.as_str().with_context(|| format!("motion.clips.{clip}.from: expected rest, idle, walk, run or crawl"))?;
            ensure!(matches!(from, "rest" | "idle" | "walk" | "run" | "crawl"),
                "motion.clips.{clip}.from: unknown underlay {from:?}; use rest, idle, walk, run or crawl");
            Ok(from)
        }
    }
}

/// Reject a track name the animator would ignore, naming what is allowed.
fn check_tracks(rig: &AnimRig, parents: &[Option<usize>], clip: &str, spec: &Value) -> anyhow::Result<Vec<BoneTrack>> {
    let base = j::s(spec, "base");
    let neutral = underlay(spec, clip)? == "rest";
    if neutral {
        ensure!(spec.get("style").is_none(), "motion.clips.{clip}.style: rest has no procedural gait to style");
        for op in j::arr(spec, "ops").iter().filter(|op| matches!(j::s(op, "op"), Some("plant" | "release"))) {
            let key = j::s(op, "limb").unwrap_or("");
            ensure!(rig.limbs.iter().any(|l| l.key == key && l.role == "leg"),
                "motion.clips.{clip}.ops: {key:?} is not a ground support; use hold for other limbs");
        }
    }
    if base.is_some() && spec.get("tracks").is_some() {
        anyhow::bail!("motion.clips.{clip}: use overlay with base, or omit base to author tracks in seconds");
    }
    let procedural = base.unwrap_or(clip);
    let free_pose = (base.is_some() && is_free(procedural)) || procedural == "regrip";
    let (mut bones, mut driven) = (vec![], vec![]);
    let ways = super::bone_tracks::Ways { slides: rig.parts.iter().filter_map(|p| p.slide.map(|(a, r)| (p.bone, a, r))).collect(), glides: &rig.glides };
    for field in ["tracks", "overlay"] {
        let Some(obj) = spec.get(field) else { continue };
        let tracks = obj.as_object().with_context(|| format!("motion.clips.{clip}.{field}: expected an object"))?;
        for (k, v) in tracks {
            if neutral && !["bone:", "driver:", "shape:"].iter().any(|p| k.starts_with(p)) {
                bail!("motion.clips.{clip}.{field}.{k}: rest has no procedural pose controls; use bone:NAME.rotation/translation, a driver or a hold op, or choose from: idle for body controls");
            }
            if BODY_TRACKS.contains(&k.as_str()) { continue; }
            let path = format!("motion.clips.{clip}.{field}.{k}");
            if let Some(name) = k.strip_prefix("bone:") {
                bones.push(BoneTrack::parse(name, v, &rig.names, parents, field == "overlay", &ways).context(path)?);
                continue;
            }
            if let Some(name) = k.strip_prefix("shape:") {
                bones.push(BoneTrack::shape(name, v, &rig.shapes, field == "overlay").context(path)?);
                continue;
            }
            if let Some(name) = k.strip_prefix("driver:") {
                driven.extend(super::drivers::compile(rig, parents, &ways, name, v, field == "overlay").context(path)?);
                continue;
            }
            match k.rsplit_once('.') {
                Some((limb, ch)) if LIMB_CHANNELS.contains(&ch) => {
                    let mut matches = rig.limbs.iter().filter(|l| l.key == limb || l.uid == limb).peekable();
                    if matches.peek().is_none() {
                        let mut ks: Vec<&str> = rig.limbs.iter().map(|l| l.key.as_str()).collect(); ks.sort(); ks.dedup();
                        anyhow::bail!("{path}: no limb {limb:?}; limbs: {}", ks.join(", "));
                    }
                    for l in matches {
                        let unsupported = free_pose || matches!(l.role.as_str(), "tail" | "wing")
                            || (l.role == "leg" && ch != "swivel") || (ch == "swivel" && l.joints.len() < 3);
                        if unsupported {
                            anyhow::bail!("{path}: {} does not support {ch} in this pose; use bone:NAME.rotation or bone:NAME.translation", l.key);
                        }
                        if ch == "weight" && !["tracks", "overlay"].iter().any(|f| {
                            [&l.key, &l.uid].iter().any(|name| spec[*f].get(format!("{name}.hand")).is_some())
                        }) {
                            anyhow::bail!("{path}: weight requires a hand target for {}", l.key);
                        }
                    }
                    let width = if ch == "hand" { 4 } else { 2 };
                    let rows: Vec<Vec<f64>> = serde_json::from_value(v.clone()).with_context(|| format!("{path}: expected numeric keys"))?;
                    if rows.is_empty() || rows.iter().any(|r| r.len() != width) {
                        anyhow::bail!("{path}: expected nonempty keys of the form {}", if ch == "hand" { "[t, x, y, z]" } else { "[t, value]" });
                    }
                }
                Some((_, ch)) => anyhow::bail!("{path}: unknown limb channel {ch:?}; channels: {}", LIMB_CHANNELS.join(", ")),
                None => anyhow::bail!("{path}: unknown track; tracks: {}, driver:NAME, shape:NAME, LIMB.channel ({}), bone:NAME.rotation bone:NAME.translation bone:NAME.slide or bone:NAME.glide", BODY_TRACKS.join(", "), LIMB_CHANNELS.join(", ")),
            }
        }
    }
    // Drivers come last: a pose they blend to is where the limb ends up.
    bones.extend(driven);
    Ok(bones)
}

/// The clip with its drift laid over its tracks, which are checked as written.
fn drifted<'a>(rig: &AnimRig, parents: &[Option<usize>], clip: &str, spec: &'a Value) -> anyhow::Result<std::borrow::Cow<'a, Value>> {
    if spec.get("drift").is_some() { check_tracks(rig, parents, clip, spec)?; }
    super::drift::laid(clip, spec)
}

fn last_key(tracks: &std::collections::HashMap<String, Vec<(f64, f64)>>, bones: &[BoneTrack]) -> f64 {
    let last = tracks.values().flat_map(|keys| keys.iter().map(|key| key.0)).fold(0.0, f64::max);
    bones.iter().filter(|b| !b.phase).map(BoneTrack::end_time).fold(last, f64::max)
}

/// When a clip says it stands on the ground.
#[derive(Debug, PartialEq)]
pub(super) enum Ground { Unsaid, Always, Never, During(Vec<[f64; 2]>) }

impl Ground {
    /// How far a body may be down at `t`: it comes down after a time on the
    /// ground begins and is up again when it ends, within `ramp` of either. An
    /// end that is also the clip's own has no ramp.
    pub(super) fn holds(&self, t: f64, ramp: f64, looped: bool, full: f64) -> f64 {
        let Ground::During(spans) = self else { return if *self == Ground::Never { 0.0 } else { 1.0 } };
        let (first, last) = (spans[0][0] <= 1e-9, spans[spans.len() - 1][1] >= full - 1e-9);
        let open = !looped || first && last;
        spans.iter().map(|[a, b]| {
            if t < a - 1e-9 || t > b + 1e-9 { return 0.0; }
            if ramp <= 0.0 { return 1.0; }
            let into = if open && *a <= 1e-9 { 1.0 } else { (t - a) / ramp };
            let left = if open && *b >= full - 1e-9 { 1.0 } else { (b - t) / ramp };
            into.min(left).clamp(0.0, 1.0)
        }).fold(0.0, f64::max)
    }
}

/// `motion.clips.NAME.ground`. Its times run to `length`, as the clip's tracks do.
fn read_ground(clip: &str, spec: &Value, length: f64) -> anyhow::Result<Ground> {
    let at = format!("motion.clips.{clip}.ground");
    let settle = spec["ops"].as_array().into_iter().flatten().find(|o| o["op"] == "settle");
    Ok(match spec.get("ground") {
        None => {
            // A settle op says the body is on the ground, unless the base is a swim or a flight.
            if let (Some(op), Some(base)) = (settle, spec["base"].as_str().filter(|b| is_free(b))) {
                anyhow::bail!("{at}: the settle op {} rests the body on the ground, but {base} is off the ground. Add \"ground\": true, or the times it is on the ground as [[from, to], ...], or remove the op", op["id"]);
            }
            if settle.is_some() { Ground::Always } else { Ground::Unsaid }
        }
        Some(Value::Bool(true)) => Ground::Always,
        Some(Value::Bool(false)) => {
            if let Some(op) = settle {
                anyhow::bail!("{at}: the settle op {} rests the body on the ground, but this clip says it is never on the ground. Give the times it is, as [[from, to], ...], or remove the op", op["id"]);
            }
            Ground::Never
        }
        Some(v) => {
            let spans: Vec<[f64; 2]> = serde_json::from_value(v.clone()).with_context(|| format!("{at}: expected true, false, or the times it is on the ground as [[from, to], ...]"))?;
            anyhow::ensure!(!spans.is_empty(), "{at}: no times given; use false for a clip that is never on the ground");
            let mut last = f64::NEG_INFINITY;
            for [a, b] in &spans {
                anyhow::ensure!(*a >= 0. && a < b && *b <= length + 1e-6, "{at}: [{a}, {b}] must run forward within the clip, from 0 to {length}");
                anyhow::ensure!(*a > last, "{at}: [{a}, {b}] must start after the one before it ends");
                last = *b;
            }
            Ground::During(spans)
        }
    })
}

/// Explicit travel is authored separately from the in-place bone tracks. Each
/// row is seconds, recipe-unit displacement xyz and unwrapped yaw degrees.
fn root_path(clip: &str, spec: &Value) -> Result<Option<Vec<[f64; 5]>>> {
    let Some(raw) = spec.get("rootMotion") else { return Ok(None) };
    let path = format!("motion.clips.{clip}.rootMotion");
    ensure!(spec.get("base").is_none() && spec.get("gait").is_none() && underlay(spec, clip)? == "rest",
        "{path}: explicit travel requires from: rest; procedural base travel cannot be combined");
    let rows: Vec<[f64; 5]> = serde_json::from_value(raw.clone())
        .with_context(|| format!("{path}: expected [[seconds, x, y, z, yawDegrees], ...]"))?;
    ensure!(rows.len() >= 2 && rows.iter().flatten().all(|v| (*v as f32).is_finite())
        && rows.windows(2).all(|w| w[1][0] > w[0][0]) && rows[0] == [0.; 5],
        "{path}: at least two finite rows, strictly increasing times, first [0,0,0,0,0]");
    let last = rows.last().unwrap();
    if spec["loop"] == true {
        let lap = last[4] / 360.;
        ensure!(last[2].abs() <= 1e-9 && (lap - lap.round()).abs() <= 1e-9,
            "{path}: a traveling loop currently needs matching start/end height and yaw; use a one-shot for a net turn or climb");
    }
    Ok(Some(rows))
}

/// Journeys carry speed through intermediate keys. A shape-preserving
/// tangent per coordinate avoids overshoot and stops/resumes where adjacent
/// secants disagree. One-shots ease in/out at their endpoints; loops inherit
/// adjacent secants through the displaced seam (constant speed if equal).
fn sample_root_path(path: &[[f64; 5]], duration: f64, frames: usize, looped: bool, name: &str) -> Result<Vec<[f64; 4]>> {
    let travel: Vec<[f64; 4]> = (0..=frames).map(|f| {
        let t = duration * f as f64 / frames as f64;
        super::continuous::sample(path,t,looped)
    }).collect();
    ensure!(travel.iter().flatten().all(|v| (*v as f32).is_finite()),
        "motion.clips.{name}.rootMotion: interpolated path must fit glTF numbers");
    ensure!(travel.windows(2).all(|w| (w[1][3] - w[0][3]).abs() < 179.0),
        "motion.clips.{name}.rootMotion: yaw changes too far between baked samples; increase fps");
    Ok(travel)
}

/// Keep the independently authored scene journey when the local pose closes.
pub(super) fn close_local(quats: &mut [Vec<Quat>], trans: &mut [Vec<V3>]) {
    let end = quats.len() - 1;
    let (q, t) = (quats[end][0], trans[end][0]);
    quats[end] = quats[0].clone();
    trans[end] = trans[0].clone();
    quats[end][0] = q;
    trans[end][0] = t;
}

/// Blend authored shapes and their bone pulls, shared by all direct motion routes.
fn blend_shapes(name: &str, names: &[String], shape_names: &[String], gains: &[Vec<(usize, [f64; 2])>], pulls: &[Vec<(usize, V3)>], bone_tracks: &[BoneTrack], duration: f64, looped: bool, trans: &mut [Vec<V3>]) -> Result<Vec<(usize, Vec<f32>)>> {
    let frames = trans.len() - 1;
    // Shapes from several tracks add up, and none goes past full.
    let mut on = std::collections::BTreeMap::new();
    for t in bone_tracks.iter().filter(|t| t.shapes()) { t.blend(duration, looped, &mut on, frames); }
    for w in on.values_mut() {
        for x in w.iter_mut() { *x = x.clamp(0., 1.); }
        if looped { w[frames] = w[0]; }
    }
    let shapes: Vec<(usize, Vec<f32>)> = on.into_iter().collect();
    // Stretches that are on together add up, and can turn a bone inside out.
    let stretched: std::collections::BTreeSet<usize> = shapes.iter().flat_map(|(s, _)| gains[*s].iter().map(|g| g.0)).collect();
    for b in stretched {
        let on: Vec<(&str, [f64; 2], &Vec<f32>)> = shapes.iter().flat_map(|(s, w)| gains[*s].iter().filter(|g| g.0 == b).map(move |g| (g.1, w)).map(|(g, w)| (shape_names[*s].as_str(), g, w))).collect();
        if on.len() < 2 { continue; }
        for i in 0..=frames {
            let [long, thick] = [0, 1].map(|k| 1.0 + on.iter().map(|(_, g, w)| g[k] * w[i] as f64).sum::<f64>());
            if long < LEAST_STRETCH || thick < LEAST_STRETCH {
                let active: Vec<&str> = on.iter().filter(|o| o.2[i] > 0.0).map(|o| o.0).collect();
                bail!("clip {name}: at {:.3} s, shapes {} together leave {} {long:.2} times as long and {thick:.2} times as thick; turn one down there, or write one shape that goes as far as you want", duration * i as f64 / frames as f64, active.join(" and "), names[b]);
            }
        }
    }
    for (s, w) in &shapes {
        for &(b, by) in &pulls[*s] { for (t, w) in trans.iter_mut().zip(w) { t[b] = add(t[b], scale(by, *w as f64)); } }
    }
    Ok(shapes)
}

/// Emit the same root-local TRS channels for both axial and spineless rigs.
fn baked_tracks(poser: &Poser, bone_tracks: &[BoneTrack], quats: &[Vec<Quat>], trans: &[Vec<V3>], scales: &[Vec<V3>], neutral: bool, has_shapes: bool) -> Vec<Track> {
    let n = poser.len();
    let frames = quats.len() - 1;
    let mut tracks = vec![];
    for b in 1..n {
        let mut vals: Vec<[f32; 4]> = Vec::with_capacity(frames + 1);
        let mut moving = bone_tracks.iter().any(|track| track.rotates(b));
        for fq in quats {
            let mut q = fq[b];
            if let Some(pv) = vals.last() {
                let d = pv[0] as f64 * q[0] + pv[1] as f64 * q[1] + pv[2] as f64 * q[2] + pv[3] as f64 * q[3];
                if d < 0.0 { q = [-q[0], -q[1], -q[2], -q[3]]; }
            }
            vals.push(q.map(|x| x as f32));
            if q[3].abs() < 0.999999 { moving = true; }
        }
        if moving { tracks.push(Track { bone: b, channel: Channel::Rotation(vals) }); }
    }
    for b in 1..n {
        let rest_local = poser.rest_local[b];
        if bone_tracks.iter().any(|track| track.translates(b)) || trans.iter().any(|t| len(sub(t[b], rest_local)) > 1e-6) {
            tracks.push(Track { bone: b, channel: Channel::Translation(trans.iter().map(|t| t[b].map(|x| x as f32)).collect()) });
        }
    }
    for b in 0..n {
        if scales.iter().any(|s| len(sub(s[b], [1.0; 3])) > 1e-6) {
            tracks.push(Track { bone: b, channel: Channel::Scale(scales.iter().map(|s| s[b].map(|x| x as f32)).collect()) });
        }
    }
    if neutral && tracks.is_empty() && !has_shapes && n > 1 {
        // A deliberately still clip is valid glTF only with a channel.
        tracks.push(Track { bone: 1, channel: Channel::Translation(
            vec![poser.rest_local[1].map(|x| x as f32); frames + 1]) });
    }
    tracks
}

/// Report explicit numeric interpolation choices without changing default clip metadata.
pub(crate) fn continuous_tracks(spec:&Value) -> Vec<String> {
    ["tracks","overlay"].iter().flat_map(|field|spec[*field].as_object().into_iter().flatten())
        .filter(|(_,v)|v["interpolation"]=="continuous").map(|(k,_)|k.clone()).collect()
}

/// Check clip tracks before baking, and return the last timed key in seconds.
/// Also compiles typed ops, rejecting ambiguous writes; returns their report.
pub fn validate_tracks(rig: &AnimRig, parents: &[Option<usize>], clip: &str, spec: &Value) -> anyhow::Result<(f64, Value)> {
    let spec = &*drifted(rig, parents, clip, spec)?;
    let bones = check_tracks(rig, parents, clip, spec)?;
    let path = root_path(clip, spec)?;
    ensure!(spec.get("base").is_some() || spec.get("tracks").is_some() || spec.get("ops").is_some() || path.is_some(),
        "motion.clips.{clip}: give base (a clip to restyle), tracks (an empty object for stillness), ops or rootMotion");
    let last = last_key(&parse_tracks(&spec["tracks"]), &bones).max(ops_end(spec)).max(path.as_ref().map_or(0., |k| k.last().unwrap()[0]));
    let phase = spec.get("base").is_some();
    let length = if phase { 1. } else { j::f(spec, "length", last.max(0.1)) };
    let looped = if phase { true } else { spec["loop"].as_bool() == Some(true) };
    if let Some(path) = &path { ensure!((path.last().unwrap()[0] - length).abs() < 1e-9, "motion.clips.{clip}.rootMotion: last key must equal clip length {length}"); }
    // Procedural base clips resolve one-shot vs loop during recording.
    // Direct clips already know their duration and loop intent here.
    if !phase { for track in &bones { track.validate_timing(length, looped).with_context(|| format!("motion.clips.{clip}"))?; } }
    read_ground(clip, spec, length)?;
    let ops = super::ops::compile_checked(rig, parents, clip, spec, phase, length, looped)?;
    Ok((last, ops.map_or(Value::Null, |o| o.report)))
}

/// The latest op end or contact time in seconds (for a clip authored from tracks).
fn ops_end(spec: &Value) -> f64 {
    if spec.get("base").is_some() { return 0.; }
    j::arr(spec, "ops").iter().map(|o| j::f(o, "end", 0.).max(j::f(o, "at", 0.))).fold(0., f64::max)
}

/// Bake one clip. `parents` is the asset hierarchy the tracks are written against.
/// `custom` is the clip's recipe spec when it is authored (motion.clips.NAME).
pub fn record(rig: &AnimRig, name: &str, fps: f64, parents: &[Option<usize>], poser: &Poser, chains: &[Chain], custom: Option<&Value>) -> anyhow::Result<Recorded> {
    anyhow::ensure!(fps.is_finite() && fps > 0., "motion.fps: expected a positive sampling rate");
    let drifts = custom.and_then(super::drift::report);
    let custom = custom.map(|spec| drifted(rig, parents, name, spec)).transpose()?;
    let custom = custom.as_deref();
    let mut rig2 = rig.clone();
    let mut base = name.to_string();
    let mut authored: Option<(Action, bool, String)> = None;
    let mut bone_tracks = Vec::new();
    let path = custom.map(|spec| root_path(name, spec)).transpose()?.flatten();
    if let Some(spec) = custom {
        bone_tracks = check_tracks(rig, parents, name, spec)?;
        rig2.style = rig2.style.clone().with(spec.get("style").unwrap_or(&Value::Null));
        if underlay(spec, name)? == "rest" { rig2.style.whole_body = Some(false); }
        if let Some(b) = j::s(spec, "base") { base = b.to_string(); }
        else if spec.get("tracks").is_some() || spec.get("ops").is_some() || path.is_some() {
            let tracks = parse_tracks(&spec["tracks"]);
            let last = last_key(&tracks, &bone_tracks).max(ops_end(spec)).max(path.as_ref().map_or(0., |k| k.last().unwrap()[0]));
            let length = j::f(spec, "length", last.max(0.1));
            anyhow::ensure!(length.is_finite() && length > 0., "motion.clips.{name}.length: expected positive duration");
            if let Some(path) = &path { ensure!((path.last().unwrap()[0] - length).abs() < 1e-9, "motion.clips.{name}.rootMotion: last key must equal clip length {length}"); }
            // Each frame retains full local TRS for every bone until baking.
            // A mistyped time or chain delay must not request an unbounded recording.
            anyhow::ensure!(length * fps * rig.names.len() as f64 <= 8_000_000.,
                "motion.clips.{name}: more than 8 million bone samples; check key times, chain delay, length and fps");
            authored = Some((Action { length, tracks }, spec["loop"].as_bool() == Some(true), underlay(spec, name)?.to_owned()));
        } else { anyhow::bail!("motion.clips.{name}: give \"base\" (a clip to restyle) or \"tracks\" (a new action)"); }
    }
    let compiled_ops = match custom {
        Some(spec) if spec.get("ops").is_some() => {
            let phase = spec.get("base").is_some();
            let (length, looped) = match &authored { Some((a, lp, _)) => (a.length, *lp), None => (1., true) };
            super::ops::compile_checked(rig, parents, name, spec, phase, length, looped)?
        }
        _ => None,
    };
    let mut an = Animator::new(rig2);
    if let Some(wave) = custom.and_then(|v| v.get("finWave")) {
        let wave: super::fin_wave::FinWave = serde_json::from_value(wave.clone()).context("invalid finWave")?;
        wave.validate(rig, &base)?;
        anyhow::ensure!(authored.is_none() && an.rig.style.frequency > 0.0,
            "finWave needs a supported swim cycle and positive frequency");
        an.fin_wave = Some(wave);
    }
    if let Some(o) = custom.and_then(|c| c.get("overlay")) { an.overlay = Some(parse_tracks(o)); }
    let bname: &str = &base;
    let action_spec = authored.as_ref().map(|(_, lp, from)| (*lp, from.clone()));
    if action_spec.is_none() && !an.can_play(bname) { anyhow::bail!("clip {bname:?} is unavailable for this rig; available: {}", an.clips.join(", ")); }
    let variant = action_spec.is_none() && matches!(an.ground_variant(bname), Some(Variant::Direction(..) | Variant::Curve(..)));
    let mut looped = true;
    let mut frames = 0usize;
    let mut dt = 1.0 / fps;
    let length;
    let ty;
    let neutral = action_spec.as_ref().is_some_and(|(_, from)| from == "rest");
    if let Some((lp, from)) = &action_spec {
        // An authored action, from a settled idle or over a running gait.
        if neutral {
            // Direct recording below starts at the actual bind pose.
        } else if matches!(from.as_str(), "walk" | "run" | "crawl") {
            ensure!(an.can_play(from), "motion.clips.{name}.from: {from} is not available for this rig; use rest or idle");
            an.play(from);
            let c = an.cycle_length();
            an.advance_to(3.0 * c, 1.0 / fps);
        } else {
            an.play("idle");
            // A loop that ends partway through a breath would snap back. One
            // too short for a whole breath holds still.
            let length = authored.as_ref().unwrap().0.length;
            let rate = if *lp { (length / IDLE_LOOP).round() * IDLE_LOOP / length } else { 1.0 };
            if rate == 0.0 { an.idle_rate = rate; }
            an.advance_to(IDLE_LOOP, 1.0 / fps);
            an.idle_rate = rate;
        }
        let (act, _, _) = authored.take().unwrap();
        length = act.length;
        // Install the action only after settling its underlay. The authored
        // name may itself be "walk" or "idle"; inserting it sooner shadows
        // the stock underlay while it is being warmed up.
        an.custom.insert(name.to_owned(), act);
        an.clips.push(name.to_owned());
        if !neutral { an.play(name); }
        // The first sample is what the clip's own tracks say at 0, and not the last of what came
        // before it, which a loop would also end on. Twice, so that nothing swings from the change.
        if !neutral && an.action_def(name).tracks.iter().any(|(k, keys)| k.contains('.') || keys.first().is_some_and(|k| k.1 != 0.0)) {
            an.pose();
            an.pose();
        }
        looped = *lp;
        ty = if *lp { "locomotion" } else { "action" };
    } else if bname == "idle" {
        an.play("idle");
        an.advance_to(IDLE_LOOP, 1.0 / fps);
        length = IDLE_LOOP;
        ty = "idle";
    } else if GROUND_CLIPS.contains(&bname) || variant {
        an.play(bname);
        // One whole stride at the rate the legs actually step: directional and
        // turning variants step faster or slower than the natural cycle (the
        // Python baker used the natural cycle, so those loops popped at the seam).
        let cyc = if !an.legs.is_empty() { 1.0 / an.gait_freq.max(1e-6) }
            else if bname == "crawl" { an.cycle_length() } else { 1.0 / an.slither_rate().max(0.05) };
        frames = MIN_CYCLE_KEYS.max((cyc * fps).round() as usize);
        dt = cyc / frames as f64;
        for _ in 0..frames * 3 { an.step(dt); }
        // A turn or sidestep eases the step rate in during warm-up: measure the
        // stride once it is steady and settle one more cycle at that length.
        let cyc = if !an.legs.is_empty() { 1.0 / an.gait_freq.max(1e-6) } else { cyc };
        frames = MIN_CYCLE_KEYS.max((cyc * fps).round() as usize);
        dt = cyc / frames as f64;
        for _ in 0..frames { an.step(dt); }
        length = cyc;
        ty = "locomotion";
    } else if is_free(bname) {
        an.play(bname);
        length = an.cycle_length();
        if an.fin_wave.is_some() {
            anyhow::ensure!(length * fps >= MIN_CYCLE_KEYS as f64 &&
                length * fps * rig.names.len() as f64 <= 8_000_000.,
                "finWave needs at least {MIN_CYCLE_KEYS} samples within the recording budget");
        }
        looped = FREE_LOOPS.contains(&bname);
        // A small flier beats too fast for the clip's own rate to show it.
        if an.rig.sized.is_some() && an.fin_wave.is_none() {
            let beat = an.stroke_length(if super::animator::is_swim(bname) { "swim" } else { "fly" }) / an.rig.style.frequency.max(1e-6);
            frames = ((length * fps).round() as usize).max((length / beat * MIN_BEAT_KEYS as f64).ceil() as usize).min(4000);
            dt = length / frames as f64;
        }
        ty = if looped { "locomotion" } else { "action" };
    } else if bname == "walk_halt" {
        an.play("walk");
        let c = an.cycle_length();
        an.advance_to(2.0 * c, 1.0 / fps);
        an.play(bname);
        length = an.action_def(bname).length;
        looped = false;
        ty = "action";
    } else if let Some(Variant::Turn(_)) = an.ground_variant(bname) {
        an.play(bname);
        length = 0.0;
        looped = false;
        ty = "action";
    } else {
        an.play("idle");
        an.advance_to(IDLE_LOOP, 1.0 / fps);
        an.play(bname);
        length = an.action_def(bname).length;
        looped = false;
        ty = "action";
    }
    // A turn in place runs until it settles (capped), like the Python bake_turn.
    let turning = action_spec.is_none() && matches!(an.ground_variant(bname), Some(Variant::Turn(_)));
    if frames == 0 && !turning {
        frames = ((length * fps).round() as usize).max(2);
        dt = length / frames as f64;
    }
    an.joint_misses.clear();
    an.seed_fallbacks.clear();
    let initial = an.world.inv();
    let n = an.rest.len();
    let mut quats: Vec<Vec<Quat>> = vec![];
    let mut trans: Vec<Vec<V3>> = vec![];
    let mut scales: Vec<Vec<V3>> = vec![];
    let mut travel: Vec<[f64; 4]> = vec![];
    let mut stance: Vec<Vec<bool>> = vec![];
    let coordinated_walk = looped && action_spec.is_none() && an.active_walk_plan().is_some();
    let mut max_swivel = 0_f64;
    let mut worst_sweep = None;
    let mut correction = super::clearance::CorrectionFrame::default();
    let leg_keys: Vec<String> = an.legs.iter().map(|&si| an.limb(si).key.clone()).collect();
    // Per frame: the body-to-world transform and each support's contact point
    // in body space, to re-measure stance on the final pose.
    let mut worlds: Vec<X> = vec![];
    let mut contacts: Vec<Vec<V3>> = vec![];
    let mut missing_ik = std::collections::BTreeMap::<usize,(f64,f64)>::new();
    let mut f = 0usize;
    let mut done_at: Option<usize> = None;
    loop {
        if !neutral {
            for (&bone,&peak) in &an.missing_ik_rotation {
                let row=missing_ik.entry(bone).or_insert((peak,f as f64*dt));
                if peak>row.0{*row=(peak,f as f64*dt);}
            }
        }
        let (q, t, sc) = if neutral {
            (vec![QID; n], poser.rest_local.clone(), vec![[1.; 3]; n])
        } else { local_pose(&an.g, parents, n) };
        quats.push(q);
        trans.push(t);
        scales.push(sc);
        let tr = if neutral { X::default() } else { initial.then(&an.world) };
        let fwd = tr.b.mv(BACKV);
        travel.push([tr.o[0], tr.o[1], tr.o[2], fwd[0].atan2(fwd[2]).to_degrees()]);
        stance.push(an.legs.iter().map(|&si| {
            let sole = an.world.apply(an.contact(si));
            !neutral && !an.st[si].swinging && sole[1] < 0.01 * an.st[si].length
        }).collect());
        worlds.push(if neutral { X::default() } else { an.world });
        contacts.push(an.legs.iter().map(|&si| {
            if neutral {
                let st = &an.st[si];
                add(*st.rest_j.last().unwrap(), st.knuckle_local.unwrap_or(st.sole_local))
            } else { an.contact(si) }
        }).collect());
        if coordinated_walk {
            let step = &an.correction;
            correction.passes = correction.passes.max(step.passes);
            for angle in &step.swivels { max_swivel = max_swivel.max(angle.abs().to_degrees()); }
            correction.max_planted_error = correction.max_planted_error.max(step.max_planted_error);
            if step.max_reach_error > correction.max_reach_error {
                correction.max_reach_error = step.max_reach_error;
                correction.limiting_limb.clone_from(&step.limiting_limb);
            }
            correction.max_penetration = correction.max_penetration.max(step.max_penetration);
            if step.max_swept_penetration > correction.max_swept_penetration {
                correction.max_swept_penetration = step.max_swept_penetration;
                correction.closest_pair.clone_from(&step.closest_pair);
                worst_sweep = Some(f);
            }
            correction.max_body_shift = correction.max_body_shift.max(step.max_body_shift);
            correction.max_swing_shift = correction.max_swing_shift.max(step.max_swing_shift);
        }
        if turning {
            if done_at.is_none() && an.motion_done() { done_at = Some(f); }
            if f >= (12.0 * fps) as usize || done_at.map_or(false, |d| f - d >= (0.25 * fps).round() as usize) { break; }
        } else if f >= frames { break; }
        if !neutral { an.step(dt); }
        f += 1;
    }
    let frames = quats.len() - 1;
    let duration = if turning { frames as f64 / fps } else { length };
    for track in &bone_tracks { track.validate_timing(duration, looped).with_context(|| format!("motion.clips.{name}"))?; }
    let edited = bone_tracks.iter().any(|t| !t.idle()) || compiled_ops.is_some();
    let (base_quats, base_trans) = if edited { (quats.clone(), trans.clone()) } else { (vec![], vec![]) };
    for track in &bone_tracks { track.apply(duration,looped,&mut quats,&mut trans,&an.rig.joint_intents,name)?; }
    if let Some(ops) = &compiled_ops { ops.apply_checked(duration,&mut quats,&an.rig.joint_intents,name)?; }
    let shapes = blend_shapes(name, &an.rig.names, &an.rig.shapes, &an.rig.gains, &an.rig.pulls, &bone_tracks, duration, looped, &mut trans)?;
    if looped {
        quats[frames] = quats[0].clone();
        trans[frames] = trans[0].clone();
        scales[frames] = scales[0].clone();
        stance[frames] = stance[0].clone();
    }
    if let Some(path) = &path {
        travel = sample_root_path(path, duration, frames, looped, name)?;
    }
    let speed = if path.is_some() { 0.0 } else if ty == "locomotion" || is_free(bname) { an.speed } else { 0.0 };
    // Secondary follow-through on looping clips (frames wrap).
    let mut secondary = vec![];
    let mut coordinated_secondary = Value::Null;
    // Bones typed ops write or lock stay free of springs, with their ancestors.
    let locked = compiled_ops.as_ref().map(|o| o.locked()).unwrap_or_default();
    let mut secondary_locked = vec![];
    let mut cut_off: Vec<(String, f64)> = vec![];
    if coordinated_walk {
        coordinated_secondary = secondary::coordinate(
            &an.rig, poser, &bone_tracks, an.overlay.as_ref(), &locked, chains, &mut quats,
            &trans, &scales, &stance, &leg_keys, frames as f64 / duration, speed,
        );
    } else if chains.iter().any(|c| (!neutral && looped) || !c.contacts.is_empty()) {
        let mut owners: Vec<Option<&'static str>> = vec![None; poser.len()];
        for &(bone, owner) in &locked {
            secondary::reserve(bone, owner, &poser.parent, &mut owners);
        }
        let free: Vec<crate::dynamics::Chain> = chains
            .iter()
            .filter(|c| (!neutral && looped) || !c.contacts.is_empty())
            .filter_map(|c| {
                let mut c = c.clone();
                let keep: Vec<bool> = c.bones.iter().map(|&b| owners[b].is_none()).collect();
                for (&b, k) in c.bones.iter().zip(&keep) {
                    if !k {
                        secondary_locked.push(json!({"chain":c.name,"bone":an.rig.names[b],"owner":owners[b]}));
                    }
                }
                let mut it = keep.iter();
                c.bones.retain(|_| *it.next().unwrap());
                let mut it = keep.iter();
                c.ends.retain(|_| *it.next().unwrap());
                let mut it = keep.iter();
                c.contacts.retain(|_| *it.next().unwrap());
                (!c.bones.is_empty()).then_some(c)
            })
            .collect();
        let mut lq: Vec<Vec<Quat>> = quats.clone();
        let way: Vec<(Quat, V3)> = travel.iter().map(|t| (quat_axis_angle([0.0, 1.0, 0.0], t[3].to_radians()), [t[0], t[1], t[2]])).collect();
        secondary = simulate_frames(poser, &mut lq, &trans, &free, frames as f64 / duration, speed, (!looped).then_some(&way));
        if !looped {
            // A chain that still swings over the last fifth of a second is cut off.
            let back = ((0.2 * frames as f64 / duration).round() as usize).clamp(1, frames);
            for (c, swing) in free.iter().zip(&secondary) {
                let left = c.bones.iter().map(|&b| {
                    let off = |f: usize| quat_mul(lq[f][b], quat_conj(quats[f][b]));
                    let last = off(frames);
                    (frames - back..frames).map(|f| 2.0 * last.iter().zip(off(f)).map(|(a, b)| a * b).sum::<f64>().abs().min(1.0).acos().to_degrees()).fold(0.0, f64::max)
                }).fold(0.0, f64::max);
                if left > 1.0 && left > 0.1 * swing.peak { cut_off.push((c.name.clone(), left)); }
            }
        }
        quats = lq;
    }
    // Solve scene-space contacts against the same baked root transform that
    // export will apply. Internal clip channels stay in place: journey-aware
    // consumers already apply report.travel and must not apply it twice.
    if path.is_some() {
        for (f, row) in travel.iter().enumerate() {
            quats[f][0] = quat_axis_angle([0., 1., 0.], row[3].to_radians());
            trans[f][0] = [row[0], row[1], row[2]];
        }
    }
    // Roots that glide go to their places on the body as it is now posed.
    let mut glided = vec![vec![[0.0; 2]; frames + 1]; an.rig.glides.ways.len()];
    for t in &bone_tracks { t.glide(duration, looped, &mut glided); }
    let (went, mut glided) = super::glide::apply(&an.rig, parents, duration, looped, &mut glided, &mut quats, &mut trans, &scales, &shapes);
    // Linked bars where the pose leaves them, so grips can hold them.
    an.rig.links.apply(&mut quats, &mut trans, &scales);
    // The body comes to rest before anything takes hold of it.
    let ground = match custom { Some(spec) => read_ground(name, spec, if spec.get("base").is_some() { 1. } else { duration })?, None => Ground::Unsaid };
    let (rested,settle_pressure) = compiled_ops.as_ref().map(|ops| {
        let up: Vec<f64> = travel.iter().map(|t| if looped || path.is_some() { 0.0 } else { t[1] }).collect();
        super::settle::apply(&an.rig, parents, ops, &ground, duration, looped, &mut quats, &mut trans, &scales, &shapes, &up)
    }).unwrap_or_default();
    // A limb that a grip puts somewhere else is meant to be there, and not where a glide found it.
    let ungripped = (!glided.is_empty()).then(|| quats.clone());
    // Grips last, so that nothing above moves them again.
    let felt = an.rig.felt.get(name).map_or(&[][..], |f| f);
    let solved = match &compiled_ops {
        Some(ops) => super::hold::apply(&an.rig, parents, ops, duration, looped, &mut quats, &mut trans, &scales, &shapes, felt).with_context(|| format!("clip {name}"))?,
        None => vec![],
    };
    // Layers move only pieces that no grip depends on.
    let fixed = compiled_ops.as_ref().map(|ops| super::hold::placing(ops, parents, &solved)).unwrap_or_default();
    let layers = super::layer::apply(&an.rig, parents, &fixed, duration, looped, &mut quats, &mut trans, &scales);
    // A grip may have moved what another limb glides over. Feet and grips stay where they are now.
    if !solved.is_empty() && !glided.is_empty() { let by = compiled_ops.as_ref().map(|ops| super::hold::gripping(ops, &solved)).unwrap_or_default(); 
        let limbs = super::glide::limbs(&an.rig, &by);
        for (g, (_, bones)) in glided.iter_mut().zip(&limbs).filter_map(|(g, l)| Some((g, l.as_ref()?))) { for (f, g) in g.iter_mut().enumerate() {
            let was = &ungripped.as_ref().unwrap()[f];
            if bones.iter().any(|b| by.contains(b)) && bones.iter().any(|b| (0..4).any(|i| (quats[f][*b][i] - was[*b][i]).abs() > 1e-9)) { *g = crate::clip::Went::to(g.at); }
        } }
        super::glide::settle(&an.rig, parents, &limbs, &mut glided, &mut quats, &mut trans, &scales, &shapes); }
    // A grip may have moved a driving bar. Close the loops first, so that the
    // grips are measured where the clip leaves them.
    an.rig.links.apply(&mut quats, &mut trans, &scales);
    let holds = compiled_ops.as_ref().map(|ops| super::hold::report(&an.rig, parents, ops, &solved, duration, looped, &quats, &trans, &scales, &shapes, felt)).unwrap_or_default();
    // Stance on the final pose. Bone tracks and typed ops can lift a support
    // the base clip planted; they never plant one it did not. Typed plant and
    // release ops are checked against this measured stance, not added to it.
    let mut typed_contacts = vec![];
    if edited && !leg_keys.is_empty() {
        let ends: Vec<usize> = an.legs.iter().map(|&si| *an.st[si].bones.last().unwrap()).collect();
        let lengths: Vec<f64> = an.legs.iter().map(|&si| an.st[si].length).collect();
        let mut heights = vec![vec![0.0; leg_keys.len()]; frames + 1];
        let mut grounds = vec![vec![[0.0; 3]; leg_keys.len()]; frames + 1];
        let base_stance = stance.clone();
        for fi in 0..=frames {
            for (k, &e) in ends.iter().enumerate() {
                let (q0, p0) = chain_world(parents, &base_quats[fi], &base_trans[fi], e);
                let (q1, p1) = chain_world(parents, &quats[fi], &trans[fi], e);
                let local = quat_rotate(quat_conj(q0), sub(contacts[fi][k], p0));
                let w = worlds[fi].apply(add(quat_rotate(q1, local), p1));
                heights[fi][k] = w[1];
                grounds[fi][k] = w;
                stance[fi][k] = if neutral { w[1].abs() < 0.01 * lengths[k] }
                    else { stance[fi][k] && w[1] < 0.01 * lengths[k] };
            }
        }
        if let Some(ops) = &compiled_ops {
            typed_contacts = check_typed_contacts(name, ops, parents, &leg_keys, &ends, &lengths, &base_stance, &stance, &heights, &grounds, frames, duration, looped, neutral, path.as_ref().map(|_| travel[frames]))?;
        }
    }
    let times: Vec<f32> = (0..=frames).map(|i| (i as f64 * duration / frames as f64) as f32).collect();
    let tracks = baked_tracks(poser, &bone_tracks, &quats, &trans, &scales, neutral, !shapes.is_empty());
    // Footfall events from the recorded stance.
    let mut events = vec![];
    for (k, key) in leg_keys.iter().enumerate().filter(|_| !neutral) {
        for i in 0..frames {
            let (a, b) = (stance[i][k], stance[(i + 1).min(frames)][k]);
            if a != b {
                let ph = (i + 1) as f64 / frames as f64;
                events.push(json!({"time": round_dp(ph * duration, 6), "phase": round_dp(ph % 1.0, 6), "type": if b { "footdown" } else { "footup" }, "foot": key}));
            }
        }
    }
    // A foot in the air throughout (flight, a tucked leg) gets a footup at the start.
    for (k, key) in leg_keys.iter().enumerate().filter(|_| !neutral) {
        if stance.iter().all(|s| !s[k]) && !events.iter().any(|e| e["foot"] == json!(key)) {
            events.push(json!({"time": 0.0, "phase": 0.0, "type": "footup", "foot": key}));
        }
    }
    if neutral {
        // An unmarked support is unknown, not an inferred stance or swing.
        if let Some(ops) = &compiled_ops {
            events.extend(ops.events.iter().filter(|e| {
                typed_contacts.iter().any(|c| c["type"] == "plant" && c["limb"] == e["foot"])
                    && typed_contacts.iter().any(|c| c["op"] == e["source"])
            }).cloned());
        }
    }
    events.sort_by(|a, b| a["time"].as_f64().partial_cmp(&b["time"].as_f64()).unwrap().then_with(|| a["foot"].as_str().cmp(&b["foot"].as_str())));
    let mut report = json!({
        "name": name, "duration": duration, "frames": frames + 1, "loop": looped, "speed": speed, "type": ty,
        "engine": "animator", "events": events, "grounded": !is_free(bname), "base": bname, "authored": custom.is_some(), "drop": an.walk_settle, "clamped": 0, "maxReach": Value::Null,
        "travel": if path.is_some() { json!(travel) } else if looped && ty == "locomotion" && !variant { Value::Null } else { json!(travel.iter().map(|t| t.map(|x| round_dp(x, 6))).collect::<Vec<_>>()) },
        "gait": {"walkSpeed": an.walk_speed, "runSpeed": an.run_speed, "duty": an.duty, "legs": an.legs.len(), "humanoid": an.humanoid},
        "secondary": secondary.iter().map(|s| {
            let mut row = s.row(frames as f64 / duration);
            if let Some((_, left)) = cut_off.iter().find(|x| x.0 == s.chain) { row["stillMovingDeg"] = json!(round_dp(*left, 1)); }
            row
        }).collect::<Vec<_>>(),
        "stance": if edited { "measured on the final pose" } else { "base clip" },
    });
    if let Some((_, from)) = &action_spec { report["underlay"] = json!(from); }
    if path.is_some() { report["authoredRootMotion"] = json!(true); }
    let continuous: Vec<_> = bone_tracks.iter().filter_map(BoneTrack::continuous_name).collect();
    if !continuous.is_empty() { report["continuousTracks"] = json!(continuous); }
    if neutral {
        report["stance"] = json!("explicit plant/release only");
        report["supportIntent"] = json!("explicit");
        report["drop"] = json!(0.0);
        report["base"] = json!("rest");
        report.as_object_mut().unwrap().shift_remove("gait");
    }
    if let Some(spec) = custom {
        let phase = spec.get("base").is_some();
        match ground {
            Ground::Always => report["grounded"] = json!(true),
            Ground::Never => report["grounded"] = json!(false),
            Ground::During(spans) => {
                report["grounded"] = json!(true);
                report["groundTimes"] = json!(spans.iter().map(|s| s.map(|t| round_dp(if phase { t * duration } else { t }, 6))).collect::<Vec<_>>());
            }
            // A generated clip knows. A hand-made one that plants nothing has not said.
            Ground::Unsaid if !phase && !typed_contacts.iter().any(|c| c["type"] == "plant") => report["groundAssumed"] = json!(true),
            Ground::Unsaid => {}
        }
    }
    if !typed_contacts.is_empty() {
        report["typedContacts"] = json!(typed_contacts);
    }
    if let Some(ops) = &compiled_ops { report["ops"] = ops.report.clone(); }
    if !rested.is_empty() { report["settled"] = json!(rested); }
    // Where each sliding part went, on the final pose.
    let slid: serde_json::Map<String, Value> = an.rig.parts.iter().filter_map(|p| {
        let (axis, [least, most]) = p.slide?;
        let went = |t: &Vec<V3>| dot(sub(t[p.bone], poser.rest_local[p.bone]), axis);
        let (lo, hi) = trans.iter().map(went).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), d| (a.min(d), b.max(d)));
        let mut row = json!({"from": round_dp(lo, 5), "to": round_dp(hi, 5), "range": [least, most]});
        // A raw translation or a carrying hold can also take it off the line.
        let off = |t: &Vec<V3>| { let d = sub(t[p.bone], poser.rest_local[p.bone]); len(sub(d, scale(axis, dot(d, axis)))) };
        let (at, most_off) = trans.iter().map(off).enumerate().fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
        if most_off > 1e-5 { row["offLine"] = json!({"distance": round_dp(most_off, 5), "time": round_dp(duration * at as f64 / (trans.len() - 1).max(1) as f64, 4)}); }
        if lo < least - 1e-6 || hi > most + 1e-6 { row["pastLimit"] = json!(true); }
        Some((an.rig.names[p.bone].clone(), row))
    }).collect();
    if !shapes.is_empty() { report["shapes"] = json!(shapes.iter().map(|(s, w)| (an.rig.shapes[*s].clone(), json!(w.iter().fold([1f32, 0.], |[a, b], x| [a.min(*x), b.max(*x)])))).collect::<serde_json::Map<_, _>>()); }
    let drivers = custom.map(super::drivers::used).unwrap_or_default();
    if !drivers.is_empty() { report["drivers"] = json!(drivers); }
    if let Some(d) = drifts { report["drift"] = d; }
    if !went.is_null() { report["glides"] = went; }
    if !slid.is_empty() { report["slides"] = json!(slid); }
    if !layers.is_empty() { report["layers"] = json!(layers); }
    if !holds.is_empty() { report["holds"] = json!(holds); }
    if !missing_ik.is_empty() {
        // Internal provenance consumed before delivery, including when this
        // clip is baked as the source of another selected clip.
        report["missingIkRotationRequests"] = json!(missing_ik.into_iter().map(|(bone,(peak,time))|
            json!({"boneIndex":bone,"peakProposedDegrees":peak,"sourceSampleSeconds":time,"sourceClip":name})).collect::<Vec<_>>());
    }
    if !an.joint_misses.is_empty() { report["proceduralIk"] = json!({"peakSolverAttemptEndpointMissRecipeUnits": an.joint_misses,"attemptsWithFreshSeedFallback":an.seed_fallbacks}); }
    if !secondary_locked.is_empty() { report["secondaryLocked"] = json!(secondary_locked); }
    if coordinated_walk {
        report["secondary"] = coordinated_secondary["chains"].clone();
        report["secondarySupportCheck"] = coordinated_secondary["supportCheck"].clone();
        report["wholeBodyCorrection"] = json!({
            "passes": correction.passes,"maxKneeSwivelDeg":max_swivel, "maxPlantedError": correction.max_planted_error,
            "maxReachError": correction.max_reach_error, "limitingLimb": correction.limiting_limb,
            "units":"recipe units", "collisionModel":"tapered limb capsules with shared proximal rest overlap",
            "sweepPair":correction.closest_pair, "sweepEndFrame":worst_sweep,
            "maxPenetration": correction.max_penetration, "maxSweptPenetration": correction.max_swept_penetration,
            "maxBodyShift": correction.max_body_shift, "maxSwingShift": correction.max_swing_shift,
            // The correction runs at most passBudget passes per frame; when a frame
            // uses them all, what is left is reported, not hidden.
            "passBudget": super::clearance::MAX_PASSES,
            "budgetExhausted": correction.passes >= super::clearance::MAX_PASSES,
            "residual": {"plantedError": correction.max_planted_error, "reachError": correction.max_reach_error,
                "penetration": correction.max_penetration, "units": "recipe units"},
        });
    }
    Ok(Recorded { clip: Clip { name: name.into(), duration, times, tracks, report, shapes, glides: glided, before: None, dents: vec![], pressed: vec![], skin_anchor_triangles: vec![], settle_pressure }, travel })
}

/// Local rotations, translations and scales against the asset hierarchy
/// (glTF TRS: a local basis decomposes as rotation times axis scale).
fn local_pose(g: &[X], parents: &[Option<usize>], n: usize) -> (Vec<Quat>, Vec<V3>, Vec<V3>) {
    let mut q = vec![QID; n];
    let mut t = vec![[0.0; 3]; n];
    let mut sc = vec![[1.0; 3]; n];
    for i in 0..n {
        let local = match parents[i] { None => g[i], Some(p) => g[p].inv().then(&g[i]) };
        let s = [len(local.b.col(0)), len(local.b.col(1)), len(local.b.col(2))];
        q[i] = local.b.normalized().to_quat();
        t[i] = local.o;
        sc[i] = s;
    }
    (q, t, sc)
}

/// Posed world transforms per frame, stepped exactly as `record` steps
/// (no dynamics, no export): for parity checks against the Python animator.
pub fn debug_frames(rig: &AnimRig, name: &str, fps: f64) -> Vec<Vec<[f64; 12]>> {
    let mut an = Animator::new(rig.clone());
    let mut frames;
    let dt;
    if GROUND_CLIPS.contains(&name) {
        an.play(name);
        // One whole stride at the rate the legs actually step: directional and
        // turning variants step faster or slower than the natural cycle (the
        // Python baker used the natural cycle, so those loops popped at the seam).
        let cyc = if !an.legs.is_empty() { 1.0 / an.gait_freq.max(1e-6) }
            else if name == "crawl" { an.cycle_length() } else { 1.0 / an.slither_rate().max(0.05) };
        frames = MIN_CYCLE_KEYS.max((cyc * fps).round() as usize);
        dt = cyc / frames as f64;
        for _ in 0..frames * 3 { an.step(dt); }
    } else if name == "idle" {
        an.play("idle");
        an.advance_to(IDLE_LOOP, 1.0 / fps);
        frames = (IDLE_LOOP * fps).round() as usize;
        dt = IDLE_LOOP / frames as f64;
    } else if is_free(name) {
        an.play(name);
        let l = an.cycle_length();
        frames = (l * fps).round() as usize;
        dt = l / frames as f64;
    } else {
        an.play("idle");
        an.advance_to(IDLE_LOOP, 1.0 / fps);
        an.play(name);
        let l = actions()[name].length;
        frames = (l * fps).round() as usize;
        dt = l / frames as f64;
    }
    frames = frames.max(2);
    let mut out = vec![];
    for f in 0..=frames {
        out.push(an.g.iter().map(|x| { let b = &x.b.0; [b[0][0], b[0][1], b[0][2], b[1][0], b[1][1], b[1][2], b[2][0], b[2][1], b[2][2], x.o[0], x.o[1], x.o[2]] }).collect());
        if f < frames { an.step(dt); }
    }
    out
}

/// World rotation and position of `bone` in body space from local rotations
/// and translations (bones carry no rest rotation; scale is ignored).
fn chain_world(parents: &[Option<usize>], q: &[Quat], t: &[V3], bone: usize) -> (Quat, V3) {
    let mut path = vec![bone];
    while let Some(p) = parents[*path.last().unwrap()] {
        path.push(p);
    }
    let (mut wq, mut wp) = (QID, [0.0; 3]);
    for &b in path.iter().rev() {
        wp = add(wp, quat_rotate(wq, t[b]));
        wq = quat_mul(wq, q[b]);
    }
    (wq, wp)
}

/// Check typed plant and release ops against the measured stance. A plant
/// holds its support from its time until the next release of that support
/// (the whole cycle without one). Each frame in that hold must be in measured
/// stance, and the contact must not drift more than 5 % of the leg length.
/// Otherwise the build is refused with the op, support, time and cause:
/// these ops check contacts; they do not solve them.
#[allow(clippy::too_many_arguments)]
fn check_typed_contacts(
    clip: &str, ops: &super::ops::Compiled, parents: &[Option<usize>], keys: &[String], ends: &[usize],
    lengths: &[f64], base: &[Vec<bool>], stance: &[Vec<bool>], heights: &[Vec<f64>], grounds: &[Vec<V3>], frames: usize, duration: f64, looped: bool, neutral: bool, lap: Option<[f64; 4]>,
) -> Result<Vec<Value>> {
    let mut out = vec![];
    for (k, key) in keys.iter().enumerate() {
        let mut marks: Vec<(f64, bool, String)> = ops.events.iter()
            .filter(|e| e["foot"] == json!(key) && e["source"].is_string())
            .filter(|e| ops.ops.iter().any(|o| Some(o.id.as_str()) == e["source"].as_str() && matches!(o.kind.as_str(), "plant" | "release")))
            .map(|e| (e["phase"].as_f64().unwrap_or(0.), e["type"] == "footdown", e["source"].as_str().unwrap().to_owned()))
            .collect();
        marks.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (i, (a, plant, id)) in marks.iter().enumerate() {
            if !plant {
                out.push(json!({"op": id, "type": "release", "limb": key, "time": round_dp(a * duration, 6),
                    "meaning": "ends the previous plant's hold; footup events come from the measured stance"}));
                continue;
            }
            let next = marks.iter().skip(i + 1).chain(marks.iter().take(i)).find(|m| !m.1).map(|m| m.0);
            let b = match next {
                Some(b) if b > *a => b,
                Some(b) if looped => b + 1.,
                Some(_) => 1.,
                None => if looped { a + 1. } else { 1. },
            };
            let held: Vec<(usize, bool)> = if lap.is_some() {
                let count = if looped { frames * 2 } else { frames + 1 };
                (0..count).filter_map(|i| {
                    let u = i as f64 / frames as f64;
                    (u >= *a && u < b).then_some((if looped { i % frames } else { i }, looped && i >= frames))
                }).collect()
            } else {
                (0..=frames).map(|f| f as f64 / frames as f64)
                    .flat_map(|ph| [ph, ph + 1.]).filter(|&u| u >= *a && u < b)
                    .map(|u| (((u.rem_euclid(1.) * frames as f64).round() as usize).min(frames), false)).collect()
            };
            ensure!(!neutral || !held.is_empty(), "motion.typedContact: clip {clip}: plant {id:?} has no sampled contact keys; increase fps or widen the interval");
            let (start, second) = held.first().copied().unwrap_or((0, false));
            let point = |f: usize, second: bool| {
                let p = grounds[f][k];
                if second { if let Some(lap) = lap { return add(p, [lap[0], lap[1], lap[2]]); } }
                p
            };
            let anchor = point(start, second);
            let (mut drift, mut top) = (0f64, f64::NEG_INFINITY);
            for &(f, second) in &held {
                let t = f as f64 / frames as f64 * duration;
                if !stance[f][k] {
                    let cause = if neutral {
                        format!("the authored contact is {:.3} from the ground", heights[f][k])
                    } else if !base[f][k] {
                        format!("the base clip swings it there ({:.3} above the ground)", heights[f][k])
                    } else {
                        let lifting: Vec<&str> = ops.ops.iter()
                            .filter(|o| o.writes_any(|bone| is_ancestor_or_self(parents, bone, ends[k])))
                            .filter(|o| o.active(f as f64 / frames as f64, duration, ops.phase))
                            .map(|o| o.id.as_str()).collect();
                        let who = if lifting.is_empty() { "a bone track".to_owned() } else { lifting.join(", ") };
                        format!("{who} lift{} it {:.3} above the ground", if lifting.len() > 1 { "" } else { "s" }, heights[f][k])
                    };
                    bail!("motion.typedContact: clip {clip}: plant {id:?} holds {key} from {:.3} to {:.3} s, but at {t:.3} s the support is not planted: {cause}. Plant and release check the baked contact; they do not hold the foot. Plant where the base clip is in stance, or change the edit that lifts it.",
                        a * duration, (b * duration).min(if looped { 2. * duration } else { duration }));
                }
                let p = point(f, second);
                let d = (p[0] - anchor[0]).hypot(p[2] - anchor[2]);
                drift = drift.max(d);
                top = top.max(heights[f][k]);
            }
            ensure!(drift <= 0.05 * lengths[k],
                "motion.typedContact: clip {clip}: plant {id:?} holds {key}, but the planted contact drifts {drift:.4} (more than 5 % of the leg, {:.4}). Plant and release check the baked contact; they do not hold the foot.", 0.05 * lengths[k]);
            out.push(json!({"op": id, "type": "plant", "limb": key, "hold": [round_dp(a * duration, 6), round_dp(b * duration, 6)],
                "frames": held.len(), "maxHeight": round_dp(top, 6), "maxDrift": round_dp(drift, 6), "verified": true}));
        }
    }
    Ok(out)
}

fn is_ancestor_or_self(parents: &[Option<usize>], a: usize, mut b: usize) -> bool {
    loop {
        if a == b {
            return true;
        }
        match parents[b] {
            Some(p) => b = p,
            None => return false,
        }
    }
}
