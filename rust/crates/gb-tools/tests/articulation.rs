//! A limb's joint limits, axes, named poses and flight come from the recipe.
use gb_core::Recipe;
use gb_motion::Clip;
use serde_json::{json, Value};

/// A plain winged body: two chain legs and a three-bone wing.
fn bird(wing: Value) -> Recipe {
    let mut r = gb_tools::ops::new_recipe("bird", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.02);
    let mut w = json!({"uid": "wing", "role": "wing", "mirror": true, "mount": {"bind": ["r1", "r1", 0], "theta": 60, "depth": 0.8},
        "segments": [[0.16, 0.025, -0.095], [0.18, 0.024, 0.09], [0.12, 0.003, -0.05]], "radii": [0.045, 0.035, 0.028, 0.02]});
    for (k, v) in wing.as_object().unwrap() { w[k] = v.clone(); }
    r["limbs"] = json!([
        {"uid": "leg", "role": "leg", "mirror": true, "mount": {"bind": ["r0", "r1", 0.5], "theta": 150, "depth": 0.7},
         "segments": [[0.0, -0.17, 0.05], [0.0, -0.17, -0.05]], "radii": [0.05, 0.04, 0.035]},
        w]);
    r["motion"] = json!({"locomotion": "flight", "include": ["idle", "fly", "glide"]});
    Recipe::from_value(r).unwrap()
}
fn clips(r: &Recipe) -> anyhow::Result<(gb_rig::Asset, Vec<Clip>)> {
    let asset = gb_rig::assemble(r, &Default::default())?;
    let clips = gb_motion::build_clips(&asset, r, None)?;
    Ok((asset, clips))
}
/// The angle between the wing's first two bones in a clip's first frame.
fn elbow(asset: &gb_rig::Asset, clip: &Clip) -> f64 {
    let scene = gb_render::from_asset(asset, Some(clip), 0.0, None).unwrap();
    let at = |n: &str| scene.joint(n).unwrap();
    let names = &asset.layout.limbs.iter().find(|(k, _)| k == "wing_L").unwrap().1.bones;
    let (a, b, c) = (at(&names[0]), at(&names[1]), at(&names[2]));
    let (u, v) = (gb_core::norm(gb_core::sub(b, a)), gb_core::norm(gb_core::sub(c, b)));
    gb_core::dot(u, v).clamp(-1.0, 1.0).acos().to_degrees()
}
fn folding() -> Value {
    json!({"articulation": {"root": [0, 150], "joints": [{"bend": [10, 115]}, {"bend": [0, 115]}],
        "poses": {"stand": "stowed", "move": "stowed", "stowed": [100, 90], "air": "rest"}, "sweptFlight": true}})
}

#[test]
fn a_standing_pose_folds_the_wing_by_the_authored_bends_and_flight_opens_it() {
    let idle = |stowed: Value| {
        let mut w = folding();
        w["articulation"]["poses"]["stowed"] = stowed;
        let (asset, c) = clips(&bird(w)).unwrap();
        let find = |n: &str| elbow(&asset, c.iter().find(|c| c.name == n).unwrap_or_else(|| panic!("no {n}")));
        (find("idle"), find("glide"))
    };
    let (closed, open) = idle(json!([100, 90]));
    assert!((closed - 100.0).abs() < 1.0, "idle elbow {closed}");
    assert!(open < closed - 25.0, "glide elbow {open}, idle {closed}");
    assert!((idle(json!([60, 40])).0 - 60.0).abs() < 1.0, "the pose's own bends are followed");
    // The engine's own fold, held at the joint limit.
    let flank = idle(json!("flank")).0;
    assert!(flank > 100.0 && flank < 115.5, "flank fold {flank}");
}

#[test]
fn a_mistake_names_the_limb_and_field_before_anything_is_built() {
    let e = clips(&bird(json!({"articulation": {"poses": {"stowed": [100]}}}))).err().unwrap();
    let d = e.downcast_ref::<gb_core::diagnostic::Diagnostic>().expect("a diagnostic");
    assert!(e.to_string().contains("wing.articulation.poses.stowed"), "{e}");
    assert!(json!(d).to_string().contains("/limbs/1/articulation"), "{}", json!(d));
}

#[test]
fn authored_articulation_moves_exactly_like_the_library_card() {
    let mut r = bird(json!({"family": "wing_feathered"}));
    let old = clips(&r).unwrap().1;
    r.0["limbs"][1].as_object_mut().unwrap().remove("family");
    r.0["limbs"][1]["articulation"] = json!({"root": [0, 150], "joints": [{"bend": [10, 115]}, {"bend": [0, 115]}],
        "poses": {"stand": "stowed", "move": "stowed", "stowed": "flank", "air": "rest", "water": "stowed"}, "sweptFlight": true});
    let new = clips(&r).unwrap().1;
    assert_eq!(old.len(), new.len());
    for (a, b) in old.iter().zip(&new) { assert!(a.name == b.name && format!("{:?}", a.tracks) == format!("{:?}", b.tracks), "{}", a.name); }
}
