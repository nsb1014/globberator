#[path = "common/bodies.rs"]
mod bodies;
use gb_core::Recipe;
use serde_json::json;

#[test]
fn support_transfer_is_opt_in_and_repeatable() {
    for pairs in [1, 2, 3] {
        let mut v = bodies::walker("transfer");
        v["clay"]["voxel"] = json!(0.019);
        v["motion"]["include"] = json!(["walk"]);
        // A step rate at which six close legs can be kept apart. At many
        // others their knees still cross.
        v["motion"]["style"]["frequency"] = json!(1.2);
        if pairs == 1 {
            v["limbs"].as_array_mut().unwrap().remove(0);
        }
        if pairs == 3 {
            let mut mid = v["limbs"][0].clone();
            mid["uid"] = json!("middle");
            mid["mount"]["bind"] = json!(["r3", "r4", 0.1]);
            v["limbs"].as_array_mut().unwrap().push(mid);
        }
        let mut r = Recipe::from_value(v).unwrap();
        let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
        let sample = |r: &Recipe, threads| {
            rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap()
                .install(|| {
                    let clip = gb_motion::build_clips(&asset, r, None).unwrap().remove(0);
                    assert_eq!(clip.name, "walk");
                    if pairs == 3 && r.0["motion"]["wholeBody"] == true {
                        // The middle and rear knees used to overlap despite
                        // a valid footprint schedule. Check both keys and
                        // inter-key sweeps at their unpadded proxy radii.
                        let c = &clip.report["wholeBodyCorrection"];
                        assert!(c["maxKneeSwivelDeg"].as_f64().unwrap() > 0., "{c}");
                        assert!(c["maxPenetration"].as_f64().unwrap() < 1e-5, "{c}");
                        assert!(c["maxSweptPenetration"].as_f64().unwrap() < 1e-5, "{c}");
                        assert!(c["maxPlantedError"].as_f64().unwrap() < 1e-5, "{c}");
                        assert!(c["passes"].as_u64().unwrap() <= 4, "{c}");
                    }
                    let mut x = vec![];
                    for t in clip.tracks {
                        if let gb_motion::Channel::Translation(keys) = t.channel {
                            if asset
                                .layout
                                .trunk
                                .names
                                .iter()
                                .any(|s| asset.bone_index[s] == t.bone)
                            {
                                x.extend(keys.iter().map(|p| p[0]));
                            }
                        }
                    }
                    (x, clip.duration)
                })
        };
        let baseline = sample(&r, 1);
        r.0["motion"]["wholeBody"] = json!(false);
        assert_eq!(baseline, sample(&r, 2));
        r.0["motion"]["wholeBody"] = json!(true);
        let active = sample(&r, 1);
        assert_eq!(active, sample(&r, 2));
        assert_eq!(baseline.1, active.1);
        if pairs == 1 {
            assert_eq!(baseline, active)
        } else {
            assert!(active.0.iter().all(|x| x.is_finite()));
            assert_ne!(baseline.0, active.0);
        }
    }
}

/// At this rate six close legs can't all be kept apart. The clip is still made, and its report
/// says how far the legs go into each other.
#[test]
fn a_crossing_that_is_left_is_reported() {
    let mut v = bodies::six_legs("crossing");
    v["clay"]["voxel"] = json!(0.019);
    v["limbs"][2]["mount"]["bind"] = json!(["r3", "r4", 0.1]);
    v["motion"]["include"] = json!(["walk"]);
    v["motion"]["style"]["frequency"] = json!(0.695);
    v["motion"]["wholeBody"] = json!(true);
    let r = Recipe::from_value(v).unwrap();
    let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    let clip = gb_motion::build_clips(&asset, &r, None).unwrap().remove(0);
    let c = &clip.report["wholeBodyCorrection"];
    println!("{c}");
    assert!(c["maxPenetration"].as_f64().unwrap().max(c["maxSweptPenetration"].as_f64().unwrap()) > 1e-3, "{c}");
}

