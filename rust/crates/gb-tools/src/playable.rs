//! `motion list`: the clips the engine can generate for a rig, and what each of
//! the rest would need.
use anyhow::Result;
use gb_core::Recipe;
use gb_motion::anim::{AnimRig, Animator};
use serde_json::{json, Value};

/// A core without a spine has no animator, even when limbs are attached.
struct Playable {
    animator: Option<Animator>,
    clips: Vec<String>,
}

impl Playable {
    fn of(recipe: &Recipe) -> Result<Self> {
        let asset = gb_rig::assemble(recipe, &Default::default())?;
        if asset.layout.spine.is_none() { return Ok(Self { animator: None, clips: gb_motion::core_body::actions(recipe) }); }
        let an = Animator::new(AnimRig::from_asset(&asset, recipe)?);
        let mut clips = an.clips.clone();
        clips.extend(gb_motion::native::actions(recipe));
        Ok(Self { animator: Some(an), clips })
    }

    fn rows(&self, recipe: &Recipe) -> Vec<Value> {
        let mut result = vec![];
        let mut names = self.clips.clone();
        for id in ["walk","run","trot","gallop","sniff","grasp","curl","bite","fly","swim","pulse","crawl"] {
            if !names.iter().any(|n|n==id) { names.push(id.into()); }
        }
        for name in names {
            let (status,reason)=match self.animator.as_ref() {
                None if self.clips.contains(&name) => ("available","Native core action"),
                None => ("blocked","No matching action on this core"),
                Some(an) if matches!(name.as_str(),"walk"|"run") && an.legs.is_empty() =>
                    ("provisional","No ground supports. Review the legless fallback."),
                Some(an) if name=="roar" && !an.clips.iter().any(|c|c=="bite") =>
                    ("provisional","No articulated mouth. Review the body pose."),
                Some(an) if name=="walk" && an.walk_plan.as_ref().is_some_and(|p| p.to_json()["feasible"]==false) =>
                    ("provisional","Support schedule is infeasible. Inspect motion plan."),
                Some(_) if self.clips.contains(&name) => ("available","Resolved anatomy supports this action"),
                Some(an) if matches!(name.as_str(),"trot"|"gallop"|"sniff") => match gb_motion::capability::route(an,recipe,&name,&recipe.get("motion")["clips"][name.as_str()]) {
                    Ok(r) if r.reason=="support groups" => ("available","Support-group gait from the rig's supports. Inspect motion plan."),
                    Ok(r) if r.engine=="quadruped" => ("provisional","Quadruped fallback. Check chain lengths and inspect the bake."),
                    Ok(_) => ("available","Resolved anatomy supports this action"),
                    Err(_) => ("blocked",if name=="trot" {"Requires foreleg and hindleg roles or three or more support pairs"} else {"Requires foreleg and hindleg roles"}),
                },
                _ => ("blocked", match name.as_str() {
                    "grasp"=>"Requires an articulated grip or digits",
                    "bite"=>"Requires an articulated mouth",
                    "curl"=>"Requires a native flexible arm or tail",
                    "fly"=>"Requires a flight profile and wings",
                    "swim"=>"Requires an axial swimming profile or paddling supports",
                    "pulse"=>"Requires a radial bell core",
                    "crawl"=>"Requires a crawling profile or ray supports",
                    _=>"Requires foreleg and hindleg roles",
                }),
            };
            result.push(json!({"clip":name,"status":status,"reason":reason}));
        }
        result
    }
}

pub fn list(recipe: &Recipe) -> Result<Value> {
    let (mut available, mut provisional, mut blocked) = (vec![], json!({}), json!({}));
    for row in Playable::of(recipe)?.rows(recipe) {
        let name = row["clip"].as_str().unwrap();
        match row["status"].as_str() {
            Some("available") => available.push(json!(name)),
            Some("provisional") => provisional[name] = row["reason"].clone(),
            _ => blocked[name] = row["reason"].clone(),
        }
    }
    Ok(json!({"available": available, "provisional": provisional, "blocked": blocked,
        "next": "Put a name in motion.include, or build with --clips. To change one, see the guide page motion-controls. motion plan explains a clip in detail."}))
}
