use gb_core::{diagnostic::Diagnostic, math::*, Recipe};
use gb_motion::{anim::AnimRig, build_clips, Channel, Clip};
use gb_rig::{assemble, AssembleOptions, Asset};
use serde_json::{json, Value};

#[path = "../../gb-tools/tests/common/bodies.rs"]
mod bodies;

fn built(v: Value) -> (Recipe, Asset) {
    let recipe = Recipe::from_value(v).unwrap();
    let asset = assemble(
        &recipe,
        &AssembleOptions {
            voxel: Some(0.02),
            ..Default::default()
        },
    )
    .unwrap();
    (recipe, asset)
}

fn walker() -> (Recipe, Asset) {
    built(bodies::walker("walker"))
}

/// A deliberately mobile carrier with a paw directly on its two-span limb.
fn carrier_control() -> (Recipe, Asset) {
    let mut v = bodies::walker("carrier");
    let fore = &mut v["limbs"][0];
    fore["girdle"] = json!([-0.04, 0.15, -0.15]);
    fore["joints"] = json!(["upper", "lower"]);
    fore["segments"] = json!([[0.01, -0.24, -0.12], [0, -0.42, 0.08]]);
    fore["radii"] = json!([0.085, 0.06, 0.036]);
    // The authored carrier moves and turns independently of its rigid
    // limb spans. Declare the intended signed bend plane and carrier TRS.
    let axis = norm(cross([0.01,-0.24,-0.12],[0.,-0.42,0.08]));
    v["limbs"][0]["articulation"]["joints"] = json!([{"axis":axis,"bend":[10,130]}]);
    for side in ["L","R"] {
        v["rig"]["constraints"][format!("fore_girdle_{side}")] = json!({
            "type":"hinge","axis":[1.,0.,0.],"min":-10,"max":10,
            "translation":[[0,0],[-0.02,0],[0,0.02]]
        });
    }
    v["motion"] = json!({"fps":60,"include":["gather","extend"],"clips":{
        "gather":{"from":"rest","length":0.4,"loop":true,"ground":false,"tracks":{
            "bone:fore_girdle_L.translation":[[0,0,0,0],[0.2,0,-0.02,0.02],[0.4,0,0,0]],
            "bone:fore_girdle_R.translation":[[0,0,0,0],[0.2,0,-0.02,0.02],[0.4,0,0,0]],
            "bone:fore_girdle_L.rotation":[[0,0,0,0],[0.2,6,0,0],[0.4,0,0,0]],
            "bone:fore_girdle_R.rotation":[[0,0,0,0],[0.2,6,0,0],[0.4,0,0,0]]
        }},
        "extend":{"from":"rest","length":0.6,"ground":false,"tracks":{
            "bone:hind_pastern_L.rotation":[[0,0,0,0],[0.3,-20,0,0],[0.6,0,0,0]]
        }}
    }});
    built(v)
}

fn translation(c: &Clip, b: usize) -> &[[f32; 3]] {
    c.tracks
        .iter()
        .find_map(|t| match &t.channel {
            Channel::Translation(v) if t.bone == b => Some(v.as_slice()),
            _ => None,
        })
        .unwrap()
}

#[test]
fn authored_bone_tracks_follow_the_exported_hierarchy() {
    for (name, uid) in [
        ("walker", "fore"),
        ("flyer", "forewing"),
        ("swimmer", "fin"),
    ] {
        let (mut recipe, asset) = built(match name {
            "walker" => bodies::walker(name),
            "flyer" => bodies::flyer(name),
            _ => bodies::swimmer(name),
        });
        let rig = AnimRig::from_asset(&asset, &recipe).unwrap();
        let limb = rig.limbs.iter().find(|l| l.uid == uid).unwrap();
        let (parent, child) = (limb.bones[0], limb.bones[1]);
        let channel = format!("bone:{}.translation", rig.names[parent]);
        // This test alone translates the root and delayed child. Declare
        // precisely those two local X channels, independently of their
        // existing articulated angular intent.
        for i in [parent,child] {
            recipe.0["rig"]["constraints"][&rig.names[i]] = json!({
                "translation":[[0,0.1],[0,0],[0,0]]
            });
        }
        let tracks = json!({(channel): {
            "keys": [[0,0,0,0],[0.5,0.1,0,0],[1,0,0,0]],
            "chain": [rig.names[child]], "delay": 0.5
        }});
        // Seconds on every morphology; the same exact delayed-child
        // hierarchy assertion is independent of automatic support timing.
        recipe.0["motion"]["clips"]["edited"] = json!({"from":"rest","length":1,"loop":true,"ground":false,"tracks":tracks});
        let field="tracks";
        let clips = build_clips(&asset, &recipe, Some(&["edited".into()])).unwrap();
        let t = translation(&clips[0], child);
        let x = (rig.rest[child][0] - rig.rest[parent][0]) as f32;
        assert!((t[0][0] - x - 0.1).abs() < 1e-5, "{name}");
        assert!((t[t.len() / 2][0] - x).abs() < 0.005, "{name}");
        assert_eq!(t.first(), t.last());

        // A support leg cannot use the hand target control. Free limbs
        // may use it, but must supply complete finite XYZ keys.
        recipe.0["motion"]["clips"]["edited"][field] =
            json!({(format!("{uid}.hand")):[[0,0,1]]});
        let err = build_clips(&asset, &recipe, Some(&["edited".into()])).unwrap_err();
        let d=err.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!(d.path,format!("/motion/clips/edited/tracks/{uid}.hand"));
        if name=="walker" {assert_eq!(d.code,"motion.limbChannel"); assert_eq!(d.received,Some(json!("hand")));}
        else {assert_eq!(d.code,"motion.limbTrackRows"); assert_eq!(d.received,Some(json!([[0,0,1]]))); assert_eq!(d.allowed["items"]["minItems"],4);}
    }
}

