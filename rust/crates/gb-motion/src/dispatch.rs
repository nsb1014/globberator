//! Plan the same clip selection used by the recorder, without sampling frames.
use crate::anim::{record, AnimRig, Animator};
use anyhow::{bail, ensure, Context, Result};
use gb_core::{json as j, Recipe};
use gb_rig::Asset;
use serde_json::{json, Value};

pub struct Selection {
    pub name: String,
    pub custom: Option<Value>,
    /// Another clip played over again instead of one of its own.
    pub copy: Option<crate::reuse::Copy>,
    pub blend: Option<crate::graded::Blend>,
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
    fn unused(&self, probe: &Animator) -> Vec<String> {
        let mut paths = vec![];
        if let Some(fields) = self.spec.as_object() {
            for (key, value) in fields {
                let path = format!("{}/{}", self.prefix, pointer(key));
                if !self.read.contains_key(key) {
                    paths.push(path);
                } else {
                    check_fields(probe, key, value, &path, &mut paths);
                }
            }
        } else if !self.spec.is_null() {
            paths.push(self.prefix.clone());
        }
        paths.sort();
        paths
    }
}

// Style is checked here; tracks, gait and typed operations have their own parsers.
fn check_fields(
    probe: &Animator,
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

/// The recipe grammar is checked even in non-strict previews, including
/// declarations not selected this time. No route may turn a name into motion.
pub(crate) fn validate_spec(name: &str, raw: &Value) -> Result<()> {
    let at = format!("motion.clips.{name}");
    let fields = raw.as_object().with_context(|| format!("motion.unavailable: {at} must be an authored clip object (tracks, ops, rootMotion, supportSchedule, copy or blend)"))?;
    for key in ["base","gait","finWave","type","tail","period","stride","duty","lift","drop","legs","offsets","bob","roll","yaw","headNod","pitch","flex",
        "duration","dips","lower","trunkPitch","chestPitch","headPitch","sniffAmp","sniffRate","noseHeight","maxNeck","breath","sway","look"] {
        ensure!(!fields.contains_key(key), "motion.legacyControls: {at}.{key} is retired. Author tracks, ops, or an explicit supportSchedule");
    }
    if let Some(from) = fields.get("from") {
        ensure!(from == "rest", "{at}.from: only rest is supported; author the complete motion");
    }
    if raw.get("blend").is_some() { return Ok(()); }
    ensure!(raw.get("weight").is_none() && raw.get("phasePairs").is_none(),"{at}: weight and phasePairs belong to a blend declaration");
    if raw.get("copy").is_some() {
        crate::reuse::Copy::read(name, raw)?;
        return Ok(());
    }
    ensure!(crate::capability::authored(raw), "motion.unavailable: {at} has no authored motion. Give tracks ({{}} for stillness), ops, rootMotion or supportSchedule");
    if let Some(length)=raw.get("length") { ensure!(length.as_f64().is_some_and(|x|x.is_finite()&&x>0.), "{at}.length: expected positive seconds"); }
    if let Some(looped)=raw.get("loop") { ensure!(looped.is_boolean(), "{at}.loop: expected true or false"); }
    if let Some(tracks)=raw.get("tracks") { ensure!(tracks.is_object(), "{at}.tracks: expected an object"); }
    if let Some(schedule) = raw.get("supportSchedule") {
        let fields = schedule.as_object().with_context(|| format!("{at}.supportSchedule: expected an object"))?;
        ensure!(schedule["groups"].is_array(), "{at}.supportSchedule.groups: explicitly list arrays of support keys");
        for key in ["touchdownPhases", "duty", "stride"] { ensure!(fields.contains_key(key), "{at}.supportSchedule.{key}: explicitly declare this value"); }
        ensure!(fields.contains_key("frequencyHz") != fields.contains_key("period"), "{at}.supportSchedule: give frequencyHz or period, not both");
        for key in ["from","tracks","rootMotion","length","loop"] {
            ensure!(raw.get(key).is_none(), "{at}.{key}: supportSchedule specifies the looping timing and travel; use phase overlay, or author direct tracks instead");
        }
    } else {
        for key in ["style","overlay"] {
            ensure!(!fields.contains_key(key), "{at}.{key}: not a direct rest track; use tracks in seconds or a supportSchedule");
        }
    }
    Ok(())
}

/// An explicit command selection overrides the recipe. Otherwise export the
/// include list, or just the clip names the recipe actually declares. A rig
/// with no selected or declared clips exports without animations.
pub fn selected_names(recipe: &Recipe, only: Option<&[String]>) -> Result<Vec<String>> {
    let motion = recipe.get("motion");
    ensure!(motion["clips"].is_null() || motion["clips"].is_object(), "motion.clips: expected an object of declared clips");
    for key in ["locomotion", "bell", "gait"] {
        ensure!(motion.get(key).is_none(), "motion.legacyControls: motion.{key} is retired; author movement per clip");
    }
    crate::environment::Environment::all(recipe)?;
    for (name, raw) in motion["clips"].as_object().into_iter().flatten() {
        validate_spec(name, raw)?;
        if raw.get("blend").is_some() { crate::graded::Blend::read(recipe,name,raw)?; }
        crate::reuse::check_chain(recipe, name)?;
    }
    let names:Vec<String>=if let Some(names)=only {names.to_vec()}
    else if let Some(names)=motion.get("include") {
        serde_json::from_value(names.clone()).context("motion.include: expected an array of clip names")?
    } else { motion["clips"].as_object().into_iter().flatten().map(|(name,_)|name.clone()).collect() };
    for name in &names {
        ensure!(motion["clips"].get(name).is_some(), "motion.unavailable: no declared clip {name:?}; author motion.clips.{name} first");
        crate::reuse::check_chain(recipe, name)?;
    }
    Ok(names)
}

pub fn select(
    asset: &Asset,
    recipe: &Recipe,
    only: Option<&[String]>,
    strict: bool,
) -> Result<(AnimRig, Vec<Selection>)> {
    let rig=AnimRig::from_asset(asset,recipe)?;
    select_rig(asset,recipe,only,strict,rig)
}
pub(crate) fn select_with_table(asset:&Asset,recipe:&Recipe,only:Option<&[String]>,strict:bool,table:&gb_rig::joint_limits::JointTable)->Result<(AnimRig,Vec<Selection>)>{
    let rig=AnimRig::from_asset_with_table(asset,recipe,table.clone())?;
    select_rig(asset,recipe,only,strict,rig)
}
fn select_rig(asset:&Asset,recipe:&Recipe,only:Option<&[String]>,strict:bool,rig:AnimRig)->Result<(AnimRig,Vec<Selection>)>{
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
    let mut heading_cache: Option<Result<Option<f64>>> = None;
    for name in names {
        let raw = &specs[&name];
        if raw.get("blend").is_some() {
            let blend=crate::graded::Blend::read(recipe,&name,raw)?;
            let a=select_with_table(asset,recipe,Some(std::slice::from_ref(&blend.sources[0])),strict,&rig.joint_intents)?.1.remove(0).report;
            let b=select_with_table(asset,recipe,Some(std::slice::from_ref(&blend.sources[1])),strict,&rig.joint_intents)?.1.remove(0).report;
            let report=blend.plan(&name,recipe,[a,b],fps)?;
            selections.push(Selection { name, custom:None, copy:None, blend:Some(blend), report });
            continue;
        }
        if raw.get("copy").is_some() {
            crate::reuse::check_chain(recipe, &name)?;
            let source = crate::reuse::source(raw).map(str::to_owned);
            let from = match &source { Some(s) => select_with_table(asset,recipe,Some(std::slice::from_ref(s)),strict,&rig.joint_intents).with_context(|| format!("motion.clips.{name}.copy"))?.1.remove(0), None => bail!("motion.clips.{name}.copy: expected the name of a clip") };
            // Some clips only know their length once they are recorded.
            let lasts = from.report["duration"].as_f64();
            let copy = crate::reuse::Copy::read(&name, raw)?;
            let mut report = from.report;
            for k in ["ops", "controls", "defaults", "selectedFields", "unused"] { report.as_object_mut().unwrap().shift_remove(k); }
            copy.retime_support_schedule(asset,&mut report,lasts,None);
            report["name"] = json!(name);
            report["reason"] = json!(format!("copy of {}", copy.of));
            report["duration"] = json!(lasts.map(|t| copy.duration(t)));
            report["source"] = json!(format!("/motion/clips/{}", pointer(&name)));
            selections.push(Selection { name, custom: None, copy: Some(copy), blend:None, report });
            continue;
        }
        let route = crate::capability::route(&probe, recipe, &name, raw)?;
        let spec = route.spec.as_ref().context("authored route has no spec")?;
        let mut inputs = Inputs {
            prefix: format!("/motion/clips/{}", pointer(&name)),
            spec,
            read: Default::default(),
        };
        let tracks = spec.get("base").is_none();
        let base = if tracks { "rest" } else { "walk" };
        inputs.take(&["ops", "ground", "drift", "scene"]);
        if tracks { inputs.take(&["tracks", "from", "length", "loop", "rootMotion"]); }
        else { inputs.take(&["style", "overlay", "base"]); }
        let reason = route.reason;
        let mut resolved = rig.clone();
        resolved.style = resolved.style.with(&spec["style"]);
        if tracks { resolved.style.whole_body = Some(false); }
        let styled = Animator::new(resolved);
        let active = &styled;
        let underlay = if tracks { Some(record::underlay(spec, &name)?) } else { None };
        let (last, ops_report) = record::validate_tracks(&rig, &parents, &name, spec)?;
        ensure!(tracks || !active.legs.is_empty(), "motion.unavailable: {name} needs resolved supports");
        let mut unused = inputs.unused(active);
        check_fields(active,"style",&motion["style"],"/motion/style",&mut unused);
        if base == "walk" && !tracks && motion.get("walkSpeed").is_some()
            && (active.legs.is_empty() || rig.requested_walk_speed.is_none()) {
            unused.push("/motion/walkSpeed".into());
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
        let duration = if tracks {
            if spec.get("length").is_none() {
                defaults.push("length".to_owned());
            }
            Some(j::f(spec, "length", last.max(0.1)))
        } else {
            ensure!(active.rig.style.frequency > 0., "motion.frequency: {name} needs positive frequency");
            schedule = animator_schedule(active, "walk");
            Some(1. / schedule["frequencyHz"].as_f64().context("support planner has no frequency")?)
        };
        if let Some(seconds) = duration {
            ensure!(
                seconds.is_finite() && seconds > 0.,
                "motion.clips.{name}.length: expected positive duration"
            );
            ensure!(seconds*fps*rig.names.len() as f64 <= 8_000_000., "motion.clips.{name}: more than 8 million bone samples; check key times, chain delay, length and fps");
        }
        let mut diagnostics:Vec<_> = route.diagnostics.clone();
        // Explicit schedule stride and rate own the requested travel.
        if route.support_schedule.as_ref().and_then(|g| j::fo(g, "stride")).is_some() {
            let path = if j::fo(&raw["style"], "stride").is_some() {
                Some(format!("{}/style/stride", inputs.prefix))
            } else if j::fo(&motion["style"], "stride").is_some() {
                Some("/motion/style/stride".to_owned())
            } else { None };
            if let Some(path) = path {
                diagnostics.push(json!({"code":"motion.supportScheduleOverridesStyle","severity":"info","id":name,"path":path,
                    "message":"supportSchedule.stride sets the requested distance per cycle; style.stride is ignored for this support schedule.",
                    "next":"Change supportSchedule.stride to adjust travel; remove the redundant style.stride."}));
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
            "next":"Remove this field or author a direct track or explicit supportSchedule."})));
        if schedule["unsupportedWalk"] == true {
            let limb = schedule
                .get("limitingLimb")
                .unwrap_or(&schedule["shortestReach"]);
            ensure!(!strict, "motion.infeasible: {name}, limiting limb {limb}");
            diagnostics.push(json!({"code":"motion.infeasible","severity":"warning","id":limb,"path":inputs.prefix,
                "next":"Reduce walk speed or revise support placement and stance offsets."}));
        }
        let mut controls = serde_json::Map::new();
        if !tracks && matches!(base, "walk" | "run") {
            let style = &active.rig.style;
            for (key, value) in [
                ("frequency", style.frequency),
                ("stride", style.stride),
                ("lift", style.lift),
                ("settle", style.settle),
                ("bob", style.bob),
            ] {
                let local = j::fo(&spec["style"], key);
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
        let mut report = json!({"schedule":schedule,"controls":controls,"engine":route.engine,"reason":reason,
            "name":name,"fps":fps,"fpsDefaulted":j::fo(motion,"fps").is_none_or(|x|x==0.),
            "base":if tracks {"rest"} else {"supportSchedule"},"duration":duration,"defaults":defaults,"source":inputs.prefix,"supportSchedule":route.support_schedule,"ops":ops_report,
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
        let continuous = record::continuous_tracks(spec);
        if !continuous.is_empty() { report["continuousTracks"] = json!(continuous); }
        selections.push(Selection {
            name,
            custom: Some(Value::Object(inputs.read)),
            copy: None,
            blend: None,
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
    selected_names(recipe, None)?;
    let rig = AnimRig::from_asset(asset, recipe)?;
    let parents: Vec<_> = asset.bones.iter().map(|b| b.parent).collect();
    let mut out = vec![];
    for (name, spec) in recipe.get("motion")["clips"].as_object().into_iter().flatten() {
        if spec.get("ops").is_none() {
            continue;
        }
        let phase = spec.get("supportSchedule").is_some();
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

#[cfg(test)]
mod authored_selection_tests {
    use super::*;
    fn recipe(motion: Value) -> Recipe { Recipe(json!({"motion":motion})) }

    #[test]
    fn names_select_only_declared_motion() {
        let bare = recipe(json!({}));
        assert!(selected_names(&bare,None).unwrap().is_empty());
        assert!(selected_names(&bare,Some(&["walk".into()])).is_err());
        let made = recipe(json!({"clips":{"walk":{"tracks":{}},"custom":{"ops":[]}}}));
        assert_eq!(selected_names(&made,Some(&["walk".into()])).unwrap(),["walk"]);
        assert_eq!(selected_names(&made,Some(&["custom".into()])).unwrap(),["custom"]);
        assert!(selected_names(&made,Some(&["swim".into()])).is_err());
    }

    #[test]
    fn a_retired_or_incomplete_declaration_cannot_hide_behind_selection() {
        for bad in [
            json!({"base":"walk"}), json!({"style":{"frequency":2}}),
            json!({"tracks":{},"from":"idle"}), json!({"gait":{"groups":"alternating"}}),
            json!({"supportSchedule":{"groups":"tripod","duty":0.6,"stride":0.2,"period":1,"touchdownPhases":[0,0.5]}}),
            json!({"supportSchedule":{"groups":[["left"],["right"]],"duty":0.6,"stride":0.2,"period":1}}),
            json!({"copy":"undeclared"}), json!({"copy":"bad"})] {
            let r = recipe(json!({"include":["good"],"clips":{"good":{"tracks":{}},"bad":bad}}));
            assert!(selected_names(&r,None).is_err(), "{bad}");
        }
        let complete = recipe(json!({"clips":{"stride":{"supportSchedule":{"groups":[["support_a"],["support_b"]],
            "duty":0.6,"stride":0.2,"period":1,"touchdownPhases":[0,0.5]}}}}));
        assert_eq!(selected_names(&complete,None).unwrap(), ["stride"]);
    }
}
