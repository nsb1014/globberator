//! Generated clips: pace from the creature's real size and stated speed.
mod common;
use gb_core::Recipe;
use serde_json::{json, Value};

/// A trunk on `pairs` pairs of two-jointed legs.
fn walker(pairs: usize, scale: Value, motion: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("walker", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.03);
    r["spine"] = json!((0..5).map(|i| json!({"id": format!("r{i}"), "y": 0.4, "z": -0.6 + 0.3 * i as f64, "w": 0.12, "h": 0.1})).collect::<Vec<_>>());
    r["rig"] = json!({"spine": [{"name": "pelvis", "station": "r0"}, {"name": "waist", "station": "r1"}, {"name": "ribs", "station": "r2"}, {"name": "chest", "station": "r3"}]});
    r["limbs"] = json!((0..pairs).map(|i| json!({"uid": format!("leg{i}"), "role": "leg", "mount": {"bind": ["r0", "r3", i as f64 / (pairs - 1).max(1) as f64], "theta": -20},
        "segments": [[0.08, -0.16, 0.03], [0, -0.2, -0.03]], "radii": [0.04, 0.03, 0.03]})).collect::<Vec<_>>());
    // This fixture deliberately tests both speed-dependent pitch and lateral
    // load transfer with a moving articulated support chain and rolling feet.
    // Only the body carrier can translate; none of the leg spans can stretch.
    for bone in ["pelvis", "waist", "ribs", "chest"] {
        common::intent(&mut r, bone, common::swing([0.,0.,1.],[0.,1.,0.],25.,[-20.,20.]));
    }
    common::intent(&mut r, "pelvis", json!({"translation":[[-0.08,0.08],[-0.16,0.12],[-0.08,0.08]]}));
    for leg in r["limbs"].as_array_mut().unwrap() {
        leg["articulation"] = json!({
            "first":common::swing([0.,-1.,0.],[0.,0.,1.],80.,[-60.,60.]),
            "each":common::swing([0.,-1.,0.],[0.,0.,1.],110.,[-80.,80.]),
            "last":common::swing([0.,0.,1.],[0.,1.,0.],90.,[-60.,60.])
        });
    }
    if !scale.is_null() { r["scale"] = scale; }
    r["motion"] = motion;
    r
}

fn schedule(pairs:usize,stride:f64,hz:f64)->Value {
    let groups=(0..2).map(|k|(0..pairs).map(|i|format!("leg{i}_{}",if (i+k)%2==0 {"L"}else{"R"})).collect::<Vec<_>>()).collect::<Vec<_>>();
    json!({"groups":groups,"touchdownPhases":[0,0.5],"duty":0.65,"frequencyHz":hz,"stride":stride})
}

fn clip(r: Value, name: &str) -> gb_motion::clip::Clip {
    let r = Recipe::from_value(r).unwrap();
    let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    gb_motion::build_clips(&asset, &r, None).unwrap().into_iter().find(|c| c.name == name).unwrap()
}

#[test]
fn explicit_rate_and_distance_are_not_replaced_by_stock_size_heuristics() {
    for meters in [0.04,0.4,4.] {
        let c=clip(walker(3,json!({"metersPerUnit":meters}),json!({"clips":{"pace":{"supportSchedule":schedule(3,0.14,1.2)}}})),"pace");
        assert!((c.duration-1./1.2).abs()<1e-6,"{}",c.report);
        assert!((c.report["speed"].as_f64().unwrap()-0.168).abs()<1e-6,"{}",c.report);
    }
}

#[test]
fn a_body_on_many_legs_moves_by_explicit_track_and_rest_stays_still() {
    let ride = |by: f64| {
        let c = clip(walker(4, Value::Null, json!({"clips":{"act":{"from":"rest","length":1,"ground":false,"loop":true,
             "tracks":{"bone:pelvis.translation":[[0,0,0,0],[0.5,0,by,0],[1,0,0,0]]}}}})), "act");
        let mut y = vec![];
        for t in &c.tracks { if let gb_motion::clip::Channel::Translation(v) = &t.channel { let col: Vec<f32> = v.iter().map(|p| p[1]).collect(); y.push(col.iter().copied().fold(f32::MIN, f32::max) - col.iter().copied().fold(f32::MAX, f32::min)); } }
        y.into_iter().fold(0.0, f32::max)
    };
    let (on, off) = (ride(0.05), ride(0.0));
    assert!(on > 0.012 && off < 0.002, "{on} {off}");
}

