//! What a rig can do, read from its resolved supports, chains, contacts,
//! symmetry, joint limits and axes, and the one routing decision that
//! `motion plan`, animation discovery and baking all consume.
//!
//! Legacy routing is derived from the same data: a rig whose supports are one
//! foreleg pair and one hindleg pair keeps the quadruped engine for clips the
//! animator cannot play, and every use of it is reported.
use crate::anim::Animator;
use anyhow::{bail, ensure, Context, Result};
use gb_core::{json as j, Recipe};
use serde_json::{json, Map, Value};

/// The decision for one clip name.
pub struct Route {
    /// animator, quadruped or (on error) none.
    pub engine: &'static str,
    pub reason: &'static str,
    /// The spec the recorder bakes: the authored spec with any support-group
    /// gait compiled into style controls, or a generated spec.
    pub spec: Option<Value>,
    /// Resolved support groups, phases, duty, timing and clamps.
    pub gait: Option<Value>,
    pub diagnostics: Vec<Value>,
}

/// Fields that make a clip spec authored rather than stock.
pub fn authored(spec: &Value) -> bool {
    ["base", "tracks", "gait", "ops", "copy", "drift", "rootMotion", "from"].iter().any(|k| spec.get(*k).is_some())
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

/// Two alternating support groups. Along the body, left and right swap groups
/// from one pair to the next: a diagonal pattern for two pairs and the
/// alternating tripod for three.
pub fn alternating(an: &Animator) -> Vec<Vec<String>> {
    let mut groups = vec![vec![], vec![]];
    for (gi, members) in pairs(an).iter().enumerate() {
        for &si in members {
            let left = an.st[si].side >= 0.;
            let g = (gi + usize::from(!left)) % 2;
            groups[g].push(an.limb(si).key.clone());
        }
    }
    groups.retain(|g| !g.is_empty());
    groups
}

/// One support per group, stepping from tail to head on the left side and then
/// on the right: a metachronal wave.
pub fn wave(an: &Animator) -> Vec<Vec<String>> {
    let pairs = pairs(an);
    let side = |left: bool| {
        pairs.iter().flat_map(move |m| m.iter().copied().filter(move |&si| (an.st[si].side >= 0.) == left))
    };
    side(true).chain(side(false)).map(|si| vec![an.limb(si).key.clone()]).collect()
}

pub fn legacy_quadruped(an: &Animator, recipe: &Recipe) -> bool {
    let roles: Vec<&str> = recipe.limbs().iter().filter_map(|l| j::s(l, "role")).collect();
    roles.contains(&"foreleg") && roles.contains(&"hindleg") && pairs(an).len() == 2
}

fn legacy_roles(recipe: &Recipe) -> bool {
    let roles: Vec<&str> = recipe.limbs().iter().filter_map(|l| j::s(l, "role")).collect();
    roles.contains(&"foreleg") && roles.contains(&"hindleg")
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
    let mut groups = Map::new();
    if an.legs.len() >= 2 {
        groups.insert("alternating".into(), json!(alternating(an)));
    }
    if pair_keys.len() >= 2 {
        groups.insert("wave".into(), json!(wave(an)));
    }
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
    let quadruped = legacy_quadruped(an, recipe);
    let roles = legacy_roles(recipe);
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
                    else { "A branch ending in a heel-to-toe patch is a ground support: gaits and the walk solver plan its footprints with the generated legs." }}))
        })
        .collect();
    json!({
        "authoredContacts": authored_contacts,
        "chains": chains,
        "axial": {"spine": rig.spine.iter().map(|&b| &rig.names[b]).collect::<Vec<_>>(), "tails": tails, "fins": fins,
            "locomotion": rig.locomotion},
        "supports": support,
        "pairs": pair_keys,
        "supportGroups": groups,
        "symmetry": rig.limbs.iter().filter(|l| l.side > 0.).filter_map(|l| rig.limbs.iter()
            .find(|o| o.uid == l.uid && o.side == -l.side).map(|o| json!([l.key, o.key]))).collect::<Vec<_>>(),
        "clips": an.clips,
        "legacy": {"quadruped": quadruped, "roles": roles,
            "fallbackClips": if quadruped { json!(["trot","gallop","sniff"]) } else if roles { json!(["gallop","sniff"]) } else { json!([]) },
            "note": "Recipes with foreleg and hindleg roles keep the quadruped engine for clips the animator cannot play. Rigs with three or more support pairs use support groups for trot; their gallop and sniff keep the quadruped engine with a partial-fallback warning, as before support groups."},
    })
}

