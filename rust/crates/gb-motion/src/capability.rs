//! What a rig can do, read from its resolved supports, chains, contacts,
//! symmetry, joint limits and axes, and the one routing decision that
//! `motion plan`, animation discovery and baking all consume.
//!
//! No role-based legacy animation fallback: unsupported actions need explicit
//! generic schedules or direct tracks.
use crate::anim::Animator;
use anyhow::{bail, ensure, Context, Result};
use gb_core::{json as j, Recipe};
use serde_json::{json, Map, Value};

/// The decision for one clip name.
pub struct Route {
    /// The animator route; errors report unavailable actions.
    pub engine: &'static str,
    pub reason: &'static str,
    /// Authored spec or explicit support timing compiled into internal planner controls.
    pub spec: Option<Value>,
    /// Resolved support groups, phases, duty, timing and clamps.
    pub support_schedule: Option<Value>,
    pub diagnostics: Vec<Value>,
}

/// Explicit clip-authoring fields. An arbitrary name is not an action.
pub fn authored(spec: &Value) -> bool {
    ["tracks", "supportSchedule", "ops", "copy", "blend", "drift", "rootMotion"].iter().any(|k| spec.get(*k).is_some())
}

fn side_name(side: f64) -> &'static str {
    if side > 0. {
        "L"
    } else if side < 0. {
        "R"
    } else {
        "C"
    }
}

/// Support pairs from tail to head (rest hip position along travel): limbs
/// sharing a uid, each sorted left first.
pub fn pairs(an: &Animator) -> Vec<Vec<usize>> {
    let mut groups: Vec<(String, Vec<usize>)> = vec![];
    for &si in &an.legs {
        let uid = an.limb(si).uid.clone();
        match groups.iter_mut().find(|g| g.0 == uid) {
            Some(g) => g.1.push(si),
            None => groups.push((uid, vec![si])),
        }
    }
    groups.sort_by(|a, b| an.st[a.1[0]].rest_j[0][2].total_cmp(&an.st[b.1[0]].rest_j[0][2]));
    groups
        .into_iter()
        .map(|(_, mut m)| {
            m.sort_by(|a, b| an.st[*b].side.total_cmp(&an.st[*a].side));
            m
        })
        .collect()
}