/// Explicit support travel supersedes redundant legacy style stride. The
/// planner reports the ignored control rather than creating hidden motion.
#[test]
fn support_schedule_stride_precedence_is_informational_not_unused() {
    let gait = schedule(3,0.14,1.2);
    let plan = |gait: Value, style: Value, inherited: Value| {
        // Three support pairs keep the slow alternating gait feasible, so
        // strict planning tests the diagnostic independently of support gaps.
        let r = Recipe::from_value(walker(3, Value::Null, json!({"style":inherited,
            "clips":{"walk":{"supportSchedule":gait,"style":style}}}))).unwrap();
        let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
        let p = gb_motion::dispatch::plan(&asset, &r, None, true).unwrap();
        let c = &p["clips"][0];
        assert_eq!(c["unused"], json!([]), "{c}");
        c["diagnostics"].as_array().unwrap().iter().filter(|d|
            d["code"] == "motion.supportScheduleOverridesStyle" && d["path"].as_str().is_some_and(|p| p.ends_with("/stride")))
            .cloned().collect::<Vec<_>>()
    };
    for (local, inherited, want) in [
        (json!({"stride":0.4}), json!({}), Some("/motion/clips/walk/style/stride")),
        (json!({}), json!({"stride":0.4}), Some("/motion/style/stride")),
        (json!({"stride":0.4}), json!({"stride":0.8}), Some("/motion/clips/walk/style/stride")),
        (json!({"lift":0.4,"bob":0}), json!({}), None),
        (json!({}), json!({}), None),
    ] {
        let notes = plan(gait.clone(), local, inherited);
        match want {
            Some(path) => {
                assert_eq!(notes.len(), 1, "{notes:?}");
                assert_eq!(notes[0]["path"], path);
                assert_eq!(notes[0]["severity"], "info");
                assert!(notes[0]["message"].as_str().unwrap().contains("style.stride is ignored for this support schedule"));
            }
            None => assert!(notes.is_empty(), "{notes:?}"),
        }
    }
}

#[test]
fn an_explicit_hinge_track_can_move_a_mounted_panel() {
    let mut r=walker(2,Value::Null,json!({"clips":{"act":{"from":"rest","ground":false,"length":1,
        "tracks":{"bone:hinged_panel_flap.rotation":[[0,0,0,0],[0.5,40,0,0],[1,0,0,0]]}}}}));
    r["parts"].as_array_mut().unwrap().push(json!({"uid":"hinged_panel","part":"prims","orient":"surface",
        "mount":{"bind":["r2","r3",0.4],"theta":90},"params":{
            "hinges":{"flap":{"pivot":[0,0,0.04],"axis":[1,0,0],"angle":45,"role":"spine"}},
            "shapes":[{"type":"ellipsoid","center":[0,0,0],"radii":[0.03,0.02,0.05]},
                {"type":"ellipsoid","hinge":"flap","center":[0,0.025,0],"radii":[0.035,0.01,0.045]}]}}));
    common::intent(&mut r,"hinged_panel_flap",json!({"type":"hinge","axis":[1,0,0],"min":0,"max":45}));
    let c=clip(r,"act");
    assert!(c.tracks.iter().any(|t|matches!(&t.channel,gb_motion::Channel::Rotation(k) if k.windows(2).any(|q|q[0]!=q[1]))));
}

/// An upright trunk on two legs with feet that roll. Limb directions follow the
/// trunk, so down is its -z.
fn upright(motion: Value) -> Value {
    let mut r = walker(1, Value::Null, motion);
    r["spine"] = json!((0..5).map(|i| json!({"id": format!("r{i}"), "y": 0.62 + 0.12 * i as f64, "z": 0, "w": 0.11, "h": 0.09})).collect::<Vec<_>>());
    r["limbs"] = json!([{"uid": "leg", "role": "leg", "mount": {"bind": ["r0", "r3", 0.02], "theta": -10},
        "segments": [[0.05, -0.02, -0.27], [0, 0.02, -0.27], [0, -0.12, -0.03]], "radii": [0.05, 0.04, 0.03, 0.03],
        "articulation": {
            "first":common::swing([0.,0.,-1.],[0.,1.,0.],80.,[-60.,60.]),
            "each":common::swing([0.,0.,-1.],[0.,1.,0.],110.,[-80.,80.]),
            "last":common::swing([0.,-1.,0.],[0.,0.,1.],90.,[-60.,60.])
        }}]);
    r
}

/// The same on flat feet that land on the heel and leave from the toe.
fn on_soles(motion: Value) -> Value {
    let mut r = upright(motion);
    r["limbs"][0]["segments"] = json!([[0.05, -0.03, -0.25], [0, 0.03, -0.25]]);
    r["limbs"][0]["radii"] = json!([0.05, 0.04, 0.035]);
    r["limbs"][0]["stance"] = json!("plantigrade");
    r["limbs"][0]["tip"] = json!({"part": "prims", "contactMode": "anatomical", "forward": [0, -1, 0], "up": [0, 0, 1], "params": {
        "contacts": {"heel": [0, -0.09, -0.05], "sole": [0, -0.09, 0.05], "toe": [0, -0.09, 0.16]},
        "shapes": [{"type": "ellipsoid", "center": [0, -0.055, 0.055], "radii": [0.045, 0.035, 0.11]},
            {"type": "cone", "a": [0, 0.02, 0], "b": [0, -0.05, 0], "r": [0.035, 0.035]}]}});
    r
}

