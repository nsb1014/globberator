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

fn clip(r: Value, name: &str) -> gb_motion::clip::Clip {
    let r = Recipe::from_value(r).unwrap();
    let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    gb_motion::quadruped::build_clips(&asset, &r, None).unwrap().into_iter().find(|c| c.name == name).unwrap()
}

#[test]
fn a_stated_size_sets_how_fast_the_legs_step_and_a_stated_speed_slows_them() {
    let walk = |scale: Value, speed: Value| {
        let mut m = json!({"include": ["walk"]});
        if !speed.is_null() { m["walkSpeed"] = speed; }
        let c = clip(walker(2, scale, m), "walk");
        (c.duration, c.report["speed"].as_f64().unwrap())
    };
    let plain = walk(Value::Null, Value::Null);
    let small = walk(json!({"metersPerUnit": 0.04}), Value::Null);
    let large = walk(json!({"metersPerUnit": 4}), Value::Null);
    assert!((small.0 / plain.0 - 0.2).abs() < 0.02 && (large.0 / plain.0 - 2.0).abs() < 0.1, "{plain:?} {small:?} {large:?}");
    // A quarter of the speed: half as often, half as far.
    let slow = walk(Value::Null, json!(plain.1 / 4.0));
    assert!((slow.0 / plain.0 - 2.0).abs() < 0.1 && (slow.1 / plain.1 - 0.25).abs() < 0.02, "{plain:?} {slow:?}");
}

#[test]
fn a_body_on_many_legs_moves_and_bob_zero_stills_it() {
    let ride = |bob: f64| {
        let c = clip(walker(4, Value::Null, json!({"include": ["walk"], "style": {"bob": bob}})), "walk");
        let mut y = vec![];
        for t in &c.tracks { if let gb_motion::clip::Channel::Translation(v) = &t.channel { let col: Vec<f32> = v.iter().map(|p| p[1]).collect(); y.push(col.iter().copied().fold(f32::MIN, f32::max) - col.iter().copied().fold(f32::MAX, f32::min)); } }
        y.into_iter().fold(0.0, f32::max)
    };
    let (on, off) = (ride(1.0), ride(0.0));
    assert!(on > 0.012 && off < 0.002, "{on} {off}");
}

/// Explicit gait stride specifies travel, while style stride can still
/// affect a speed-responsive hinge through the animator's run speed.
#[test]
fn gait_stride_precedence_is_informational_not_unused() {
    let gait = json!({"groups":"alternating","duty":0.6,"frequencyHz":1.2,"stride":0.14});
    let plan = |gait: Value, style: Value, inherited: Value| {
        // Three support pairs keep the slow alternating gait feasible, so
        // strict planning tests the diagnostic independently of support gaps.
        let r = Recipe::from_value(walker(3, Value::Null, json!({"style":inherited,
            "clips":{"walk":{"gait":gait,"style":style}}}))).unwrap();
        let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
        let p = gb_motion::dispatch::plan(&asset, &r, None, true).unwrap();
        let c = &p["clips"][0];
        assert_eq!(c["unused"], json!([]), "{c}");
        c["diagnostics"].as_array().unwrap().iter().filter(|d|
            d["code"] == "motion.gaitOverridesStyle" && d["path"].as_str().is_some_and(|p| p.ends_with("/stride")))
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
                assert!(notes[0]["message"].as_str().unwrap().contains("may still affect"));
            }
            None => assert!(notes.is_empty(), "{notes:?}"),
        }
    }
    let mut no_stride = gait.clone();
    no_stride.as_object_mut().unwrap().remove("stride");
    assert!(plan(no_stride, json!({"stride":0.4}), json!({})).is_empty());
    let mut no_rate = gait;
    no_rate.as_object_mut().unwrap().remove("frequencyHz");
    assert_eq!(plan(no_rate, json!({"stride":0.4}), json!({})).len(), 1);
}

