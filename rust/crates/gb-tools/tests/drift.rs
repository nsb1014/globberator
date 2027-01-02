//! `motion.clips.NAME.drift`: small irregular motion, read from the exported file.
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

/// A trunk with a tail of three joints.
fn recipe(clip: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("drifter", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.03);
    r["spine"] = json!((0..5).map(|i| json!({"id": format!("r{i}"), "y": 0.4, "z": -0.8 + 0.4 * i as f64, "w": 0.12, "h": 0.12})).collect::<Vec<_>>());
    r["rig"] = json!({"spine": [{"name": "pelvis", "station": "r0"}, {"name": "waist", "station": "r1"}, {"name": "ribs", "station": "r2"}, {"name": "chest", "station": "r3"}]});
    // Authored chest rotations include a 40° key past the clip end
    // and small independent drift about the three axes.
    r["rig"]["constraints"]["chest"]=json!({"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":60,"twist":[-25,25]});
    r["shapes"] = json!({"breath": {"ops": [{"op": "inflate", "mask": {"sphere": [0, 0.52, 0]}, "radius": 0.05, "falloff": 0.15, "strength": 0.05}]}});
    r["motion"] = json!({"include": ["act"], "clips": {"act": clip}});
    r
}

struct Built { glb: Vec<u8>, scene: GlbAsset, report: Value }

fn build(clip: Value) -> anyhow::Result<Built> {
    let b = gb_tools::build_asset(&Recipe::from_value(recipe(clip))?, &gb_tools::BuildOptions { texture: 64, ao_rays: 4, ..Default::default() })?;
    assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
    let report = b.report["clips"].as_array().unwrap().iter().find(|c| c["name"] == "act").unwrap().clone();
    Ok(Built { scene: GlbAsset::load(&b.glb)?, glb: b.glb, report })
}

impl Built {
    fn skin(&self, t: f64) -> Vec<V3> {
        self.scene.scene(0, Some("act"), t, false).unwrap().meshes[0].positions.chunks_exact(3).map(|p| [p[0], p[1], p[2]].map(|x| x as f64)).collect()
    }
    fn apart(&self, a: f64, b: f64) -> f64 { self.skin(a).iter().zip(self.skin(b)).map(|(a, b)| len(sub(*a, b))).fold(0.0, f64::max) }
}

fn sway() -> Value { json!({"length": 6, "loop": true, "drift": {"bone:chest.rotation": {"by": [3, 5, 0], "every": 1}}}) }

#[test]
fn a_loop_wanders_closes_and_comes_out_the_same_every_time() {
    let b = build(sway()).unwrap();
    assert!(b.apart(0.0, 6.0) < 1e-5);
    // It never settles, and no second repeats another.
    let still = build(json!({"length": 6, "loop": true, "tracks": {"bone:chest.rotation": [[0, 0, 0, 0], [6, 0, 0, 0]]}})).unwrap();
    let off = |t: f64| -> f64 { b.skin(t).iter().zip(still.skin(t)).map(|(a, b)| len(sub(*a, b))).fold(0.0, f64::max) };
    let row: Vec<f64> = (0..12).map(|i| off(i as f64 / 2.0)).collect();
    assert!(row.iter().copied().fold(0.0, f64::max) > 0.01, "{row:?}");
    assert!((1..6).all(|k| (0..12).any(|i| (row[i] - row[(i + 2 * k) % 12]).abs() > 0.002)), "{row:?}");
    // The seam is as smooth as anywhere else.
    let step = |t: f64| b.apart(t, t + 1.0 / 30.0);
    let usual = (0..60).map(|i| step(i as f64 / 10.0)).fold(0.0, f64::max);
    assert!(b.apart(5.9667, 6.0) <= 1.2 * usual);
    assert_eq!(b.glb, build(sway()).unwrap().glb);
    let mut other = sway();
    other["drift"]["bone:chest.rotation"]["seed"] = json!(4);
    assert_ne!(b.glb, build(other).unwrap().glb);
    assert_eq!(b.report["drift"]["bone:chest.rotation"]["every"], 1);
}

