use gb_core::{math::*, Recipe};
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

/// The walker with shoulder blades that slide, a paw straight on the forearm,
/// and a gallop that uses both.
fn galloper() -> (Recipe, Asset) {
    let mut v = bodies::walker("galloper");
    let fore = &mut v["limbs"][0];
    fore["girdle"] = json!([-0.04, 0.15, -0.15]);
    fore["joints"] = json!(["upper", "lower"]);
    fore["segments"] = json!([[0.01, -0.24, -0.12], [0, -0.42, 0.08]]);
    fore["radii"] = json!([0.085, 0.06, 0.036]);
    v["motion"] = json!({"include": ["run", "gallop"], "clips": {"gallop": {
        "period": 0.4, "stride": 0.55, "duty": 0.21, "flex": {"amp": 30, "phase": 0.8},
        "legs": {
            "foreleg": {"girdleCycle": [[0, 0.08, -10], [0, -0.1, 15], [0.08, -0.02, 0], [0, 0.06, -8]],
                "bendLimits": [10, 130], "curl": 90, "lift": 0.18},
            "hindleg": {"pasternCycle": [-60, -10, 30, 5, -45, -70], "curl": 40, "lift": 0.11, "center": 0.15}
        }
    }}});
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
fn bone_overlays_follow_the_exported_hierarchy_in_all_modes() {
    for (name, base, uid) in [
        ("walker", "walk", "fore"),
        ("flyer", "fly", "forewing"),
        ("swimmer", "swim", "fin"),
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
        recipe.0["motion"]["clips"]["edited"] = json!({
            "base": base, "overlay": {
                (channel): {
                    "keys": [[0,0,0,0],[0.5,0.1,0,0],[1,0,0,0]],
                    "chain": [rig.names[child]], "delay": 0.5
                }
            }
        });
        let clips = build_clips(&asset, &recipe, Some(&["edited".into()])).unwrap();
        let t = translation(&clips[0], child);
        let x = (rig.rest[child][0] - rig.rest[parent][0]) as f32;
        assert!((t[0][0] - x - 0.1).abs() < 1e-5, "{name}");
        assert!((t[t.len() / 2][0] - x).abs() < 0.005, "{name}");
        assert_eq!(t.first(), t.last());

        recipe.0["motion"]["clips"]["edited"]["overlay"] =
            json!({(format!("{uid}.hand")):[[0,0,0,1]]});
        let err = build_clips(&asset, &recipe, Some(&["edited".into()])).unwrap_err();
        assert!(err.to_string().contains("does not support hand"), "{err:#}");
    }
}

#[test]
fn actions_infer_duration_with_chain_delay_and_rotate_locally() {
    let (mut recipe, asset) = walker();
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

    for (k, v) in [
        ("bone:missing.rotation", json!([[0, 0, 0, 1]])),
        ("bone:head.translation", json!([[0, 0, 0]])),
        (
            "bone:head.rotation",
            json!({"keys":[[0,0,0,1]], "chain":["spine1"]}),
        ),
        ("bone:head.rotation", json!([[1, 0, 0, 1], [0, 1, 1, 1]])),
        ("bone:head.swing", json!([[0, 0, 0, 1]])),
    ] {
        recipe.0["motion"]["clips"]["edited"]["tracks"] = json!({(k):v});
        let err = build_clips(&asset, &recipe, Some(&["edited".into()])).unwrap_err();
        assert!(err.to_string().contains(k), "{err:#}");
    }
}

#[test]
fn cruise_mirrors_fin_lift_and_delays_the_tips_without_paddling() {
    let (mut recipe, asset) = built(bodies::swimmer("swimmer"));
    let rig = AnimRig::from_asset(&asset, &recipe).unwrap();
    let fins: Vec<_> = rig.limbs.iter().filter(|l| l.uid == "fin").collect();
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
    assert!(err.to_string().contains("paired fin"));
}

#[test]
fn named_gallop_gathers_and_extends_independently_of_run() {
    let (mut recipe, asset) = galloper();
    let clips = build_clips(&asset, &recipe, None).unwrap();
    assert!(clips.iter().any(|c| c.name == "run"));
    let c = clips.iter().find(|c| c.name == "gallop").unwrap();
    assert_eq!(c.report["engine"], "quadruped");
    assert_eq!(c.times.len(), 25);
    let rig = AnimRig::from_asset(&asset, &recipe).unwrap();
    let paw = |uid| {
        rig.limbs
            .iter()
            .find(|l| l.uid == uid)
            .unwrap()
            .bones
            .last()
            .copied()
            .unwrap()
    };
    let (fore, hind) = (paw("fore"), paw("hind"));
    let mut spans = vec![];
    for &t in &c.times {
        let (_, pos) = gb_motion::pose_at(&asset, Some(c), t.into());
        spans.push(pos[fore][2] - pos[hind][2]);
    }
    assert!(spans.iter().any(|&s| s > 1.65), "{spans:?}");
    assert!(spans.iter().any(|&s| s.abs() < 0.25), "{spans:?}");
    let specs = &mut recipe.0["motion"]["clips"];
    specs["run"] = json!({"period": 0.6});
    let named = gb_motion::quadruped::clip_specs(&recipe);
    assert_eq!(named["gallop"]["period"], json!(0.4));
    recipe.0["motion"]["clips"]
        .as_object_mut()
        .unwrap()
        .remove("gallop");
    let legacy = gb_motion::quadruped::clip_specs(&recipe);
    assert_eq!(legacy["gallop"]["period"], json!(0.6));
}

#[test]
fn gait_bakes_moving_carriers_before_ik_and_respects_authored_flexion() {
    let (mut recipe, asset) = galloper();
    let gallop = ["gallop".into()];
    let clip = build_clips(&asset, &recipe, Some(&gallop))
        .unwrap()
        .remove(0);
    let params = &recipe.0["motion"]["clips"]["gallop"]["legs"]["foreleg"];
    let limits = &params["bendLimits"];
    for side in ["L", "R"] {
        let bone = |name| asset.bone_index[&format!("fore_{name}_{side}")];
        assert_eq!(asset.bones[bone("paw")].parent, Some(bone("lower")));
        assert!(asset
            .bone_index
            .contains_key(&format!("hind_pastern_{side}")));
        let shift = translation(&clip, bone("girdle"));
        assert_eq!(shift.first(), shift.last());
        assert!(shift.iter().any(|t| t != &shift[0]));
        for &time in &clip.times {
            let (_, p) = gb_motion::pose_at(&asset, Some(&clip), time.into());
            let (a, b, c) = (p[bone("upper")], p[bone("lower")], p[bone("paw")]);
            let flex = dot(norm(sub(b, a)), norm(sub(c, b)))
                .clamp(-1., 1.)
                .acos()
                .to_degrees();
            assert!(
                flex >= limits[0].as_f64().unwrap() - 0.001
                    && flex <= limits[1].as_f64().unwrap() + 0.001,
                "{side} at {time}: {flex}"
            );
        }
        assert!(
            clip.report["legs"][format!("fore_{side}")]["stanceError"]
                .as_f64()
                .unwrap()
                < 1e-5
        );
    }
    // The first sample applies even during stance. The paw stays planted.
    let (_, p) = gb_motion::pose_at(&asset, Some(&clip), 0.);
    let leg = sub(
        p[asset.bone_index["hind_paw_L"]],
        p[asset.bone_index["hind_pastern_L"]],
    );
    let angle = (-leg[2]).atan2(-leg[1]).to_degrees();
    let first = recipe.0["motion"]["clips"]["gallop"]["legs"]["hindleg"]["pasternCycle"][0]
        .as_f64()
        .unwrap();
    assert!((angle - first).abs() < 0.01, "{angle} vs {first}");
    assert!(
        clip.report["legs"]["hind_L"]["stanceError"]
            .as_f64()
            .unwrap()
            < 1e-5
    );

    recipe.0["motion"]["clips"]["gallop"]["legs"]["foreleg"]["girdleCycle"] = json!([[0, 0, 0]]);
    let err = build_clips(&asset, &recipe, Some(&gallop)).unwrap_err();
    assert!(err.to_string().contains("girdleCycle"));
}

#[test]
fn default_trot_keeps_the_hock_behind_the_shank_on_shortened_legs() {
    let mut recipe = walker().0;
    for fitted in [false, true] {
        if fitted {
            // Shorter legs whose hip stands ahead of the paw.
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
        let asset = assemble(
            &recipe,
            &AssembleOptions {
                voxel: Some(0.02),
                ..Default::default()
            },
        )
        .unwrap();
        let clip = build_clips(&asset, &recipe, Some(&["trot".into()]))
            .unwrap()
            .remove(0);
        for side in ["L", "R"] {
            assert!(
                clip.report["legs"][format!("hind_{side}")]["stanceError"]
                    .as_f64()
                    .unwrap()
                    < 1e-5
            );
            for i in 0..96 {
                let time = clip.duration * i as f64 / 96.;
                let (_, p) = gb_motion::pose_at(&asset, Some(&clip), time);
                let joint = |name| p[asset.bone_index[&format!("hind_{name}_{side}")]];
                let thigh = sub(joint("lower"), joint("upper"));
                let shank = sub(joint("pastern"), joint("lower"));
                let foot = sub(joint("paw"), joint("pastern"));
                assert!(
                    thigh[1] < 0. && cross(shank, foot)[0] < 0.,
                    "hind_{side} at {time}, fitted={fitted}"
                );
            }
        }
    }
}

#[test]
fn trot_head_carriage_does_not_change_the_foot_solve() {
    let (mut recipe, asset) = walker();
    recipe.0["motion"]["clips"] = json!({"trot": {"headNod": {"amp": 3, "harmonic": 2, "bias": 11}}});
    let trot = ["trot".into()];
    let bake = |r: &Recipe| build_clips(&asset, r, Some(&trot)).unwrap().remove(0);
    let relaxed = bake(&recipe);
    recipe.0["motion"]["clips"]["trot"]["headNod"]
        .as_object_mut()
        .unwrap()
        .remove("bias");
    let neutral = bake(&recipe);
    let head = asset.bone_index["head"];
    for &time in &relaxed.times {
        let (_, a) = gb_motion::pose_at(&asset, Some(&relaxed), time.into());
        let (_, b) = gb_motion::pose_at(&asset, Some(&neutral), time.into());
        assert!(a[head][1] < b[head][1]);
        for name in ["fore_paw_L", "fore_paw_R", "hind_paw_L", "hind_paw_R"] {
            let i = asset.bone_index[name];
            assert_eq!(a[i], b[i]);
        }
    }
}

#[test]
fn report_dispatch_before_baking_without_changing_the_walk() {
    let (mut recipe, asset) = walker();
    let walk = ["walk".to_string()];
    let before = build_clips(&asset, &recipe, Some(&walk)).unwrap();
    recipe.0["motion"]["clips"]["walk"] = json!({"period":9.0});
    let after = build_clips(&asset, &recipe, Some(&walk)).unwrap();
    let report = &after[0].report["dispatch"];
    assert_eq!(report["reason"], "stock animator");
    assert_eq!(report["unused"], json!(["/motion/clips/walk/period"]));
    assert_eq!(before[0].times, after[0].times);
    assert_eq!(format!("{:?}",before[0].tracks),format!("{:?}",after[0].tracks));
    let err = gb_motion::dispatch::select(&asset, &recipe, Some(&walk), true).err().unwrap();
    assert!(err.to_string().contains("/motion/clips/walk/period"));
    recipe.0["motion"]["clips"]["walk"] = json!({"base":"walk","style":{"frequency":1.2}});
    let (_,plans) = gb_motion::dispatch::select(&asset,&recipe,Some(&["walk".into(),"trot".into()]),true).unwrap();
    assert_eq!(plans[0].report["reason"],"authored base");
    assert_eq!(plans[1].report["engine"],"quadruped");
}

#[test]
fn authored_rest_is_independent_of_procedural_underlays() {
    let (mut recipe, asset) = walker();
    let tracks = json!({"bone:head.rotation": [[0,0,0,0],[1,0,15,0],[2,0,0,0]]});
    for from in ["rest", "idle", "walk"] {
        recipe.0["motion"]["clips"][from] = json!({"from":from,"length":2,"loop": true,"tracks":tracks});
    }
    let names = ["rest".into(), "idle".into(), "walk".into()];
    let (.., plans) = gb_motion::dispatch::select(&asset, &recipe, Some(&names), false).unwrap();
    let clips = build_clips(&asset, &recipe, Some(&names)).unwrap();
    for (i, from) in ["rest", "idle", "walk"].iter().enumerate() {
        assert_eq!(plans[i].report["underlay"], *from);
        assert_eq!(clips[i].report["underlay"], *from);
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
    assert!(clips[2].report["speed"].as_f64().unwrap() > 0.);
    recipe.0["motion"]["clips"]["rest"]["from"] = json!("typo");
    assert!(gb_motion::dispatch::select(&asset, &recipe, Some(&names[..1]), false).err().unwrap().to_string().contains("unknown underlay"));
    recipe.0["motion"]["clips"]["rest"]["from"] = json!("rest");
    recipe.0["motion"]["clips"]["rest"]["tracks"]["body_pitch"] = json!([[0,10],[2,0]]);
    assert!(gb_motion::dispatch::select(&asset, &recipe, Some(&names[..1]), false).err().unwrap().to_string().contains("rest has no procedural pose controls"));
}


#[test]
fn neutral_plant_checks_authored_pose_without_inventing_other_supports() {
    let (mut recipe, asset) = walker();
    let rig = AnimRig::from_asset(&asset, &recipe).unwrap();
    let leg = rig.limbs.iter().find(|l| l.key == "fore_L").unwrap();
    let below = rig.rest[*leg.bones.last().unwrap()][1] + leg.sole_local[1];
    let track = format!("bone:{}.translation", rig.names[leg.bones[0]]);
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
    assert!(build_clips(&asset, &recipe, Some(&names)).unwrap_err().to_string().contains("not planted"));
}

#[test]
fn neutral_body_keys_and_scene_hold_work_together() {
    let (mut recipe, asset) = walker();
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
    assert!(build_clips(&asset,&recipe,Some(&names)).err().unwrap().to_string().contains("drifts"));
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
    for (spec, expected) in [
        (json!({"from":"walk","rootMotion":[[0,0,0,0,0],[1,0,0,1,0]]}),"from: rest"),
        (json!({"from":"rest","rootMotion":[[0,0,0,0,0],[0,0,0,1,0]]}),"strictly increasing"),
        (json!({"from":"rest","length":2,"rootMotion":[[0,0,0,0,0],[1,0,0,1,0]]}),"last key"),
        (json!({"from":"rest","loop":true,"rootMotion":[[0,0,0,0,0],[1,0,0,1,90]]}),"matching start/end"),
    ] {
        recipe.0["motion"]["clips"]["path"]=spec;
        let e=gb_motion::dispatch::select(&asset,&recipe,Some(&names),false).err().unwrap();
        assert!(format!("{e:#}").contains(expected),"{e:#}");
    }
}
