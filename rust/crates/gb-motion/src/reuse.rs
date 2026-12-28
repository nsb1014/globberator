//! `copy` clips: another clip played as a mirror image, at another pace, or in part.
use crate::{Channel, Clip, Track};
use anyhow::{bail, ensure, Context, Result};
use gb_core::json as j;
use gb_core::math::*;
use gb_core::Recipe;
use gb_rig::Asset;
use serde_json::{json, Value};

/// Bone samples a copy may take, like any other clip.
const SAMPLES: f64 = 8_000_000.;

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
        ensure!(clips.get(next).is_some(), "motion.clips.{name}.copy: {next:?} is not a declared clip");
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
            // Rows closer than this would share a key in the file, which holds times as f32.
            ensure!(rows.windows(2).all(|w| w[1].0 - w[0].0 >= gap(rows[rows.len() - 1].0)), "{at}.timing: two rows are less than {:.1e} seconds apart, too close to keep as separate keys", gap(rows[rows.len() - 1].0));
            Pace::Curve(rows)
        } else { Pace::Even(1.) };
        Ok(Copy { of, mirror: flag("mirror")? == Some(true), pace, looped: flag("loop")? })
    }

    pub fn duration(&self, lasts: f64) -> f64 { match &self.pace { Pace::Even(x) => lasts / x.abs(), Pace::Lasting(x) => *x, Pace::Curve(c) => c.last().unwrap().0 } }

    /// How many times as fast it runs, if that is the same all through.
    fn even(&self, lasts: f64) -> Option<f64> { match &self.pace { Pace::Even(x) => Some(*x), Pace::Lasting(x) => Some(lasts / x), Pace::Curve(_) => None } }

    /// Describe a full-cycle even copy without reusing the source planner's
    /// predicted balance, reach or feasibility claims. A drawn clock may
    /// trim, pause, reverse locally or span multiple laps: it has no single
    /// gait period. Preserve its source only as provenance.
    pub(crate) fn retime_support_schedule(&self, asset: &Asset, report: &mut Value, lasts: Option<f64>, actual_speed: Option<f64>) {
        // Match the same support-name mapping used by baked contact events.
        let twins = (self.mirror && report["supportSchedule"].is_object()).then(|| {
            let size = asset.bones.iter().map(|b|len(sub(b.rest,asset.bones[0].rest))).fold(0.,f64::max);
            opposites(asset,0.01*size)
        });
        let mirror_name = |key: &str| -> Option<String> {
            if let Some(n) = other(key) {
                if asset.layout.limbs.iter().any(|l|l.0 == n) || asset.bone_index.contains_key(&n) { Some(n) }
                else { None }
            } else if let (Some((map,unsure)),Some(&bone))=(&twins,asset.bone_index.get(key)) {
                (!unsure.contains(&bone)).then(||asset.bones[map[bone]].name.clone())
            } else { Some(key.to_owned()) }
        };
        self.retime_support_report(report,lasts,actual_speed,mirror_name);
    }

    fn retime_support_report(&self, report:&mut Value, lasts:Option<f64>, actual_speed:Option<f64>, mirror_name:impl Fn(&str)->Option<String>) {
        let source = report.as_object_mut().unwrap().shift_remove("supportSchedule").filter(Value::is_object);
        let plan = report.as_object_mut().unwrap().shift_remove("schedule").filter(Value::is_object);
        // If this source itself was a retimed copy, these resolved quantities
        // are already expressed on its clock. Keep only actual criterion
        // inputs, not the original planner margin or feasibility.
        let source_froude = report.as_object_mut().unwrap().shift_remove("stabilityFroude").and_then(|v|v.as_f64())
            .or_else(||plan.as_ref().and_then(|p| {
                let f=p["stability"]["froude"].as_f64()?;
                // A baker may resolve a different actual speed from the
                // planner. Keep the same height reference, but use its speed.
                let ratio=actual_speed.zip(p["speed"].as_f64()).filter(|(_,s)|s.abs()>1e-12).map_or(1.,|(a,s)|a/s);
                Some(f*ratio*ratio)
            }));
        let source_threshold = report.as_object_mut().unwrap().shift_remove("stabilityDynamicThreshold").and_then(|v|v.as_f64())
            .or_else(||plan.as_ref().and_then(|p|p["stability"]["dynamicThreshold"].as_f64()));
        report.as_object_mut().unwrap().shift_remove("stabilityCriterion");
        let Some(mut schedule)=source else { return };
        if report.get("sourceSupportSchedule").is_none() {
            report["sourceSupportSchedule"]=json!({"clip":self.of,"schedule":schedule.clone()});
        }
        let unavailable = |report:&mut Value, why:&str| { report["supportTiming"]=json!(why); };
        let Some(lasts)=lasts.filter(|t|*t>0.&&t.is_finite()) else {
            unavailable(report,"source duration is not resolved"); return
        };
        let Some(rate)=self.even(lasts).filter(|x|x.is_finite()&&x.abs()>0.) else {
            unavailable(report,"drawn timing: use the retimed contact events, not a single periodic support schedule"); return
        };
        let duration=self.duration(lasts);
        if !duration.is_finite() || duration<=0. {
            unavailable(report,"copy duration is not resolved"); return
        }
        let Some(source_speed)=actual_speed.filter(|x|x.is_finite())
            .or_else(||plan.as_ref().and_then(|p|p["speed"].as_f64()))
            .or_else(||(schedule["pattern"]=="copied").then(||schedule["stride"].as_f64()).flatten().map(|d|d/lasts*if schedule["travelDirection"]=="reverse"{-1.}else{1.})) else {
            unavailable(report,"source travel speed is not resolved"); return
        };
        let speed=source_speed*rate;
        if !speed.is_finite() { unavailable(report,"retimed speed is not finite"); return }
        let Some(duty)=schedule["duty"].as_f64() else {
            unavailable(report,"source support duty is not resolved"); return
        };
        if self.mirror {
            let Some(groups) = schedule["groups"].as_array_mut() else {
                unavailable(report,"source support groups are not resolved"); return
            };
            for group in groups.iter_mut() {
                let Some(keys) = group.as_array_mut() else {
                    unavailable(report,"source support groups are not resolved"); return
                };
                for key in keys {
                    let Some(name)=key.as_str().and_then(&mirror_name) else {
                        unavailable(report,"copied support has no verified mirror partner; inspect the actual contact events"); return
                    };
                    *key=json!(name);
                }
            }
        }
        if rate<0. {
            // Playback reverse turns the source's lift-off into touchdown.
            // Contact durations remain fractions of the same cycle.
            let Some(phases)=schedule["touchdownPhases"].as_array() else {
                unavailable(report,"source touchdown phases are not resolved"); return
            };
            let wrap = |x:f64| { let p=x.rem_euclid(1.); if (1.-p).abs()<1e-12 || p.abs()<1e-12 {0.}else{p} };
            let phases: Vec<_>=phases.iter().filter_map(Value::as_f64).map(|p|wrap(-(p+duty))).collect();
            schedule["phases"]=json!(phases.iter().map(|&p|wrap(-p)).collect::<Vec<_>>());
            schedule["touchdownPhases"]=json!(phases);
            for key in ["aerialIntervals","lowSupportIntervals"] {
                if let Ok(mut spans)=serde_json::from_value::<Vec<[f64;2]>>(schedule[key].clone()) {
                    spans.reverse();
                    schedule[key]=json!(spans.into_iter().map(|[a,b]|[1.-b,1.-a]).collect::<Vec<_>>());
                }
            }
        }
        schedule["frequencyHz"]=json!(1./duration);
        schedule["stride"]=json!(speed.abs()*duration);
        schedule["travelDirection"]=json!(if speed<0.{"reverse"}else{"forward"});
        schedule["timingBasis"]=json!("retimed source support intent; actual baked contact events are authoritative");
        schedule["pattern"]=json!("copied");
        schedule.as_object_mut().unwrap().shift_remove("naturalFrequencyHz");
        report["supportSchedule"]=schedule;
        report["supportTiming"]=json!("even full-cycle copy, not replanned");
        if let (Some(froude),Some(threshold))=(source_froude,source_threshold) {
            let froude=froude*rate*rate;
            if froude.is_finite()&&threshold.is_finite() {
                report["stabilityFroude"]=json!(froude);
                report["stabilityDynamicThreshold"]=json!(threshold);
                report["stabilityCriterion"]=json!(if froude>=threshold {"predictedCaptureRegion"}else{"slowSupportRegion"});
            }
        }
    }

    /// The source's time at time `t` here, before a loop is wrapped, on row `i`
    /// and the way to the next.
    fn on(c: &[(f64, f64)], i: usize, t: f64) -> f64 {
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

    /// Keys for a drawn timing: even frames, every row and every footfall, event
    /// or grip of the source, and its own keys too where they pass faster than the frames.
    fn keys(&self, at: &str, c: &[(f64, f64)], from: &Clip, clock: &[f64], fps: f64, bones: f64) -> Result<Vec<(f64, f64)>> {
        let (lasts, duration) = (from.duration, c[c.len() - 1].0);
        let step = lasts / (from.times.len() - 1) as f64;
        let frames = (duration * fps.max(1. / step) - 1e-6).ceil().max(2.);
        // Counted before anything is made, so that no timing can take long to refuse.
        let passes: f64 = c.windows(2).map(|w| (w[1].1 - w[0].1).abs() / step).sum();
        ensure!((frames + passes) * bones <= SAMPLES, "{at}.timing: it is {duration:.4} seconds long and plays {:.1} times through {}, more than 8 million bone samples. Play less of it, or make it shorter", passes * step / lasts, self.of);
        let marks = moments(from);
        let near = gap(duration);
        let mut out: Vec<(f64, f64)> = vec![];
        for (i, w) in c.windows(2).enumerate() {
            let ((t0, a), (t1, b)) = (w[0], w[1]);
            // When the source gets to `s`. It never turns back between two rows.
            let when = |s: f64| {
                let (mut lo, mut hi) = (t0, t1);
                for _ in 0..50 { let m = 0.5 * (lo + hi); if (Self::on(c, i, m) < s) == (b > a) { lo = m } else { hi = m } }
                0.5 * (lo + hi)
            };
            let inside = |s: &f64| *s > a.min(b) && *s < a.max(b);
            let turns = laps(a, b, lasts, from.report["loop"] != json!(false));
            let first = (t0 / duration * frames).floor() as usize;
            let grid: Vec<f64> = (first..=frames as usize).map(|k| duration * k as f64 / frames).skip_while(|t| *t <= t0 + near).take_while(|t| *t < t1 - near).collect();
            // Each kind gives way to the ones before it.
            let mut here = vec![(t0, a)];
            let mut put = |t: f64, s: f64| {
                let k = here.partition_point(|h| h.0 < t);
                if t - t0 >= near && t1 - t >= near && (k == 0 || t - here[k - 1].0 >= near) && here.get(k).is_none_or(|h| h.0 - t >= near) { here.insert(k, (t, s)); }
            };
            if a != b { for l in turns.clone() { for m in &marks { let s = m + l as f64 * lasts; if inside(&s) { put(when(s), s); } } } }
            for &t in &grid { put(t, Self::on(c, i, t)); }
            if (b - a).abs() > 0. {
                let edges: Vec<f64> = std::iter::once(t0).chain(grid.iter().copied()).chain([t1]).collect();
                for e in edges.windows(2) {
                    let (x, y) = (Self::on(c, i, e[0]), Self::on(c, i, e[1]));
                    if (y - x).abs() <= 1.01 * step { continue; }
                    for l in laps(x, y, lasts, from.report["loop"] != json!(false)) {
                        for t in clock { let s = *t + l as f64 * lasts; if s > x.min(y) && s < x.max(y) { put(when(s), s); } }
                    }
                }
            }
            out.extend(here);
        }
        out.push(c[c.len() - 1]);
        Ok(out)
    }

    pub fn make(&self, asset: &Asset, name: &str, from: &Clip, fps: f64) -> Result<(Clip, Vec<Value>)> {
        let at = format!("motion.clips.{name}");
        let lasts = from.duration;
        let source_loops = from.report["loop"] != json!(false);
        let duration = self.duration(lasts);
        let bones = asset.bones.len() as f64;
        // Baked keys are f32, but report/event time and copy duration are f64.
        // Recognize the serialized representation of the nominal endpoint, not
        // an arbitrary near-end time. Interior keys retain their actual clock.
        let clock = source_clock(lasts, &from.times).with_context(|| format!("{at}.copy: invalid key times in {}", self.of))?;
        // Times here and in the source.
        let keys: Vec<(f64, f64)> = match (&self.pace, self.even(lasts).unwrap_or(1.)) {
            (Pace::Even(_) | Pace::Lasting(_), x) => {
                let mut k: Vec<(f64, f64)> = clock.iter().map(|&s| (
                    if x > 0. {
                        if s == lasts { duration } else { s / x }
                    } else if s == 0. { duration } else { (lasts - s) / -x },
                    s)).collect();
                if x < 0. { k.reverse(); }
                k
            }
            (Pace::Curve(c), _) => {
                let (lo, hi) = c.iter().fold((f64::MAX, f64::MIN), |(a, b), r| (a.min(r.1), b.max(r.1)));
                ensure!(source_loops || lo >= -1e-6 && hi <= lasts + 1e-6, "{at}.timing: {} lasts {lasts:.4} seconds and does not loop, so its times go from 0 to that", self.of);
                // Which time round a loop it starts on makes no difference.
                let back = if source_loops { (c[0].1 / lasts).floor() * lasts } else { 0. };
                let c: Vec<(f64, f64)> = c.iter().map(|r| (r.0, r.1 - back)).collect();
                self.keys(&at, &c, from, &clock, fps, bones)?
            }
        };
        ensure!(keys.len() as f64 * bones <= SAMPLES, "{at}: more than 8 million bone samples; make it shorter");
        ensure!(duration * fps * bones <= SAMPLES, "{at}: {duration:.4} seconds is more than 8 million bone samples at {fps} frames a second; make it shorter");
        ensure!(keys.iter().all(|k| k.0 >= 0. && k.0 <= duration && (k.0 as f32).is_finite()), "{at}: key times must be finite and within the clip duration");
        ensure!(keys.windows(2).all(|w| w[1].0 - w[0].0 >= 0.01 * gap(duration) && w[1].0 as f32 > w[0].0 as f32), "{at}: {duration:.3e} seconds is too short to keep the {} keys of {} apart; make it longer", keys.len(), self.of);
        let (first, last) = (keys[0].1, keys[keys.len() - 1].1);
        // It ends on the pose it starts with: a whole number of loops, or there and back.
        let round = (last - first) / lasts;
        let closes = if source_loops { (round - round.round()).abs() * lasts < 1e-6 } else { (last - first).abs() < 1e-6 };
        ensure!(self.looped != Some(true) || closes, "{at}.loop: it ends on another pose than it starts with. End timing where it begins{}", if source_loops { format!(", or a whole number of {lasts:.4} second loops from there") } else { String::new() });
        let looped = self.looped.unwrap_or(source_loops && closes);
        // A loop's end is its start, but a moment on the end itself stays there.
        let wrap = |s: f64| if !source_loops || (-1e-6..=lasts + 1e-6).contains(&s) { s.clamp(0., lasts) } else { s.rem_euclid(lasts) };
        ensure!(from.report["authoredRootMotion"] != true || !j::arr(&from.report,"holds").iter().any(|h| h["holds"] == "scene"),
            "{at}: copying scene-fixed holds over an explicit root journey needs reauthoring their world anchors; author the destination clip's holds");
        let mut clip = match self.even(lasts) {
            Some(x) => {
                let mut c = from.clone();
                if x < 0. {
                    for t in &mut c.tracks { match &mut t.channel { Channel::Rotation(v) => v.reverse(), Channel::Translation(v) | Channel::Scale(v) => v.reverse() } }
                    for s in &mut c.shapes { s.1.reverse(); }
                    for g in &mut c.glides { g.reverse(); }
                    for (_,w) in &mut c.settle_pressure {w.reverse();}
                }
                c
            }
            None => sampled(asset, from, keys.iter().map(|k| {
                // Selecting the nominal end means the exact last baked pose,
                // even when its f32 time was rounded up.
                let t = wrap(k.1);
                if t == lasts && from.times.last() == Some(&(lasts as f32)) {
                    lasts as f32 as f64
                } else { t }
            })),
        };
        // A copy can change material identity through mirror or trim. Resolve its final anchors afresh.
        clip.skin_anchor_triangles.clear();
        clip.name = name.to_owned();
        clip.duration = duration;
        clip.times = keys.iter().map(|k| k.0 as f32).collect();
        // The mean pace carries a walk's ground speed with it.
        let rate = (last - first) / duration;
        let mut notes = vec![];
        self.retell(&mut clip.report, from, &keys, looped, rate, &mut notes);
        if self.mirror { mirror(asset, &mut clip, &mut notes); }
        // Unlike the destination pose labels, failed source-authoring requests
        // identify the actual source bake's joint indices, clip and clock.
        if let Some(requests)=from.report.get("missingIkRotationRequests") {
            clip.report["missingIkRotationRequests"]=requests.clone();
        }
        clip.report["name"] = json!(name);
        clip.report["copyOf"] = json!(self.of);
        for n in &mut notes { n["id"] = json!(name); n["path"] = json!(format!("/motion/clips/{name}")); }
        Ok((clip, notes))
    }

    /// Bring the report's times over, and leave out what describes the source's own making.
    fn retell(&self, report: &mut Value, from: &Clip, keys: &[(f64, f64)], looped: bool, rate: f64, notes: &mut Vec<Value>) {
        let (duration, lasts) = (keys[keys.len() - 1].0, from.duration);
        let r = report.as_object_mut().unwrap();
        // These were measured/solved for the source; the destination support
        // report is reconstructed independently from its clock.
        r.shift_remove("supportMetrics");
        if let Some(blend)=r.shift_remove("graded"){r.insert("sourceGraded".into(),blend);}
        for k in ["ops", "secondary", "secondarySupportCheck", "secondaryLocked", "typedContacts", "layers", "slides", "glides", "heading"] { r.shift_remove(k); }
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
        let loops = from.report["loop"] != json!(false);
        report["events"] = json!(events(j::arr(&from.report, "events"), keys, lasts, loops, looped));
        // The way across, from where this clip starts.
        if let Some(rows) = from.report["travel"].as_array().filter(|r| !r.is_empty()) {
            let rows: Vec<[f64; 4]> = rows.iter().map(|r| { let r = j::nums(r); [0, 1, 2, 3].map(|k| r.get(k).copied().unwrap_or(0.)) }).collect();
            let times = j::nums(&from.report["travelTimes"]);
            let whole = |s: f64| -> [f64; 4] {
                let turns = if loops && !(-1e-9..=lasts + 1e-9).contains(&s) { (s / lasts).floor() } else { 0. };
                let mut p = along(&rows, &times, s - turns * lasts, lasts);
                // The same lap over and over, by doubling.
                let (mut lap, mut n) = (rows[rows.len() - 1], turns.abs() as u64);
                if turns < 0. { lap = undo(lap); }
                while n > 0 { if n & 1 == 1 { p = after(lap, p); } lap = after(lap, lap); n >>= 1; }
                p
            };
            let home = undo(whole(keys[0].1));
            report["travel"] = json!(keys.iter().map(|k| after(home, whole(k.1)).map(|x| round_dp(x, 6))).collect::<Vec<_>>());
            // Rows are evenly spaced unless their times are given.
            let step = duration / (keys.len() - 1) as f64;
            if keys.iter().enumerate().any(|(i, k)| (k.0 - step * i as f64).abs() > 1e-3 * step) {
                report["travelTimes"] = json!(keys.iter().map(|k| round_dp(k.0, 6)).collect::<Vec<_>>());
            } else { report.as_object_mut().unwrap().shift_remove("travelTimes"); }
        }
        // It is on the ground wherever the source was.
        if let Some(on) = from.report["groundTimes"].as_array() {
            let on: Vec<(f64, f64)> = on.iter().filter_map(|k| Some((k[0].as_f64()?, k[1].as_f64()?))).collect();
            let on = carried(&on, keys, lasts, loops);
            if on.is_empty() { report["grounded"] = json!(false); report.as_object_mut().unwrap().shift_remove("groundTimes"); }
            else { report["groundTimes"] = json!(on.iter().map(|s| s.map(|t| round_dp(t, 6))).collect::<Vec<_>>()); }
        }
        // A grip is firm wherever the source's was. A copy that leaves out all of that has no such
        // grip, and what the source's measured would not be true of it.
        if let Some(rows) = report["holds"].as_array_mut() {
            rows.retain(|h| h[crate::follow::SKIN].is_null() || !carried(&pairs(&h[crate::follow::SKIN]["spans"]), keys, lasts, loops).is_empty());
        }
        for h in report["holds"].as_array_mut().into_iter().flatten() {
            let spans = carried(&pairs(&h["firmKeys"]), keys, lasts, loops);
            let h = h.as_object_mut().unwrap();
            for k in ["start", "end", "phase", "keysHeld", "worstAt"] { h.shift_remove(k); }
            if let Some(s) = spans.first() { h.insert("firmAt".into(), json!(round_dp(s[0], 6))); } else { h.shift_remove("firmAt"); }
            h.insert("firmKeys".into(), json!(spans));
            // Where a grip slides to is told by the source's own times.
            if let Some(own) = h.get_mut(crate::follow::SKIN) {
                own["spans"] = json!(carried(&pairs(&own["spans"]), keys, lasts, loops));
                // A copy of a copy goes back to the first of them.
                let was: Vec<(f64, f64)> = serde_json::from_value(own["clock"].clone()).unwrap_or_default();
                let first = own["lasts"].as_f64().unwrap_or(lasts);
                let clock: Vec<(f64, f64)> = if was.is_empty() { keys.to_vec() } else {
                    keys.iter().map(|k| (k.0, crate::anim::grip::source(&was, first, if loops && !(-1e-9..=lasts + 1e-9).contains(&k.1) { k.1.rem_euclid(lasts) } else { k.1 }))).collect()
                };
                own["clock"] = json!(clock);
                if loops { own["lasts"] = json!(first); }
                if j::arr(own, "path").len() > 1 { own["lost"] = json!("it slides, in a clip that is a copy"); } }
        }
    }
}