#[test]
fn actions_infer_duration_with_chain_delay_and_rotate_locally() {
    let (mut recipe, asset) = walker();
    // The chain-delay control deliberately turns two trunk joints 60°
    // about Z, independently of the stock gait's smaller trunk budget.
    for n in ["spine1","spine2"] {
        recipe.0["rig"]["constraints"][n] = json!({
            "type":"hinge","axis":[0,0,1],"min":0,"max":60
        });
    }
    recipe.0["motion"]["clips"] = json!({
        "edited": {"tracks":{
            "bone:spine1.rotation": {"keys":[[0,0,0,0],[0.75,0,0,60]],"chain":["spine2"],"delay":0.25}
        }},
        "original":{"length":1.0, "tracks":{}}
    });
    let clips = build_clips(&asset, &recipe, Some(&["edited".into(), "original".into()])).unwrap();
    assert_eq!(clips[0].duration, 1.);
    let end_rotation = |clip: &Clip| {
        let mut q = vec![QID; asset.bones.len()];
        clip.sample(
            clip.duration,
            &mut q,
            &mut vec![[0.; 3]; asset.bones.len()],
            &mut vec![[1.; 3]; asset.bones.len()],
        );
        q[asset.bone_index["spine2"]]
    };
    let added = quat_mul(quat_conj(end_rotation(&clips[1])), end_rotation(&clips[0]));
    let p = quat_rotate(added, [1., 0., 0.]);
    assert!(len(sub(p, [0.5, 3f64.sqrt() / 2., 0.])) < 1e-5, "{p:?}");

    for (k, v,code,suffix,received) in [
        ("bone:missing.rotation", json!([[0, 0, 0, 1]]),"motion.unknownBone","",json!("missing")),
        ("bone:head.translation", json!([[0, 0, 0]]),"motion.boneTrackRows","",json!([[0,0,0]])),
        (
            "bone:head.rotation",
            json!({"keys":[[0,0,0,1]], "chain":["spine1"]}),"motion.boneChain","/chain/0",json!("spine1")
        ),
        ("bone:head.rotation", json!([[1, 0, 0, 1], [0, 1, 1, 1]]),"motion.boneTrackRows","",json!([[1,0,0,1],[0,1,1,1]])),
        ("bone:head.swing", json!([[0, 0, 0, 1]]),"motion.boneChannel","",json!("swing")),
    ] {
        recipe.0["motion"]["clips"]["edited"]["tracks"] = json!({(k):v});
        let err = build_clips(&asset, &recipe, Some(&["edited".into()])).unwrap_err();
        let d=err.downcast_ref::<Diagnostic>().unwrap(); assert_eq!(d.code,code); assert_eq!(d.path,format!("/motion/clips/edited/tracks/{k}{suffix}")); assert_eq!(d.received,Some(received));
    }
}

