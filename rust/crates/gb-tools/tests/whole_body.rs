use gb_core::Recipe;
use serde_json::json;

#[test]
fn support_transfer_is_opt_in_and_repeatable() {
    for pairs in [1, 2, 3] {
        let mut v = gb_tools::ops::new_recipe("transfer", "quadruped").unwrap();
        v["clay"]["voxel"] = json!(0.019);
        v["motion"]["include"] = json!(["walk"]);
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
