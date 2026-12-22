//! `copy` clips: another clip played as a mirror image, at another pace, or in part.
use crate::{Channel, Clip, Track};
use anyhow::{bail, ensure, Context, Result};
use gb_core::json as j;
use gb_core::math::*;
use gb_core::Recipe;
use gb_rig::Asset;
use serde_json::{json, Value};

const KEYS: [&str; 6] = ["copy", "mirror", "speed", "length", "timing", "loop"];

/// Which of the source's moments each moment of the copy shows.
enum Pace {
    /// Evenly, this many times as fast. Below 0 it runs backwards.
    Even(f64),
    /// Evenly, over this many seconds.
    Lasting(f64),
    /// Seconds of the copy against seconds of the source.
    Curve(Vec<(f64, f64)>),
}

pub struct Copy { pub of: String, mirror: bool, pace: Pace, looped: Option<bool> }

/// The clip a spec copies.
pub fn source(spec: &Value) -> Option<&str> { j::s(spec, "copy") }

/// The clips a copy goes back through, down to one that is not a copy.
pub fn check_chain(recipe: &Recipe, name: &str) -> Result<()> {
    let clips = &recipe.get("motion")["clips"];
    let mut seen = vec![name];
    while let Some(next) = source(&clips[*seen.last().unwrap()]) {
        ensure!(!seen.contains(&next), "motion.clips.{name}.copy: {} -> {next} goes round in a circle", seen.join(" -> "));
        seen.push(next);
    }
    Ok(())
}

impl Copy {
    pub fn read(name: &str, spec: &Value) -> Result<Copy> {
        let at = format!("motion.clips.{name}");
        let of = source(spec).with_context(|| format!("{at}.copy: expected the name of a clip"))?.to_owned();
        if let Some(k) = spec.as_object().unwrap().keys().find(|k| !KEYS.contains(&k.as_str())) {
            bail!("{at}.{k}: a copy takes only {}. To change the motion itself, edit {of}, or author a clip of its own", KEYS.join(", "));
        }
        let flag = |k: &str| match spec.get(k) { None => Ok(None), Some(v) => v.as_bool().map(Some).with_context(|| format!("{at}.{k}: expected true or false")) };
        let number = |k: &str| spec[k].as_f64().filter(|x| x.is_finite()).with_context(|| format!("{at}.{k}: expected a number"));
        ensure!(["speed", "length", "timing"].iter().filter(|k| spec.get(**k).is_some()).count() < 2, "{at}: give one of speed, length and timing");
        let pace = if spec.get("speed").is_some() {
            let x = number("speed")?;
            ensure!(x.abs() >= 0.01 && x.abs() <= 100., "{at}.speed: expected 0.01 to 100 times as fast, or below 0 to play it backwards");
            Pace::Even(x)
        } else if spec.get("length").is_some() {
            let x = number("length")?;
            ensure!(x > 0., "{at}.length: expected seconds above 0");
            Pace::Lasting(x)
        } else if let Some(rows) = spec.get("timing") {
            let rows: Vec<(f64, f64)> = serde_json::from_value(rows.clone()).with_context(|| format!("{at}.timing: expected [[seconds here, seconds in {of}], ...]"))?;
            ensure!(rows.len() > 1 && rows[0].0 == 0. && rows.iter().all(|r| r.0.is_finite() && r.1.is_finite()), "{at}.timing: expected two or more rows, the first at 0 here");
            ensure!(rows.windows(2).all(|w| w[1].0 > w[0].0), "{at}.timing: the times in this clip must go up");
            Pace::Curve(rows)
        } else { Pace::Even(1.) };
        Ok(Copy { of, mirror: flag("mirror")? == Some(true), pace, looped: flag("loop")? })
    }

    pub fn duration(&self, lasts: f64) -> f64 { match &self.pace { Pace::Even(x) => lasts / x.abs(), Pace::Lasting(x) => *x, Pace::Curve(c) => c.last().unwrap().0 } }

    /// How many times as fast it runs, if that is the same all through.
    fn even(&self, lasts: f64) -> Option<f64> { match &self.pace { Pace::Even(x) => Some(*x), Pace::Lasting(x) => Some(lasts / x), Pace::Curve(_) => None } }