#[test]
fn cruise_mirrors_fin_lift_and_delays_the_tips_without_paddling() {
    let (mut recipe, asset) = built(bodies::swimmer("swimmer"));
    let rig = AnimRig::from_asset(&asset, &recipe).unwrap();
    let fins: Vec<_> = rig.limbs.iter().filter(|l| l.uid == "fin").collect();
    // Author two mirrored roll curves, each with a 0.2 s delay down
    // the chain. This tests the generic propagation, not a fin preset.
    let tracks = recipe.0["motion"]["clips"]["cruise"]["tracks"].as_object_mut().unwrap();
    for (fin, sign) in fins.iter().zip([1., -1.]) {
        for &b in &fin.bones[..3] { tracks.remove(&format!("bone:{}.rotation", rig.names[b])); }
        tracks.insert(format!("bone:{}.rotation", rig.names[fin.bones[0]]), json!({
            "keys":[[0,0,0,0],[0.5,3,0,20.*sign],[1.5,-3,0,-20.*sign],[2,0,0,0]],
            "chain":[rig.names[fin.bones[1]],rig.names[fin.bones[2]]], "delay":0.2
        }));
    }
    let clips = build_clips(&asset, &recipe, None).unwrap();
    let c = &clips[0];
    assert_eq!(c.name, "cruise");
    let half = c.times.len() / 2;
    let mut peaks = Vec::new();
    for joint in 0..3 {
        let rotations = |bone| {
            c.tracks
                .iter()
                .find_map(|t| match &t.channel {
                    Channel::Rotation(v) if t.bone == bone => Some(v),
                    _ => None,
                })
                .unwrap()
        };
        let left = rotations(fins[0].bones[joint]);
        let right = rotations(fins[1].bones[joint]);
        assert_eq!(left.first(), left.last());
        for (a, b) in left.iter().zip(right) {
            assert!((a[2] + b[2]).abs() < 1e-5);
            assert!((a[0] - b[0]).abs() < 1e-5);
            assert!(a[1].abs() < 0.01 && b[1].abs() < 0.01);
        }
        // Compare the upstroke only. A delayed tip can still be finishing
        // the previous downstroke at frame zero.
        let sign = left[half / 2][2].signum();
        let (frame, q) = left
            .iter()
            .take(half)
            .enumerate()
            .max_by(|a, b| (sign * a.1[2]).total_cmp(&(sign * b.1[2])))
            .unwrap();
        assert!(q[2].abs() > 0.04);
        peaks.push(frame);
    }
    assert!(peaks.windows(2).all(|f| f[0] < f[1]), "{peaks:?}");
    recipe.0["motion"]["clips"]["cruise"]["finWave"]["bend"] = json!([20]);
    let err = build_clips(&asset, &recipe, None).unwrap_err();
    let d=err.downcast_ref::<Diagnostic>().unwrap(); assert_eq!((d.code,d.path.as_str()),("motion.legacyControls","/motion/clips/cruise/finWave")); assert_eq!(d.received,Some(json!({"bend":[20]}))); assert_eq!(d.allowed,json!({"not":{}}));
}

#[test]
fn named_direct_clips_keep_their_own_clock_and_motion() {
    let (mut recipe, asset) = carrier_control();
    let bake = |r: &Recipe| build_clips(&asset, r, None).unwrap();
    let clips = bake(&recipe);
    let gather = clips.iter().find(|c| c.name == "gather").unwrap();
    let extend = clips.iter().find(|c| c.name == "extend").unwrap();
    assert_eq!(gather.times.len(), 25);
    assert!((gather.duration - 0.4).abs() < 1e-9);
    assert!((extend.duration - 0.6).abs() < 1e-9);
    let fore = asset.bone_index["fore_girdle_L"];
    let (_, a) = gb_motion::pose_at(&asset, Some(gather), 0.);
    let (_, b) = gb_motion::pose_at(&asset, Some(gather), 0.2);
    let (_, c) = gb_motion::pose_at(&asset, Some(extend), 0.3);
    assert!(len(sub(sub(b[fore], a[fore]), [0.,-0.02,0.02])) < 1e-5);
    assert!(len(sub(c[fore], a[fore])) < 1e-5);
    recipe.0["motion"]["clips"]["extend"]["length"] = json!(0.9);
    let after = bake(&recipe);
    let again = after.iter().find(|c| c.name == "gather").unwrap();
    assert_eq!(again.times, gather.times);
    assert_eq!(format!("{:?}",again.tracks),format!("{:?}",gather.tracks));
    assert!((after.iter().find(|c| c.name == "extend").unwrap().duration - 0.9).abs() < 1e-9);
}