/// The rig's capabilities as reported by `motion plan`.
pub fn discover(an: &Animator, recipe: &Recipe) -> Value {
    let rig = &an.rig;
    let support: Vec<&str> = an.legs.iter().map(|&si| an.limb(si).key.as_str()).collect();
    let chains: Vec<Value> = rig
        .limbs
        .iter()
        .map(|l| {
            let bones: Vec<&str> = l.bones.iter().map(|&b| rig.names[b].as_str()).collect();
            let mirror = rig
                .limbs
                .iter()
                .find(|o| o.uid == l.uid && o.key != l.key && o.side == -l.side)
                .map(|o| o.key.clone());
            json!({"key":l.key,"uid":l.uid,"role":l.role,"side":side_name(l.side),"bones":bones,
                "effector":bones.last(),"support":support.contains(&l.key.as_str()),
                "contacts":l.contacts.as_ref().map(|_| {
                    // An authored support lists the points its tip joint declares.
                    let mut names = vec!["heel".to_owned(), "sole".to_owned(), "toe".to_owned()];
                    if let Some(c) = j::arr(recipe.get("skeleton"), "joints").iter().find(|jt| j::s(jt, "id") == Some(l.uid.as_str())).and_then(|jt| jt.get("contacts")).and_then(Value::as_object) {
                        let extra: Vec<String> = c.keys().filter(|k| !names.contains(k)).cloned().collect();
                        names.extend(extra);
                    }
                    json!(names)
                }).unwrap_or(json!([])),
                "supportRadius":l.support_radius,"mirror":mirror,"mountLateral":l.lateral,
                "limits":l.joint_limits.iter().map(|x|x.map(|(a,b)|json!([a,b])).unwrap_or(Value::Null)).collect::<Vec<_>>(),
                "axes":l.joint_axes.iter().map(|x|x.map(|v|json!(v)).unwrap_or(Value::Null)).collect::<Vec<_>>(),
                "bends":crate::anim::ops::bends(rig, rig.limbs.iter().position(|o| o.key == l.key).unwrap()).into_iter()
                    .map(|(b, axis, rest, lim)| json!({"bone":rig.names[b],"axis":axis,"restDeg":rest,"limits":lim.map(|(a, b)| json!([a, b]))}))
                    .collect::<Vec<_>>()})
        })
        .collect();
    let pair_keys: Vec<Vec<String>> = pairs(an)
        .iter()
        .map(|m| m.iter().map(|&si| an.limb(si).key.clone()).collect())
        .collect();
    let fins: Vec<&str> = rig
        .limbs
        .iter()
        .filter(|l| l.role == "fin")
        .map(|l| l.key.as_str())
        .collect();
    let tails: Vec<&str> = rig
        .limbs
        .iter()
        .filter(|l| l.role == "tail")
        .map(|l| l.key.as_str())
        .collect();
    // Contacts on authored joints. A branch whose tip carries both a heel and
    // a toe is a support (its chain is listed in `chains`, under the tip's
    // name); any other contact is a reported point, not planted.
    let authored_contacts: Vec<Value> = j::arr(recipe.get("skeleton"), "joints")
        .iter()
        .filter_map(|jt| {
            let names: Vec<&String> = jt.get("contacts")?.as_object()?.keys().collect();
            let id = j::s(jt, "id")?;
            let keys: Vec<&str> = rig.limbs.iter().filter(|l| l.uid == id && l.role == "leg").map(|l| l.key.as_str()).collect();
            Some(json!({"joint": id, "contacts": names, "support": !keys.is_empty(), "supports": keys,
                "reason": if keys.is_empty() { "A contact point without both a heel and a toe is reported, not planted: give the tip joint both to make the branch a ground support." }
                    else { "A branch ending in a heel-to-toe patch is a ground support: the explicit support schedule and plant/release tools can use its contact patch." }}))
        })
        .collect();
    json!({
        "authoredContacts": authored_contacts,
        "chains": chains,
        "axial": {"spine": rig.spine.iter().map(|&b| &rig.names[b]).collect::<Vec<_>>(), "tails": tails, "fins": fins},
        "supports": support,
        "pairs": pair_keys,
        "symmetry": rig.limbs.iter().filter(|l| l.side > 0.).filter_map(|l| rig.limbs.iter()
            .find(|o| o.uid == l.uid && o.side == -l.side).map(|o| json!([l.key, o.key]))).collect::<Vec<_>>(),
        "clips": recipe.get("motion")["clips"].as_object().into_iter().flatten().map(|(k,_)|k).collect::<Vec<_>>(),

    })
}

fn resolve_groups(an: &Animator, value: &Value) -> Result<(String, Vec<Vec<String>>)> {
    let rows = value.as_array().context("motion.supportSchedule.groups: explicitly list arrays of support limb keys")?;
    let mut out = vec![];
    for row in rows {
        let keys: Vec<String> = row
            .as_array()
            .context("motion.supportSchedule.groups: expected arrays of limb keys")?
            .iter()
            .map(|k| k.as_str().map(str::to_owned).context("motion.supportSchedule.groups: expected limb keys"))
            .collect::<Result<_>>()?;
        out.push(keys);
    }
    let groups = ("authored".to_owned(), out);
    let support: Vec<String> = an.legs.iter().map(|&si| an.limb(si).key.clone()).collect();
    ensure!(!support.is_empty(), "motion.supportSchedule: the rig has no ground supports");
    let mut seen = vec![];
    for key in groups.1.iter().flatten() {
        ensure!(
            support.contains(key),
            "motion.supportSchedule.groups: {key:?} is not a support; supports: {}",
            support.join(", ")
        );
        ensure!(!seen.contains(key), "motion.supportSchedule.groups: {key:?} is in two groups");
        seen.push(key.clone());
    }
    let missing: Vec<&String> = support.iter().filter(|k| !seen.contains(k)).collect();
    ensure!(
        missing.is_empty(),
        "motion.supportSchedule.groups: every support needs a group; missing {}",
        missing.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
    );
    ensure!(groups.1.iter().all(|g| !g.is_empty()), "motion.supportSchedule.groups: empty group");
    Ok(groups)
}