    /// The source's time at time `t` here, before a loop is wrapped.
    fn at(c: &[(f64, f64)], t: f64) -> f64 {
        let i = c.partition_point(|r| r.0 <= t).clamp(1, c.len() - 1) - 1;
        let pace = |i: usize| (c[i + 1].1 - c[i].1) / (c[i + 1].0 - c[i].0);
        // Eased through the rows without passing them: a flat stretch stays flat.
        let slope = |k: usize| {
            if k == 0 { return pace(0); }
            if k + 1 == c.len() { return pace(k - 1); }
            let (a, b) = (pace(k - 1), pace(k));
            if a * b <= 0. { 0. } else { 2. * a * b / (a + b) }
        };
        let h = c[i + 1].0 - c[i].0;
        let s = ((t - c[i].0) / h).clamp(0., 1.);
        let (s2, s3) = (s * s, s * s * s);
        c[i].1 * (2. * s3 - 3. * s2 + 1.) + c[i + 1].1 * (3. * s2 - 2. * s3) + h * (slope(i) * (s3 - 2. * s2 + s) + slope(i + 1) * (s3 - s2))
    }

    pub fn make(&self, asset: &Asset, name: &str, from: &Clip, fps: f64) -> Result<(Clip, Vec<Value>)> {
        let at = format!("motion.clips.{name}");
        let lasts = from.duration;
        let source_loops = from.report["loop"] != json!(false);
        let duration = self.duration(lasts);
        // Times here and in the source.
        let keys: Vec<(f64, f64)> = match (&self.pace, self.even(lasts).unwrap_or(1.)) {
            (Pace::Even(_) | Pace::Lasting(_), x) => {
                let mut k: Vec<(f64, f64)> = from.times.iter().map(|&s| (if x > 0. { s as f64 / x } else { (lasts - s as f64) / -x }, s as f64)).collect();
                if x < 0. { k.reverse(); }
                k
            }
            (Pace::Curve(c), _) => {
                let (lo, hi) = c.iter().fold((f64::MAX, f64::MIN), |(a, b), r| (a.min(r.1), b.max(r.1)));
                ensure!(source_loops || lo >= -1e-6 && hi <= lasts + 1e-6, "{at}.timing: {} lasts {lasts:.4} seconds and does not loop, so its times go from 0 to that", self.of);
                let rate = fps.max((from.times.len() - 1) as f64 / lasts);
                let n = (duration * rate - 1e-6).ceil().max(2.);
                ensure!(n * asset.bones.len() as f64 <= 8_000_000., "{at}.timing: more than 8 million bone samples; make it shorter");
                (0..=n as usize).map(|i| duration * i as f64 / n).map(|t| (t, Self::at(c, t))).collect()
            }
        };
        let (first, last) = (keys[0].1, keys[keys.len() - 1].1);
        // It ends on the pose it starts with: a whole number of loops, or there and back.
        let round = (last - first) / lasts;
        let closes = if source_loops { (round - round.round()).abs() * lasts < 1e-6 } else { (last - first).abs() < 1e-6 };
        ensure!(self.looped != Some(true) || closes, "{at}.loop: it ends on another pose than it starts with. End timing where it begins{}", if source_loops { format!(", or a whole number of {lasts:.4} second loops from there") } else { String::new() });
        let looped = self.looped.unwrap_or(source_loops && closes);
        // A loop's end is its start, but a moment on the end itself stays there.
        let wrap = |s: f64| if (-1e-9..=lasts + 1e-9).contains(&s) { s.clamp(0., lasts) } else { s.rem_euclid(lasts) };
        let mut clip = match self.even(lasts) {
            Some(x) => {
                let mut c = from.clone();
                if x < 0. {
                    for t in &mut c.tracks { match &mut t.channel { Channel::Rotation(v) => v.reverse(), Channel::Translation(v) | Channel::Scale(v) => v.reverse() } }
                    for s in &mut c.shapes { s.1.reverse(); }
                }
                c
            }
            None => sampled(asset, from, keys.iter().map(|k| wrap(k.1))),
        };
        clip.name = name.to_owned();
        clip.duration = duration;
        clip.times = keys.iter().map(|k| k.0 as f32).collect();
        // The mean pace carries a walk's ground speed with it.
        let rate = (last - first) / duration;
        let mut notes = vec![];
        self.retell(&mut clip.report, from, &keys, looped, rate, &mut notes);
        if self.mirror { mirror(asset, &mut clip, &mut notes); }
        clip.report["name"] = json!(name);
        clip.report["copyOf"] = json!(self.of);
        for n in &mut notes { n["id"] = json!(name); n["path"] = json!(format!("/motion/clips/{name}")); }
        Ok((clip, notes))
    }