#[test]
fn an_action_keeps_its_ends_its_own_keys_and_a_shape_above_nothing() {
    let tracks = json!({"bone:chest.rotation": [[0, 0, 0, 0], [1.5, 20, 0, 0], [3, 0, 0, 0]]});
    let plain = build(json!({"length": 3, "loop": false, "tracks": tracks})).unwrap();
    let b = build(json!({"length": 3, "loop": false, "tracks": tracks, "drift": {
        "bone:chest.rotation": {"by": [1, 1, 0], "every": 0.5, "chain": []}, "shape:breath": {"by": 0.4, "every": 0.5}}})).unwrap();
    let off = |t: f64| b.skin(t).iter().zip(plain.skin(t)).map(|(a, b)| len(sub(*a, b))).fold(0.0, f64::max);
    assert!(off(0.0) < 1e-4 && off(3.0) < 1e-4, "{} {}", off(0.0), off(3.0));
    assert!((1..30).any(|i| off(i as f64 / 10.0) > 0.003));
    let on: [f64; 2] = serde_json::from_value(b.report["shapes"]["breath"].clone()).unwrap();
    assert!(on[0] >= 0.0 && on[1] > 0.1 && on[1] <= 0.4 + 1e-6, "{on:?}");
}

#[test]
fn a_mistake_in_a_drift_is_named() {
    for (drift, says) in [
        (json!({"bone:chest.rotation": {"by": 3, "every": 1}}), "[x, y, z]"),
        (json!({"bone:chest.rotation": {"by": [3, 0, 0]}}), "every is about how long"),
        (json!({"bone:chest.rotation": {"by": [3, 0, 0], "every": 4}}), "too long"),
        (json!({"bone:chest.rotation": {"by": [3, 0, 0], "every": 1, "speed": 2}}), "unknown field \"speed\""),
        (json!({"shape:breath": {"by": 0.3, "every": 1, "chain": ["chest"]}}), "chain is for bone tracks"),
        (json!({"bone:nope.rotation": {"by": [3, 0, 0], "every": 1}}), "nope"),
    ] {
        let e=build(json!({"length":6,"loop":true,"drift":drift})).err().expect("it built");let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        let code=match says{"[x, y, z]"=>"motion.driftBy","every is about how long"|"too long"=>"motion.driftEvery","unknown field \"speed\""=>"motion.driftField","chain is for bone tracks"=>"motion.driftChain",_=>"motion.unknownBone"};assert_eq!(d.code,code);assert!(d.path.starts_with("/motion/clips/"));assert!(d.allowed.is_object());if says=="every is about how long"{assert!(d.received.is_none());}else{assert!(d.received.is_some());}
    }
}

/// The clip as it is written to the file, at 240 frames a second.
fn clip(clip: Value) -> anyhow::Result<gb_motion::clip::Clip> {
    let mut r = recipe(clip);
    r["motion"]["fps"] = json!(240);
    let r = Recipe::from_value(r)?;
    let asset = gb_rig::assemble(&r, &Default::default())?;
    Ok(gb_motion::build_clips(&asset, &r, None)?.into_iter().find(|c| c.name == "act").unwrap())
}

/// Compare all local pose channels on the exact same baked clock. A still
/// direct-rest clip may omit its identity rotations and carry only the
/// mandatory constant GLB channel, so channel counts alone do not compare poses.
fn differ(a: &gb_motion::clip::Clip, b: &gb_motion::clip::Clip) -> f64 {
    assert_eq!(a.duration, b.duration);
    assert_eq!(a.times, b.times);
    let asset = gb_rig::assemble(&Recipe::from_value(recipe(json!({"length": 1, "tracks": {}}))).unwrap(), &Default::default()).unwrap();
    let rest = gb_motion::pose::Poser::new(&asset);
    let sample = |c: &gb_motion::clip::Clip, t: f64| {
        let mut q = rest.q.clone();
        let mut p: Vec<V3> = rest.t.iter().map(|v| v.map(|x| x as f32 as f64)).collect();
        let mut s = vec![[1.0; 3]; rest.len()];
        c.sample(t, &mut q, &mut p, &mut s);
        (q, p, s)
    };
    let mut largest: f64 = 0.0;
    for &t in &a.times {
        let (aq, ap, as_) = sample(a, t as f64);
        let (bq, bp, bs) = sample(b, t as f64);
        for (a, b) in aq.iter().zip(&bq) {
            // The same quaternion and its negation describe one rotation.
            // Retain the existing quaternion-component error tolerances.
            let error = |sign: f64| a.iter().zip(b).map(|(x,y)| (x-sign*y).abs()).fold(0.0, f64::max);
            largest = largest.max(error(1.0).min(error(-1.0)));
        }
        for (a, b) in ap.iter().chain(&as_).zip(bp.iter().chain(&bs)) {
            largest = largest.max(a.iter().zip(b).map(|(x,y)| (x-y).abs()).fold(0.0, f64::max));
        }
    }
    largest
}