/// The same on long feet held flat, whose ankles run out of reach first.
fn on_long_feet(motion: Value) -> Value {
    let mut r = on_soles(motion);
    // This purposely extreme flat-foot reach control can lower the body
    // by approximately half the two 0.25-unit leg spans. That is body
    // crouch, not stretching the articulated legs.
    r["rig"]["constraints"]["pelvis"]["translation"][1][0] = json!(-0.26);
    r["motion"]["style"]["footRoll"] = json!(0);
    let tip = &mut r["limbs"][0]["tip"]["params"];
    tip["contacts"] = json!({"heel": [0, -0.09, 0.1], "sole": [0, -0.09, 0.3], "toe": [0, -0.09, 0.45]});
    tip["shapes"][0] = json!({"type": "ellipsoid", "center": [0, -0.055, 0.2], "radii": [0.045, 0.035, 0.26]});
    r
}

/// The build report, and what the gate on planted feet found for each foot in
/// the exported file.
fn stance(r: Value) -> (Value, Value) {
    let opts = gb_tools::BuildOptions { texture: 256, ao_rays: 4, ..Default::default() };
    let r = Recipe::from_value(r).unwrap();
    let b = gb_tools::build_asset(&r, &opts).unwrap();
    let gates = gb_tools::gates::check(&b.glb, &r, &b.report["validation"], None).unwrap();
    let feet = gates["gates"].as_array().unwrap().iter().find(|g| g["gate"].as_str().unwrap().starts_with("planted feet")).unwrap();
    (b.report["clips"][0].clone(), feet["detail"]["clips"].as_object().unwrap().values().next().unwrap().clone())
}

#[test]
fn feet_stay_planted_for_explicit_timing_on_unlike_support_rigs() {
    for (name, pairs, make) in [("two",1,&(|m| upright(m)) as &dyn Fn(Value) -> Value), ("soles",1,&|m| on_soles(m)), ("long feet",1,&|m| on_long_feet(m)), ("four",2,&|m| walker(2,json!({"metersPerUnit":0.3}),m)), ("eight",4,&|m| walker(4,json!({"metersPerUnit":0.3}),m))] {
        for hz in [0.8,1.2] {
            let mut timing=schedule(pairs,0.08,hz);
            if pairs==1 {timing["groups"]=json!([["leg_L"],["leg_R"]]);}
            timing["footRoll"]=json!(0);
            let (c,feet)=stance(make(json!({"clips":{"walk":{"supportSchedule":timing}}})));
            assert!(feet.as_object().is_some_and(|f| !f.is_empty() && f.values().all(|f| f["pass"] == true)), "{name}: {feet}");
            assert!((c["duration"].as_f64().unwrap()-1./hz).abs()<1e-6,"{name}: {c}");
        }
    }
}

/// A foot that dips for one key of a clip with 240 a second, between any two
/// sixtieths.
#[test]
fn a_dip_one_key_long_is_seen() {
    let go = |by: f64| {
        let at = 0.5 + 1.0 / 240.0;
        let mut r = walker(2, Value::Null, json!({"include": ["act"], "fps": 240, "clips": {"act": {"length": 1, "loop": false, "ground": true, "tracks": {
            "bone:leg0_1_L.translation": [[0, 0, 0, 0], [at - 1.0 / 240.0, 0, 0, 0], [at, 0, -by, 0], [at + 1.0 / 240.0, 0, 0, 0], [1, 0, 0, 0]]}}}}));
        // The deliberate negative floor-contact test moves exactly this
        // joint along Y for one key, not an unintended rigid-span error.
        common::intent(&mut r,"leg0_1_L",json!({"translation":[[0,0],[-0.1,0],[0,0]]}));
        r["expectations"] = json!({"clips": ["act"]});
        stance(r).1
    };
    let (dip, still) = (go(0.1), go(0.0));
    assert!(still.as_object().unwrap().values().all(|f| f["pass"] == true) && dip["leg0_L"]["pass"] == false, "{dip}\n{still}");
    let at = dip.as_object().unwrap().values().map(|f| (f["sink"].as_f64().unwrap(), f["sinkTime"].as_f64().unwrap())).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    assert!((at.1 - 0.5 - 1.0 / 240.0).abs() < 1e-3 && at.0 > 0.05, "{at:?}");
}