#[test]
fn lengthening_one_pair_replans_four_and_six_support_walks() {
    use gb_core::math::{len, sub};
    use gb_motion::anim::{AnimRig, Animator};

    for pairs in [2, 3] {
        let mut v = bodies::walker("fitted walk");
        v["clay"]["voxel"] = json!(0.019);
        v["motion"]["wholeBody"] = json!(true);
        v["motion"]["include"] = json!(["walk"]);
        if pairs == 3 {
            let mut mid = v["limbs"][0].clone();
            mid["uid"] = json!("middle");
            mid["mount"]["bind"] = json!(["r3", "r4", 0.1]);
            v["limbs"].as_array_mut().unwrap().push(mid);
        }
        let build = |v| {
            let recipe = Recipe::from_value(v).unwrap();
            let asset = gb_rig::assemble(&recipe, &Default::default()).unwrap();
            Animator::new(AnimRig::from_asset(&asset, &recipe).unwrap())
        };
        let normal = build(v.clone());
        for segment in v["limbs"][0]["segments"].as_array_mut().unwrap() {
            segment[1] = json!(1.08 * segment[1].as_f64().unwrap());
        }
        let mut longer = build(v);
        let old = normal.walk_plan.unwrap();
        let plan = longer.walk_plan.clone().unwrap();
        let report = plan.to_json();
        assert_eq!(plan.supports.len(), 2 * pairs);
        assert_ne!(old.stride, plan.stride);
        assert_ne!(old.frequency, plan.frequency);
        assert!(old
            .supports
            .iter()
            .zip(&plan.supports)
            .any(|(a, b)| { a.limb == b.limb && (a.offset - b.offset).abs() > 1e-5 }));
        assert_eq!(report["feasible"], true, "{pairs} pairs: {report}");
        assert!(longer.play("walk"));
        let mut worst = 0f64;
        for _ in 0..350 {
            longer.step(1. / (125. * plan.frequency));
            for &si in &longer.legs {
                let state = &longer.st[si];
                let phase = (longer.gait_clock + state.offset).rem_euclid(1.);
                let edge = (phase - plan.duty).abs().min(phase).min(1. - phase);
                if edge > 1e-7 {
                    assert_eq!(state.swinging, phase >= plan.duty);
                }
                if state.swinging {
                    continue;
                }
                let contact_in_travel_space = longer.world.apply(longer.contact(si));
                worst = worst.max(len(sub(contact_in_travel_space, state.plant)));
            }
        }
        assert!(
            worst < 0.045 * longer.leg_len,
            "{pairs} pairs: worst planted error {worst}; {report}"
        );
    }
}

#[test]
fn brisk_walk_separates_opposite_hind_legs_without_moving_stance_feet() {
    let mut v = bodies::walker("brisk walk");
    v["clay"]["voxel"] = json!(0.019);
    v["motion"] = json!({
        "include":["walk"], "wholeBody":true, "walkSpeed":1.4, "style":{"frequency":2.1}
    });
    let recipe = Recipe::from_value(v).unwrap();
    let asset = gb_rig::assemble(&recipe, &Default::default()).unwrap();
    let clip = gb_motion::build_clips(&asset, &recipe, None)
        .unwrap()
        .remove(0);
    let c = &clip.report["wholeBodyCorrection"];
    // Swing-only correction left 0.001417 recipe units of hind_L/hind_R overlap.
    assert!(c["maxPenetration"].as_f64().unwrap() < 1e-5, "{c}");
    assert!(c["maxSweptPenetration"].as_f64().unwrap() < 1e-5, "{c}");
    assert!(c["maxPlantedError"].as_f64().unwrap() < 1e-5, "{c}");
    assert!(c["maxKneeSwivelDeg"].as_f64().unwrap() < 5., "{c}");
    assert!(c["passes"].as_u64().unwrap() <= 4, "{c}");
}