/// The logical source clock for copy timing and metadata. Only the actual
/// encoded terminal key can stand for duration; no other out-of-range key
/// is repaired, and a genuinely earlier terminal key stays where authored.
fn source_clock(duration: f64, times: &[f32]) -> Result<Vec<f64>> {
    ensure!(duration.is_finite() && duration > 0. && (duration as f32).is_finite() && duration as f32 > 0. && times.len() >= 2, "invalid source duration or empty key clock");
    let mut clock: Vec<f64> = times.iter().map(|&s| s as f64).collect();
    if times.last() == Some(&(duration as f32)) {
        *clock.last_mut().unwrap() = duration;
    }
    ensure!(clock.iter().all(|&s| s.is_finite() && s >= 0. && s <= duration) &&
        clock.windows(2).all(|w| w[1] > w[0]), "source keys must be finite, ordered and within duration");
    Ok(clock)
}

/// Rows of two numbers.
fn pairs(v: &Value) -> Vec<(f64, f64)> { v.as_array().into_iter().flatten().filter_map(|k| Some((k[0].as_f64()?, k[1].as_f64()?))).collect() }

/// The source's spans of time, at the times here that reach them.
fn carried(firm: &[(f64, f64)], keys: &[(f64, f64)], lasts: f64, loops: bool) -> Vec<[f64; 2]> {
    let mut spans: Vec<[f64; 2]> = vec![];
    for w in keys.windows(2) {
        let ((t0, a), (t1, b)) = (w[0], w[1]);
        for l in laps(a, b, lasts, loops) {
            for f in firm {
                let (lo, hi) = (f.0 + l as f64 * lasts, f.1 + l as f64 * lasts);
                // The part of this step the grip is firm for.
                let (x, y) = if a == b { if a < lo - 1e-9 || a > hi + 1e-9 { continue; } (t0, t1) } else {
                    let at = |s: f64| t0 + (t1 - t0) * (s - a) / (b - a);
                    let (x, y) = (at(if b > a { lo } else { hi }).max(t0), at(if b > a { hi } else { lo }).min(t1));
                    if x > y + 1e-9 { continue; }
                    (x, y.max(x))
                };
                match spans.last_mut() { Some(s) if x <= s[1] + 1e-6 => s[1] = s[1].max(y), _ => spans.push([x, y]) }
            }
        }
    }
    // A brush with the very edge of a span is not one, unless it is all there is.
    if spans.iter().any(|s| s[1] - s[0] > 1e-6) { spans.retain(|s| s[1] - s[0] > 1e-6); }
    spans
}