/// Routes offered by `motion list` are structurally valid, but not promised to meet every
/// joint's declared authority before baking. Blocked routes do not bake, on a
/// walker, a rig without legs and a body without a spine. A clip of the recipe's own counts as it
/// is written there. Listing isolates each source closure, but the full malformed
/// recipe remains invalid even when selecting only a good closure.
#[test]
fn the_list_offers_only_declared_structural_routes() {
    let clips = json!({"idle": {"copy": "nowhere"}, "stroll": {"from":"rest","ground":false,"length":1,"tracks":{}}, "lost": {"copy": "nowhere"}, "again": {"copy": "stroll"}});
    let mut walker = common::sitter();
    walker["motion"] = json!({"clips": clips});
    let mut swimmer = common::seal();
    swimmer["motion"] = json!({"clips": {"nod": {"from":"rest","ground":false,"length": 1, "loop": true, "tracks": {}}, "nods": {"copy": "nod"}, "none": {"copy": "gone"}}});
    let core = json!({"format": "globberator.recipe", "body": common::star(5, false), "clay": {"voxel": 0.02},
        "motion": {"clips": {"crawl":{"from":"rest","ground":false,"length":1,"tracks":{}},"slow": {"copy": "crawl", "speed": 0.5}, "none": {"copy": "gone"}}}});
    for (what, r, has, not) in [
        ("walker", walker, vec!["stroll", "again"], vec!["idle", "lost", "fly","walk","run"]),
        ("swimmer", swimmer, vec!["nod", "nods"], vec!["none", "idle","walk_left", "turn_left_90", "trot"]),
        ("core", core, vec!["crawl", "slow"], vec!["none", "idle", "walk", "turn_left_90"]),
    ] {
        let source = r;
        let r = Recipe::from_value(source.clone()).unwrap();
        let v = gb_tools::playable::list(&r).unwrap();
        let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
        assert_eq!(v["verification"]["state"],"notBaked");
        let bakes = |n: &str| gb_motion::build_clips(&asset, &r, Some(&[n.to_string()]));
        let names = |k: &str| -> Vec<String> { match &v[k] { Value::Array(a) => a.iter().map(|n| n.as_str().unwrap().into()).collect(), o => o.as_object().map(|m|m.keys().cloned().collect()).unwrap_or_default() } };
        let (good, bad) = ([names("available"), names("provisional")].concat(), names("blocked"));
        for n in &good {
            assert!(bakes(n).is_err(),"{what}: the whole malformed recipe must be rejected even when selecting {n}");
            let mut closure = source.clone();
            let declared = source["motion"]["clips"].as_object().unwrap();
            let mut isolated = serde_json::Map::new();
            let mut next = Some(n.as_str());
            while let Some(name) = next {
                let clip = declared.get(name).unwrap();
                assert!(isolated.insert(name.into(), clip.clone()).is_none(),"unexpected source cycle");
                next = clip.get("copy").and_then(Value::as_str);
            }
            closure["motion"]["clips"] = Value::Object(isolated);
            let isolated_recipe = Recipe::from_value(closure).unwrap();
            let isolated_asset = gb_rig::assemble(&isolated_recipe,&Default::default()).unwrap();
            assert!(gb_motion::build_clips(&isolated_asset,&isolated_recipe,Some(&[n.clone()])).is_ok(),"{what}: {n} closure {v}");
        }
        for n in &bad { assert!(bakes(n).is_err(), "{what}: {n} bakes, and is blocked: {}", v["blocked"][n]); }
        for n in has { assert!(good.iter().any(|g| g == n), "{what} {n}: {v}"); }
        for n in not { assert!(!good.iter().any(|g| g == n) && bakes(n).is_err(), "{what} {n}: {v}"); }
    }
}

#[test]
fn retired_recipe_fields_and_missing_copy_sources_fail_even_without_strict_planning() {
    let invalid=[
        json!({"base":"walk","tracks":{}}),
        json!({"from":"idle","tracks":{}}),
        json!({"style":{"stride":0.7}}),
        json!({"gait":{"groups":"alternating"}}),
        json!({"supportSchedule":{"groups":"alternating","touchdownPhases":[0,0.5],"duty":0.6,"frequencyHz":1.2,"stride":0.14}}),
        json!({"supportSchedule":{"groups":[["leg0_L","leg1_R"],["leg1_L","leg0_R"]],"duty":0.6,"frequencyHz":1.2,"stride":0.14}}),
        json!({"copy":"walk"})];
    for bad in invalid {
        // Test both direct selection and traversal through a named copy.
        for selected in ["bad","alias"]{
            let v=walker(2,Value::Null,json!({"include":[selected],"clips":{"bad":bad,"alias":{"copy":"bad"}}}));
            let checked=Recipe::from_value(v).and_then(|r|gb_rig::assemble(&r,&Default::default()).and_then(|asset|gb_motion::build_clips(&asset,&r,None).map(|_|())));
            assert!(checked.is_err(),"retired spec accepted through {selected}: {bad}");
        }
    }
}
