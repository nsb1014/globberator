//! List the recipe's declared clips and ask the bake's planner about each.
use anyhow::Result;
use gb_core::Recipe;
use gb_motion::{core_body, dispatch};
use serde_json::{json, Value};

/// Preserve every declaration required by this candidate, but omit unrelated
/// routes in this *diagnostic* view. The real build still validates the whole
/// recipe, including unselected declarations. Missing and cyclic sources are
/// left to the same canonical planner's copy-chain validation.
fn diagnostic_view(recipe: &Recipe, name: &str) -> Recipe {
    let mut seen = std::collections::BTreeSet::new();
    let declared = &recipe.get("motion")["clips"];
    let mut clips = serde_json::Map::new();
    let mut next = vec![name];
    while let Some(current) = next.pop() {
        if !seen.insert(current) { continue; }
        let Some(spec) = declared.get(current) else { continue; };
        clips.insert(current.to_owned(), spec.clone());
        next.extend(spec["copy"].as_str());
        next.extend(spec["blend"].as_array().into_iter().flatten().filter_map(Value::as_str));
    }
    let mut view = recipe.clone();
    view.0["motion"]["clips"] = Value::Object(clips);
    view.0["motion"]["include"] = json!([name]);
    view
}

pub fn list(recipe: &Recipe) -> Result<Value> {
    let asset = gb_rig::assemble(recipe, &Default::default())?;
    let motion = recipe.get("motion");
    let mut names: Vec<_> = motion["clips"].as_object().into_iter().flatten().map(|c| c.0.clone()).collect();
    names.sort();
    let (mut available, mut provisional, mut blocked) = (vec![], json!({}), json!({}));
    for name in names {
        let one = Some(std::slice::from_ref(&name));
        // One malformed declaration does not advertise any invented alternatives.
        let view = diagnostic_view(recipe, &name);
        let plan = if asset.layout.spine.is_some() {
            dispatch::plan(&asset, &view, one, false).map(|p| p["clips"][0].clone())
        } else {
            core_body::plan(&asset, &view, one, false).map(|mut p| p.remove(0))
        };
        match plan {
            Err(e) => blocked[&name] = json!(format!("{e:#}")),
            Ok(p) if p["diagnostics"].as_array().into_iter().flatten().any(|d| d["code"] == "motion.infeasible") => {
                provisional[&name] = json!("Support schedule is infeasible. Inspect motion plan.");
            }
            Ok(_) => available.push(json!(name)),
        }
    }
    Ok(json!({
        "available": available, "provisional": provisional, "blocked": blocked,
        "verification": {"state":"notBaked","scope":"Declared clips and structural planner routes, not verified joint ranges or playback. An available/provisional clip may need explicit joint intent or target adjustments."},
        "next": "Author a named motion.clips entry using tracks, ops, explicit supportSchedule or a declared copy or blend. Select declared names with motion.include or --clips. rig resolve shows joint intent; motion plan explains the route. See motion-controls."
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_advertises_only_declared_names() -> Result<()> {
        let mut r = crate::ops::new_recipe("discovery", "blank")?;
        r["clay"]["voxel"] = json!(0.025);
        let blank = list(&Recipe::from_value(r.clone())?)?;
        assert_eq!(blank["available"], json!([]));
        assert_eq!(blank["provisional"], json!({}));
        assert_eq!(blank["blocked"], json!({}));
        r["motion"] = json!({"include":["arbitrary"], "clips":{
            "arbitrary":{"length":1,"tracks":{}},
            "walk":{"length":1,"tracks":{}},
            "again":{"copy":"walk"},
            "broken":{"copy":"missing"},
            "cycleA":{"copy":"cycleB"},
            "cycleB":{"copy":"cycleA"}
        }});
        let declared = list(&Recipe::from_value(r)?)?;
        assert_eq!(declared["available"], json!(["again","arbitrary","walk"]));
        assert_eq!(declared["blocked"].as_object().unwrap().len(), 3);
        assert!(declared["blocked"]["broken"].is_string());
        assert!(declared["blocked"]["cycleA"].is_string());
        assert!(declared["blocked"]["cycleB"].is_string());
        Ok(())
    }
}