fn resolve_groups(an: &Animator, value: &Value) -> Result<(String, Vec<Vec<String>>)> {
    let groups = match value {
        Value::Null => ("alternating".to_owned(), alternating(an)),
        Value::String(s) if matches!(s.as_str(), "alternating" | "tripod" | "diagonal") => {
            (s.clone(), alternating(an))
        }
        Value::String(s) if s == "wave" => (s.clone(), wave(an)),
        Value::String(s) => bail!("motion.gait.groups: unknown pattern {s:?}; use alternating, tripod, diagonal, wave or [[limb, ...], ...]"),
        Value::Array(rows) => {
            let mut out = vec![];
            for row in rows {
                let keys: Vec<String> = row
                    .as_array()
                    .context("motion.gait.groups: expected arrays of limb keys")?
                    .iter()
                    .map(|k| k.as_str().map(str::to_owned).context("motion.gait.groups: expected limb keys"))
                    .collect::<Result<_>>()?;
                out.push(keys);
            }
            ("authored".to_owned(), out)
        }
        _ => bail!("motion.gait.groups: expected a pattern name or [[limb, ...], ...]"),
    };
    let support: Vec<String> = an.legs.iter().map(|&si| an.limb(si).key.clone()).collect();
    ensure!(!support.is_empty(), "motion.gait: the rig has no ground supports");
    let mut seen = vec![];
    for key in groups.1.iter().flatten() {
        ensure!(
            support.contains(key),
            "motion.gait.groups: {key:?} is not a support; supports: {}",
            support.join(", ")
        );
        ensure!(!seen.contains(key), "motion.gait.groups: {key:?} is in two groups");
        seen.push(key.clone());
    }
    let missing: Vec<&String> = support.iter().filter(|k| !seen.contains(k)).collect();
    ensure!(
        missing.is_empty(),
        "motion.gait.groups: every support needs a group; missing {}",
        missing.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
    );
    ensure!(groups.1.iter().all(|g| !g.is_empty()), "motion.gait.groups: empty group");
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

/// Compile a support-group gait into the walk solver's style controls.
///
/// `gait`: groups (pattern or explicit), duty (stance fraction per support),
/// optional touchdownPhases (one normalized touchdown per group),
/// frequencyHz or period (s), stride (grounded recipe units travelled per
/// cycle), footRoll (scale) and aerial (allow deliberate flight intervals).
pub fn compile_gait(an: &Animator, name: &str, spec: &Value) -> Result<(Value, Value, Vec<Value>)> {
    let gait = &spec["gait"];
    ensure!(gait.is_object(), "motion.clips.{name}.gait: expected an object");
    for key in gait.as_object().unwrap().keys() {
        ensure!(
            matches!(key.as_str(), "groups" | "touchdownPhases" | "duty" | "frequencyHz" | "period" | "stride" | "footRoll" | "aerial"),
            "motion.clips.{name}.gait.{key}: unknown field; fields: groups, touchdownPhases, duty, frequencyHz, period, stride, footRoll, aerial"
        );
    }
    let base = j::s(spec, "base").unwrap_or("walk");
    ensure!(base == "walk", "motion.clips.{name}.gait: support-group gaits use base walk, not {base:?}");
    ensure!(!an.legs.is_empty(), "motion.clips.{name}.gait: the rig has no ground supports");
    let (pattern, groups) = resolve_groups(an, &gait["groups"])?;
    let n = groups.len();
    let default_duty = if n == 1 { 0.6 } else { (1. / n as f64 + 0.05).min(0.9) };
    let duty = j::fo(gait, "duty").unwrap_or(default_duty);
    let (lo, hi) = crate::anim::gait::AUTHORED_DUTY;
    ensure!(
        (lo..=hi).contains(&duty),
        "motion.clips.{name}.gait.duty: {duty} is outside the range the walk solver bakes ({lo}–{hi})"
    );
    let natural = an.natural_freq("walk");
    let hz = match (j::fo(gait, "frequencyHz"), j::fo(gait, "period")) {
        (Some(_), Some(_)) => bail!("motion.clips.{name}.gait: give frequencyHz or period, not both"),
        (Some(f), None) => Some(f),
        (None, Some(p)) => {
            ensure!(p > 0., "motion.clips.{name}.gait.period: expected a positive period");
            Some(1. / p)
        }
        _ => None,
    };
    if let Some(f) = hz {
        ensure!(f.is_finite() && f > 0., "motion.clips.{name}.gait.frequencyHz: expected a positive rate");
    }
    let stride = j::fo(gait, "stride");
    if let Some(s) = stride {
        ensure!(s.is_finite() && s > 0., "motion.clips.{name}.gait.stride: expected a positive distance");
    }
    let aerial = gait["aerial"].as_bool().unwrap_or(false);
    // The walk engine uses an offset added to the cycle clock, so its
    // touchdown is (-offset) mod 1. Preserve historical group offsets
    // when the new, explicitly touchdown-based field is absent.
    let group_offsets: Vec<f64> = if let Some(v) = gait.get("touchdownPhases") {
        let phases = v.as_array().with_context(|| format!("motion.clips.{name}.gait.touchdownPhases: expected an array of {n} phases"))?;
        ensure!(phases.len() == n, "motion.clips.{name}.gait.touchdownPhases: expected {n} phases, one per group");
        phases.iter().enumerate().map(|(k, v)| {
            let p = v.as_f64().filter(|p| p.is_finite() && (0. .. 1.).contains(p))
                .with_context(|| format!("motion.clips.{name}.gait.touchdownPhases[{k}]: expected a finite phase in [0, 1)"))?;
            Ok(if p == 0. { 0. } else { 1. - p })
        }).collect::<Result<_>>()?
    } else {
        (0..n).map(|k| k as f64 / n as f64).collect()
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
            diagnostics.push(json!({"code":"motion.gaitOverridesStyle","severity":"warning",
                "path":format!("/motion/clips/{name}/style/{key}"),
                "next":"The gait sets this control. Remove it from style or from gait."}));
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
    if an.legs.len() >= 3 {
        // Support groups plan body transfer and contacts with the coordinated walk.
        set(&mut style, "wholeBody", json!(true));
    }
    if let Some(r) = j::fo(gait, "footRoll") {
        ensure!(r.is_finite() && r >= 0., "motion.clips.{name}.gait.footRoll: expected a nonnegative scale");
        set(&mut style, "footRoll", json!(r));
    }
    let largest = groups.iter().map(Vec::len).min().unwrap_or(0);
    let unsupported = gaps(&phases, duty, 1);
    ensure!(
        aerial || unsupported.is_empty(),
        "motion.clips.{name}.gait: duty {duty} leaves {} interval(s) with no support (first {:?} of the cycle); raise duty or set aerial: true for deliberate flight",
        unsupported.len(),
        unsupported[0]
    );
    let mut out = spec.clone();
    out["base"] = json!("walk");
    out["style"] = style;
    if let Some(o) = out.as_object_mut() {
        o.remove("gait");
    }
    let touchdown_phases: Vec<f64> = group_offsets.iter().map(|&o| (-o).rem_euclid(1.)).collect();
    // The walk planner still models support transfer on the ground.
    // Deliberate gaps are allowed by the schedule, not evidence of a
    // feasible airborne center-of-mass trajectory or landing.
    if !unsupported.is_empty() {
        diagnostics.push(json!({"code":"motion.aerialScheduleOnly","severity":"info",
            "path":format!("/motion/clips/{name}/gait/aerial"),
            "next":"Deliberate unsupported intervals are scheduled, but the walk planner does not solve flight or landing dynamics; inspect actual motion and infeasibility warnings."}));
    }
    let report = json!({"pattern":pattern,"groups":groups,"phases":group_offsets,"touchdownPhases":touchdown_phases,
        "duty":duty,"dutyDefaulted":gait.get("duty").is_none(),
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
    let ground = r.gait.is_some() || matches!(name.split('_').next(), Some("walk" | "run" | "trot" | "gallop" | "hop"));
    if let (true, Some(yaw)) = (ground && !an.legs.is_empty(), trunk_yaw(an)) {
        if yaw.abs() > 10. {
            r.diagnostics.push(json!({"code":"motion.trunkHeading","severity":"warning","id":name,"yawDeg":(yaw * 10.).round() / 10.,
                "next":"The walk solver plans footprints and travel along +Z. This trunk faces another way, so the gait crabs and paired legs are not symmetric about the trunk's midplane."}));
        }
    }
    Ok(r)
}

fn route_clip(an: &Animator, recipe: &Recipe, name: &str, raw: &Value) -> Result<Route> {
    let generated_curl = name == "curl" && !authored(raw) && crate::native::actions(recipe).iter().any(|a| a == name);
    ensure!(raw.get("rootMotion").is_none() || (raw.get("base").is_none() && raw.get("gait").is_none() && raw.get("copy").is_none() && (raw.get("from").is_none() || raw["from"] == "rest")), "motion.clips.{name}.rootMotion: use from: rest (the default) without base, gait or copy");
    if raw.get("gait").is_some() {
        let (spec, gait, diagnostics) = compile_gait(an, name, raw)?;
        return Ok(Route { engine: "animator", reason: "support groups", spec: Some(spec), gait: Some(gait), diagnostics });
    }
    if authored(raw) {
        let reason = if raw.get("base").is_some() { "authored base" } else { "authored tracks" };
        return Ok(Route { engine: "animator", reason, spec: Some(raw.clone()), gait: None, diagnostics: vec![] });
    }
    // A local style on a stock animator clip is shorthand for restyling
    // that same base. Send it through the existing authored-base route so
    // planning, control validation and the recorder all consume it.
    if let Some(style) = raw.get("style") {
        ensure!(style.is_object(), "motion.clips.{name}.style: expected a style object");
        ensure!(!generated_curl && an.can_play(name),
            "motion.clips.{name}.style: this clip has no restyleable stock animator base; use base with an available stock animator clip, explicit gait controls or direct tracks");
        let mut spec = raw.clone();
        spec["base"] = json!(name);
        return Ok(Route { engine: "animator", reason: "styled stock animator", spec: Some(spec), gait: None, diagnostics: vec![] });
    }
    if generated_curl {
        return Ok(Route { engine: "animator", reason: "native curl", spec: None, gait: None, diagnostics: vec![] });
    }
    if an.can_play(name) {
        return Ok(Route { engine: "animator", reason: "stock animator", spec: None, gait: None, diagnostics: vec![] });
    }
    let pair_count = pairs(an).len();
    if name == "trot" && pair_count >= 3 {
        // A trot on three or more support pairs: two alternating groups at a
        // quicker rate, with stance overlap so a group is always planted.
        let spec = json!({"base":"walk","gait":{"groups":"alternating","duty":0.54,
            "frequencyHz": 1.45 * an.natural_freq("walk")}});
        let (spec, gait, mut diagnostics) = compile_gait(an, name, &spec)?;
        diagnostics.push(json!({"code":"motion.generatedGait","severity":"info","id":name,
            "next":"Author motion.clips.trot.gait to set groups, duty, rate and stride."}));
        return Ok(Route { engine: "animator", reason: "support groups", spec: Some(spec), gait: Some(gait), diagnostics });
    }
    let quadruped = legacy_quadruped(an, recipe);
    let legacy = legacy_roles(recipe);
    if (quadruped && name == "trot") || (legacy && matches!(name, "gallop" | "sniff")) {
        let mut diagnostics = vec![json!({"code":"motion.legacyFallback","severity":"info","id":name,
            "next":"The quadruped engine bakes this clip from foreleg and hindleg roles."})];
        if !quadruped {
            let role_of = |uid: &str| {
                recipe.limbs().iter().find(|r| j::s(r, "uid").or(j::s(r, "id")) == Some(uid)).and_then(|r| j::s(r, "role")).map(str::to_owned)
            };
            // Supports the quadruped engine does not pose at all: no leg role.
            let idle: Vec<String> = an
                .legs
                .iter()
                .map(|&si| an.limb(si))
                .filter(|l| role_of(&l.uid).is_none_or(|r| !matches!(r.as_str(), "foreleg" | "hindleg")))
                .map(|l| l.key.clone())
                .collect();
            if !idle.is_empty() {
                diagnostics.push(json!({"code":"motion.legacyFallbackPartial","severity":"warning","id":name,"limbs":idle,
                    "next":"The quadruped engine poses foreleg and hindleg roles only. Author this clip with tracks or ops to move every support."}));
            }
            // A repeated role: every pair after the first copies that role's
            // controls with no phase of its own.
            let mut seen: Vec<String> = vec![];
            let mut shared: Vec<String> = vec![];
            for l in an.legs.iter().map(|&si| an.limb(si)) {
                let Some(role) = role_of(&l.uid).filter(|r| matches!(r.as_str(), "foreleg" | "hindleg")) else { continue };
                let first = seen.iter().find(|u| role_of(u).as_deref() == Some(role.as_str())).cloned();
                match first {
                    Some(u) if u != l.uid => shared.push(l.key.clone()),
                    Some(_) => {}
                    None => seen.push(l.uid.clone()),
                }
            }
            if !shared.is_empty() {
                diagnostics.push(json!({"code":"motion.legacyFallbackSharedRole","severity":"warning","id":name,"limbs":shared,
                    "next":"The quadruped engine gives these supports the controls of the first limb with the same role and no phase of their own. Author this clip with tracks or ops to stagger them."}));
            }
        }
        return Ok(Route { engine: "quadruped", reason: "quadruped fallback", spec: None, gait: None, diagnostics });
    }
    let need = match name {
        "trot" => "two alternating support groups: foreleg and hindleg roles, or three or more support pairs",
        "gallop" => "foreleg and hindleg roles, or an authored gait with aerial: true",
        "sniff" => "foreleg and hindleg roles",
        "walk" | "run" | "hop" => "ground supports",
        "swim" => "an axial swimming profile or paddling supports",
        "fly" | "glide" => "a flight profile and wings",
        "grasp" => "an articulated grip or digits",
        "bite" | "roar" => "an articulated mouth",
        _ => "a stock clip or an authored spec",
    };
    bail!("motion.unavailable: no clip {name:?} for this rig: it needs {need}; available: {}", an.clips.join(", "))
}