/// The least time between two keys that stay apart as f32.
fn gap(duration: f64) -> f64 { (4. * f32::EPSILON as f64 * duration).max(1e-4) }

/// Every time round a loop that meets the source times from `a` to `b`.
fn laps(a: f64, b: f64, lasts: f64, loops: bool) -> std::ops::RangeInclusive<i64> {
    if loops { ((a.min(b) / lasts).floor() as i64 - 1)..=((a.max(b) / lasts).ceil() as i64) } else { 0..=0 }
}

/// Source times that must not fall between two keys.
fn moments(from: &Clip) -> Vec<f64> {
    let mut m: Vec<f64> = j::arr(&from.report, "events").iter().filter_map(|e| e["time"].as_f64()).collect();
    for h in j::arr(&from.report, "holds") { for k in j::arr(h, "firmKeys") { m.extend(j::nums(k)); } }
    m.sort_by(f64::total_cmp);
    m.dedup_by(|a, b| *a - *b < 1e-7);
    m
}

/// The source's events, at the times here that reach them.
///
/// A foot is down or up throughout each step between two events, so a footfall is
/// told where that changes, whichever way the clip runs. Any other event is told
/// each time its moment is reached, and once if the clip then waits there.
fn events(from: &[Value], keys: &[(f64, f64)], lasts: f64, loops: bool, looped: bool) -> Vec<Value> {
    let duration = keys[keys.len() - 1].0;
    let foot = |e: &Value| e["foot"].is_string() && (e["type"] == "footdown" || e["type"] == "footup");
    let time = |e: &Value| e["time"].as_f64();
    let tell = |e: &Value, t: f64| {
        let mut e = e.clone();
        e["time"] = json!(round_dp(t, 6));
        e["phase"] = json!(round_dp((t / duration) % 1., 6));
        e
    };
    let mut out: Vec<Value> = vec![];
    // Where each moving step meets a source time, as (time here, which event).
    let crossed = |marks: &[f64]| {
        let mut hits: Vec<(f64, usize)> = vec![];
        for w in keys.windows(2) {
            let ((t0, a), (t1, b)) = (w[0], w[1]);
            if a == b { continue; }
            for l in laps(a, b, lasts, loops) {
                for (k, m) in marks.iter().enumerate() {
                    let s = m + l as f64 * lasts;
                    if if b > a { s > a + 1e-9 && s <= b + 1e-9 } else { s < a - 1e-9 && s >= b - 1e-9 } { hits.push((t0 + (t1 - t0) * (s - a) / (b - a), k)); }
                }
            }
        }
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        hits
    };
    let others: Vec<(f64, &Value)> = from.iter().filter(|e| !foot(e)).filter_map(|e| Some((time(e)?, e))).collect();
    let at: Vec<f64> = others.iter().map(|o| o.0).collect();
    if !looped {
        let start = if loops { keys[0].1.rem_euclid(lasts) } else { keys[0].1 };
        out.extend(others.iter().filter(|o| (o.0 - start).abs() < 1e-9).map(|o| tell(o.1, 0.)));
    }
    // A loop's last moment is its first.
    out.extend(crossed(&at).into_iter().map(|(t, k)| tell(others[k].1, if looped && at[k].abs() < 1e-9 && duration - t < 1e-6 { 0. } else { t })));
    let feet: std::collections::BTreeSet<&str> = from.iter().filter(|e| foot(e)).filter_map(|e| j::s(e, "foot")).collect();
    for name in feet {
        let mut marks: Vec<(f64, &Value)> = from.iter().filter(|e| foot(e) && e["foot"] == name).filter_map(|e| Some((time(e)?, e))).collect();
        marks.sort_by(|a, b| a.0.total_cmp(&b.0));
        let lands = |e: &Value| e["type"] == "footdown";
        let down = |s: f64| marks.iter().rev().find(|m| m.0 <= s).map_or_else(|| if loops { lands(marks[marks.len() - 1].1) } else { !lands(marks[0].1) }, |m| lands(m.1));
        let hits = crossed(&marks.iter().map(|m| m.0).collect::<Vec<_>>());
        // Every step of one state: from where it starts, and the event met there.
        let mut steps: Vec<(f64, bool, Option<&Value>)> = vec![];
        let mut next = 0;
        let mut met: Option<&Value> = None;
        for w in keys.windows(2) {
            let ((t0, a), (t1, b)) = (w[0], w[1]);
            if a == b { continue; }
            let mut from = t0;
            loop {
                let hit = hits.get(next).filter(|h| h.0 <= t1 + 1e-9);
                let to = hit.map_or(t1, |h| h.0.min(t1));
                if to - from > 1e-9 {
                    let s = a + (b - a) * (0.5 * (from + to) - t0) / (t1 - t0);
                    steps.push((from, down(if loops { s.rem_euclid(lasts) } else { s }), met.take()));
                }
                let Some(h) = hit else { break };
                (from, met, next) = (to, Some(marks[h.1].1), next + 1);
            }
        }
        let Some(&(_, first, _)) = steps.first() else { continue };
        let plain = json!({"foot": name});
        let mut say = |t: f64, lands: bool, e: Option<&Value>| {
            let mut e = tell(e.unwrap_or(&plain), t);
            e["type"] = json!(if lands { "footdown" } else { "footup" });
            out.push(e);
        };
        let mut was = first;
        let mut told = false;
        for (t, now, met) in &steps { if *now != was { say(*t, *now, *met); (was, told) = (*now, true); } }
        if looped && was != first { say(duration, first, met); told = true; }
        // In the air from the start and never down: the report says so at 0.
        if !told && !first { say(0., false, None); }
    }
    out.sort_by(|a, b| time(a).unwrap().total_cmp(&time(b).unwrap()).then_with(|| a["foot"].as_str().cmp(&b["foot"].as_str())));
    out
}

