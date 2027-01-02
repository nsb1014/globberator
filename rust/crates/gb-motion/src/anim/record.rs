//! Record authored clips from rest into baked tracks and apply explicit operations.
use super::animator::*;
use super::bone_tracks::BoneTrack;
use super::m3::*;
use super::rig::AnimRig;
use anyhow::{bail, ensure, Context, Result};
use gb_core::{diagnostic::{Diagnostic,pointer},json as j};
use crate::clip::{Channel, Clip, Track};
use crate::dynamics::{simulate_frames, Chain};
use crate::pose::Poser;
use gb_core::math::*;
use serde_json::{json, Value};

mod secondary;
pub(crate) mod direct;

/// The least that stretches together may leave of a bone's length or thickness.
const LEAST_STRETCH: f64 = 0.15;

/// Minimum intervals for looping sliding holds, so playback between keys follows authored paths.
pub const MIN_CYCLE_KEYS: usize = 64;

pub struct Recorded { pub clip: Clip, pub travel: Vec<[f64; 4]> }

/// Bake one clip. `parents` is the asset hierarchy the tracks are written against.
/// A recipe-authored timed clip (motion.clips.NAME).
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
    "crouch", "jump", "head_pitch", "head_yaw", "head_tilt", "mouth", "arms_up", "reach",
    "grasp", "finger_curl", "hand_to_mouth"];
/// Per-limb channels, written `KEY.channel` (one limb: arm_R) or `UID.channel` (both sides).
pub const LIMB_CHANNELS: &[&str] = &["hand", "weight", "swivel", "hand_pitch", "hand_yaw", "hand_roll"];

/// The actual underlay for a tracks/ops clip. Never turn a misspelled
/// underlay into an idle.
pub(crate) fn underlay<'a>(spec: &'a Value, clip: &str) -> Result<&'a str> {
    match spec.get("from") {
        None => Ok("rest"),
        Some(v) => {
            if v != "rest" {return Err(Diagnostic::error("motion.from",clip,format!("/motion/clips/{}/from",pointer(clip)),"only rest is supported",Some(v.clone()),json!({"const":"rest"})).into());}
            Ok("rest")
        }
    }
}