    /// Bring the report's times over, and leave out what describes the source's own making.
    fn retell(&self, report: &mut Value, from: &Clip, keys: &[(f64, f64)], looped: bool, rate: f64, notes: &mut Vec<Value>) {
        let (duration, lasts) = (keys[keys.len() - 1].0, from.duration);
        let r = report.as_object_mut().unwrap();
        for k in ["ops", "secondary", "secondarySupportCheck", "secondaryLocked", "typedContacts", "layers", "slides", "heading"] { r.shift_remove(k); }
        let speed = j::f(&from.report, "speed", 0.);
        if speed != 0. {
            report["speed"] = json!(speed * rate);
            if let Pace::Curve(c) = &self.pace {
                let paces: Vec<f64> = c.windows(2).map(|w| (w[1].1 - w[0].1) / (w[1].0 - w[0].0)).collect();
                if paces.iter().any(|p| (p - rate).abs() > 0.05 * rate.abs().max(1e-9)) {
                    notes.push(json!({"code": "motion.unevenPace", "severity": "warning",
                        "next": "The body travels at one speed, so planted feet slide where this timing runs faster or slower than its mean. Use speed or length for an even pace."}));
                }
            }
        }
        report["duration"] = json!(duration);
        report["frames"] = json!(keys.len());
        report["loop"] = json!(looped);
        for k in ["period"] { if let Some(p) = report["gait"].get(k).and_then(Value::as_f64) { if rate != 0. { report["gait"][k] = json!(p / rate.abs()); } } }
        // Footfalls, by the moment here at which the source passes them.
        let events = j::arr(&from.report, "events");
        let mut out: Vec<Value> = vec![];
        let feet: Vec<&str> = events.iter().filter_map(|e| j::s(e, "foot")).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        let loops = from.report["loop"] != json!(false);
        for foot in feet {
            let mut marks: Vec<(f64, bool)> = events.iter().filter(|e| e["foot"] == foot).filter_map(|e| Some((e["time"].as_f64()?, e["type"] == "footdown"))).collect();
            marks.sort_by(|a, b| a.0.total_cmp(&b.0));
            // Whether the foot is down just after a source time.
            let down = |s: f64| marks.iter().rev().find(|m| m.0 <= s + 1e-9).map_or_else(|| if loops { marks.last().unwrap().1 } else { !marks[0].1 }, |m| m.1);
            let mut found = vec![];
            for w in keys.windows(2) {
                let ((t0, a), (t1, b)) = (w[0], w[1]);
                if a == b { continue; }
                let turns = if loops { ((a.min(b) / lasts).floor() as i64 - 1)..=((a.max(b) / lasts).ceil() as i64) } else { 0..=0 };
                for k in turns {
                    for &(e, lands) in &marks {
                        let s = e + k as f64 * lasts;
                        let inside = if b > a { s > a + 1e-9 && s <= b + 1e-9 } else { s < a - 1e-9 && s >= b - 1e-9 };
                        if inside { found.push((t0 + (t1 - t0) * (s - a) / (b - a), lands == (b > a))); }
                    }
                }
            }
            // In the air from the start and never down: the report says so at 0.
            let start = keys[0].1;
            let start = if loops { start.rem_euclid(lasts) } else { start };
            let air = !down(if rate < 0. || keys[1].1 < keys[0].1 { start - 2e-9 } else { start });
            if found.is_empty() && air { found.push((0., false)); }
            out.extend(found.into_iter().map(|(t, lands)| json!({"time": round_dp(t, 6), "phase": round_dp((t / duration) % 1., 6), "type": if lands { "footdown" } else { "footup" }, "foot": foot})));
        }
        out.sort_by(|a, b| a["time"].as_f64().unwrap().total_cmp(&b["time"].as_f64().unwrap()).then_with(|| a["foot"].as_str().cmp(&b["foot"].as_str())));
        report["events"] = json!(out);
        // The way across, from where this clip starts.
        if let Some(rows) = from.report["travel"].as_array().filter(|r| !r.is_empty()) {
            let rows: Vec<[f64; 4]> = rows.iter().map(|r| { let r = j::nums(r); [0, 1, 2, 3].map(|k| r.get(k).copied().unwrap_or(0.)) }).collect();
            let whole = |s: f64| -> [f64; 4] {
                let turns = if loops && !(-1e-9..=lasts + 1e-9).contains(&s) { (s / lasts).floor() } else { 0. };
                let x = ((s - turns * lasts) / lasts).clamp(0., 1.) * (rows.len() - 1) as f64;
                let i = (x as usize).min(rows.len().saturating_sub(2));
                let (a, b) = (rows[i], rows[(i + 1).min(rows.len() - 1)]);
                let mut p = [0, 1, 2, 3].map(|k| a[k] + (b[k] - a[k]) * (x - i as f64));
                let lap = rows[rows.len() - 1];
                for _ in 0..turns.max(0.) as usize { p = after(lap, p); }
                for _ in 0..(-turns).max(0.) as usize { p = after(undo(lap), p); }
                p
            };
            let home = undo(whole(keys[0].1));
            report["travel"] = json!(keys.iter().map(|k| after(home, whole(k.1)).map(|x| round_dp(x, 6))).collect::<Vec<_>>());
        }
        // A grip is firm wherever the source's was.
        for h in report["holds"].as_array_mut().into_iter().flatten() {
            let firm: Vec<(f64, f64)> = j::arr(h, "firmKeys").iter().filter_map(|k| Some((k[0].as_f64()?, k[1].as_f64()?))).collect();
            let mut spans: Vec<[f64; 2]> = vec![];
            let mut open = false;
            for &(t, s) in keys {
                let s = if loops && !(0. ..=lasts).contains(&s) { s.rem_euclid(lasts) } else { s };
                let on = firm.iter().any(|f| s >= f.0 - 1e-6 && s <= f.1 + 1e-6);
                if on && open { spans.last_mut().unwrap()[1] = t; } else if on { spans.push([t, t]); }
                open = on;
            }
            let h = h.as_object_mut().unwrap();
            for k in ["start", "end", "phase", "keysHeld", "worstAt"] { h.shift_remove(k); }
            if let Some(s) = spans.first() { h.insert("firmAt".into(), json!(round_dp(s[0], 6))); } else { h.shift_remove("firmAt"); }
            h.insert("firmKeys".into(), json!(spans));
        }
    }
}