/// Where a clip's body has got to `t` seconds in, from its `travel` rows: evenly
/// spaced, or at `times`.
pub fn along(rows: &[[f64; 4]], times: &[f64], t: f64, duration: f64) -> [f64; 4] {
    let last = rows.len() - 1;
    let (i, f) = if times.len() == rows.len() {
        let i = times.partition_point(|x| *x <= t).clamp(1, last.max(1)) - 1;
        let j = (i + 1).min(last);
        (i, if times[j] > times[i] { ((t - times[i]) / (times[j] - times[i])).clamp(0., 1.) } else { 0. })
    } else {
        let x = clamp(t / duration.max(1e-9), 0., 1.) * last as f64;
        let i = (x as usize).min(last.saturating_sub(1));
        (i, x - i as f64)
    };
    let (a, b) = (rows[i], rows[(i + 1).min(last)]);
    [0, 1, 2, 3].map(|k| a[k] + (b[k] - a[k]) * f)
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

pub(crate) fn sampled(asset: &Asset, from: &Clip, times: impl Iterator<Item = f64>) -> Clip {
    let n = asset.bones.len();
    let (mut q, mut p, mut sc) = (vec![QID; n], vec![[0.; 3]; n], vec![[1.; 3]; n]);
    let mut out = from.clone();
    for t in &mut out.tracks { match &mut t.channel { Channel::Rotation(v) => v.clear(), Channel::Translation(v) | Channel::Scale(v) => v.clear() } }
    for s in &mut out.shapes { s.1.clear(); }
    for g in &mut out.glides { g.clear(); }
    for (_,w) in &mut out.settle_pressure {w.clear();}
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
        for (g, x) in out.glides.iter_mut().zip(from.glided(t)) { g.push(x); }
        let (i,j,u)=from.between(t);
        for ((_,dst),(_,src)) in out.settle_pressure.iter_mut().zip(&from.settle_pressure){
            dst.push((src[i] as f64+(src[j]-src[i]) as f64*u) as f32);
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

/// The names of those of `bones` that the clip moves.
fn moving(clip: &Clip, asset: &Asset, bones: &[usize]) -> Vec<String> {
    clip.tracks.iter().filter(|t| bones.contains(&t.bone)).map(|t| asset.bones[t.bone].name.clone()).collect()
}

/// The bone opposite each one that has no side in its name, or itself, and the
/// ones that had more than one to choose from. Whatever a bone is given to has
/// it back, so no two ever land on the same one.
fn opposites(asset: &Asset, close: f64) -> (Vec<usize>, Vec<usize>) {
    let bones = &asset.bones;
    let n = bones.len();
    let off = |a: usize, b: usize| len(sub([-bones[a].rest[0], bones[a].rest[1], bones[a].rest[2]], bones[b].rest));
    let mut twins: Vec<usize> = (0..n).map(|b| other(&bones[b].name).and_then(|o| asset.bone_index.get(&o).copied()).unwrap_or(b)).collect();
    let mut unsure = vec![];
    let depth = |mut b: usize| { let mut d = 0; while let Some(p) = bones[b].parent { b = p; d += 1; } d };
    let mut order: Vec<usize> = (0..n).filter(|&b| other(&bones[b].name).is_none()).collect();
    order.sort_by_key(|&b| depth(b));
    let bare: Vec<bool> = (0..n).map(|b| other(&bones[b].name).is_none()).collect();
    // On the opposite branch only: parents are paired before their children.
    let fits = |a: usize, b: usize, twins: &[usize]| bare[b] && off(a, b) <= close && match (bones[a].parent, bones[b].parent) { (None, None) => true, (Some(p), Some(q)) => twins[p] == q, _ => false };
    // The nearest, if it is clearly nearer than any other.
    let best = |a: usize, twins: &[usize]| -> (Option<usize>, bool) {
        let mut all: Vec<(f64, usize)> = (0..n).filter(|&b| fits(a, b, twins)).map(|b| (off(a, b), b)).collect();
        all.sort_by(|x, y| x.0.total_cmp(&y.0));
        match all[..] { [] => (None, false), [x] => (Some(x.1), false), [x, y, ..] if y.0 > 2. * x.0 + 0.1 * close => (Some(x.1), false), _ => (None, true) }
    };
    let mut level = 0;
    while level < order.len() {
        let d = depth(order[level]);
        let end = order[level..].iter().position(|&b| depth(b) != d).map_or(order.len(), |k| level + k);
        let found: Vec<(usize, (Option<usize>, bool))> = order[level..end].iter().map(|&a| (a, best(a, &twins))).collect();
        for &(a, (b, torn)) in &found {
            let back = b.and_then(|b| found.iter().find(|f| f.0 == b)).is_some_and(|f| f.1 .0 == Some(a));
            if back { twins[a] = b.unwrap(); } else if torn || b.is_some() { unsure.push(a); }
        }
        level = end;
    }
    (twins, unsure)
}

/// Left for right, across the plane x = 0.
fn mirror(asset: &Asset, clip: &mut Clip, notes: &mut Vec<Value>) {
    let bones = &asset.bones;
    let flat = |v: V3| [-v[0], v[1], v[2]];
    let local = |b: usize| bones[b].parent.map_or(bones[b].rest, |p| sub(bones[b].rest, bones[p].rest));
    let size = bones.iter().map(|b| len(sub(b.rest, bones[0].rest))).fold(0., f64::max);
    let (twins, unsure) = opposites(asset, 0.01 * size);
    let twin = |b: usize| twins[b];
    let (mut lost, mut uneven) = (vec![], vec![]);
    let told = moving(clip, asset, &unsure);
    clip.tracks.retain_mut(|t| {
        let name = &bones[t.bone].name;
        let to = match other(name) {
            Some(n) => match asset.bone_index.get(&n) { Some(&b) => b, None => { lost.push(name.clone()); return false; } },
            None => twin(t.bone),
        };
        if len(sub(flat(bones[t.bone].rest), bones[to].rest)) > 0.01 * size && !unsure.contains(&t.bone) { uneven.push(bones[to].name.clone()); }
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
    // The two sides of a paired glide are built as mirror images, across and all.
    if !clip.glides.is_empty() {
        let went = clip.glides.clone();
        for (k, g) in asset.layout.glides.iter().enumerate() {
            let to = bones[twin(asset.bone_index[&g.bone])].name.clone();
            let to = other(&g.bone).unwrap_or(to);
            match asset.layout.glides.iter().position(|o| o.bone == to) { Some(i) => { clip.glides[i] = went[k].clone(); for g in &mut clip.glides[i] { g.off[0] = -g.off[0]; g.turn[1] = -g.turn[1]; g.turn[2] = -g.turn[2]; } } None => lost.push(g.bone.clone()) }
        }
    }
    if let Some(rows) = clip.report["travel"].as_array_mut() {
        for r in rows { for k in [0, 3] { if let Some(x) = r[k].as_f64() { r[k] = json!(if x == 0. { 0. } else { -x }); } } }
    }
    let known = |s: &str| if let (None, Some(&b)) = (other(s), asset.bone_index.get(s)) { Some(bones[twin(b)].name.clone()) } else { other(s).filter(|n| asset.bone_index.contains_key(n) || asset.layout.limbs.iter().any(|l| l.0 == *n) || asset.shapes.iter().any(|x| x.name == *n)) };
    // Do not compare against an unchanged bone when its mirrored motion was dropped.
    for h in clip.report["holds"].as_array_mut().into_iter().flatten() {
        let unpaired = [h["by"].as_str(), h[crate::follow::SKIN]["to"].as_str()].into_iter().flatten()
            .any(|n| other(n).is_some_and(|partner| !asset.bone_index.contains_key(&partner)));
        if unpaired && !h[crate::follow::SKIN].is_null() { h[crate::follow::SKIN]["facingLost"] = json!("a facing bone has no mirror partner"); }
    }
    // A grip is in the axes of its bone. A place on the skin has no twin to be sure of.
    for own in clip.report["holds"].as_array_mut().into_iter().flatten().filter_map(|h| h.get_mut(crate::follow::SKIN)) {
        if let Some(p) = gb_core::json::v3(&own["grip"]) { own["grip"] = json!(flat(p)); }
        for p in own["aim"].as_array_mut().into_iter().flatten() { if let Some(at) = gb_core::json::v3(&p[1]) { p[1] = json!(flat(at)); } }
        if let Ok(mut q) = serde_json::from_value::<Quat>(own["facing"].clone()) {
            q[1] = -q[1]; q[2] = -q[2];
            own["facing"] = json!(q);
        }
        own["mirror"] = json!(own["mirror"] != true);
        if !j::arr(own, "path").is_empty() { own["lost"] = json!("it is on skin, in a clip that is a mirror image"); }
    }
    // `skin:PART` names a part of the skin.
    let skin = |s: &str| s.strip_prefix("skin:").and_then(other).filter(|n| asset.regions.contains(n)).map(|n| format!("skin:{n}"));
    swap(&mut clip.report, &|s| skin(s).or_else(|| known(s)));
    for (names, code, next) in [
        (told, "motion.mirrorAmbiguous", "More than one joint could stand opposite these, so they keep their own motion, turned the other way. Name the pairs with _L and _R."),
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

#[cfg(test)]
mod clock_tests {
    use super::source_clock;

    #[test]
    fn only_the_encoded_terminal_key_is_canonicalized() {
        for duration in [0.2, 0.7] {
            let middle = 0.1_f32;
            assert_eq!(source_clock(duration, &[0., middle, duration as f32]).unwrap(),
                [0., middle as f64, duration]);
        }
        assert_eq!(source_clock(1., &[0., 0.5]).unwrap(), [0., 0.5]);
        assert!(source_clock(0.2, &[0., 0.201]).is_err());
        assert!(source_clock(0.2, &[0., 0.2, 0.2]).is_err());
        assert!(source_clock(0.2, &[-0.0001, 0.2]).is_err());
        assert!(source_clock(0.2, &[0., f32::NAN, 0.2]).is_err());
    }
}

#[cfg(test)]
mod support_copy_tests {
    use super::*;

    fn source_report() -> Value {
        json!({"supportSchedule":{"groups":[["leg_L"],["leg_R"]],"touchdownPhases":[0.0,0.6],
            "phases":[0.0,0.4],"duty":0.45,"frequencyHz":2.0/3.0,"stride":1.0,
            "naturalFrequencyHz":1.2,"aerialIntervals":[[0.45,0.6]],"lowSupportIntervals":[[0.45,0.6]],
            "strideUnits":"grounded recipe units per cycle"},
            "schedule":{"speed":0.6,"wholeBody":true,"stability":{"froude":0.36,"dynamicThreshold":0.25,"margin":0.1}}})
    }
    fn close(a:f64,b:f64) { assert!((a-b).abs()<1e-10, "{a} != {b}"); }

    #[test]
    fn slower_support_copy_retains_timing_but_does_not_inherit_balance_claims() {
        let copy=Copy::read("slow",&json!({"copy":"source","speed":0.5})).unwrap();
        let mut report=source_report();
        copy.retime_support_report(&mut report,Some(1.5),None, |s|Some(s.into()));
        let g=&report["supportSchedule"];
        close(g["frequencyHz"].as_f64().unwrap(),1./3.);
        // Use actual resolved speed, not the source's requested stride 1.0.
        close(g["stride"].as_f64().unwrap(),0.9);
        close(g["duty"].as_f64().unwrap(),0.45);
        assert_eq!(g["touchdownPhases"],json!([0.,0.6]));
        assert_eq!(report["stabilityCriterion"],"slowSupportRegion");
        close(report["stabilityFroude"].as_f64().unwrap(),0.09);
        assert!(report.get("schedule").is_none()); // no stale predicted margin
        assert_eq!(report["sourceSupportSchedule"]["clip"],"source");
        assert_eq!(report["sourceSupportSchedule"]["schedule"]["stride"],1.0);
    }

    #[test]
    fn reverse_mirror_retimes_touchdowns_and_nested_reverse_restores_them() {
        let copy=Copy::read("back",&json!({"copy":"source","speed":-2.0,"mirror":true})).unwrap();
        let mut report=source_report();
        copy.retime_support_report(&mut report,Some(1.5),None,other);
        let g=&report["supportSchedule"];
        close(g["frequencyHz"].as_f64().unwrap(),1./0.75);
        assert_eq!(g["groups"],json!([["leg_R"],["leg_L"]]));
        close(g["touchdownPhases"][0].as_f64().unwrap(),0.55);
        close(g["touchdownPhases"][1].as_f64().unwrap(),0.95);
        assert_eq!(g["travelDirection"],"reverse");
        close(g["aerialIntervals"][0][0].as_f64().unwrap(),0.4);
        close(g["aerialIntervals"][0][1].as_f64().unwrap(),0.55);
        assert_eq!(report["stabilityCriterion"],"predictedCaptureRegion");
        close(report["stabilityFroude"].as_f64().unwrap(),1.44);
        let reverse=Copy::read("back_again",&json!({"copy":"back","speed":-0.5,"mirror":true})).unwrap();
        reverse.retime_support_report(&mut report,Some(0.75),None,other);
        let g=&report["supportSchedule"];
        assert_eq!(g["groups"],json!([["leg_L"],["leg_R"]]));
        assert_eq!(g["travelDirection"],"forward");
        close(g["touchdownPhases"][0].as_f64().unwrap(),0.);
        close(g["touchdownPhases"][1].as_f64().unwrap(),0.6);
        close(g["frequencyHz"].as_f64().unwrap(),1./1.5);
        close(report["stabilityFroude"].as_f64().unwrap(),0.36);
        assert_eq!(report["sourceSupportSchedule"]["clip"],"source");
    }

    #[test]
    fn drawn_timing_and_unpaired_mirror_keep_only_source_intent() {
        for spec in [
            json!({"copy":"source","timing":[[0,0],[0.4,0.2],[1.5,1.5]]}),
            json!({"copy":"source","timing":[[0,0.2],[0.5,0.7]]}),
            json!({"copy":"source","mirror":true})
        ] {
            let copy=Copy::read("changed",&spec).unwrap();
            let mut report=source_report();
            copy.retime_support_report(&mut report,Some(1.5),None, |_|None);
            assert!(report.get("supportSchedule").is_none());
            assert!(report.get("stabilityCriterion").is_none());
            assert!(report.get("schedule").is_none());
            assert!(report["sourceSupportSchedule"]["schedule"].is_object());
            assert!(report["supportTiming"].is_string());
        }
    }
}
