//! Plan the same clip selection used by the recorder, without sampling frames.
use crate::anim::{animator, record, AnimRig, Animator};
use anyhow::{bail, ensure, Context, Result};
use gb_core::{json as j, Recipe};
use gb_rig::Asset;
use serde_json::{json, Value};

pub struct Selection {
    pub name: String,
    pub custom: Option<Value>,
    pub fallback: bool,
    /// Another clip played over again instead of one of its own.
    pub copy: Option<crate::reuse::Copy>,
    pub report: Value,
}

fn pointer(name: &str) -> String {
    name.replace('~', "~0").replace('/', "~1")
}

struct Inputs<'a> {
    prefix: String,
    spec: &'a Value,
    read: serde_json::Map<String, Value>,
}
impl Inputs<'_> {
    fn take(&mut self, fields: &[&str]) {
        for &key in fields {
            if let Some(value) = self.spec.get(key) {
                self.read.insert(key.to_owned(), value.clone());
            }
        }
    }
    fn unused(&self, probe: &Animator, gait: bool) -> Vec<String> {
        let mut paths = vec![];
        if let Some(fields) = self.spec.as_object() {
            for (key, value) in fields {
                let path = format!("{}/{}", self.prefix, pointer(key));
                if !self.read.contains_key(key) {
                    paths.push(path);
                } else {
                    check_fields(probe, gait, key, value, &path, &mut paths);
                }
            }
        } else if !self.spec.is_null() {
            paths.push(self.prefix.clone());
        }
        paths.sort();
        paths
    }
}

// Mirror the nested controls accepted by gait_pose and
// Articulation::read. Track and fin-wave payloads have their own parsers.
fn check_fields(
    probe: &Animator,
    gait: bool,
    parent: &str,
    value: &Value,
    path: &str,
    unused: &mut Vec<String>,
) {
    if parent == "style" {
        crate::anim::rig::Style::default().read(value, |parts, ok| {
            let known_limb = parts.first() != Some(&"offsets")
                || parts.get(1).is_none_or(|key| {
                    probe.legs.iter().any(|&i| {
                        let limb = probe.limb(i);
                        limb.uid == *key || limb.key == *key
                    })
                });
            if !ok || !known_limb {
                let n = if known_limb { parts.len() } else { 2 };
                let mut full = path.to_owned();
                for part in &parts[..n] {
                    full.push('/');
                    full.push_str(&pointer(part));
                }
                unused.push(full);
            }
        });
        return;
    }
    let Some(fields) = value.as_object() else {
        return;
    };
    for (field, child) in fields {
        let next = format!("{path}/{}", pointer(field));
        let known = match parent {
            "offsets" => {
                child.is_number() && probe.legs.iter().any(|&si| probe.limb(si).key == *field)
            }
            "legs" => matches!(field.as_str(), "foreleg" | "hindleg"),
            "foreleg" | "hindleg" => matches!(
                field.as_str(),
                "girdleCycle"
                    | "bendLimits"
                    | "pasternEnd"
                    | "pasternCycle"
                    | "pasternFollow"
                    | "pasternBias"
                    | "lift"
                    | "foldEnd"
                    | "pastern"
                    | "curl"
                    | "reach"
                    | "reachStart"
                    | "reachPastern"
                    | "center"
            ),
            "pitch" | "flex" => matches!(field.as_str(), "phase" | "amp"),
            "bob" | "headNod" => {
                matches!(field.as_str(), "amp" | "phase" | "harmonic")
                    || (parent == "headNod" && field == "bias")
            }
            "breath" => matches!(field.as_str(), "period" | "lift" | "pitch"),
            "look" => matches!(field.as_str(), "yaw" | "pitch"),
            "tail" if gait => matches!(field.as_str(), "wag" | "lift" | "harmonic"),
            "tail" => matches!(field.as_str(), "wag" | "rate"),
            _ => return,
        };
        if !known {
            unused.push(next);
        } else if parent == "legs" {
            check_fields(probe, gait, field, child, &next, unused);
        }
    }
}

