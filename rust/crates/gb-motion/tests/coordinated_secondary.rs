use gb_core::{math::*, Recipe};
use gb_motion::{anim::AnimRig, build_clips, pose_at, Channel, Clip};
use gb_rig::{assemble, AssembleOptions, Asset};
use serde_json::{json, Value};

#[path = "../../gb-tools/tests/common/bodies.rs"]
mod bodies;

fn clip(asset: &Asset, recipe: &Recipe, name: &str) -> Clip {
    build_clips(asset, recipe, Some(&[name.to_owned()]))
        .unwrap()
        .remove(0)
}

fn chain<'a>(clip: &'a Clip, chain: &str) -> &'a Value {
    clip.report["secondary"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["chain"] == chain)
        .unwrap()
}

#[test]
fn authored_walk_springs_respect_held_supports_and_explicit_rotation() {
    let mut recipe = Recipe::from_value(bodies::walker("walker")).unwrap();
    let asset=assemble(&recipe,&AssembleOptions{voxel:Some(0.02),..Default::default()}).unwrap();
    let rig=AnimRig::from_asset(&asset,&recipe).unwrap();
    let tail=rig.limbs.iter().find(|limb|limb.uid=="tail").unwrap();
    let fore=rig.limbs.iter().find(|limb|limb.key=="fore_L").unwrap();
    let no_dynamics=clip(&asset,&recipe,"walk");
    assert!(no_dynamics.report["secondary"].as_array().unwrap().is_empty());
    // Authored scene holds reserve support bones. Springs are opt-in
    // per chain, not inferred from a tail or leg role.
    recipe.0["limbs"].as_array_mut().unwrap().iter_mut().find(|l|l["uid"]=="fore").unwrap()["dynamics"]=json!({});
    let mut no_tail_springs=recipe.clone();
    recipe.0["limbs"].as_array_mut().unwrap().iter_mut().find(|l|l["uid"]=="tail").unwrap()["dynamics"]=json!({"freq":2,"maxDeg":18});
    no_tail_springs.0["limbs"].as_array_mut().unwrap().iter_mut().find(|l|l["uid"]=="tail").unwrap()["dynamics"]=json!(false);
    let base=clip(&asset,&no_tail_springs,"walk");
    let baked=clip(&asset,&recipe,"walk");

    // No hidden procedural tail arc remains. Check local bone channels
    // across the cycle, including root and mid-chain, before authors opt
    // into a deliberate arc. Body follow-through does not change the
    // local rotations of unanimated joints.
    for &bone in &tail.bones {
        let rotations = base.tracks.iter().find_map(|track| match &track.channel {
            Channel::Rotation(keys) if track.bone == bone => Some(keys),
            _ => None,
        });
        // Unchanged local channels are omitted from the actual clip.
        let Some(rotations) = rotations else { continue };
        let q = rotations[0].map(f64::from);
        for r in rotations {
            let d = quat_mul(quat_conj(q), r.map(f64::from));
            assert!(2.0 * len([d[0],d[1],d[2]]).atan2(d[3].abs()) < 1e-5,
                "hidden tail rotation on bone {bone}: {d:?}");
        }
    }

    // Independently author a periodic arc with explicit amplitudes and
    // exercise the actual local rotation curve's seam and excursion.
    let mut with_arc = no_tail_springs.clone();
    let mut arc = with_arc.0["motion"]["clips"]["walk"].clone();
    let duration=arc["length"].as_f64().unwrap();
    let n = tail.bones.len() as f64;
    let root_share = (0.36 * 2. / (n * (n + 1.))).to_degrees();
    let joints = [(tail.bones[0], root_share), (tail.bones[tail.bones.len()/2], 4.)];
    for (bone, amplitude) in joints {
        arc["tracks"][format!("bone:{}.rotation",rig.names[bone])] = json!({
            "interpolation":"continuous",
            "keys":[[0,0,0,0],[duration*0.25,0,amplitude,0],[duration*0.5,0,0,0],[duration*0.75,0,-amplitude,0],[duration,0,0,0]]
        });
    }
    with_arc.0["motion"]["clips"]["tail_arc"] = arc;
    let authored_arc = clip(&asset, &with_arc, "tail_arc");
    for (tail_joint, minimum) in [
        (tail.bones[0], 0.5 * root_share),
        (tail.bones[tail.bones.len() / 2], 2.),
    ] {
        let rotations = authored_arc
            .tracks
            .iter()
            .find_map(|track| match &track.channel {
                Channel::Rotation(keys) if track.bone == tail_joint => Some(keys),
                _ => None,
            })
            .unwrap();
        let last = rotations.len() - 1;
        assert_eq!(rotations[0], rotations[last]);
        let q = |i: usize| rotations[i].map(f64::from);
        let angular_step = |a, b| {
            let d = quat_mul(quat_conj(q(a)), q(b));
            let axis = [d[0], d[1], d[2]];
            scale(
                norm(axis),
                (2.0 * len(axis).atan2(d[3].abs())).copysign(d[3]),
            )
        };
        let fps = last as f64 / authored_arc.duration;
        let seam = len(sub(angular_step(0, 1), angular_step(last - 1, last))) * fps;
        let interior = (1..last)
            .map(|i| len(sub(angular_step(i, i + 1), angular_step(i - 1, i))) * fps)
            .fold(0.0_f64, f64::max);
        assert!(
            seam <= 1.1 * interior + 1e-6,
            "tail velocity jump: {seam} rad/s"
        );
        let swing = (1..last)
            .map(|i| len(angular_step(0, i)).to_degrees())
            .fold(0.0_f64, f64::max);
        assert!(
            swing > minimum,
            "tail joint {tail_joint} excursion {swing} degrees, expected > {minimum}"
        );
    }

    let follow_through=chain(&baked,&tail.key);
    assert!(follow_through["peakDeg"].as_f64().unwrap()>0.01,"{follow_through}");
    assert!(baked.report["secondaryLocked"].as_array().unwrap().iter().any(|v|v["chain"]==fore.key && v["owner"]=="lock"));
    assert_eq!(baked.report["events"],base.report["events"]);

    let mut tip_travel: f64 = 0.0;
    for &time in &baked.times {
        let (_, before) = pose_at(&asset, Some(&base), time.into());
        let (_, after) = pose_at(&asset, Some(&baked), time.into());
        for limb in rig.limbs.iter().filter(|limb| limb.role == "leg") {
            for &b in &limb.bones {
                assert_eq!(before[b], after[b]);
            }
        }
        for pair in tail.bones.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            assert!((len(sub(before[b], before[a])) - len(sub(after[b], after[a]))).abs() < 1e-6);
        }
        let tip = *tail.bones.last().unwrap();
        tip_travel = tip_travel.max(len(sub(before[tip], after[tip])));
    }
    assert!(tip_travel > 0.001, "{tip_travel}");

    let tip = *tail.bones.last().unwrap();
    // This comparison deliberately authors the terminal displacement in
    // both controls. No dynamic solver movement of other spans is allowed.
    for r in [&mut recipe, &mut no_tail_springs] {
        r.0["rig"]["constraints"][&rig.names[tip]] = json!({"translation":[[0,0.02],[0,0.01],[0,0]]});
    }
    let mut authored=recipe.0["motion"]["clips"]["walk"].clone();
    let duration=authored["length"].as_f64().unwrap();
    authored["tracks"][format!("bone:{}.translation",rig.names[tip])]=json!([[0,0,0,0],[duration*0.5,0.02,0.01,0],[duration,0,0,0]]);
    // Explicit lock is the generic way to reserve the authored chain from
    // secondary springs, without relying on the removed gait overlay owner.
    authored["ops"].as_array_mut().unwrap().push(json!({"op":"lock","chain":"tail","end":duration}));
    recipe.0["motion"]["clips"]["authored"]=authored.clone();
    no_tail_springs.0["motion"]["clips"]["authored"]=authored;
    let written=clip(&asset,&recipe,"authored");
    let control=clip(&asset,&no_tail_springs,"authored");
    assert!(written.report["secondaryLocked"].as_array().unwrap().iter().any(|v|v["chain"]==tail.key && v["owner"]=="lock"));
    for &time in &written.times {
        let (_,before)=pose_at(&asset,Some(&control),time.into());
        let (_,after)=pose_at(&asset,Some(&written),time.into());
        assert_eq!(before[tip],after[tip]);
    }
}
