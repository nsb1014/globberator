use gb_core::Recipe;
use gb_motion::{build_clips, dispatch::select};
use serde_json::json;

#[path = "../../gb-tools/tests/common/bodies.rs"]
mod bodies;

fn walker() -> (Recipe, gb_rig::Asset) {
    let mut recipe = Recipe::from_value(bodies::walker("walker")).unwrap();
    recipe.0["clay"]["voxel"] = json!(0.019);
    let asset = gb_rig::assemble(&recipe, &Default::default()).unwrap();
    (recipe, asset)
}

#[test]
fn restyled_and_explicit_schedules_match_recording() {
    let (mut r, a) = walker();
    r.0["motion"] = json!({"wholeBody":true, "clips":{
        "amble":{"base":"walk","style":{"frequency":1.2}},
        "walk":{"base":"idle"},
        "trot":{"gait":{"groups":"alternating","period":0.41,"duty":0.48,"stride":0.14,"aerial":true}},
        "custom":{"tracks":{"bone:head.rotation":[[0,0,0,0],[1.7,2,0,0]]}}
    }});
    let requested = ["amble", "walk", "trot", "custom"].map(String::from);
    let (_, plans) = select(&a, &r, Some(&requested), false).unwrap();
    let baked = build_clips(&a, &r, Some(&requested)).unwrap();
    assert_eq!(plans[0].report["schedule"]["wholeBody"], true);
    assert!(plans[1].report["schedule"].is_null());
    assert_eq!(plans[3].report["duration"], 1.7);
    for (plan, clip) in plans.iter().zip(baked) {
        assert_eq!(plan.report, clip.report["dispatch"]);
        assert!(
            (plan.report["duration"].as_f64().unwrap() - clip.duration).abs() < 1e-8,
            "{}",
            clip.name
        );
        if let Some(speed) = plan.report["schedule"]["speed"].as_f64() {
            assert!(
                (speed - clip.report["speed"].as_f64().unwrap()).abs() < 1e-8,
                "{}",
                clip.name
            );
        }
    }
}

#[test]
fn strict_planning_detects_nested_typos_orphans_and_infeasible_walks() {
    let (mut r, a) = walker();
    for (name, spec, reason) in [
        (
            "amble",
            json!({"base":"walk","style":{"offsets":{"fore_L":{"wlk":0.5}}}}),
            "/style/offsets/fore_L/wlk",
        ),
        (
            "trot",
            json!({"gait":{"groups":"alternating","touchdownPhases":[0,"late"],"duty":0.6}}),
            "motion.clips.trot.gait.touchdownPhases[1]",
        ),
        (
            "trot",
            json!({"legs":{"hindleg":{"girdleCycl":3}}}),
            "motion.clips.trot.legs belongs to the retired role-driven clip engine",
        ),
        (
            "action",
            json!({"base":"walk","overlay":{"bone:gone.rotation":[[0,0,0,0]]}}),
            "bone:gone.rotation",
        ),
        (
            "walk",
            json!({"base":"walk","style":{"offsets":{"fore":0,"hind":0}}}),
            "motion.infeasible",
        ),
    ] {
        r.0["motion"] = json!({"wholeBody":true,"clips":{(name):spec}});
        let fault = select(&a, &r, Some(&[name.into()]), true).err().unwrap();
        assert!(format!("{fault:#}").contains(reason), "{fault:#}");
    }
}

#[test]
fn overrides_and_dynamic_support_reach_the_recorder() {
    let (mut r, a) = walker();
    r.0["motion"] = json!({"wholeBody":true,"walkSpeed":1.4,"style":{"frequency":1.1},
        "clips":{"brisk":{"base":"walk","style":{"frequency":2.1}}}});
    let clips = ["brisk".into()];
    let (_, plan) = select(&a, &r, Some(&clips), true).unwrap();
    let dispatch = &plan[0].report;
    assert_eq!(dispatch["controls"]["frequency"]["overrides"], 1.1);
    assert_eq!(dispatch["controls"]["frequency"]["value"], 2.1);
    assert_eq!(
        dispatch["schedule"]["stability"]["criterion"],
        "predictedCaptureRegion"
    );
    assert_eq!(dispatch["schedule"]["minimumSupportCount"], 2);
    let clip = build_clips(&a, &r, Some(&clips)).unwrap().remove(0);
    assert_eq!(&clip.report["dispatch"], dispatch);
    assert!((clip.report["speed"].as_f64().unwrap() - 1.4).abs() < 1e-8);
    r.0["motion"]["wholeBody"] = json!(false);
    // Every walker takes its speed from here, whether or not it plans its body.
    select(&a, &r, Some(&clips), true).unwrap();
    let speed = |r: &Recipe| build_clips(&a, r, Some(&clips)).unwrap().remove(0).report["speed"].as_f64().unwrap();
    let slow = { let mut r = r.clone(); r.0["motion"]["walkSpeed"] = json!(0.4); speed(&r) };
    assert!((slow - 0.4).abs() < 1e-6 && speed(&r) > slow, "{slow}");
    // A speed that can't be used is still an error.
    r.0["motion"]["walkSpeed"] = json!(0);
    let err = select(&a, &r, Some(&clips), true).err().unwrap();
    assert!(err.to_string().contains("/motion/walkSpeed"), "{err}");
}

#[test]
fn style_conversion_reports_malformed_values_that_fall_back() {
    let (mut r, a) = walker();
    r.0["motion"] = json!({"style":{"frequency":1.2,"duty":{"walk":"slow"}},
        "clips":{"amble":{"base":"walk","style":{"frequency":false,
            "offsets":{"fore_L":{"walk":"late"},"fake/leg":0.33}}}}});
    let only = ["amble".into()];
    let (_, plans) = select(&a, &r, Some(&only), false).unwrap();
    let report = &plans[0].report;
    assert_eq!(report["controls"]["frequency"]["value"], 1.2);
    assert_eq!(
        report["unused"],
        json!([
            "/motion/clips/amble/style/frequency",
            "/motion/clips/amble/style/offsets/fake~1leg",
            "/motion/clips/amble/style/offsets/fore_L/walk",
            "/motion/style/duty/walk"
        ])
    );
    assert!(select(&a, &r, Some(&only), true).is_err());
    assert_eq!(
        &build_clips(&a, &r, Some(&only)).unwrap()[0].report["dispatch"],
        report
    );
}
