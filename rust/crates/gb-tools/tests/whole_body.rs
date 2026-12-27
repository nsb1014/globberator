#[path = "common/bodies.rs"]
mod bodies;
use gb_core::Recipe;
use serde_json::{json,Value};


// Explicit clock, travel and footfall table for each numerical control.
// Values preserve the deliberately crowded/rapid prior measured trials,
// not a generic species gait or runtime inference.
fn schedule(case:&str)->Value {
    let (feet, offsets,duty,hz,speed):(&[&str], &[f64], f64,f64,f64)=match case {
        "one"=>(&["hind_L","hind_R"],&[0.,0.5],0.75,1.2,0.2),
        "four"=>(&["fore_L","fore_R","hind_L","hind_R"],&[0.8315852104078305,0.3316476162413694,0.07498441204225836,0.5750164863261537],0.8315852104078305,2.1139207736212438,1.1031095121975232),
        "six"=>(&["fore_L","fore_R","hind_L","hind_R","middle_L","middle_R"],&[0.7402365402269928,0.24034809881259778,0.3968448694173904,0.8967350589092173,0.5691188524920138,0.06906812204891266],0.7402365402269928,2.1615748609108043,1.4573333677010296),
        "crossing"=>(&["fore_L","fore_R","hind_L","hind_R","middle_L","middle_R"],&[0.7854913517429236,0.28537979315731854,0.11963555550833771,0.6197461022893976,0.9551362532127008,0.45518591422770993],0.7854913517429236,1.251912106944174,0.844038908793513),
        "brisk"=>(&["fore_L","fore_R","hind_L","hind_R"],&[0.6645779047405491,0.403214217429921,0.15804511932562226,0.8964018448632066],0.6645779047405491,3.6993613538371766,1.4),
        _=>panic!("unknown fixture")
    };
    json!({"groups":feet.iter().map(|f|vec![f]).collect::<Vec<_>>(),"touchdownPhases":offsets.iter().map(|p|(-p).rem_euclid(1.)).collect::<Vec<_>>(),"duty":duty,"frequencyHz":hz,"stride":speed/hz})
}
fn set_motion(v:&mut Value,case:&str,whole:bool) {
    v["motion"]=json!({"include":["walk"],"clips":{"walk":{"supportSchedule":schedule(case),"style":{"wholeBody":whole}}}});
}


/// A per-clip explicit support schedule uses the actual physical scale
/// just as a project-wide whole-body opt-in does. Neither is allowed to
/// infer a one-metre unit and inadvertently reduce requested speed.
#[test]
fn a_local_support_schedule_uses_the_same_physical_scale_as_global_opt_in() {
    let mut v=bodies::walker("scaled support control");
    v["clay"]["voxel"]=json!(0.019);
    set_motion(&mut v,"four",true);
    let plan=|v:Value|{
        let r=Recipe::from_value(v).unwrap();
        let a=gb_rig::assemble(&r,&Default::default()).unwrap();
        let scale=gb_rig::scale::resolve_scale(&a,&r,None).unwrap().meters_per_unit;
        let p=gb_motion::dispatch::plan(&a,&r,None,true).unwrap();
        let row=p["clips"][0]["schedule"].clone();
        assert!((row["metersPerUnit"].as_f64().unwrap()-scale).abs()<1e-12);
        assert!((scale-1.).abs()>0.1,"control must not use one metre per unit");
        row
    };
    let local=plan(v.clone());
    v["motion"]["wholeBody"]=json!(true);
    assert_eq!(local,plan(v));
}

#[test]
fn support_transfer_is_opt_in_and_repeatable() {
    for pairs in [1, 2, 3] {
        let mut v = bodies::walker("transfer");
        v["clay"]["voxel"] = json!(0.019);

        if pairs == 1 {
            v["limbs"].as_array_mut().unwrap().remove(0);
        }
        if pairs == 3 {
            let mut mid = v["limbs"][0].clone();
            mid["uid"] = json!("middle");
            mid["mount"]["bind"] = json!(["r3", "r4", 0.1]);
            v["limbs"].as_array_mut().unwrap().push(mid);
        }
        set_motion(&mut v,["one","four","six"][pairs-1],false);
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
                    if pairs == 3 && r.0["motion"]["clips"]["walk"]["style"]["wholeBody"] == true {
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
        r.0["motion"]["clips"]["walk"]["style"]["wholeBody"] = json!(false);
        assert_eq!(baseline, sample(&r, 2));
        r.0["motion"]["clips"]["walk"]["style"]["wholeBody"] = json!(true);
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
    set_motion(&mut v,"crossing",true);
    let r = Recipe::from_value(v).unwrap();
    let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    let clip = gb_motion::build_clips(&asset, &r, None).unwrap().remove(0);
    let c = &clip.report["wholeBodyCorrection"];
    println!("{c}");
    assert!(c["maxPenetration"].as_f64().unwrap().max(c["maxSweptPenetration"].as_f64().unwrap()) > 1e-3, "{c}");
}

#[test]
fn lengthening_one_pair_replans_reach_without_replacing_authored_timing() {
    for pairs in [2,3] {
        let mut v = bodies::walker("fitted walk");
        if pairs == 3 {
            let mut mid=v["limbs"][0].clone();mid["uid"]=json!("middle");
            mid["mount"]["bind"]=json!(["r3","r4",0.1]);v["limbs"].as_array_mut().unwrap().push(mid);
        }
        set_motion(&mut v,if pairs==2{"four"}else{"six"},true);
        let plan=|v:Value|{
            let r=Recipe::from_value(v).unwrap();
            let a=gb_rig::assemble(&r,&Default::default()).unwrap();
            let p=gb_motion::dispatch::plan(&a,&r,None,true).unwrap();
            p["clips"][0].clone()
        };
        let normal=plan(v.clone());
        for segment in v["limbs"][0]["segments"].as_array_mut().unwrap() {
            segment[1]=json!(1.08*segment[1].as_f64().unwrap());
        }
        let longer=plan(v);
        let old=&normal["schedule"];let new=&longer["schedule"];
        assert_eq!(old["frequencyHz"],new["frequencyHz"]);
        assert_eq!(old["supports"].as_array().unwrap().len(),2*pairs);
        assert_eq!(new["supports"].as_array().unwrap().len(),2*pairs);
        assert!(old["supports"].as_array().unwrap().iter().zip(new["supports"].as_array().unwrap()).any(|(a,b)| a["limb"]==b["limb"] && a["length"]!=b["length"]));
        for (a,b) in old["supports"].as_array().unwrap().iter().zip(new["supports"].as_array().unwrap()){
            assert_eq!(a["offset"],b["offset"],"authored support timing must stay fixed");
        }
    }
}

#[test]
fn brisk_walk_separates_opposite_hind_legs_without_moving_stance_feet() {
    let mut v = bodies::walker("brisk walk");
    v["clay"]["voxel"] = json!(0.019);
    set_motion(&mut v,"brisk",true);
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