/// Reject a track name the animator would ignore, naming what is allowed.
fn check_tracks(rig: &AnimRig, parents: &[Option<usize>], clip: &str, spec: &Value) -> anyhow::Result<Vec<BoneTrack>> {
    underlay(spec, clip)?;
    for op in j::arr(spec, "ops").iter().filter(|op| matches!(j::s(op, "op"), Some("plant" | "release"))) {
        let key = j::s(op, "limb").unwrap_or("");
        ensure!(rig.limbs.iter().any(|l| l.key == key && l.role == "leg"),
            "motion.clips.{clip}.ops: {key:?} is not a ground support");
    }
    let (mut bones, mut driven) = (vec![], vec![]);
    let ways = super::bone_tracks::Ways { slides: rig.parts.iter().filter_map(|p| p.slide.map(|(a, r)| (p.bone, a, r))).collect(), glides: &rig.glides };
    for field in ["tracks"] {
        let Some(obj) = spec.get(field) else { continue };
        let tracks = obj.as_object().with_context(|| format!("motion.clips.{clip}.{field}: expected an object"))?;
        for (k, v) in tracks {
            let path = format!("motion.clips.{clip}.{field}.{k}");
            let source=format!("/motion/clips/{}/{field}/{}",pointer(clip),pointer(k));
            if BODY_TRACKS.contains(&k.as_str()) {
                let rows: Vec<Vec<f64>> = serde_json::from_value(v.clone()).with_context(|| format!("{path}: expected numeric [time, value] keys"))?;
                ensure!(!rows.is_empty() && rows.iter().all(|r| r.len()==2 && r.iter().all(|x|x.is_finite()) && r[0]>=0.) && rows.windows(2).all(|w|w[0][0]<w[1][0]),
                    "{path}: expected increasing nonnegative times and finite values");
                continue;
            }
            if let Some(name) = k.strip_prefix("bone:") {
                bones.push(BoneTrack::parse(name, v, &rig.names, parents, false, &ways,&source).context(path)?);
                continue;
            }
            if let Some(name) = k.strip_prefix("shape:") {
                bones.push(BoneTrack::shape(name, v, &rig.shapes, false,&source).context(path)?);
                continue;
            }
            if let Some(name) = k.strip_prefix("driver:") {
                driven.extend(super::drivers::compile(rig, parents, &ways, name, v, false,&format!("/motion/clips/{}/tracks/{}",gb_core::diagnostic::pointer(clip),gb_core::diagnostic::pointer(k))).context(path)?);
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
                        let unsupported = (l.role == "leg" && ch != "swivel") || (ch == "swivel" && l.joints.len() < 3);
                        if unsupported {
                            return Err(Diagnostic::error("motion.limbChannel",clip,&source,format!("{} does not support {ch} in this pose",l.key),Some(json!(ch)),json!({"enum":LIMB_CHANNELS.iter().copied().filter(|c| !(l.role=="leg"&&*c!="swivel"||*c=="swivel"&&l.joints.len()<3)).collect::<Vec<_>>() })).into());
                        }
                        if ch == "weight" && !["tracks"].iter().any(|f| {
                            [&l.key, &l.uid].iter().any(|name| spec[*f].get(format!("{name}.hand")).is_some())
                        }) {
                            anyhow::bail!("{path}: weight requires a hand target for {}", l.key);
                        }
                    }
                    let width = if ch == "hand" { 4 } else { 2 };
                    let rows: Vec<Vec<f64>> = serde_json::from_value(v.clone()).with_context(|| format!("{path}: expected numeric keys"))?;
                    if rows.is_empty() || rows.iter().any(|r| r.len() != width || !r.iter().all(|x|x.is_finite()) || r[0]<0.) || rows.windows(2).any(|w|w[0][0]>=w[1][0]) {
                        return Err(Diagnostic::error("motion.limbTrackRows",clip,&source,"expected nonempty keys with strictly increasing nonnegative times",Some(v.clone()),json!({"type":"array","minItems":1,"items":{"type":"array","minItems":width,"maxItems":width,"items":{"type":"number"}}})).into());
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
    let pointer=format!("/motion/clips/{}/ground",gb_core::diagnostic::pointer(clip));
    let ground_error=|code:&'static str,path:&str,message:String,received:Value,allowed:Value|Diagnostic::error(code,clip,path,message,Some(received),allowed);
    let settle = spec["ops"].as_array().into_iter().flatten().find(|o| o["op"] == "settle");
    let plant = spec["ops"].as_array().into_iter().flatten().any(|o| o["op"] == "plant");
    Ok(match spec.get("ground") {
        None => {
            // These are declarations of support, not name-based guesses.
            if settle.is_some() || plant { Ground::Always } else { Ground::Unsaid }
        }
        Some(Value::Bool(true)) => Ground::Always,
        Some(Value::Bool(false)) => {
            if let Some(op) = settle {
                return Err(Diagnostic::error("motion.settleGroundConflict",op["id"].as_str().unwrap_or(clip),&pointer,"settle requires ground contact",Some(json!(false)),json!({"not":{"const":false}})).into());
            }
            Ground::Never
        }
        Some(v) => {
            let spans: Vec<[f64; 2]> = serde_json::from_value(v.clone()).with_context(|| format!("{at}: expected true, false, or the times it is on the ground as [[from, to], ...]"))?;
            if spans.is_empty(){return Err(ground_error("motion.groundEmpty",&pointer,"empty ground interval list; expected true, false or nonempty [[from, to], ...]".into(),v.clone(),json!({"anyOf":[{"type":"boolean"},{"type":"array","minItems":1}]})).into());}
            let mut last = f64::NEG_INFINITY;
            for (i,[a,b]) in spans.iter().enumerate() {
                let path=format!("{pointer}/{i}");
                if !(*a>=0. && a<b && *b<=length+1e-6){
                    let code=if a>=b{"motion.groundIntervalOrder"}else{"motion.groundIntervalBounds"};
                    return Err(ground_error(code,&path,format!("[{a}, {b}] must run forward within the clip, from 0 to {length}"),json!([a,b]),json!({"type":"array","minItems":2,"maxItems":2,"prefixItems":[{"type":"number","minimum":0},{"type":"number","exclusiveMinimum":a,"maximum":length+1e-6}]})).into());
                }
                if *a<=last {return Err(ground_error("motion.groundIntervalOverlap",&path,format!("[{a}, {b}] starts at {a}; previous interval ends at {last}"),json!([a,b]),json!({"type":"array","minItems":2,"maxItems":2,"prefixItems":[{"type":"number","exclusiveMinimum":last},{"type":"number","exclusiveMinimum":a,"maximum":length+1e-6}]})).into());}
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
    let source=format!("/motion/clips/{}/rootMotion",pointer(clip));
    ensure!(underlay(spec, clip)? == "rest",
        "{path}: explicit travel requires from: rest");
    let rows: Vec<[f64; 5]> = serde_json::from_value(raw.clone())
        .with_context(|| format!("{path}: expected [[seconds, x, y, z, yawDegrees], ...]"))?;
    if !(rows.len()>=2 && rows.iter().flatten().all(|v|(*v as f32).is_finite()) && rows.windows(2).all(|w|w[1][0]>w[0][0]) && rows[0]==[0.;5]) {
        return Err(Diagnostic::error("motion.rootRows",clip,&source,"at least two finite rows, strictly increasing times, first [0,0,0,0,0]",Some(raw.clone()),json!({"type":"array","minItems":2,"prefixItems":[{"const":[0,0,0,0,0]}],"items":{"type":"array","minItems":5,"maxItems":5,"items":{"type":"number"}}})).into());
    }
    let last = rows.last().unwrap();
    if spec["loop"] == true {
        let lap = last[4] / 360.;
        if last[2].abs()>1e-9 || (lap-lap.round()).abs()>1e-9 {
            return Err(Diagnostic::error("motion.rootLoop",clip,format!("{source}/{}",rows.len()-1),"traveling loop needs matching start/end height and yaw",Some(json!(last)),json!({"type":"array","minItems":5,"maxItems":5,"prefixItems":[{},{},{"minimum":-1e-9,"maximum":1e-9},{},{"description":"Yaw must be within 3.6e-7 degrees of an integral multiple of 360"}]})).into());
        }
    }
    Ok(Some(rows))
}

fn root_end(clip:&str,path:&[[f64;5]],length:f64)->Result<()> {
    let i=path.len()-1;
    let actual=path[i][0];
    if (actual-length).abs()>=1e-9 {
        return Err(Diagnostic::error("motion.rootEnd",clip,format!("/motion/clips/{}/rootMotion/{i}/0",pointer(clip)),"last key must equal clip length",Some(json!(actual)),json!({"type":"number","exclusiveMinimum":length-1e-9,"exclusiveMaximum":length+1e-9})).into());
    }
    Ok(())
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
        "motion.clips.{name}.rootMotion: maximum yaw change {:.6} degrees between baked samples, required < 179 degrees",travel.windows(2).map(|w|(w[1][3]-w[0][3]).abs()).fold(0.0,f64::max));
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
fn blend_shapes(name: &str, names: &[String], shape_names: &[String], gains: &[Vec<(usize, [f64; 2])>], pulls: &[Vec<(usize, V3)>], radial:&[Option<super::rig::StretchThickness>], bone_tracks: &[BoneTrack], duration: f64, looped: bool, trans: &mut [Vec<V3>]) -> Result<Vec<(usize, Vec<f32>)>> {
    let frames = trans.len() - 1;
    // Shapes from several tracks add up, and none goes past full.
    let mut on = std::collections::BTreeMap::new();
    for t in bone_tracks.iter().filter(|t| t.shapes()) { t.blend(duration, looped, &mut on, frames); }
    for w in on.values_mut() {
        for x in w.iter_mut() { *x = x.clamp(0., 1.); }
        if looped { w[frames] = w[0]; }
    }
    let mut shapes: Vec<(usize, Vec<f32>)> = on.into_iter().collect();
    // Blend author/driver contributions first, then derive one physical
    // radial channel from that combined weight at each baked sample.
    let radial_weights:std::collections::BTreeMap<usize,Vec<f32>>=shapes.iter().filter_map(|(s,w)|{
        let r=radial.get(*s)?.as_ref()?;
        Some((*s,w.iter().map(|x|gb_rig::stretch::thickness_weight(r.by,r.volume,*x as f64) as f32).collect()))
    }).collect();
    // Stretches that are on together add up, and can turn a bone inside out.
    let stretched: std::collections::BTreeSet<usize> = shapes.iter().flat_map(|(s, _)| gains[*s].iter().map(|g| g.0)).collect();
    for b in stretched {
        let on: Vec<(usize, [f64; 2], &Vec<f32>)> = shapes.iter().flat_map(|(s,w)|gains[*s].iter().filter(|g|g.0==b).map(move |g|(*s,g.1,w))).collect();
        if on.len() < 2 { continue; }
        for i in 0..=frames {
            let [long,thick]=[0,1].map(|k|1.+on.iter().map(|(s,g,w)|
                g[k]*(if k==1 {radial_weights.get(s).unwrap_or(*w)[i] as f64}else{w[i] as f64})).sum::<f64>());
            if long < LEAST_STRETCH || thick < LEAST_STRETCH {
                let active: Vec<&str> = on.iter().filter(|o| o.2[i] > 0.0).map(|o| shape_names[o.0].as_str()).collect();
                bail!(Diagnostic::error("motion.combinedStretch",&names[b],format!("/motion/clips/{}/tracks",pointer(name)),"combined shapes leave an invalid stretch factor",Some(json!({"shapes":active,"bone":names[b],"time":duration*i as f64/frames as f64,"lengthFactor":long,"thicknessFactor":thick})),json!({"properties":{"lengthFactor":{"minimum":LEAST_STRETCH},"thicknessFactor":{"minimum":LEAST_STRETCH}}})));
            }
        }
    }
    for (s, w) in &shapes {
        for &(b, by) in &pulls[*s] { for (t, w) in trans.iter_mut().zip(w) { t[b] = add(t[b], scale(by, *w as f64)); } }
    }
    for (s,w) in radial_weights {
        let r=radial[s].as_ref().expect("radial weights have a physical channel");
        for &(b,by) in &r.pulls {
            for (t,w) in trans.iter_mut().zip(&w) { t[b]=add(t[b],scale(by,*w as f64)); }
        }
        shapes.push((r.shape,w));
    }
    Ok(shapes)
}

/// Emit the same root-local TRS channels for both axial and spineless rigs.
fn baked_tracks(poser: &Poser, bone_tracks: &[BoneTrack], quats: &[Vec<Quat>], trans: &[Vec<V3>], scales: &[Vec<V3>], has_shapes: bool) -> Vec<Track> {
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
    if tracks.is_empty() && !has_shapes && n > 1 {
        // A deliberately still clip is valid glTF only with a channel.
        tracks.push(Track { bone: 1, channel: Channel::Translation(
            vec![poser.rest_local[1].map(|x| x as f32); frames + 1]) });
    }
    tracks
}

/// Report explicit numeric interpolation choices without changing default clip metadata.
pub(crate) fn continuous_tracks(spec:&Value) -> Vec<String> {
    spec["tracks"].as_object().into_iter().flatten()
        .filter(|(_,v)|v["interpolation"]=="continuous").map(|(k,_)|k.clone()).collect()
}

/// Check clip tracks before baking, and return the last timed key in seconds.
/// Also compiles typed ops, rejecting ambiguous writes; returns their report.
pub fn validate_tracks(rig: &AnimRig, parents: &[Option<usize>], clip: &str, spec: &Value) -> anyhow::Result<(f64, Value)> {
    let spec = &*drifted(rig, parents, clip, spec)?;
    let bones = check_tracks(rig, parents, clip, spec)?;
    let path = root_path(clip, spec)?;
    ensure!(spec.get("tracks").is_some() || spec.get("ops").is_some() || path.is_some(),
        "motion.clips.{clip}: no tracks, ops or rootMotion declaration");
    let last = last_key(&parse_tracks(&spec["tracks"]), &bones).max(ops_end(spec)).max(path.as_ref().map_or(0., |k| k.last().unwrap()[0]));
    let length = j::f(spec, "length", last.max(0.1));
    let looped = spec["loop"].as_bool() == Some(true);
    if let Some(path) = &path { root_end(clip,path,length)?; }
    for track in &bones { track.validate_timing(length, looped).with_context(|| format!("motion.clips.{clip}"))?; }
    let scalar = parse_tracks(&spec["tracks"]);
    for (key, rows) in &scalar {
        ensure!(rows.last().is_none_or(|r| r.0 <= length + 1e-9), "motion.clips.{clip}.{key}: a scalar key exceeds clip duration {length}");
    }

    read_ground(clip, spec, length)?;
    let ops = super::ops::compile_checked(rig, parents, clip, spec, false, length, looped)?;
    Ok((last, ops.map_or(Value::Null, |o| o.report)))
}

/// The latest op end or contact time in seconds (for a clip authored from tracks).
fn ops_end(spec: &Value) -> f64 {
    j::arr(spec, "ops").iter().map(|o| j::f(o, "end", 0.).max(j::f(o, "at", 0.))).fold(0., f64::max)
}

/// Bake one clip. `parents` is the asset hierarchy the tracks are written against.
/// `custom` is the clip's recipe spec when it is authored (motion.clips.NAME).
pub(crate) fn record(rig: &AnimRig, name: &str, fps: f64, parents: &[Option<usize>], poser: &Poser, chains: &[Chain], custom: Option<&Value>) -> anyhow::Result<Recorded> {
    anyhow::ensure!(fps.is_finite() && fps > 0., "motion.fps: expected a positive sampling rate");
    let drifts = custom.and_then(super::drift::report);
    let custom = custom.map(|spec| drifted(rig, parents, name, spec)).transpose()?;
    let custom = custom.as_deref();
    let spec = custom.context("motion: recording requires an authored clip")?;
    let bone_tracks = check_tracks(rig, parents, name, spec)?;
    let path = root_path(name, spec)?;
    let controls = parse_tracks(&spec["tracks"]);
    let last = last_key(&controls, &bone_tracks).max(ops_end(spec)).max(path.as_ref().map_or(0., |k| k.last().unwrap()[0]));
    let authored_length = j::f(spec, "length", last.max(0.1));
    ensure!(authored_length.is_finite() && authored_length > 0., "motion.clips.{name}.length: expected positive duration");
    if let Some(path) = &path { root_end(name,path,authored_length)?; }
    ensure!(authored_length * fps * rig.names.len() as f64 <= 8_000_000.,
        "motion.clips.{name}: more than 8 million bone samples: estimated {} (duration {authored_length}s, fps {fps}, {} bones)",authored_length*fps*rig.names.len() as f64,rig.names.len());
    let looped = spec["loop"] == true;
    let mut compiled_ops = super::ops::compile_checked(rig, parents, name, spec, false, authored_length, looped)?;
    let mut an = Animator::new(rig.clone());
    let pose_controls = !controls.is_empty();
    // Evaluate scalar pose controls with an internal action key, never the clip name.
    if pose_controls {
        an.authored_rest_pose = true;
        an.custom.insert("__authored_pose".into(), Action { length: authored_length, tracks: controls });
        an.action = "__authored_pose".into();
    }
    let pose_ground = read_ground(name, spec, authored_length)?;

    let sliding = looped && compiled_ops.as_ref().is_some_and(|c| c.ops.iter().any(|o| o.hold.as_ref().is_some_and(|h| h.at.as_ref().is_some_and(|w| w.slides()))));
    let frames = ((authored_length * fps).round() as usize).max(if sliding { MIN_CYCLE_KEYS } else { 2 });
    if sliding { ensure!(frames.saturating_mul(rig.names.len()) <= 8_000_000,
        "motion.clips.{name}: more than 8 million bone samples: {} samples ({} frames, {} bones)",frames.saturating_mul(rig.names.len()),frames,rig.names.len()); }
    let length=authored_length;
    let dt=length/frames as f64;
    let ty = if looped { "locomotion" } else { "action" };
    an.joint_misses.clear();
    an.seed_fallbacks.clear();
    let n = an.rest.len();
    let mut quats: Vec<Vec<Quat>> = vec![];
    let mut trans: Vec<Vec<V3>> = vec![];
    let mut scales: Vec<Vec<V3>> = vec![];
    let mut travel: Vec<[f64; 4]> = vec![];
    let mut stance: Vec<Vec<bool>> = vec![];
    let leg_keys: Vec<String> = an.legs.iter().map(|&si| an.limb(si).key.clone()).collect();
    // Per frame: the body-to-world transform and each support's contact point
    // in body space, to re-measure stance on the final pose.
    let mut contacts: Vec<Vec<V3>> = vec![];
    let mut missing_ik = std::collections::BTreeMap::<usize,(f64,f64)>::new();
    for f in 0..=frames {
        if pose_controls {
            an.action_t = f as f64 * dt;
            an.time = an.action_t;
            an.authored_ground_pose = match &pose_ground {
                Ground::Always => true,
                Ground::During(spans) => spans.iter().any(|[a,b]| an.action_t >= *a - 1e-9 && an.action_t <= *b + 1e-9),
                _ => false,
            };
            an.pose();
        }
        if pose_controls {
            for (&bone,&peak) in &an.missing_ik_rotation {
                let row=missing_ik.entry(bone).or_insert((peak,f as f64*dt));
                if peak>row.0{*row=(peak,f as f64*dt);}
            }
        }
        let (q, t, sc) = if !pose_controls {
            (vec![QID; n], poser.rest_local.clone(), vec![[1.; 3]; n])
        } else { local_pose(&an.g, parents, n) };
        quats.push(q);
        trans.push(t);
        scales.push(sc);
        travel.push([0.;4]);
        stance.push(vec![false;leg_keys.len()]);
        contacts.push(an.legs.iter().map(|&si| {
            if !pose_controls {
                let st = &an.st[si];
                add(*st.rest_j.last().unwrap(), st.knuckle_local.unwrap_or(st.sole_local))
            } else { an.contact(si) }
        }).collect());
    }
    let frames = quats.len() - 1;
    let duration = length;
    for track in &bone_tracks { track.validate_timing(duration, looped).with_context(|| format!("motion.clips.{name}"))?; }
    let edited = pose_controls || bone_tracks.iter().any(|t| !t.idle()) || compiled_ops.is_some();
    let (base_quats, base_trans) = if edited { (quats.clone(), trans.clone()) } else { (vec![], vec![]) };
    for track in &bone_tracks { track.apply(duration,looped,&mut quats,&mut trans,&an.rig.joint_intents,name)?; }
    if let Some(ops) = &compiled_ops { ops.apply_checked(duration,&mut quats,&an.rig.joint_intents,name)?; }
    let shapes = blend_shapes(name, &an.rig.names, &an.rig.shapes, &an.rig.gains, &an.rig.pulls, &an.rig.thickness, &bone_tracks, duration, looped, &mut trans)?;
    if looped {
        quats[frames] = quats[0].clone();
        trans[frames] = trans[0].clone();
        scales[frames] = scales[0].clone();
        stance[frames] = stance[0].clone();
    }
    if let Some(path) = &path {
        travel = sample_root_path(path, duration, frames, looped, name)?;
    }
    let speed = 0.0;
    // Secondary follow-through on looping clips (frames wrap).
    let mut secondary = vec![];
    // Bones typed ops write or lock stay free of springs, with their ancestors.
    let locked = compiled_ops.as_ref().map(|o| o.locked()).unwrap_or_default();
    let mut secondary_locked = vec![];
    let mut cut_off: Vec<(String, f64)> = vec![];
    if chains.iter().any(|c| !c.contacts.is_empty()) {
        let mut owners: Vec<Option<&'static str>> = vec![None; poser.len()];
        for &(bone, owner) in &locked {
            secondary::reserve(bone, owner, &poser.parent, &mut owners);
        }
        let free: Vec<crate::dynamics::Chain> = chains
            .iter()
            .filter(|c| !c.contacts.is_empty())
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
    let ground = match custom { Some(spec) => read_ground(name, spec, duration)?, None => Ground::Unsaid };
    let (rested,settle_pressure) = compiled_ops.as_ref().map(|ops| {
        let up: Vec<f64> = travel.iter().map(|t| if looped || path.is_some() { 0.0 } else { t[1] }).collect();
        super::settle::apply(&an.rig, parents, ops, &ground, duration, looped, &mut quats, &mut trans, &scales, &shapes, &up)
    }).unwrap_or_default();
    // A limb that a grip puts somewhere else is meant to be there, and not where a glide found it.
    let ungripped = (!glided.is_empty()).then(|| quats.clone());
    // Grips last, so that nothing above moves them again. Use the actual
    // scene displacement carried by this clip's baked root, not a separate
    // estimate of travel; the local hold paths use zero lap displacement.
    if looped {
        if let Some(ops) = &mut compiled_ops {
            super::hold::prepare_loop_paths(ops, &an.rig, sub(trans[frames][0], trans[0][0]));
        }
    }
    let felt = an.rig.felt.get(name).map_or(&[][..], |f| f);
    let solved = match &compiled_ops {
        Some(ops) => super::hold::apply(&an.rig, parents, ops, duration, looped, &mut quats, &mut trans, &scales, &shapes, felt,name).with_context(|| format!("clip {name}"))?,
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
    let holds = compiled_ops.as_ref().map(|ops| super::hold::report(&an.rig, parents, ops, &solved, duration, looped, &quats, &trans, &scales, &shapes, felt,name)).unwrap_or_default();
    // Stance on the final pose. Bone tracks and typed ops can lift a support
    // the base clip planted; they never plant one it did not. Typed plant and
    // release ops are checked against this measured stance, not added to it.
    let mut typed_contacts = vec![];
    if edited && !leg_keys.is_empty() {
        let ends: Vec<usize> = an.legs.iter().map(|&si| *an.st[si].bones.last().unwrap()).collect();
        let lengths: Vec<f64> = an.legs.iter().map(|&si| an.st[si].length).collect();
        let mut heights = vec![vec![0.0; leg_keys.len()]; frames + 1];
        let mut grounds = vec![vec![[0.0; 3]; leg_keys.len()]; frames + 1];
        for fi in 0..=frames {
            for (k, &e) in ends.iter().enumerate() {
                let (q0, p0) = chain_world(parents, &base_quats[fi], &base_trans[fi], e);
                let (q1, p1) = chain_world(parents, &quats[fi], &trans[fi], e);
                let local = quat_rotate(quat_conj(q0), sub(contacts[fi][k], p0));
                let w = add(quat_rotate(q1, local), p1);
                heights[fi][k] = w[1];
                grounds[fi][k] = w;
                stance[fi][k] = w[1].abs() < 0.01 * lengths[k];
            }
        }
        if let Some(ops) = &compiled_ops {
            typed_contacts = check_typed_contacts(name, ops, &leg_keys, &lengths, &stance, &heights, &grounds, frames, duration, looped, path.as_ref().map(|_| travel[frames]))?;
        }
    }
    let times: Vec<f32> = (0..=frames).map(|i| (i as f64 * duration / frames as f64) as f32).collect();
    let tracks = baked_tracks(poser, &bone_tracks, &quats, &trans, &scales, !shapes.is_empty());
    // An unmarked support is unknown, not inferred stance or swing.
    let mut events = vec![];
    if let Some(ops) = &compiled_ops {
        events.extend(ops.events.iter().filter(|e| {
            typed_contacts.iter().any(|c| c["type"] == "plant" && c["limb"] == e["foot"])
                && typed_contacts.iter().any(|c| c["op"] == e["source"])
        }).cloned());
    }
    events.sort_by(|a, b| a["time"].as_f64().partial_cmp(&b["time"].as_f64()).unwrap().then_with(|| a["foot"].as_str().cmp(&b["foot"].as_str())));
    let mut report = json!({
        "name": name, "duration": duration, "frames": frames + 1, "loop": looped, "speed": speed, "type": ty,
        "engine": "animator", "events": events, "grounded": false, "base": "rest", "authored": true, "drop": 0.0, "clamped": 0, "maxReach": Value::Null,
        "travel": if path.is_some() { json!(travel) } else if looped && ty == "locomotion" { Value::Null } else { json!(travel.iter().map(|t| t.map(|x| round_dp(x, 6))).collect::<Vec<_>>()) },
        "secondary": secondary.iter().map(|s| {
            let mut row = s.row(frames as f64 / duration);
            if let Some((_, left)) = cut_off.iter().find(|x| x.0 == s.chain) { row["stillMovingDeg"] = json!(round_dp(*left, 1)); }
            row
        }).collect::<Vec<_>>(),
        "stance": "explicit plant/release only", "supportIntent": "explicit",
    });
    report["underlay"] = json!("rest");
    if pose_controls { report["poseControls"] = json!("explicit timed scalar controls from bind"); }
    if path.is_some() { report["authoredRootMotion"] = json!(true); }
    let continuous: Vec<_> = bone_tracks.iter().filter_map(BoneTrack::continuous_name).collect();
    if !continuous.is_empty() { report["continuousTracks"] = json!(continuous); }
    {
        match ground {
            Ground::Always => report["grounded"] = json!(true),
            Ground::Never => report["grounded"] = json!(false),
            Ground::During(spans) => {
                report["grounded"] = json!(true);
                report["groundTimes"] = json!(spans.iter().map(|s| s.map(|t| round_dp(t, 6))).collect::<Vec<_>>());
            }
            Ground::Unsaid => { report["grounded"] = json!(false); report["groundIntent"] = json!("unspecified"); }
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
    if !shapes.is_empty() { report["shapes"] = json!(shapes.iter().filter(|(s,_)|*s<an.rig.shapes.len()).map(|(s, w)| (an.rig.shapes[*s].clone(), json!(w.iter().fold([1f32, 0.], |[a, b], x| [a.min(*x), b.max(*x)])))).collect::<serde_json::Map<_, _>>()); }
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
    clip: &str, ops: &super::ops::Compiled, keys: &[String],
    lengths: &[f64], stance: &[Vec<bool>], heights: &[Vec<f64>], grounds: &[Vec<V3>], frames: usize, duration: f64, looped: bool, lap: Option<[f64; 4]>,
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
            let index=ops.ops.iter().position(|op|op.id==*id).expect("typed contact belongs to compiled op");
            let source=format!("/motion/clips/{}/ops/{index}",pointer(clip));
            if held.is_empty() {
                return Err(Diagnostic::error("motion.plantNoSamples",id,&source,"plant interval has no sampled contact keys",Some(json!({"limb":key,"start":a*duration,"end":b*duration,"frames":frames,"sampleCount":0})),json!({"type":"object","properties":{"sampleCount":{"minimum":1}}})).into());
            }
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
                    return Err(Diagnostic::error("motion.plantNotPlanted",id,&source,"the declared plant interval contains a sample outside measured stance",Some(json!({"limb":key,"start":a*duration,"end":b*duration,"time":t,"height":heights[f][k],"stance":false})),json!({"type":"object","properties":{"stance":{"const":true}}})).into());
                }
                let p = point(f, second);
                let d = (p[0] - anchor[0]).hypot(p[2] - anchor[2]);
                drift = drift.max(d);
                top = top.max(heights[f][k]);
            }
            if drift>0.05*lengths[k] {
                return Err(Diagnostic::error("motion.plantDrift",id,&source,"declared plant interval exceeds the allowed contact drift",Some(json!({"limb":key,"start":a*duration,"end":b*duration,"drift":drift})),json!({"type":"object","properties":{"drift":{"type":"number","maximum":0.05*lengths[k]}}})).into());
            }
            out.push(json!({"op": id, "type": "plant", "limb": key, "hold": [round_dp(a * duration, 6), round_dp(b * duration, 6)],
                "frames": held.len(), "maxHeight": round_dp(top, 6), "maxDrift": round_dp(drift, 6), "verified": true}));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod root_clip_field_fact_tests {
    use super::*;

    #[test]
    fn root_motion_and_ground_examples_match_authored_parser() {
        let spec = json!({"from":"rest","rootMotion":[[0,0,0,0,0],[1,0,0,0.2,0]],"length":1,"loop":true,"ground":[[0,0.3],[0.7,1]]});
        let p = root_path("test", &spec).unwrap().unwrap();
        assert_eq!(underlay(&spec,"test").unwrap(), "rest");
        assert_eq!(p.last().unwrap()[0], 1.);
        assert_eq!(read_ground("test",&spec,1.).unwrap(), Ground::During(vec![[0.,0.3],[0.7,1.]]));
        assert!(sample_root_path(&p, 1., 30, true, "test").is_ok());
        assert!(root_path("test",&json!({"rootMotion":[[0,0,0,0,0],[1,0,0.1,0,0]],"loop":true})).is_err());
        assert!(root_path("test",&json!({"rootMotion":[[0,0,0,0,0],[1,0,0,0,90]],"loop":true})).is_err());
        assert!(root_path("test",&json!({"rootMotion":[[0,0,0,0,0],[0,0,0,0,0]]})).is_err());
        assert!(read_ground("test",&json!({"ground":[[0,0.4],[0.4,1]]}),1.).is_err());
        assert_eq!(read_ground("test",&json!({}),1.).unwrap(), Ground::Unsaid);
        assert_eq!(read_ground("test",&json!({"ops":[{"op":"plant"}]}),1.).unwrap(), Ground::Always);
    }
}
