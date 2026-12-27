use gb_core::Recipe;
use gb_motion::{build_clips, dispatch::select};
use serde_json::{json, Value};

#[path = "../../gb-tools/tests/common/bodies.rs"]
mod bodies;

fn walker() -> (Recipe, gb_rig::Asset) {
    let mut recipe = Recipe::from_value(bodies::walker("walker")).unwrap();
    recipe.0["clay"]["voxel"] = json!(0.019);
    let asset = gb_rig::assemble(&recipe, &Default::default()).unwrap();
    (recipe, asset)
}

// Resolved support keys and touchdown phases are authored explicitly. The
// four-beat control has three contacts at slow speed; the paired control
// deliberately exercises the dynamic two-contact balance criterion.
fn slow_schedule(hz: f64, stride: f64) -> Value {
    json!({"groups":[["fore_L"],["hind_R"],["fore_R"],["hind_L"]],
        "touchdownPhases":[0,0.25,0.5,0.75],"duty":0.75,"frequencyHz":hz,"stride":stride})
}

fn paired_schedule(hz: f64, stride: f64, duty: f64) -> Value {
    json!({"groups":[["fore_L","hind_R"],["fore_R","hind_L"]],
        "touchdownPhases":[0,0.5],"duty":duty,"frequencyHz":hz,"stride":stride})
}

#[test]
fn restyled_and_explicit_schedules_match_recording() {
    let (mut r, a) = walker();
    r.0["motion"] = json!({"wholeBody":true, "clips":{
        "amble":{"supportSchedule":slow_schedule(1.2,0.16),"style":{"lift":0.8}},
        "walk":{"from":"rest","length":1,"loop":true,"tracks":{}},
        "trot":{"supportSchedule":{"groups":[["fore_L","hind_R"],["fore_R","hind_L"]],
            "touchdownPhases":[0,0.5],"period":0.41,"duty":0.48,"stride":0.14,"aerial":true}},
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
            json!({"supportSchedule":slow_schedule(1.2,0.16),"style":{"lft":0.5}}),
            "/style/lft",
        ),
        (
            "trot",
            json!({"supportSchedule":{"groups":[["fore_L","hind_R"],["fore_R","hind_L"]],"touchdownPhases":[0,"late"],"duty":0.6,"period":1,"stride":0.16}}),
            "motion.clips.trot.supportSchedule.touchdownPhases[1]",
        ),
        (
            "trot",
            json!({"legs":{"hindleg":{"girdleCycl":3}}}),
            "motion.legacyControls: motion.clips.trot.legs is retired",
        ),
        (
            "action",
            json!({"supportSchedule":slow_schedule(1.2,0.16),"overlay":{"bone:gone.rotation":[[0,0,0,0]]}}),
            "bone:gone.rotation",
        ),
        (
            "walk",
            // Deliberately infeasible: two-contact timing at slow speed.
            json!({"supportSchedule":paired_schedule(1.2,0.16,0.6)}),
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
    r.0["motion"] = json!({"wholeBody":true,"style":{"lift":1.1},
        "clips":{"brisk":{"supportSchedule":paired_schedule(2.1,1.4/2.1,0.6),"style":{"lift":1.2}}}});
    let clips = ["brisk".into()];
    let (_, plan) = select(&a, &r, Some(&clips), true).unwrap();
    let dispatch = &plan[0].report;
    assert_eq!(dispatch["controls"]["lift"]["overrides"], 1.1);
    assert_eq!(dispatch["controls"]["lift"]["value"], 1.2);
    assert!((dispatch["schedule"]["frequencyHz"].as_f64().unwrap()-2.1).abs()<1e-8);
    assert_eq!(
        dispatch["schedule"]["stability"]["criterion"],
        "predictedCaptureRegion"
    );
    assert_eq!(dispatch["schedule"]["minimumSupportCount"], 2);
    let clip = build_clips(&a, &r, Some(&clips)).unwrap().remove(0);
    assert_eq!(&clip.report["dispatch"], dispatch);
    assert!((clip.report["speed"].as_f64().unwrap() - 1.4).abs() < 1e-8);
    r.0["motion"]["clips"]["brisk"]["style"]["wholeBody"] = json!(false);
    // Explicit travel and clock determine speed whether or not whole-body
    // coordination is enabled.
    select(&a, &r, Some(&clips), true).unwrap();
    let speed = |r: &Recipe| build_clips(&a, r, Some(&clips)).unwrap().remove(0).report["speed"].as_f64().unwrap();
    let slow = { let mut r = r.clone(); r.0["motion"]["clips"]["brisk"]["supportSchedule"]["stride"] = json!(0.4/2.1); speed(&r) };
    assert!((slow - 0.4).abs() < 1e-6 && speed(&r) > slow, "{slow}");
    // A speed that can't be used is still an error.
    r.0["motion"]["clips"]["brisk"]["supportSchedule"]["stride"] = json!(0);
    let err = select(&a, &r, Some(&clips), true).err().unwrap();
    assert!(err.to_string().contains("supportSchedule.stride"), "{err}");
}

#[test]
fn style_conversion_reports_malformed_values_that_fall_back() {
    let (mut r, a) = walker();
    r.0["motion"] = json!({"style":{"lift":1.2,"duty":{"walk":"slow"},
        "offsets":{"fore_L":{"walk":"late"},"fake/leg":0.33}},
        "clips":{"amble":{"supportSchedule":slow_schedule(1.2,0.16),
            "style":{"lift":false,"frequency":false,"offsets":{"fore_L":{"walk":"late"}}}}}});
    let only = ["amble".into()];
    let (_, plans) = select(&a, &r, Some(&only), false).unwrap();
    let report = &plans[0].report;
    assert_eq!(report["controls"]["lift"]["value"], 1.2);
    assert!((report["schedule"]["frequencyHz"].as_f64().unwrap()-1.2).abs()<1e-8);
    assert_eq!(
        report["unused"],
        json!([
            "/motion/clips/amble/style/lift",
            "/motion/style/duty/walk",
            "/motion/style/offsets/fake~1leg",
            "/motion/style/offsets/fore_L/walk"
        ])
    );
    // The schedule owns rate and timing, even if the redundant per-clip
    // style controls are malformed. Report both overridden paths explicitly.
    let diagnostics = report["diagnostics"].as_array().unwrap();
    for path in ["/motion/clips/amble/style/frequency", "/motion/clips/amble/style/offsets"] {
        assert!(diagnostics.iter().any(|d| d["code"] == "motion.supportScheduleOverridesStyle" && d["path"] == path));
    }
    assert!(select(&a, &r, Some(&only), true).is_err());
    assert_eq!(
        &build_clips(&a, &r, Some(&only)).unwrap()[0].report["dispatch"],
        report
    );
}