/// Where `b` is when it starts from `a`: x, y, z and a turn in degrees.
fn after(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    let p = quat_rotate(quat_axis_angle([0., 1., 0.], a[3].to_radians()), [b[0], b[1], b[2]]);
    [a[0] + p[0], a[1] + p[1], a[2] + p[2], a[3] + b[3]]
}
fn undo(a: [f64; 4]) -> [f64; 4] {
    let p = quat_rotate(quat_axis_angle([0., 1., 0.], -a[3].to_radians()), [-a[0], -a[1], -a[2]]);
    [p[0], p[1], p[2], -a[3]]
}

fn sampled(asset: &Asset, from: &Clip, times: impl Iterator<Item = f64>) -> Clip {
    let n = asset.bones.len();
    let (mut q, mut p, mut sc) = (vec![QID; n], vec![[0.; 3]; n], vec![[1.; 3]; n]);
    let mut out = from.clone();
    for t in &mut out.tracks { match &mut t.channel { Channel::Rotation(v) => v.clear(), Channel::Translation(v) | Channel::Scale(v) => v.clear() } }
    for s in &mut out.shapes { s.1.clear(); }
    let count = from.shapes.iter().map(|s| s.0 + 1).max().unwrap_or(0);
    for t in times {
        from.sample(t, &mut q, &mut p, &mut sc);
        for tr in &mut out.tracks {
            match &mut tr.channel {
                Channel::Rotation(v) => v.push(q[tr.bone].map(|x| x as f32)),
                Channel::Translation(v) => v.push(p[tr.bone].map(|x| x as f32)),
                Channel::Scale(v) => v.push(sc[tr.bone].map(|x| x as f32)),
            }
        }
        if count > 0 { let w = from.shape_weights(t, count); for s in &mut out.shapes { s.1.push(w[s.0] as f32); } }
    }
    out
}