#[test]
fn explicit_carrier_tracks_are_local_and_keep_declared_flexion() {
    let (recipe, asset) = carrier_control();
    let clip = build_clips(&asset, &recipe, Some(&["gather".into()])).unwrap().remove(0);
    for side in ["L", "R"] {
        let bone = |name| asset.bone_index[&format!("fore_{name}_{side}")];
        assert_eq!(asset.bones[bone("paw")].parent, Some(bone("lower")));
        let shift = translation(&clip, bone("girdle"));
        assert_eq!(shift.first(), shift.last());
        assert!(shift.iter().any(|t| t != &shift[0]));
        // The carrier's explicit motion must not change a rigid span length
        // or the authored bind flexion. No implicit gait pose is laid under it.
        let (_, rest) = gb_motion::pose_at(&asset, None, 0.);
        let (ra,rb,rc) = (rest[bone("upper")],rest[bone("lower")],rest[bone("paw")]);
        let rest_flex = dot(norm(sub(rb,ra)),norm(sub(rc,rb))).clamp(-1.,1.).acos().to_degrees();
        for &time in &clip.times {
            let (_, p) = gb_motion::pose_at(&asset, Some(&clip), time.into());
            let (a,b,c) = (p[bone("upper")],p[bone("lower")],p[bone("paw")]);
            let flex = dot(norm(sub(b,a)),norm(sub(c,b))).clamp(-1.,1.).acos().to_degrees();
            assert!(flex >= 10. - 0.001 && flex <= 130. + 0.001, "{side} at {time}: {flex}");
            assert!((flex-rest_flex).abs() < 0.001, "{side} at {time}: {flex} vs {rest_flex}");
            assert!((len(sub(b,a))-len(sub(rb,ra))).abs() < 1e-5);
            assert!((len(sub(c,b))-len(sub(rc,rb))).abs() < 1e-5);
        }
    }
    // The retired implicit carrier and pastern cycles must fail explicitly;
    // neither one can silently fall back to an unrelated motion.
    let mut recipe = recipe;
    for (key, value) in [
        ("period",json!(0.4)),
        ("legs",json!({"foreleg":{"girdleCycle":[[0,0.08,-10],[0,-0.1,15]]}})),
        ("legs",json!({"hindleg":{"pasternCycle":[-60,-10,30,5,-45,-70]}})),
        ("headNod",json!({"amp":3,"bias":11}))
    ] {
        recipe.0["motion"]["clips"]["old"] = json!({(key):value});
        let err = build_clips(&asset,&recipe,Some(&["old".into()])).unwrap_err();
        let d=err.downcast_ref::<Diagnostic>().unwrap(); assert_eq!(d.code,"motion.legacyControls"); assert_eq!(d.path,format!("/motion/clips/old/{key}")); assert_eq!(d.received,Some(recipe.0["motion"]["clips"]["old"][key].clone())); assert_eq!(d.allowed,json!({"not":{}}));
    }
}

#[test]
fn explicit_moving_carrier_is_applied_before_scene_hold() {
    let (mut recipe,asset) = carrier_control();
    // Exactly the same moving carrier, now with the generic hold on one
    // limb. The other side remains an independently moving control.
    recipe.0["motion"]["clips"]["gather"]["ops"] = json!([
        {"id":"pin","op":"hold","limb":"fore_L","to":"scene","end":0.4,"turn":true}
    ]);
    let clip = build_clips(&asset,&recipe,Some(&["gather".into()])).unwrap().remove(0);
    let h = &clip.report["holds"][0];
    assert_eq!(h["reached"],true,"{h}");
    let (_,rest) = gb_motion::pose_at(&asset,Some(&clip),0.);
    let left = asset.bone_index["fore_paw_L"];
    let right = asset.bone_index["fore_paw_R"];
    let carrier = asset.bone_index["fore_girdle_L"];
    for &time in &clip.times {
        let (_,p) = gb_motion::pose_at(&asset,Some(&clip),time.into());
        assert!(len(sub(p[left],rest[left])) < 1e-5,"left pin at {time}: {h}");
    }
    let (_,mid) = gb_motion::pose_at(&asset,Some(&clip),0.2);
    assert!(len(sub(mid[carrier],rest[carrier])) > 0.01);
    assert!(len(sub(mid[right],rest[right])) > 0.01);
}

