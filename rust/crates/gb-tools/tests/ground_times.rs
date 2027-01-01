//! `motion.clips.NAME.ground`: when a clip stands on the ground, and what
//! `check` makes of one that never says.
#[path = "common/bodies.rs"]
mod bodies;
#[path = "common/authored_bodies.rs"]
mod authored_bodies;
use gb_core::Recipe;
use serde_json::{json, Value};

/// A bare trunk. Its root goes 0.4 under, comes up by 1 s and stays there.
fn recipe(clips: Value) -> Recipe {
    let mut r = gb_tools::ops::new_recipe("seal", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.03);
    // The only intended movement is the deliberately sunken root.
    r["rig"]["constraints"]["pelvis"] = json!({"translation":[[0,0],[-0.4,0],[0,0]]});
    r["motion"] = json!({"include": clips.as_object().unwrap().keys().collect::<Vec<_>>(), "clips": clips});
    Recipe::from_value(r).unwrap()
}

fn clip(ground: Value) -> Value {
    let mut c = json!({"from":"rest","length": 2, "tracks": {"bone:pelvis.translation": [[0, 0, -0.4, 0], [1, 0, 0, 0], [2, 0, 0, 0]]}});
    if !ground.is_null() { c["ground"] = ground; }
    c
}

fn opts() -> gb_tools::BuildOptions { gb_tools::BuildOptions { texture: 64, ao_rays: 4, ..Default::default() } }

/// The ground gate, the warnings and each clip's exported record.
fn judged(r: &Recipe) -> anyhow::Result<(Value, Vec<Value>, Value)> {
    let b = gb_tools::build_asset(r, &opts())?;
    let gates = gb_tools::gates::check_some(&b.glb, r, &b.report["validation"], None, &["ground"])?;
    let flags = gb_tools::gates::ground_flags(&gates);
    let glb = gb_render::scene::GlbAsset::load(&b.glb)?;
    let meta = glb.glb.json["animations"].as_array().unwrap().iter().map(|a| (a["name"].as_str().unwrap().to_string(), a["extras"]["globberator"].clone())).collect::<serde_json::Map<_, _>>();
    Ok((gates["gates"][1].clone(), flags, Value::Object(meta)))
}

fn named(ground: Value) -> Recipe { recipe(json!({"haul": clip(ground)})) }

#[test]
fn a_clip_is_held_to_what_it_says() {
    // No support intent: explicitly no name-derived grounding assumption.
    let (gate, flags, meta) = judged(&named(Value::Null)).unwrap();
    assert_eq!(gate["pass"], true, "{gate}");
    assert!(flags.is_empty(), "{flags:?}");
    assert_eq!(meta["haul"]["grounded"], false);
    assert_ne!(meta["haul"]["groundAssumed"], true);
    // On the ground throughout: it fails, and says how to put it right.
    let (gate, flags, meta) = judged(&named(json!(true))).unwrap();
    assert_eq!(gate["pass"], false);
    assert!(flags.is_empty() && meta["haul"].get("groundAssumed").is_none());
    assert!(gate["detail"]["wholeMeshGround"]["clips"].as_array().unwrap().iter().any(|c| c["fix"].as_str().is_some_and(|f| f.contains("motion.clips.haul.ground"))));
    // Never on it.
    let (gate, flags, meta) = judged(&named(json!(false))).unwrap();
    assert!(gate["pass"] == true && flags.is_empty() && meta["haul"]["grounded"] == false);
}

#[test]
fn only_the_times_it_names_are_checked() {
    let (gate, flags, meta) = judged(&named(json!([[1, 2]]))).unwrap();
    assert!(gate["pass"] == true && flags.is_empty(), "{gate}");
    assert_eq!(meta["haul"]["groundTimes"], json!([[1.0, 2.0]]));
    // Too soon: still under when it says it is up. The very start of the span counts.
    let (gate, _, _) = judged(&named(json!([[0.813, 2]]))).unwrap();
    assert_eq!(gate["pass"], false);
    assert!((gate["detail"]["wholeMeshGround"]["clips"][0]["peakTime"].as_f64().unwrap() - 0.813).abs() < 1e-3, "{gate}");
}

#[test]
fn a_copy_is_on_the_ground_when_its_source_is() {
    let r = recipe(json!({"haul": clip(json!([[1, 2]])), "slow": {"copy": "haul", "speed": 0.5}, "back": {"copy": "haul", "speed": -1}, "dive": {"copy": "haul", "timing": [[0, 0.8], [1, 0]]}}));
    let (gate, flags, meta) = judged(&r).unwrap();
    assert!(gate["pass"] == true && flags.is_empty(), "{gate}");
    assert_eq!(meta["slow"]["groundTimes"], json!([[2.0, 4.0]]));
    assert_eq!(meta["back"]["groundTimes"], json!([[0.0, 1.0]]));
    assert_eq!(meta["dive"]["grounded"], false);
}