#[test]
fn style_stride_can_still_move_a_hinge_in_an_explicit_gait() {
    let build = |hinge: bool, style: Value| {
        let mut r = walker(2, Value::Null, json!({"clips":{"walk":{
            "gait":{"groups":"alternating","duty":0.6,"frequencyHz":1.2,"stride":0.14},"style":style}}}));
        if hinge {
            r["parts"].as_array_mut().unwrap().push(json!({"uid":"hinged_panel","part":"prims","orient":"surface",
                "mount":{"bind":["r2","r3",0.4],"theta":90},"params":{
                    "hinges":{"flap":{"pivot":[0,0,0.04],"axis":[1,0,0],"angle":45,"role":"spine"}},
                    "shapes":[{"type":"ellipsoid","center":[0,0,0],"radii":[0.03,0.02,0.05]},
                        {"type":"ellipsoid","hinge":"flap","center":[0,0.025,0],"radii":[0.035,0.01,0.045]}]}}));
            // A dorsal surface seat on the straight +Z trunk has its X
            // hinge along world X. The stated flap amplitude is 45 degrees.
            common::intent(&mut r,"hinged_panel_flap",json!({"type":"hinge","axis":[1,0,0],"min":0,"max":45}));
        }
        let r = Recipe::from_value(r).unwrap();
        let b = gb_tools::build_asset(&r,&gb_tools::BuildOptions {root_motion:true,texture:64,ao_rays:4,
            triangles:vec![12000,5000,2000],..Default::default()}).unwrap();
        assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
        assert!((b.report["clips"][0]["speed"].as_f64().unwrap()-0.168).abs()<1e-9);
        assert_eq!(b.report["clips"][0]["dispatch"]["unused"], json!([]));
        b.glb
    };
    assert!(build(false,json!({})) == build(false,json!({"stride":0.4})));
    let plain = gb_gltf::Glb::parse(&build(true,json!({}))).unwrap();
    let styled = gb_gltf::Glb::parse(&build(true,json!({"stride":0.4}))).unwrap();
    let rotations = |g: &gb_gltf::Glb| {
        let a = &g.json["animations"][0];
        let c = a["channels"].as_array().unwrap().iter().find(|c|
            c["target"]["path"] == "rotation" &&
            g.json["nodes"][c["target"]["node"].as_u64().unwrap() as usize]["name"] == "hinged_panel_flap").unwrap();
        g.read(a["samplers"][c["sampler"].as_u64().unwrap() as usize]["output"].as_u64().unwrap() as usize).unwrap().0
    };
    let (a,b) = (rotations(&plain),rotations(&styled));
    assert_eq!(a.len(),b.len());
    let difference = a.chunks_exact(4).zip(b.chunks_exact(4)).map(|(a,b)| {
        let dot = a.iter().zip(b).map(|(x,y)|x*y).sum::<f64>().abs();
        let norms = (a.iter().map(|x|x*x).sum::<f64>()*b.iter().map(|x|x*x).sum::<f64>()).sqrt();
        (2.*(dot/norms).min(1.).acos()).to_degrees()
    }).fold(0.,f64::max);
    assert!(difference>1., "speed-responsive hinge changed only {difference} degrees");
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
fn feet_stay_planted_at_any_stated_speed_and_a_limit_is_told() {
    for (name, make) in [("two", &(|m| upright(m)) as &dyn Fn(Value) -> Value), ("soles", &|m| on_soles(m)), ("long feet", &|m| on_long_feet(m)), ("four", &|m| walker(2, json!({"metersPerUnit": 0.3}), m)), ("eight", &|m| walker(4, json!({"metersPerUnit": 0.3}), m))] {
        let walk = |speed: Value, style: Value| {
            let mut m = json!({"include": ["walk"], "style": style});
            if !speed.is_null() { m["walkSpeed"] = speed; }
            let (clip, feet) = stance(make(m));
            assert!(feet.as_object().is_some_and(|f| !f.is_empty() && f.values().all(|f| f["pass"] == true)), "{name}: {feet}");
            clip
        };
        let speed = |c: &Value| c["speed"].as_f64().unwrap();
        let natural = walk(Value::Null, json!({}));
        let slow = walk(json!(0.4 * speed(&natural)), json!({}));
        assert!((speed(&slow) / speed(&natural) - 0.4).abs() < 0.01, "{name}: {slow}");
        assert_eq!(slow["dispatch"]["controls"]["walkSpeed"]["clamped"], false, "{name}");
        let fast = walk(json!(20.0 * speed(&natural)), json!({}));
        let control = &fast["dispatch"]["controls"]["walkSpeed"];
        assert!(control["clamped"] == true && control["limit"].is_string() && speed(&fast) < 3.0 * speed(&natural), "{name}: {control}");
        assert!(fast["dispatch"]["diagnostics"].as_array().unwrap().iter().any(|d| d["code"] == "motion.speedLimited"), "{name}: {}", fast["dispatch"]);
        assert_eq!(control["limit"] == "the reach of leg_L", name == "long feet", "{name}: {control}");
        // A stated rate of 1 is a stated rate.
        let set = walk(json!(0.4 * speed(&natural)), json!({"frequency": 1}));
        let same = |a: &Value, b: &Value| (a["duration"].as_f64().unwrap() / b["duration"].as_f64().unwrap() - 1.0).abs() < 0.03;
        assert!(same(&set, &natural) && !same(&slow, &natural), "{name}: {} {} {}", set["duration"], slow["duration"], natural["duration"]);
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
/// is written there, and one that is wrong leaves the others alone.
#[test]
fn the_list_offers_structural_routes_not_verified_motion() {
    let clips = json!({"idle": {"copy": "nowhere"}, "stroll": {"base": "walk", "style": {"stride": 0.8}}, "lost": {"base": "nowhere"}, "again": {"copy": "stroll"}});
    let mut walker = common::sitter();
    walker["motion"] = json!({"clips": clips});
    let mut swimmer = common::seal();
    swimmer["motion"] = json!({"clips": {"nod": {"from":"idle","length": 1, "loop": true, "tracks": {"body_pitch": [[0, 0], [0.5, 5], [1, 0]]}}, "nods": {"copy": "nod"}, "none": {"copy": "gone"}}});
    let core = json!({"format": "globberator.recipe", "body": common::star(5, false), "clay": {"voxel": 0.02},
        "motion": {"locomotion": "crawl", "clips": {"slow": {"copy": "crawl", "speed": 0.5}, "none": {"copy": "gone"}}}});
    for (what, r, has, not) in [
        ("walker", walker, vec!["walk", "stroll", "again", "walk_left", "run_back", "turn_left_90", "walk_turn_right"], vec!["idle", "lost", "fly"]),
        ("swimmer", swimmer, vec!["idle", "nod", "nods"], vec!["none", "walk_left", "turn_left_90", "trot"]),
        ("core", core, vec!["idle", "crawl", "slow"], vec!["none", "walk", "turn_left_90"]),
    ] {
        let r = Recipe::from_value(r).unwrap();
        let v = gb_tools::playable::list(&r).unwrap();
        let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
        assert_eq!(v["verification"]["state"],"notBaked");
        let bakes = |n: &str| gb_motion::build_clips(&asset, &r, Some(&[n.to_string()]));
        let names = |k: &str| -> Vec<String> { match &v[k] { Value::Array(a) => a.iter().map(|n| n.as_str().unwrap().into()).collect(), o => o.as_object().unwrap().keys().cloned().collect() } };
        let (good, bad) = ([names("available"), names("provisional")].concat(), names("blocked"));
        for n in &good {
            if let Err(error)=bakes(n) {
                assert!(format!("{error:#}").contains("motion.jointIntent"),
                    "{what}: {n} structural route unexpectedly fails: {error:#}");
            }
        }
        for n in &bad { assert!(bakes(n).is_err(), "{what}: {n} bakes, and is blocked: {}", v["blocked"][n]); }
        for n in has { assert!(good.iter().any(|g| g == n), "{what} {n}: {v}"); }
        for n in not { assert!(!good.iter().any(|g| g == n) && bakes(n).is_err(), "{what} {n}: {v}"); }
        for n in ["idle", "lost", "none"] { if let Some(why) = v["blocked"][n].as_str() { assert!(why.contains(if n == "none" { "gone" } else { "nowhere" }), "{what} {n}: {why}"); } }
    }
}

/// A same-name stock style is the ordinary explicit-base recording path,
/// not merely a report control or a different gait solver.
#[test]
fn a_named_stock_clip_consumes_its_local_style() {
    let build = |motion: Value| {
        let r = Recipe::from_value(walker(2, Value::Null, motion)).unwrap();
        let b = gb_tools::build_asset(&r, &gb_tools::BuildOptions {
            root_motion: true, texture: 64, ao_rays: 4, triangles: vec![12000, 5000, 2000],
            ..Default::default()
        }).unwrap();
        assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
        let glb = gb_gltf::Glb::parse(&b.glb).unwrap();
        let a = &glb.json["animations"][0];
        assert_eq!(a["name"], "walk");
        assert_eq!(glb.json["meshes"].as_array().unwrap().len(), 3);
        let keys = a["samplers"].as_array().unwrap().iter().map(|s| {
            let read = |k: &str| glb.read(s[k].as_u64().unwrap() as usize).unwrap();
            (read("input"), read("output"))
        }).collect::<Vec<_>>();
        (b.report["clips"][0].clone(), a["channels"].clone(), keys)
    };
    let ordinary = build(json!({"include":["walk"]}));
    let local = build(json!({"clips":{"walk":{"style":{"stride":0.7}}}}));
    let explicit = build(json!({"clips":{"walk":{"base":"walk","style":{"stride":0.7}}}}));
    let inherited = build(json!({"include":["walk"],"style":{"stride":0.7}}));
    let speed = |clip: &Value| clip["speed"].as_f64().unwrap();
    assert!(speed(&local.0) < speed(&ordinary.0) - 0.01, "local {} vs ordinary {}", local.0, ordinary.0);
    assert_eq!(local.0["dispatch"]["reason"], "styled stock animator");
    assert_eq!(local.0["dispatch"]["base"], "walk");
    assert!(local.0["dispatch"]["defaults"].as_array().unwrap().contains(&json!("base")));
    assert_eq!(local.0["dispatch"]["unused"], json!([]));
    assert_eq!(ordinary.0["dispatch"]["reason"], "stock animator");
    assert_eq!(explicit.0["dispatch"]["reason"], "authored base");
    for other in [&explicit, &inherited] {
        assert_eq!(speed(&local.0), speed(&other.0));
        assert_eq!(local.0["dispatch"]["schedule"], other.0["dispatch"]["schedule"]);
        assert_eq!(local.1, other.1);
        assert_eq!(local.2, other.2, "the actual exported motion must agree, including travel");
    }
    assert_ne!(local.2, ordinary.2);

    // Planning and copy use the same selection, without changing explicit
    // authored clips or requiring an include list for a named style.
    let r = Recipe::from_value(walker(2, Value::Null, json!({"clips":{
        "walk":{"style":{"stride":0.7}}, "again":{"copy":"walk"}
    }}))).unwrap();
    let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    let plan = gb_motion::dispatch::plan(&asset, &r, None, true).unwrap();
    assert_eq!(plan["clips"][0]["reason"], "styled stock animator");
    assert_eq!(plan["clips"][1]["reason"], "copy of walk");
    let clips = gb_motion::build_clips(&asset, &r, None).unwrap();
    assert_eq!(clips.len(), 2);
    assert_eq!(speed(&clips[0].report), speed(&local.0));
    assert!((speed(&clips[1].report) - speed(&local.0)).abs() < 1e-6);
}

#[test]
fn unsupported_named_styles_are_not_silently_ignored() {
    let styled = |name: &str| json!({"clips":{(name):{"style":{"stride":0.7}}}});
    let mut legacy = walker(2, Value::Null, styled("gallop"));
    legacy["limbs"][0]["role"] = json!("hindleg");
    legacy["limbs"][1]["role"] = json!("foreleg");
    let cases = [
        (legacy, "gallop", false),
        (walker(3, Value::Null, styled("trot")), "trot", false),
        (walker(2, Value::Null, styled("unknown")), "unknown", false),
        (json!({"format":"globberator.recipe","body":common::star(5,false),"clay":{"voxel":0.02},
            "motion":{"locomotion":"crawl","clips":{"idle":{"style":{"stride":0.7}}}}}), "idle", true)
    ];
    for (r,name,core) in cases {
        let r = Recipe::from_value(r).unwrap();
        let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
        let error = if core { gb_motion::core_body::plan(&asset,&r,None,false).unwrap_err() }
            else { gb_motion::dispatch::plan(&asset,&r,None,false).unwrap_err() };
        assert!(error.to_string().contains(&format!("motion.clips.{name}.style")), "{error:#}");
        let error = gb_motion::build_clips(&asset, &r, None).unwrap_err();
        assert!(format!("{error:#}").contains(&format!("motion.clips.{name}.style")), "{error:#}");
        let list = gb_tools::playable::list(&r).unwrap();
        assert!(list["blocked"][name].as_str().is_some_and(|why|why.contains(".style")), "{list}");
    }
}