#[test]
fn declared_hock_direction_survives_shortened_legs() {
    let mut recipe = walker().0;
    for fitted in [false,true] {
        if fitted {
            recipe.0["limbs"][0]["rootOffset"] = json!([0., 0.003, -0.123]);
            recipe.0["limbs"][0]["segments"] = json!([
                [0.009, -0.194, -0.018],
                [0., -0.320, 0.075],
                [0.003, -0.048, 0.015]
            ]);
            recipe.0["limbs"][1]["segments"] = json!([
                [0.032, -0.228, -0.016],
                [-0.004, -0.182, -0.257],
                [-0.006, -0.203, 0.006]
            ]);
        }
        // The designed hock bends in its negative-X plane. Here the test
        // authors that turn on both sides rather than asking a role preset
        // to invent a gait (or silently turning an undeclared joint).
        recipe.0["limbs"][1]["articulation"]["joints"] = json!([
            null, {"type":"hinge","axis":[1,0,0],"min":-25,"max":0}
        ]);
        recipe.0["motion"]["clips"]["bend"] = json!({"from":"rest","length":1,"loop":true,"ground":false,"tracks":{
            "bone:hind_pastern_L.rotation":[[0,0,0,0],[0.5,-25,0,0],[1,0,0,0]],
            "bone:hind_pastern_R.rotation":[[0,0,0,0],[0.5,-25,0,0],[1,0,0,0]]
        }});
        let asset = assemble(&recipe,&AssembleOptions{voxel:Some(0.02),..Default::default()}).unwrap();
        let clip = build_clips(&asset,&recipe,Some(&["bend".into()])).unwrap().remove(0);
        for side in ["L","R"] {
            for i in 0..96 {
                let time = clip.duration * i as f64 / 96.;
                let (_,p) = gb_motion::pose_at(&asset,Some(&clip),time);
                let joint = |name| p[asset.bone_index[&format!("hind_{name}_{side}")]];
                let thigh = sub(joint("lower"),joint("upper"));
                let shank = sub(joint("pastern"),joint("lower"));
                let foot = sub(joint("paw"),joint("pastern"));
                assert!(thigh[1] < 0. && cross(shank,foot)[0] < 0., "hind_{side} at {time}, fitted={fitted}");
            }
        }
    }
}

#[test]
fn explicit_support_head_carriage_does_not_change_the_foot_solve() {
    let (mut recipe, asset) = walker();
    let mut authored=recipe.0["motion"]["clips"]["walk"].clone();
    let duration=authored["length"].as_f64().unwrap();
    authored["tracks"]["bone:neck1.rotation"]=json!([[0,11,0,0],[duration/2.,14,0,0],[duration,11,0,0]]);
    recipe.0["motion"]["clips"]=json!({"trot":authored});
    let trot = ["trot".into()];
    let bake = |r:&Recipe| build_clips(&asset,r,Some(&trot)).unwrap().remove(0);
    let relaxed = bake(&recipe);
    recipe.0["motion"]["clips"]["trot"]["tracks"]["bone:neck1.rotation"] =
        json!([[0,0,0,0],[duration/2.,3,0,0],[duration,0,0,0]]);
    let neutral = bake(&recipe);
    let head = asset.bone_index["head"];
    assert_eq!(relaxed.times,neutral.times);
    for &time in &relaxed.times {
        let (_,a) = gb_motion::pose_at(&asset,Some(&relaxed),time.into());
        let (_,b) = gb_motion::pose_at(&asset,Some(&neutral),time.into());
        assert!(a[head][1] < b[head][1]);
        for name in ["fore_paw_L","fore_paw_R","hind_paw_L","hind_paw_R"] {
            let i = asset.bone_index[name];
            assert_eq!(a[i],b[i]);
        }
    }
}

#[test]
fn report_dispatch_before_baking_without_changing_the_walk() {
    let (mut recipe, asset) = walker();
    let walk = ["walk".to_string()];
    let before = build_clips(&asset, &recipe, Some(&walk)).unwrap();
    let authored = recipe.0["motion"]["clips"]["walk"].clone();
    recipe.0["motion"]["clips"]["walk"] = json!({"period":9.0});
    let err = build_clips(&asset, &recipe, Some(&walk)).unwrap_err();
    let d=err.downcast_ref::<Diagnostic>().unwrap(); assert_eq!((d.code,d.path.as_str()),("motion.legacyControls","/motion/clips/walk/period")); assert_eq!(d.received,Some(json!(9.0))); assert_eq!(d.allowed,json!({"not":{}}));
    let err = gb_motion::dispatch::select(&asset, &recipe, Some(&walk), true).err().unwrap();
    let d=err.downcast_ref::<Diagnostic>().unwrap(); assert_eq!((d.code,d.path.as_str()),("motion.legacyControls","/motion/clips/walk/period")); assert_eq!(d.received,Some(json!(9.0))); assert_eq!(d.allowed,json!({"not":{}}));
    recipe.0["motion"]["clips"].as_object_mut().unwrap().remove("walk");
    let err = build_clips(&asset,&recipe,Some(&walk)).unwrap_err();
    let d=err.downcast_ref::<Diagnostic>().unwrap(); assert_eq!((d.code,d.path.as_str()),("motion.unavailable","/motion/clips/walk")); assert_eq!(d.received,Some(json!("walk"))); assert!(!d.allowed["enum"].as_array().unwrap().iter().any(|x|x=="walk"));
    recipe.0["motion"]["clips"]["walk"] = authored;
    let after = build_clips(&asset,&recipe,Some(&walk)).unwrap();
    assert_eq!(before[0].times, after[0].times);
    assert_eq!(format!("{:?}",before[0].tracks),format!("{:?}",after[0].tracks));
    let (_,plans) = gb_motion::dispatch::select(&asset,&recipe,Some(&walk),true).unwrap();
    assert_eq!(plans[0].report["reason"],"authored tracks");
    assert_eq!(plans[0].report["base"],"rest");
    assert!(plans[0].report["schedule"].is_null());
    let both = ["walk".into(),"trot".into()];
    let (_,plans) = gb_motion::dispatch::select(&asset,&recipe,Some(&both),true).unwrap();
    let baked=build_clips(&asset,&recipe,Some(&both)).unwrap();
    for (p,c) in plans.iter().zip(&baked) {assert_eq!(p.report,c.report["dispatch"]);}
    recipe.0["motion"]["clips"]["trot"]=json!({"supportSchedule":{}});
    let err=gb_motion::dispatch::select(&asset,&recipe,Some(&walk),true).err().unwrap();
    let d=err.downcast_ref::<Diagnostic>().unwrap(); assert_eq!((d.code,d.path.as_str()),("motion.removedSupportSchedule","/motion/clips/trot/supportSchedule")); assert_eq!(d.received,Some(json!({}))); assert_eq!(d.allowed,json!({"not":{}}));

}