fn animator_schedule(probe: &Animator, base: &str) -> Value {
    if !matches!(base, "walk" | "run") || probe.legs.is_empty() {
        return Value::Null;
    }
    let walk = base == "walk";
    let duty = probe.duty_of(base);
    let speed = if walk {
        probe.walk_speed
    } else {
        probe.run_speed
    };
    let offset = |si: usize| {
        if walk {
            probe.st[si].walk_offset
        } else {
            probe.st[si].run_offset
        }
    };
    let (min_count, at) = (0..120)
        .map(|i| {
            let phase = i as f64 / 120.;
            (
                probe
                    .legs
                    .iter()
                    .filter(|&&si| (phase + offset(si)).rem_euclid(1.) < duty)
                    .count(),
                i,
            )
        })
        .min()
        .unwrap();
    let limiting = probe
        .legs
        .iter()
        .min_by(|&&a, &&b| probe.st[a].reach.total_cmp(&probe.st[b].reach))
        .map(|&si| &probe.limb(si).key);
    let mut schedule = json!({"speed":speed,"stride":speed*duty/probe.freq(base),
        "minimumSupportCount":min_count,"minimumSupportPhase":at as f64/120.,
        "unsupportedWalk":walk && probe.legs.len()>=3 && min_count==0, "wholeBody":false,
        "frequencyHz":probe.freq(base),"duty":duty,
        "supports":probe.legs.iter().map(|&si|json!({"limb":probe.limb(si).key,
            "length":probe.st[si].length,"offset":offset(si)})).collect::<Vec<_>>()});
    if let Some(plan) = probe.walk_plan.as_ref().filter(|_| walk) {
        schedule = plan.to_json();
    }
    schedule["shortestReach"] = json!(limiting);
    schedule["massCenter"] = probe.rig.mass.to_json();
    schedule["units"] = json!("grounded recipe units");
    schedule
}

/// An explicit command selection overrides the recipe. Otherwise export the
/// include list, or just the clip names the recipe actually declares. A rig
/// with no selected or declared clips exports without animations.
pub fn selected_names(recipe: &Recipe, only: Option<&[String]>) -> Result<Vec<String>> {
    let motion = recipe.get("motion");
    if let Some(names) = only {
        Ok(names.to_vec())
    } else if let Some(names) = motion.get("include") {
        serde_json::from_value(names.clone()).context("motion.include: expected an array of clip names")
    } else {
        Ok(motion["clips"].as_object().into_iter().flatten().map(|(name, _)| name.clone()).collect())
    }
}

