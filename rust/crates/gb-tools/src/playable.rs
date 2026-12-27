//! `motion list`: structurally available routes, its own and generated ones, and what
//! each of the rest would need. Each name is put to the planner that the bake asks.
use anyhow::Result;
use gb_core::Recipe;
use gb_motion::anim::{AnimRig, Animator};
use gb_motion::{core_body, dispatch, native};
use serde_json::{json, Value};

/// Names that people look for, whether or not this rig can do them.
const KNOWN: [&str; 12] = ["walk", "run", "trot", "gallop", "sniff", "grasp", "curl", "bite", "fly", "swim", "pulse", "crawl"];

/// What a generated clip that the rig can't do would need.
fn needs(name: &str) -> &'static str {
    match name {
        "trot" => "Requires two support pairs or an explicit gait schedule",
        "gallop" => "Requires an explicit generic gait schedule with intended aerial intervals or direct tracks",
        "sniff" => "Requires direct authored pose and motion tracks",
        "grasp" => "Requires an articulated grip or digits",
        "bite" => "Requires an articulated mouth",
        "curl" => "Requires a native flexible arm or tail",
        "fly" => "Requires a flight profile and wings",
        "swim" => "Requires an axial swimming profile or paddling supports",
        "pulse" => "Requires a radial bell core",
        "crawl" => "Requires a crawling profile or ray supports",
        _ => "Requires a supported generic route or authored motion",
    }
}

/// Why a clip that bakes should be looked at closely.
fn doubt(an: &Animator, name: &str, plan: &Value) -> Option<&'static str> {
    if plan["diagnostics"].as_array().into_iter().flatten().any(|d| d["code"] == "motion.infeasible") { return Some("Support schedule is infeasible. Inspect motion plan."); }
    if matches!(name, "walk" | "run") && an.legs.is_empty() { return Some("No ground supports. Review the legless fallback."); }
    if name == "roar" && !an.can_play("bite") { return Some("No articulated mouth. Review the body pose."); }
    None
}

pub fn list(recipe: &Recipe) -> Result<Value> {
    let asset = gb_rig::assemble(recipe, &Default::default())?;
    let motion = recipe.get("motion");
    let written = |n: &str| motion["clips"].get(n).is_some();
    // A core without a spine has no animator, even when limbs are attached.
    let an = if asset.layout.spine.is_some() { Some(Animator::new(AnimRig::from_asset(&asset, recipe)?)) } else { None };
    let mut names = match &an { Some(an) => [an.clips.clone(), an.variants(), native::actions(recipe)].concat(), None => core_body::actions(recipe) };
    names.extend(motion["clips"].as_object().into_iter().flatten().map(|c| c.0.clone()));
    names.extend(KNOWN.map(String::from));
    let mut seen = std::collections::HashSet::new();
    names.retain(|n| seen.insert(n.clone()));
    let (mut available, mut provisional, mut blocked) = (vec![], json!({}), json!({}));
    for name in names {
        let one = Some(std::slice::from_ref(&name));
        // One clip that is wrong leaves the others as they are.
        let plan = match &an {
            Some(_) => dispatch::plan(&asset, recipe, one, false).map(|p| p["clips"][0].clone()),
            None => core_body::plan(&asset,recipe, one, false).map(|mut p| p.remove(0)),
        };
        match plan {
            Err(e) => blocked[&name] = if written(&name) { json!(format!("{e:#}")) } else { json!(needs(&name)) },
            Ok(p) => match an.as_ref().and_then(|an| doubt(an, &name, &p)) { Some(why) => provisional[&name] = json!(why), None => available.push(json!(name)) },
        }
    }
    Ok(json!({"available": available, "provisional": provisional, "blocked": blocked,
        "verification": {"state":"notBaked","scope":"Structural planner routes, not verified joint ranges or playback. An available/provisional recipe may need explicit joint intent or target adjustments."},
        "next": "Put a name in motion.include, or build with --clips to verify its actual movement. rig resolve shows joint intent; motion plan explains the route. See motion-controls."}))
}