#[test]
fn authored_rest_is_independent_of_procedural_underlays() {
    let (mut recipe, asset) = walker();
    let tracks = json!({"bone:head.rotation": [[0,0,0,0],[1,0,15,0],[2,0,0,0]]});
    for name in ["rest", "idle", "walk"] {
        recipe.0["motion"]["clips"][name] = json!({"from":"rest","length":2,"loop": true,"tracks":tracks});
    }
    let names = ["rest".into(), "idle".into(), "walk".into()];
    let (.., plans) = gb_motion::dispatch::select(&asset, &recipe, Some(&names), false).unwrap();
    let clips = build_clips(&asset, &recipe, Some(&names)).unwrap();
    for (i, name) in ["rest", "idle", "walk"].iter().enumerate() {
        assert_eq!(plans[i].report["underlay"], "rest", "{name}");
        assert_eq!(clips[i].report["underlay"], "rest", "{name}");
        assert_eq!(clips[i].times,clips[0].times);
        assert_eq!(format!("{:?}",clips[i].tracks),format!("{:?}",clips[0].tracks));
    }
    let rest = &clips[0];
    assert_eq!(rest.report["supportIntent"], "explicit");
    assert_eq!(rest.report["events"], json!([]));
    assert_eq!(rest.report["speed"], 0.);
    let (rot, at) = gb_motion::pose_at(&asset, Some(rest), 1.);
    for name in ["pelvis", "chest", "fore_paw_L", "fore_paw_R", "hind_paw_L", "hind_paw_R", "tail_0"] {
        if let Some(&b) = asset.bone_index.get(name) {
            assert!(len(sub(at[b], asset.bones[b].rest)) < 1e-6, "{name}");
        }
    }
    let head = asset.bone_index["head"];
    assert!(rot[head][0] < 0.99);
    for retired in ["idle","walk","typo"] {
        recipe.0["motion"]["clips"]["rest"]["from"] = json!(retired);
        let err=gb_motion::dispatch::select(&asset, &recipe, Some(&names[..1]), false).err().unwrap();
        let d=err.downcast_ref::<Diagnostic>().unwrap(); assert_eq!((d.code,d.path.as_str()),("motion.from","/motion/clips/rest/from")); assert_eq!(d.received,Some(json!(retired))); assert_eq!(d.allowed,json!({"const":"rest"}));
    }
    recipe.0["motion"]["clips"]["rest"]["from"] = json!("rest");
    recipe.0["motion"]["clips"]["rest"]["tracks"]["body_pitch"] = json!([[0,10],[1,10],[2,10]]);
    // Generic authored pose controls remain valid on a neutral clip;
    // their presence is explicit, never supplied by the clip name.
    assert!(gb_motion::dispatch::select(&asset, &recipe, Some(&names[..1]), true).is_ok());
    recipe.0["motion"]["clips"]["rest"]["style"] = json!({"frequency":2});
    let err=gb_motion::dispatch::select(&asset,&recipe,Some(&names[..1]),false).err().unwrap();
    let d=err.downcast_ref::<Diagnostic>().unwrap(); assert_eq!((d.code,d.path.as_str()),("motion.removedGaitControl","/motion/clips/rest/style/frequency")); assert_eq!(d.received,Some(json!(2))); assert_eq!(d.allowed,json!({"not":{}}));
}