/// Intervals of the cycle where fewer than `min` supports are planted, as
/// [start, end] fractions of the cycle. Support `i` is planted while
/// `(p + offset_i) mod 1 < duty`, so the count changes only at the touchdown
/// and liftoff phases. Each interval between consecutive boundaries is
/// checked at its midpoint: exact, with no sampling grid.
fn gaps(offsets: &[f64], duty: f64, min: usize) -> Vec<[f64; 2]> {
    let mut cuts: Vec<f64> = offsets
        .iter()
        .flat_map(|&o| [(-o).rem_euclid(1.), (duty - o).rem_euclid(1.)])
        .chain([0., 1.])
        .collect();
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
    let mut out: Vec<[f64; 2]> = vec![];
    for w in cuts.windows(2) {
        let p = 0.5 * (w[0] + w[1]);
        if offsets.iter().filter(|&&o| (p + o).rem_euclid(1.) < duty).count() < min {
            match out.last_mut() {
                Some(last) if (last[1] - w[0]).abs() < 1e-12 => last[1] = w[1],
                _ => out.push([w[0], w[1]]),
            }
        }
    }
    out
}

/// Compile explicit support timing into the internal mechanical planner.
///
/// Explicit groups, duty (stance fraction per support),
/// touchdownPhases (one normalized touchdown per group),
/// frequencyHz or period (s), stride (grounded recipe units travelled per
/// cycle), footRoll (scale) and aerial (allow deliberate flight intervals).
pub fn compile_support_schedule(an: &Animator, name: &str, spec: &Value) -> Result<(Value, Value, Vec<Value>)> {
    let gait = &spec["supportSchedule"];
    ensure!(gait.is_object(), "motion.clips.{name}.supportSchedule: expected an object");
    for key in gait.as_object().unwrap().keys() {
        ensure!(
            matches!(key.as_str(), "groups" | "touchdownPhases" | "duty" | "frequencyHz" | "period" | "stride" | "footRoll" | "aerial"),
            "motion.clips.{name}.supportSchedule.{key}: unknown field; fields: groups, touchdownPhases, duty, frequencyHz, period, stride, footRoll, aerial"
        );
    }
    ensure!(!an.legs.is_empty(), "motion.clips.{name}.supportSchedule: the rig has no ground supports");
    let (pattern, groups) = resolve_groups(an, &gait["groups"])?;
    let n = groups.len();
    let duty_path = format!("/motion/clips/{}/supportSchedule/duty", gb_core::diagnostic::pointer(name));
    let raw_duty = gait.get("duty").with_context(|| format!("motion.clips.{name}.supportSchedule.duty: declare the stance fraction"))?;
    let duty = gb_core::numeric::number(raw_duty, name, &duty_path)?;
    let (lo, hi) = crate::anim::gait::AUTHORED_DUTY;
    ensure!(
        (lo..=hi).contains(&duty),
        "motion.clips.{name}.supportSchedule.duty: {duty} is outside the range the walk solver bakes ({lo}–{hi})"
    );
    let natural = an.natural_freq("walk");
    ensure!(gait.get("frequencyHz").is_none() || gait.get("period").is_none(), "motion.clips.{name}.supportSchedule: give frequencyHz or period, not both");
    let hz = match (j::fo(gait, "frequencyHz"), j::fo(gait, "period")) {
        (Some(_), Some(_)) => bail!("motion.clips.{name}.supportSchedule: give frequencyHz or period, not both"),
        (Some(f), None) => Some(f),
        (None, Some(p)) => {
            ensure!(p > 0., "motion.clips.{name}.supportSchedule.period: expected a positive period");
            Some(1. / p)
        }
        _ => bail!("motion.clips.{name}.supportSchedule: give frequencyHz or period"),
    };
    if let Some(f) = hz {
        ensure!(f.is_finite() && f > 0., "motion.clips.{name}.supportSchedule.frequencyHz: expected a positive rate");
    }
    let stride = Some(j::fo(gait, "stride").context("motion.supportSchedule.stride: explicitly declare travel per cycle")?);
    if let Some(s) = stride {
        ensure!(s.is_finite() && s > 0., "motion.clips.{name}.supportSchedule.stride: expected a positive distance");
    }
    let aerial = match gait.get("aerial") { None => false, Some(v) => v.as_bool().context("motion.supportSchedule.aerial: expected true or false")? };
    // The planner uses an offset added to the cycle clock, so its
    // touchdown is (-offset) mod 1.
    let group_offsets: Vec<f64> = if let Some(v) = gait.get("touchdownPhases") {
        let phases = v.as_array().with_context(|| format!("motion.clips.{name}.supportSchedule.touchdownPhases: expected an array of {n} phases"))?;
        ensure!(phases.len() == n, "motion.clips.{name}.supportSchedule.touchdownPhases: expected {n} phases, one per group");
        phases.iter().enumerate().map(|(k, v)| {
            let p = v.as_f64().filter(|p| p.is_finite() && (0. .. 1.).contains(p))
                .with_context(|| format!("motion.clips.{name}.supportSchedule.touchdownPhases[{k}]: expected a finite phase in [0, 1)"))?;
            Ok(if p == 0. { 0. } else { 1. - p })
        }).collect::<Result<_>>()?
    } else {
        bail!("motion.clips.{name}.supportSchedule.touchdownPhases: declare one normalized touchdown phase per group")
    };
    let mut offsets = Map::new();
    let mut phases = vec![];
    for (group, &phase) in groups.iter().zip(&group_offsets) {
        for key in group {
            offsets.insert(key.clone(), json!({"walk": phase}));
            phases.push(phase);
        }
    }
    let mut style = spec.get("style").cloned().unwrap_or_else(|| json!({}));
    ensure!(style.is_object(), "motion.clips.{name}.style: expected an object");
    let mut diagnostics = vec![];
    let mut set = |style: &mut Value, key: &str, value: Value| {
        if style.get(key).is_some() {
            diagnostics.push(json!({"code":"motion.supportScheduleOverridesStyle","severity":"warning",
                "path":format!("/motion/clips/{name}/style/{key}"),
                "next":"The supportSchedule sets this control. Remove it from style."}));
        }
        style[key] = value;
    };
    set(&mut style, "offsets", Value::Object(offsets));
    set(&mut style, "duty", json!({"walk": duty}));
    if let Some(f) = hz {
        set(&mut style, "frequency", json!(f / natural));
    }
    if let (Some(s), Some(f)) = (stride, hz) {
        set(&mut style, "speed", json!(s * f));
    } else if let Some(s) = stride {
        let scale = j::f(&style, "frequency", an.rig.style.frequency);
        set(&mut style, "speed", json!(s * natural * scale));
        // The step is what was asked for, so the rate stays put.
        style["frequency"] = json!(scale);
    }
    if an.legs.len() >= 3 && style.get("wholeBody").is_none() {
        // Support groups plan body transfer and contacts with the coordinated walk.
        set(&mut style, "wholeBody", json!(true));
    }
    if gait.get("footRoll").is_some() {
        let r = j::fo(gait, "footRoll").context("motion.supportSchedule.footRoll: expected a number")?;
        ensure!(r.is_finite() && r >= 0., "motion.clips.{name}.supportSchedule.footRoll: expected a nonnegative scale");
        set(&mut style, "footRoll", json!(r));
    }
    let largest = groups.iter().map(Vec::len).min().unwrap_or(0);
    let unsupported = gaps(&phases, duty, 1);
    ensure!(
        aerial || unsupported.is_empty(),
        "motion.clips.{name}.supportSchedule: duty {duty} leaves {} interval(s) with no support (first {:?} of the cycle); raise duty or set aerial: true for deliberate flight",
        unsupported.len(),
        unsupported[0]
    );
    let mut out = spec.clone();
    out["base"] = json!("walk");
    out["style"] = style;
    if let Some(o) = out.as_object_mut() {
        o.remove("supportSchedule");
    }
    let touchdown_phases: Vec<f64> = group_offsets.iter().map(|&o| (-o).rem_euclid(1.)).collect();
    // The walk planner still models support transfer on the ground.
    // Deliberate gaps are allowed by the schedule, not evidence of a
    // feasible airborne center-of-mass trajectory or landing.
    if !unsupported.is_empty() {
        diagnostics.push(json!({"code":"motion.aerialScheduleOnly","severity":"info",
            "path":format!("/motion/clips/{name}/supportSchedule/aerial"),
            "next":"Deliberate unsupported intervals are scheduled, but the walk planner does not solve flight or landing dynamics; inspect actual motion and infeasibility warnings."}));
    }
    let report = json!({"pattern":pattern,"groups":groups,"phases":group_offsets,"touchdownPhases":touchdown_phases,
        "duty":duty,
        "frequencyHz":hz,"naturalFrequencyHz":natural,"stride":stride,"strideUnits":"grounded recipe units per cycle",
        "smallestGroup":largest,"aerial":aerial,"aerialIntervals":unsupported,
        "lowSupportIntervals":gaps(&phases, duty, largest.max(1))});
    Ok((out, report, diagnostics))
}