/// The same name on the other side, or nothing for one in the middle.
fn other(name: &str) -> Option<String> {
    let (stem, to) = if let Some(s) = name.strip_suffix("_L") { (s, "_R") } else { (name.strip_suffix("_R")?, "_L") };
    Some(format!("{stem}{to}"))
}

/// Left for right, across the plane x = 0.
fn mirror(asset: &Asset, clip: &mut Clip, notes: &mut Vec<Value>) {
    let bones = &asset.bones;
    let flat = |v: V3| [-v[0], v[1], v[2]];
    let local = |b: usize| bones[b].parent.map_or(bones[b].rest, |p| sub(bones[b].rest, bones[p].rest));
    let size = bones.iter().map(|b| len(sub(b.rest, bones[0].rest))).fold(0., f64::max);
    let (mut lost, mut uneven) = (vec![], vec![]);
    clip.tracks.retain_mut(|t| {
        let name = &bones[t.bone].name;
        let to = match other(name) {
            Some(n) => match asset.bone_index.get(&n) { Some(&b) => b, None => { lost.push(name.clone()); return false; } },
            None => t.bone,
        };
        if len(sub(flat(bones[t.bone].rest), bones[to].rest)) > 0.01 * size { uneven.push(bones[to].name.clone()); }
        match &mut t.channel {
            Channel::Rotation(v) => for q in v { q[1] = -q[1]; q[2] = -q[2]; },
            Channel::Translation(v) => {
                let (a, b) = (local(t.bone), local(to));
                for p in v { *p = add(b, flat(sub(p.map(|x| x as f64), a))).map(|x| x as f32); }
            }
            Channel::Scale(_) => {}
        }
        t.bone = to;
        true
    });
    // In the order a clip of its own would have them.
    let kind = |t: &Track| match t.channel { Channel::Rotation(_) => 0, Channel::Translation(_) => 1, Channel::Scale(_) => 2 };
    clip.tracks.sort_by_key(|t| (kind(t), t.bone));
    clip.shapes.retain_mut(|(s, _)| match other(&asset.shapes[*s].name) {
        Some(n) => match asset.shapes.iter().position(|x| x.name == n) { Some(k) => { *s = k; true } None => { lost.push(asset.shapes[*s].name.clone()); false } },
        None => true,
    });
    clip.shapes.sort_by_key(|s| s.0);
    if let Some(rows) = clip.report["travel"].as_array_mut() {
        for r in rows { for k in [0, 3] { if let Some(x) = r[k].as_f64() { r[k] = json!(if x == 0. { 0. } else { -x }); } } }
    }
    let known = |s: &str| other(s).filter(|n| asset.bone_index.contains_key(n) || asset.layout.limbs.iter().any(|l| l.0 == *n) || asset.shapes.iter().any(|x| x.name == *n));
    swap(&mut clip.report, &known);
    for (names, code, next) in [
        (lost, "motion.mirrorNoPartner", "These have no partner on the other side, so their motion is left out. Author it on what the copy should move instead."),
        (uneven, "motion.mirrorUneven", "These are not placed as a mirror image of their partners. They turn by the same angles, so contacts and grips may miss; look at the clip."),
    ] {
        let mut names: Vec<String> = names;
        names.sort();
        names.dedup();
        if !names.is_empty() { notes.push(json!({"code": code, "severity": "warning", "names": names, "next": next})); }
    }
}

/// Every name in a report that has a partner becomes that partner.
fn swap(v: &mut Value, other: &dyn Fn(&str) -> Option<String>) {
    match v {
        Value::String(s) => if let Some(n) = other(s) { *s = n },
        Value::Array(a) => a.iter_mut().for_each(|x| swap(x, other)),
        Value::Object(o) => *o = std::mem::take(o).into_iter().map(|(k, mut x)| { swap(&mut x, other); (other(&k).unwrap_or(k), x) }).collect(),
        _ => {}
    }
}