pub fn select(
    asset: &Asset,
    recipe: &Recipe,
    only: Option<&[String]>,
    strict: bool,
) -> Result<(AnimRig, Vec<Selection>)> {
    let rig = AnimRig::from_asset(asset, recipe)?;
    let probe = Animator::new(rig.clone());
    let motion = recipe.get("motion");
    let specs = &motion["clips"];
    let names = selected_names(recipe, only)?;
    let mut selections = vec![];
    let fps = j::f_or(motion, "fps", 30.);
    ensure!(
        fps.is_finite() && fps > 0.,
        "motion.fps: expected a positive sampling rate"
    );
    let parents: Vec<_> = asset.bones.iter().map(|b| b.parent).collect();
    let fallback_specs = super::quadruped::clip_specs(recipe);
    let mut heading_cache: Option<Result<Option<f64>>> = None;
    for name in names {
        let raw = &specs[&name];
        if raw.get("copy").is_some() {
            crate::reuse::check_chain(recipe, &name)?;
            let source = crate::reuse::source(raw).map(str::to_owned);
            let from = match &source { Some(s) => select(asset, recipe, Some(std::slice::from_ref(s)), strict).with_context(|| format!("motion.clips.{name}.copy"))?.1.remove(0), None => bail!("motion.clips.{name}.copy: expected the name of a clip") };
            // Some clips only know their length once they are recorded.
            let lasts = from.report["duration"].as_f64();
            let copy = crate::reuse::Copy::read(&name, raw)?;
            let mut report = from.report;
            for k in ["ops", "controls", "defaults", "selectedFields", "unused"] { report.as_object_mut().unwrap().shift_remove(k); }
            // Footing and balance over time hold only at the source's own pace.
            if lasts.is_none_or(|t| (copy.duration(t) - t).abs() > 1e-9) { report.as_object_mut().unwrap().shift_remove("schedule"); }
            report["name"] = json!(name);
            report["reason"] = json!(format!("copy of {}", copy.of));
            report["duration"] = json!(lasts.map(|t| copy.duration(t)));
            report["source"] = json!(format!("/motion/clips/{}", pointer(&name)));
            selections.push(Selection { name, custom: None, fallback: false, copy: Some(copy), report });
            continue;
        }
        let route = crate::capability::route(&probe, recipe, &name, raw)?;
        let fallback = route.engine == "quadruped";
        let generated = route.reason == "native curl";
        let custom = route.spec.is_some() || generated;
        let source = if fallback && name == "gallop" && specs.get("gallop").is_none() {
            "run"
        } else {
            &name
        };
        let generated_spec;
        let spec = if generated {
            generated_spec = crate::native::curl_spec(asset, recipe)?;
            &generated_spec
        } else if let Some(compiled) = &route.spec {
            compiled
        } else {
            &specs[source]
        };
        let mut inputs = Inputs {
            prefix: format!("/motion/clips/{}", pointer(source)),
            spec,
            read: Default::default(),
        };
        if fallback {
            inputs.take(&["type", "tail"]);
            let resolved = &fallback_specs;
            match resolved[&name]["type"].as_str() {
                Some("gait") => inputs.take(&[
                    "period", "stride", "duty", "lift", "drop", "legs", "offsets", "bob", "roll",
                    "yaw", "headNod", "pitch", "flex",
                ]),
                Some("sniff") => inputs.take(&[
                    "duration",
                    "dips",
                    "lower",
                    "trunkPitch",
                    "chestPitch",
                    "headPitch",
                    "sniffAmp",
                    "sniffRate",
                    "noseHeight",
                    "maxNeck",
                ]),
                Some("idle") => inputs.take(&["duration", "breath", "sway", "look"]),
                _ => {}
            }
        } else if custom {
            inputs.take(&["style", "overlay", "finWave", "ops", "ground", "drift"]);
            if spec.get("base").is_some() {
                inputs.take(&["base", "tracks"]); // keep conflicting tracks for the recorder's validation
            } else {
                inputs.take(&["tracks", "from", "length", "loop", "rootMotion"]);
            }
        }
        let reason = route.reason;
        let base = j::s(spec, "base").unwrap_or(&name);
        let tracks = custom && spec.get("base").is_none();
        let styled;
        let active = if custom {
            let mut resolved = rig.clone();
            resolved.style = resolved.style.with(&spec["style"]);
            if tracks && record::underlay(spec, &name)? == "rest" { resolved.style.whole_body = Some(false); }
            styled = Animator::new(resolved);
            &styled
        } else {
            &probe
        };
        let underlay = if tracks {
            let from = record::underlay(spec, &name)?;
            ensure!(matches!(from, "rest" | "idle") || active.can_play(from),
                "motion.clips.{name}.from: {from} is not available for this rig; use rest or idle");
            Some(from)
        } else { None };
        let (last, ops_report) = if custom {
            record::validate_tracks(&rig, &parents, &name, spec)?
        } else {
            (0., Value::Null)
        };
        ensure!(
            fallback || tracks || active.can_play(base),
            "motion.unavailable: {name} needs base clip {base:?}"
        );
        let resolved = fallback_specs.get(&name);
        let gait = fallback && resolved.is_some_and(|v| v["type"] == "gait");
        let mut unused = inputs.unused(active, gait);
        if !fallback {
            check_fields(
                active,
                false,
                "style",
                &motion["style"],
                "/motion/style",
                &mut unused,
            );
            if base == "walk"
                && !tracks
                && motion.get("walkSpeed").is_some()
                && (active.legs.is_empty() || rig.requested_walk_speed.is_none())
            {
                unused.push("/motion/walkSpeed".into());
            }
        }
        if generated && !raw.is_null() {
            unused.extend(
                raw.as_object()
                    .into_iter()
                    .flatten()
                    .map(|(k, _)| format!("{}/{}", inputs.prefix, pointer(k))),
            );
        }
        unused.sort();
        unused.dedup();
        ensure!(
            !strict || unused.is_empty(),
            "motion.unused: {} ({reason})",
            unused.join(", ")
        );
        let mut schedule = Value::Null;
        let mut defaults = vec![];
        if reason == "styled stock animator" { defaults.push("base".to_owned()); }
        let duration = if fallback {
            let v = &fallback_specs[&name];
            defaults.extend(
                v.as_object()
                    .into_iter()
                    .flatten()
                    .filter(|(k, _)| spec.get(*k).is_none())
                    .map(|(k, _)| k.clone()),
            );
            if gait {
                let period = j::f(v, "period", 0.6);
                let duty = j::f(v, "duty", 0.6);
                let stride = j::f(v, "stride", 0.5);
                ensure!(
                    period > 0. && duty > 0. && duty < 1.,
                    "motion.invalidGait: {name} needs period > 0 and duty between 0 and 1"
                );
                let rate = fps
                    * (super::quadruped::MIN_CYCLE_KEYS / (period * fps))
                        .ceil()
                        .max(1.);
                schedule = json!({"period":period,"frequencyHz":1./period,"speed":stride/(duty*period),
                    "stride":stride,"duty":duty,"offsets":v["offsets"],"samplingHz":rate,"units":"grounded recipe units"});
                Some((period * rate).round().max(2.) / rate)
            } else {
                let duration = match j::s(v, "type") {
                    Some("idle") => j::f(v, "duration", 4.),
                    Some("sniff") => {
                        ensure!(
                            v["dips"].as_array().is_some_and(|rows| !rows.is_empty()
                                && rows.iter().all(|row| row
                                    .as_array()
                                    .is_some_and(|r| r.len() >= 2
                                        && r[0].is_number()
                                        && r[1].is_number()))),
                            "motion.invalidDips: {name} needs [start,end] intervals"
                        );
                        j::f(v, "duration", 3.6)
                    }
                    _ => anyhow::bail!("motion.unknownType: {name}"),
                };
                Some((duration * fps).round().max(2.) / fps)
            }
        } else if tracks {
            if spec.get("length").is_none() {
                defaults.push("length".to_owned());
            }
            Some(j::f(spec, "length", last.max(0.1)))
        } else if base == "idle" {
            Some(animator::IDLE_LOOP)
        } else if animator::GROUND_CLIPS.contains(&base) || animator::is_free(base) {
            ensure!(
                active.rig.style.frequency > 0.,
                "motion.frequency: {name} needs positive frequency"
            );
            schedule = animator_schedule(active, base);
            if let Some(freq) = schedule["frequencyHz"].as_f64() {
                Some(1. / freq)
            } else {
                let mut preview = Animator::new(active.rig.clone());
                preview.play(base);
                Some(preview.cycle_length())
            }
        } else {
            animator::actions().get(base).map(|action| action.length)
        };
        if let Some(seconds) = duration {
            ensure!(
                seconds.is_finite() && seconds > 0.,
                "motion.clips.{name}.length: expected positive duration"
            );
            ensure!(seconds*fps*rig.names.len() as f64 <= 8_000_000., "motion.clips.{name}: more than 8 million bone samples; check key times, chain delay, length and fps");
        }
        let mut diagnostics:Vec<_> = route.diagnostics.clone();
        // An explicit gait stride is converted to requested walk speed with a
        // fixed rate. Style stride no longer sets that travel, but still
        // feeds runSpeed (e.g. speed-responsive hinges), so it is not unused.
        if route.gait.as_ref().and_then(|g| j::fo(g, "stride")).is_some() {
            let path = if j::fo(&raw["style"], "stride").is_some() {
                Some(format!("{}/style/stride", inputs.prefix))
            } else if j::fo(&motion["style"], "stride").is_some() {
                Some("/motion/style/stride".to_owned())
            } else { None };
            if let Some(path) = path {
                diagnostics.push(json!({"code":"motion.gaitOverridesStyle","severity":"info","id":name,"path":path,
                    "message":"gait.stride sets the requested distance per cycle; style.stride does not set this gait's travel, but may still affect run-speed-dependent motion.",
                    "next":"Change gait.stride to adjust travel. Keep style.stride if its dependent motion is intended."}));
            }
        }
        // A trunk that turns is planned facing +Z and turned back, when its
        // layout allows; the warning stays only when it does not.
        let heading = if diagnostics.iter().any(|d| d["code"] == "motion.trunkHeading") { heading_cache.get_or_insert_with(|| crate::heading::planned(asset, recipe)).as_ref().map_err(|e| e.to_string()).copied() } else { Ok(None) };
        for d in diagnostics.iter_mut().filter(|d| d["code"] == "motion.trunkHeading") {
            match &heading {
                Ok(Some(yaw)) => {
                    d["severity"] = json!("info");
                    d["yawDeg"] = json!((*yaw * 10.).round() / 10.);
                    d["next"] = json!("Footprints and ground travel are planned along the trunk's heading: the clip is baked facing +Z, then turned about the vertical axis. Root motion and the audit follow the same heading.");
                }
                Err(e) => d["next"] = json!(format!("The walk solver plans along +Z and this trunk cannot be turned to face it: {e}")),
                Ok(None) => {}
            }
        }
        diagnostics.extend(unused.iter().map(|path|json!({"code":"motion.unused","severity":"warning","path":path,
            "next":"Remove this field or use a supported base clip with style or overlay controls."})));
        if schedule["unsupportedWalk"] == true {
            let limb = schedule
                .get("limitingLimb")
                .unwrap_or(&schedule["shortestReach"]);
            ensure!(!strict, "motion.infeasible: {name}, limiting limb {limb}");
            diagnostics.push(json!({"code":"motion.infeasible","severity":"warning","id":limb,"path":inputs.prefix,
                "next":"Reduce walk speed or revise support placement and stance offsets."}));
        }
        let mut controls = serde_json::Map::new();
        if !fallback && !tracks && matches!(base, "walk" | "run") {
            let style = &active.rig.style;
            for (key, value) in [
                ("frequency", style.frequency),
                ("stride", style.stride),
                ("lift", style.lift),
                ("settle", style.settle),
                ("bob", style.bob),
            ] {
                let local = custom.then(|| j::fo(&spec["style"], key)).flatten();
                let inherited = j::fo(&motion["style"], key);
                let source = if local.is_some() {
                    format!("{}/style/{key}", inputs.prefix)
                } else if inherited.is_some() {
                    format!("/motion/style/{key}")
                } else {
                    "default".into()
                };
                controls.insert(
                    key.into(),
                    json!({"source":source,"value":value,
                    "overrides":local.and(inherited)}),
                );
            }
            let duty = if base == "walk" {
                style.duty_walk
            } else {
                style.duty_run
            };
            let effective = schedule["duty"].as_f64();
            controls.insert(
                "duty".into(),
                json!({"authored":duty,"value":effective,
                "clamped":duty.is_some() && duty!=effective && effective.is_some()}),
            );
            if base == "walk" && active.walk_plan.is_some() {
                controls.insert(
                    "walkSpeed".into(),
                    json!({"authored":style.speed.or(rig.requested_walk_speed),
                    "value":schedule["speed"],"clamped":schedule["speedReduced"]}),
                );
            } else if let Some(speed) = style.speed.or(rig.requested_walk_speed).filter(|_| base == "walk") {
                controls.insert("walkSpeed".into(), json!({"authored":speed,"value":active.walk_speed,
                    "clamped":active.walk_limit.is_some(),"limit":active.walk_limit}));
                if let Some(limit) = &active.walk_limit {
                    diagnostics.push(json!({"code":"motion.speedLimited","severity":"warning",
                        "path":if style.speed.is_some() { format!("{}/style/speed", inputs.prefix) } else { "/motion/walkSpeed".into() },
                        "message":format!("the walk goes {:.3} a second, not {speed}, held back by {limit}", active.walk_speed),
                        "next":if style.paced { "Raise style.frequency, use a run, or ask for less." } else { "Set a higher style.frequency, use a run, or ask for less." }}));
                }
            }
        }
        let mut report = json!({"schedule":schedule,"controls":controls,"engine":if fallback{"quadruped"}else{"animator"},"reason":reason,
            "name":name,"fps":fps,"fpsDefaulted":j::fo(motion,"fps").is_none_or(|x|x==0.),
            "base":base,"duration":duration,"defaults":defaults,"source":inputs.prefix,"gait":route.gait,"ops":ops_report,
            "selectedFields":inputs.read.keys().collect::<Vec<_>>(),"unused":unused,
            "diagnostics":diagnostics});
        if let Some(from) = underlay {
            report["underlay"] = json!(from);
            if from == "rest" {
                report["base"] = json!("rest");
                report["supportIntent"] = json!("explicit");
                if spec.get("rootMotion").is_some() { report["authoredRootMotion"] = json!(true); }
            }
        }
        if custom {
            let continuous = record::continuous_tracks(spec);
            if !continuous.is_empty() { report["continuousTracks"] = json!(continuous); }
        }
        selections.push(Selection {
            name,
            custom: custom.then(|| Value::Object(inputs.read)),
            fallback,
            copy: None,
            report,
        });
    }
    Ok((rig, selections))
}