/// Yaw of the trunk at rest, tail to head, in degrees from +Z (positive
/// toward +X, the left).
pub fn trunk_yaw(an: &Animator) -> Option<f64> {
    let (a, b) = (*an.rig.spine.first()?, *an.rig.spine.last()?);
    let d = gb_core::math::sub(an.rest[b], an.rest[a]);
    (d[0].hypot(d[2]) > 1e-9).then(|| d[0].atan2(d[2]).to_degrees())
}

/// Route one clip. Errors name the missing prerequisite. Ground locomotion
/// on a trunk that does not face +Z carries a `motion.trunkHeading` note: the
/// walk solver plans along +Z, so `dispatch::select` says whether the clip is
/// baked facing +Z and turned back (`info`) or cannot be (`warning`).
pub fn route(an: &Animator, recipe: &Recipe, name: &str, raw: &Value) -> Result<Route> {
    let mut r = route_clip(an, recipe, name, raw)?;
    let ground = r.support_schedule.is_some();
    if let (true, Some(yaw)) = (ground && !an.legs.is_empty(), trunk_yaw(an)) {
        if yaw.abs() > 10. {
            r.diagnostics.push(json!({"code":"motion.trunkHeading","severity":"warning","id":name,"yawDeg":(yaw * 10.).round() / 10.,
                "next":"The walk solver plans footprints and travel along +Z. This trunk faces another way, so the gait crabs and paired legs are not symmetric about the trunk's midplane."}));
        }
    }
    Ok(r)
}

fn route_clip(an: &Animator, _recipe: &Recipe, name: &str, raw: &Value) -> Result<Route> {
    crate::dispatch::validate_spec(name, raw)?;
    if raw.get("supportSchedule").is_some() {
        let (spec, gait, diagnostics) = compile_support_schedule(an, name, raw)?;
        return Ok(Route { engine: "animator", reason: "support groups", spec: Some(spec), support_schedule: Some(gait), diagnostics });
    }
    let mut spec = raw.clone();
    let direct_scene_hold=raw["ops"].as_array().into_iter().flatten().any(|op|op["op"]=="hold"&&op["to"].as_str().is_some_and(|t|t.starts_with("scene:")));
    if !direct_scene_hold {if let Some(fields) = spec.as_object_mut() { fields.shift_remove("scene"); }}
    Ok(Route { engine: "animator", reason: "authored tracks", spec: Some(spec), support_schedule: None, diagnostics: vec![] })
}