/// Keys that fall between the drift's own are preserved on authored clips of different lengths.
#[test]
fn drift_keeps_the_keys_a_clip_already_has() {
    // One frame long, and between two steps of the drift.
    let pulse = |at: f64, w: f64, end: f64| json!({"bone:chest.rotation": [[0, 0, 0, 0], [at - w, 0, 0, 0], [at, 20, 0, 0], [at + w, 0, 0, 0], [end, 0, 0, 0]]});
    let action = json!({"from":"rest","length": 2, "loop": false, "tracks": pulse(1.0 + 1.0 / 240.0, 1.0 / 240.0, 2.0)});
    // A deliberately non-unit period and one-frame pulse on a looping clip.
    let looped = json!({"from":"rest","length": 1.375,"loop":true,"tracks":pulse(165.0/240.0,1.0/240.0,1.375)});
    let bare = |c: &Value| { let mut c = c.clone(); c["tracks"] = json!({}); c };
    // A key past the end still shapes what comes before it.
    let past = json!({"from":"rest","length": 1, "loop": false, "tracks": {"bone:chest.rotation": [[0, 0, 0, 0], [2, 40, 0, 0]]}});
    for c in [action, looped, past] {
        let plain = clip(c.clone()).unwrap();
        assert!(differ(&plain, &clip(bare(&c)).unwrap()) > 0.1, "the keys do something");
        let with = |by: Value| { let mut c = c.clone(); c["drift"] = json!({"bone:chest.rotation": {"by": by, "every": 0.25}}); clip(c).unwrap() };
        assert_eq!(differ(&plain, &with(json!([0, 0, 0]))), 0.0);
        let little = differ(&plain, &with(json!([0.1, 0.1, 0.1])));
        assert!(little > 1e-5 && little < 2e-3, "{little}");
    }
}

/// Drift doesn't hide what is wrong with the tracks under it.
#[test]
fn drift_leaves_mistakes_in_the_tracks_to_be_found() {
    for (mut c, says) in [
        (json!({"length": 1, "loop": false, "tracks": []}), "expected an object"),
        (json!({"length": 1, "loop": false, "tracks": {"bone:chest.rotation": [[-0.5, 0, 0, 0], [1, 9, 0, 0]]}}), "at or after zero"),
    ] {
        let plain=clip(c.clone()).err().unwrap_or_else(||panic!("{c} built"));let plain=plain.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(plain.code,if says=="expected an object"{"motion.tracksType"}else{"motion.boneTrackRows"});
        c["drift"] = json!({"bone:chest.rotation": {"by": [0, 0, 0], "every": 0.25}});
        for by in [0, 1] {
            c["drift"]["bone:chest.rotation"]["by"][0] = json!(by);
            let e=clip(c.clone()).err().unwrap_or_else(||panic!("{c} built"));let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,&d.path,&d.received,&d.allowed),(plain.code,&plain.path,&plain.received,&plain.allowed));
        }
    }
}

/// Continuous keys have their own period validation. Nonzero drift accepts
/// only plain keys; combining the two malformed representations still fails.
#[test]
fn drift_cannot_override_an_invalid_continuous_loop() {
    let mut c = json!({"length":1,"loop":true,"tracks":{"bone:chest.rotation":{"interpolation":"continuous","keys":[[0,0,0,0],[1.5,9,0,0]]}}});
    let error=|c:&Value|clip(c.clone()).err().unwrap_or_else(||panic!("{c} built")).downcast::<gb_core::diagnostic::Diagnostic>().unwrap();
    let plain=error(&c);assert_eq!(plain.code,"motion.continuousPeriod");assert_eq!(plain.received.as_ref().and_then(Value::as_f64),Some(1.5));assert_eq!(plain.allowed["maximum"].as_f64(),Some(1.));
    c["drift"]=json!({"bone:chest.rotation":{"by":[0,0,0],"every":0.25}});
    let zero=error(&c);assert_eq!((zero.code,zero.path,zero.received,zero.allowed),(plain.code,plain.path,plain.received,plain.allowed));
    c["drift"]["bone:chest.rotation"]["by"][0]=json!(1);
    let active=error(&c);assert_eq!(active.code,"motion.driftTrackKeys");assert!(active.path.ends_with("/tracks/bone:chest.rotation"));assert_eq!(active.received,Some(c["tracks"]["bone:chest.rotation"].clone()));
}