#[test]
fn neutral_plant_checks_authored_pose_without_inventing_other_supports() {
    let (mut recipe, asset) = walker();
    let rig = AnimRig::from_asset(&asset, &recipe).unwrap();
    let leg = rig.limbs.iter().find(|l| l.key == "fore_L").unwrap();
    let below = rig.rest[*leg.bones.last().unwrap()][1] + leg.sole_local[1];
    let track = format!("bone:{}.translation", rig.names[leg.bones[0]]);
    // The two direct controls deliberately move the limb root vertically:
    // first to the measured plane, then 0.15 above it. No other joint
    // displacement is permitted. The latter must fail the plant check,
    // not an unrelated motion-range check.
    recipe.0["rig"]["constraints"][&rig.names[leg.bones[0]]]["translation"] =
        json!([[0,0],[(-below).min(0.),(0.15-below).max(0.)],[0,0]]);
    recipe.0["motion"]["clips"]["direct"] = json!({"from":"rest","length":1,"loop":true,"ground": true,
        "tracks": {(track.clone()): [[0,0,-below,0],[1,0,-below,0]]},
        "ops":[{"id":"plant","op":"plant","limb":"fore_L","at":0.0}]});
    let names = ["direct".into()];
    let clip = build_clips(&asset, &recipe, Some(&names)).unwrap().remove(0);
    assert_eq!(clip.report["typedContacts"][0]["verified"], true);
    let events = clip.report["events"].as_array().unwrap();
    assert_eq!(events.len(),1);
    assert_eq!(events[0]["type"],"footdown");
    assert_eq!(events[0]["foot"],"fore_L");
    recipe.0["motion"]["clips"]["direct"]["tracks"][track] = json!([[0,0,0.15-below,0],[1,0,0.15-below,0]]);
    let e=build_clips(&asset,&recipe,Some(&names)).unwrap_err(); let d=e.downcast_ref::<Diagnostic>().unwrap(); assert_eq!((d.code,d.path.as_str(),d.id.as_str()),("motion.plantNotPlanted","/motion/clips/direct/ops/0","plant")); assert_eq!(d.received.as_ref().unwrap()["limb"],"fore_L"); assert_eq!(d.received.as_ref().unwrap()["stance"],false); assert_eq!(d.allowed["properties"]["stance"]["const"],true);
}

#[test]
fn neutral_body_keys_and_scene_hold_work_together() {
    let (mut recipe, asset) = walker();
    recipe.0["rig"]["constraints"]["chest"]["translation"] = json!([[0,0],[-0.03,0],[0,0]]);
    recipe.0["motion"]["clips"]["shift"] = json!({"from":"rest","length":2,"loop":true,
        "tracks":{"bone:chest.translation":[[0,0,0,0],[1,0,-0.03,0],[2,0,0,0]]},
        "ops":[{"id":"pin","op":"hold","limb":"fore_L","to":"scene","end":2,"turn":true}]});
    let clip = build_clips(&asset, &recipe, Some(&["shift".into()])).unwrap().remove(0);
    let (_, a) = gb_motion::pose_at(&asset, Some(&clip), 0.);
    let (_, b) = gb_motion::pose_at(&asset, Some(&clip), 1.);
    let chest = asset.bone_index["chest"];
    let left = asset.bone_index["fore_paw_L"];
    let right = asset.bone_index["fore_paw_R"];
    assert!((a[chest][1] - b[chest][1] - 0.03).abs() < 1e-5);
    assert!(len(sub(a[left], b[left])) < 0.01, "scene hold moved");
    assert!(len(sub(a[right], b[right])) > 0.02, "unheld side should follow the chest");
}