/// The capability report and the per-clip decisions, as `motion plan` prints them.
pub fn plan(asset: &Asset, recipe: &Recipe, only: Option<&[String]>, strict: bool) -> Result<Value> {
    let (rig, selections) = select(asset, recipe, only, strict)?;
    let probe = Animator::new(rig);
    Ok(json!({"capability": crate::capability::discover(&probe, recipe),
        "clips": selections.into_iter().map(|s| s.report).collect::<Vec<_>>()}))
}

/// Ambiguous track writes in every authored clip, as findings with the
/// chain, bone, ops and interval (in the clip's time unit).
pub fn conflicts(asset: &Asset, recipe: &Recipe) -> Result<Vec<Value>> {
    let rig = AnimRig::from_asset(asset, recipe)?;
    let parents: Vec<_> = asset.bones.iter().map(|b| b.parent).collect();
    let mut out = vec![];
    for (name, spec) in recipe.get("motion")["clips"].as_object().into_iter().flatten() {
        if spec.get("ops").is_none() {
            continue;
        }
        let phase = spec.get("base").is_some();
        let length = if phase { 1. } else { j::f(spec, "length", 1.) };
        if let Some(c) = crate::anim::ops::compile(&rig, &parents, name, spec, phase, length, false)? {
            for mut f in c.conflicts {
                f["kind"] = json!("conflict");
                f["clip"] = json!(name);
                out.push(f);
            }
        }
    }
    Ok(out)
}
