//! `motion.clips.NAME.ground`: when a clip stands on the ground, and what
//! the authored ground metadata selects for sampling.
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

/// Declared ground-window measurements and exported intent metadata.
fn judged(r: &Recipe) -> anyhow::Result<(Value, Value)> {
    let b = gb_tools::build_asset(r, &opts())?;
    let glb = gb_render::scene::GlbAsset::load(&b.glb)?;
    let floor=gb_tools::floor_measurements::measure(&glb,None)?;
    let meta=glb.glb.json["animations"].as_array().unwrap().iter().map(|a| (a["name"].as_str().unwrap().to_string(), a["extras"]["globberator"].clone())).collect::<serde_json::Map<_, _>>();
    Ok((floor,Value::Object(meta)))
}

fn named(ground: Value) -> Recipe { recipe(json!({"haul": clip(ground)})) }

#[test]
fn a_clip_has_only_its_declared_ground_intent() {
    let (floor, meta) = judged(&named(Value::Null)).unwrap();
    assert_eq!(floor["clips"],json!([{"clip":"haul","grounded":false}]));
    assert_eq!(meta["haul"]["grounded"], false);
    assert_ne!(meta["haul"]["groundAssumed"], true);
    let (floor, meta) = judged(&named(json!(true))).unwrap();
    assert!(meta["haul"].get("groundAssumed").is_none());
    assert!(floor["clips"].as_array().unwrap().iter().any(|c|c["thirdDepthM"].as_f64().unwrap()>0.003),"{floor}");
    let (floor,meta)=judged(&named(json!(false))).unwrap();
    assert_eq!(floor["clips"],json!([{"clip":"haul","grounded":false}]));
    assert_eq!(meta["haul"]["grounded"],false);
}

#[test]
fn only_the_times_it_names_are_sampled_for_declared_ground() {
    let (floor,meta)=judged(&named(json!([[1,2]]))).unwrap();
    assert!(floor["clips"].as_array().unwrap().iter().all(|c|c["thirdDepthM"].as_f64().unwrap()<=0.003),"{floor}");
    assert_eq!(meta["haul"]["groundTimes"],json!([[1.0,2.0]]));
    let (floor,_)=judged(&named(json!([[0.813,2]]))).unwrap();
    let row=&floor["clips"][0];
    assert!(row["thirdDepthM"].as_f64().unwrap()>0.003,"{row}");
    assert!((row["peakTime"].as_f64().unwrap()-0.813).abs()<1e-3,"{row}");
}

#[test]
fn a_copy_is_on_the_ground_when_its_source_is() {
    let r=recipe(json!({"haul":clip(json!([[1,2]])),"slow":{"copy":"haul","speed":0.5},"back":{"copy":"haul","speed":-1},"dive":{"copy":"haul","timing":[[0,0.8],[1,0]]}}));
    let (floor,meta)=judged(&r).unwrap();
    assert!(floor["clips"].as_array().unwrap().iter().all(|c|c["grounded"]==false || c["thirdDepthM"].as_f64().unwrap()<=0.003),"{floor}");
    assert_eq!(meta["slow"]["groundTimes"],json!([[2.0,4.0]]));
    assert_eq!(meta["back"]["groundTimes"],json!([[0.0,1.0]]));
    assert_eq!(meta["dive"]["grounded"],false);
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
    let err=said(plant,Value::Null,0.15).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str(),d.id.as_str()),("motion.plantNotPlanted","/motion/clips/act/ops/0","down"));
    let got=d.received.as_ref().unwrap();
    assert_eq!(got["limb"],"fore_L");assert_eq!(got["stance"],false);
    assert!((0.1..=1.0).contains(&got["time"].as_f64().unwrap()));
    assert_eq!(d.allowed["properties"]["stance"]["const"],true);
}

#[test]
fn mistakes_are_named() {
    let mut malformed = named(json!(false)).0;
    malformed["motion"]["clips"]["haul"]["ground"] = json!("ice");
    let e = Recipe::from_value(malformed).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("recipe.invalidField","/motion/clips/haul/ground"));
    assert_eq!(d.received,Some(json!("ice")));assert!(d.allowed.is_object());
    for (ground,code,path,received) in [
        (json!([]),"motion.groundEmpty","/motion/clips/haul/ground",json!([])),
        (json!([[1,3]]),"motion.groundIntervalBounds","/motion/clips/haul/ground/0",json!([1.0,3.0])),
        (json!([[1,0.5]]),"motion.groundIntervalOrder","/motion/clips/haul/ground/0",json!([1.0,0.5])),
        (json!([[0,1],[0.5,2]]),"motion.groundIntervalOverlap","/motion/clips/haul/ground/1",json!([0.5,2.0])),
    ]{
        let err=judged(&named(ground.clone())).err().unwrap_or_else(||panic!("{ground} built"));
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(||panic!("{ground}: {err:#}"));
        assert_eq!((d.code,d.path.as_str(),d.id.as_str()),(code,path,"haul"),"{ground}: {err:#}");
        assert_eq!(d.received,Some(received));
        match code {
            "motion.groundEmpty"=>assert_eq!(d.allowed["anyOf"][1]["minItems"],1),
            "motion.groundIntervalBounds"=>assert!((d.allowed["prefixItems"][1]["maximum"].as_f64().unwrap()-2.0).abs()<1e-5),
            "motion.groundIntervalOrder"=>assert_eq!(d.allowed["prefixItems"][1]["exclusiveMinimum"],1.0),
            "motion.groundIntervalOverlap"=>assert_eq!(d.allowed["prefixItems"][0]["exclusiveMinimum"],1.0),
            _=>unreachable!(),
        }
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