#[test]
fn explicit_path_pins_in_world_and_rejects_sliding_support() {
    let (mut recipe, asset) = walker();
    let rig = AnimRig::from_asset(&asset, &recipe).unwrap();
    let leg = rig.limbs.iter().find(|l| l.key == "fore_L").unwrap();
    let below = rig.rest[*leg.bones.last().unwrap()][1] + leg.sole_local[1];
    let track = format!("bone:{}.translation", rig.names[leg.bones[0]]);
    // Later controls deliberately place this support on the measured
    // floor plane before comparing moving-root drift with a scene hold.
    recipe.0["rig"]["constraints"][&rig.names[leg.bones[0]]]["translation"] =
        json!([[0,0],[(-below).min(0.),(-below).max(0.)],[0,0]]);
    let path = json!([[0,0,0,0,0],[1,0.015,0,-0.02,4],[2,0.03,0,-0.04,8]]);
    recipe.0["motion"]["clips"]["travel"] = json!({"from":"rest","length":2,"rootMotion":path,
        "ops":[{"id":"pin","op":"hold","limb":"fore_L","to":"scene","end":2,"turn":true}]});
    let names = ["travel".into()];
    let clip = build_clips(&asset, &recipe, Some(&names)).unwrap().remove(0);
    assert_eq!(clip.report["authoredRootMotion"],true);
    assert_eq!(clip.report["holds"][0]["reached"],true,"{}",clip.report["holds"]);
    let world = |t| {
        let (_, p) = gb_motion::pose_at(&asset, Some(&clip), t);
        let (q,d) = gb_motion::loose::authored_root_at(&clip,t).unwrap();
        p.iter().map(|v| add(quat_rotate(q,*v),d)).collect::<Vec<_>>()
    };
    let a = world(0.);
    let b = world(1.);
    let left = asset.bone_index["fore_paw_L"];
    let right = asset.bone_index["fore_paw_R"];
    assert!(len(sub(a[left], b[left])) < 0.01);
    assert!(len(sub(a[right], b[right])) > 0.01);
    let root = asset.bone_index["root"];
    assert!(len(sub(b[root], [0.015,0.,-0.02])) < 1e-5);
    recipe.0["motion"]["clips"]["travel"] = json!({"from":"rest","length":1,"loop":true,"ground":true,
        "rootMotion":[[0,0,0,0,0],[1,0,0,0.25,0]],
        "tracks":{(track.clone()):[[0,0,-below,0],[1,0,-below,0]]},
        "ops":[{"id":"plant","op":"plant","limb":"fore_L","at":0}]});
    let e=build_clips(&asset,&recipe,Some(&names)).unwrap_err(); let d=e.downcast_ref::<Diagnostic>().unwrap(); assert_eq!((d.code,d.path.as_str(),d.id.as_str()),("motion.plantDrift","/motion/clips/travel/ops/0","plant")); assert_eq!(d.received.as_ref().unwrap()["limb"],"fore_L"); assert!(d.received.as_ref().unwrap()["drift"].as_f64().unwrap()>d.allowed["properties"]["drift"]["maximum"].as_f64().unwrap());
    recipe.0["motion"]["clips"]["travel"] = json!({"from":"rest","length":1,"ground":true,
        "rootMotion":[[0,0,0,0,0],[1,0,0,-0.01,0]],
        "tracks":{(track):[[0,0,-below,0],[1,0,-below,0]]},
        "ops":[{"id":"pin","op":"hold","limb":"fore_L","to":"scene","end":1,"turn":true},
               {"id":"plant","op":"plant","limb":"fore_L","at":0}]});
    let c=build_clips(&asset,&recipe,Some(&names)).unwrap().remove(0);
    assert_eq!(c.report["typedContacts"][0]["verified"],true);
    assert_eq!(c.report["events"].as_array().unwrap().len(),1);
}

#[test]
fn explicit_root_path_requires_rest_and_valid_cycle() {
    let (mut recipe,asset)=walker();
    let names=["path".into()];
    for (spec, code,path) in [
        (json!({"from":"walk","rootMotion":[[0,0,0,0,0],[1,0,0,1,0]]}),"motion.from","/from"),
        (json!({"from":"rest","rootMotion":[[0,0,0,0,0],[0,0,0,1,0]]}),"motion.rootRows","/rootMotion"),
        (json!({"from":"rest","length":2,"rootMotion":[[0,0,0,0,0],[1,0,0,1,0]]}),"motion.rootEnd","/rootMotion/1/0"),
        (json!({"from":"rest","loop":true,"rootMotion":[[0,0,0,0,0],[1,0,0,1,90]]}),"motion.rootLoop","/rootMotion/1"),
    ] {
        recipe.0["motion"]["clips"]["path"]=spec;
        let e=gb_motion::dispatch::select(&asset,&recipe,Some(&names),false).err().unwrap();
        let d=e.downcast_ref::<Diagnostic>().unwrap(); assert_eq!(d.code,code); assert_eq!(d.path,format!("/motion/clips/path{path}")); let r=d.received.as_ref().unwrap(); assert!(d.allowed.is_object()); match code {"motion.from"=>assert_eq!(r,"walk"),"motion.rootRows"=>assert_eq!(r,&json!([[0,0,0,0,0],[0,0,0,1,0]])),"motion.rootEnd"=>assert_eq!(r.as_f64(),Some(1.)),"motion.rootLoop"=>assert_eq!(r[4].as_f64(),Some(90.)),_=>unreachable!()};
    }
}