/// Letting go of a foot is not a promise to stand on it.
#[test]
fn only_a_plant_says_it_stands_on_the_ground() {
    let said = |ops: Value, ground: Value, lift: f64| -> anyhow::Result<Value> {
        let mut r = authored_bodies::six_legs("Six");
        r["clay"]["voxel"] = json!(0.03);
        // Author the actual fore support at the measured floor. A rest
        // clip does not inherit a crouch or silently settle its feet.
        let initial = Recipe::from_value(r.clone())?;
        let asset = gb_rig::assemble(&initial, &Default::default())?;
        let rig = gb_motion::anim::AnimRig::from_asset(&asset, &initial)?;
        let limb = rig.limbs.iter().find(|l| l.key == "fore_L").unwrap();
        let root = &rig.names[limb.bones[0]];
        let height = rig.rest[*limb.bones.last().unwrap()][1] + limb.sole_local[1];
        let dy = lift - height;
        r["rig"]["constraints"][root]["translation"] = json!([[0,0],[(-height).min(0.),(0.15-height).max(0.)],[0,0]]);
        let mut c = json!({"from":"rest","length": 1, "tracks": {
            "head_pitch": [[0, 0], [0.5, 5], [1, 0]],
            (format!("bone:{root}.translation")): [[0,0,dy,0],[1,0,dy,0]]}, "ops": ops});
        if !ground.is_null() { c["ground"] = ground; }
        r["motion"]["include"] = json!(["act"]);
        r["motion"]["clips"] = json!({"act": c});
        let r = Recipe::from_value(r)?;
        let report = gb_motion::build_clips(&asset, &r, Some(&["act".to_string()]))?[0].report.clone();
        assert!(!report["typedContacts"].as_array().unwrap().is_empty());
        Ok(report)
    };
    let release = json!([{"id": "let", "op": "release", "limb": "fore_L", "at": 0.5}]);
    assert_eq!(said(release.clone(), Value::Null, 0.).unwrap()["grounded"], false);
    assert_eq!(said(release, json!(true), 0.).unwrap()["grounded"], true);
    let plant = json!([{"id": "down", "op": "plant", "limb": "fore_L", "at": 0.1}]);
    let report = said(plant.clone(), Value::Null, 0.).unwrap();
    assert_eq!(report["grounded"], true);
    assert_eq!(report["typedContacts"][0]["verified"], true);
    let err = said(plant, Value::Null, 0.15).unwrap_err().to_string();
    assert!(err.contains("not planted") && err.contains("Plant and release check the baked contact; they do not hold the foot"), "{err}");
}

#[test]
fn mistakes_are_named() {
    let mut malformed = named(json!(false)).0;
    malformed["motion"]["clips"]["haul"]["ground"] = json!("ice");
    let e = Recipe::from_value(malformed).unwrap_err();
    assert_eq!(e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap().path, "/motion/clips/haul/ground");
    for (ground, says) in [(json!([]), "use false"), (json!([[1, 3]]), "within the clip, from 0 to 2"), (json!([[1, 0.5]]), "must run forward"), (json!([[0, 1], [0.5, 2]]), "after the one before it ends")] {
        let e = format!("{:#}", judged(&named(ground.clone())).err().unwrap_or_else(|| panic!("{ground} built")));
        assert!(e.contains("motion.clips.haul.ground") && e.contains(says), "{e}");
    }
}

/// A time on the ground shorter than the gap between samples still gets its
/// foot surfaces measured, inside that time.
#[test]
fn a_short_time_on_the_ground_keeps_its_contact_report() {
    let mut r = authored_bodies::six_legs("Six");
    r["clay"]["voxel"] = json!(0.03);
    r["motion"]["include"] = json!(["act"]);
    r["motion"]["clips"] = json!({"act": {"from":"rest","length": 2, "ground": [[0.803, 0.809]], "tracks": {"head_pitch": [[0, 0], [1, 5], [2, 0]]}}});
    let b = gb_tools::build_asset(&Recipe::from_value(r).unwrap(), &opts()).unwrap();
    let rows: Vec<&Value> = b.report["game"]["deformedContacts"].as_array().unwrap().iter().filter(|c| c["clip"] == "act").collect();
    assert!(!rows.is_empty());
    for c in rows { assert!((0.803..=0.809).contains(&c["minimumTime"].as_f64().unwrap()), "{c}"); }
}
