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
fn opted_in_walk_blends_tail_and_preserves_support_and_authored_channels() {
    let mut recipe = Recipe::from_value(bodies::walker("walker")).unwrap();
    let asset = assemble(
        &recipe,
        &AssembleOptions {
            voxel: Some(0.02),
            ..Default::default()
        },
    )
    .unwrap();
    let rig = AnimRig::from_asset(&asset, &recipe).unwrap();
    let tail = rig.limbs.iter().find(|limb| limb.uid == "tail").unwrap();
    let fore = rig.limbs.iter().find(|limb| limb.key == "fore_L").unwrap();
    assert!(clip(&asset, &recipe, "walk")
        .report
        .get("secondarySupportCheck")
        .is_none());

    recipe.0["motion"]["wholeBody"] = json!(true);
    recipe.0["limbs"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|limb| limb["uid"] == "fore")
        .unwrap()["dynamics"] = json!({});
    let mut no_tail_springs = recipe.clone();
    no_tail_springs.0["limbs"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|limb| limb["uid"] == "tail")
        .unwrap()["dynamics"] = json!(false);
    let base = clip(&asset, &no_tail_springs, "walk");
    let baked = clip(&asset, &recipe, "walk");

    // Measure the procedural tail with springs disabled, in the baked local
    // channel so body rotation and follow-through do not hide the stride.
    // The procedural arc is distributed in proportion to the one-based
    // segment index. Keep checking the root, whose assigned share is small,
    // as well as the larger visible sweep at mid-chain.
    let n = tail.bones.len() as f64;
    let root_share = (0.36 * 2. / (n * (n + 1.))).to_degrees();
    for (tail_joint, minimum) in [
        (tail.bones[0], 0.5 * root_share),
        (tail.bones[tail.bones.len() / 2], 2.),
    ] {
        let rotations = base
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
        let fps = last as f64 / base.duration;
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

    let follow_through = chain(&baked, &tail.key);
    let bound = |field: &str| follow_through[field].as_f64().unwrap();
    assert!(bound("peakDeg") > 0.01, "{follow_through}");
    assert!(bound("cumulativeDeg") <= 30.0, "{follow_through}");
    assert!(bound("maxAddedDegPerSecond") <= 150.0, "{follow_through}");
    assert!(
        bound("addedLoopVelocityJumpDegPerSecond") <= 10.0,
        "{follow_through}"
    );
    assert_eq!(
        chain(&baked, &fore.key)["blocked"][0]["owner"],
        "gait support"
    );
    assert_eq!(
        baked.report["secondarySupportCheck"]["maxContactChange"],
        0.0
    );
    assert_eq!(baked.report["events"], base.report["events"]);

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
    let overlay = json!({"base":"walk", "overlay":{
        (format!("bone:{}.translation", rig.names[tip])):[[0,0,0,0],[0.5,0.02,0.01,0],[1,0,0,0]]
    }});
    recipe.0["motion"]["clips"]["authored"] = overlay.clone();
    no_tail_springs.0["motion"]["clips"]["authored"] = overlay;
    let authored = clip(&asset, &recipe, "authored");
    let control = clip(&asset, &no_tail_springs, "authored");
    assert_eq!(
        chain(&authored, &tail.key)["blocked"][0]["owner"],
        "bone overlay"
    );
    for &time in &authored.times {
        let (_, before) = pose_at(&asset, Some(&control), time.into());
        let (_, after) = pose_at(&asset, Some(&authored), time.into());
        assert_eq!(before[tip], after[tip]);
    }

    recipe.0["motion"]["clips"]["authored"]["overlay"] = json!({"tail_lift":[[0, 5], [1, 5]]});
    let authored = clip(&asset, &recipe, "authored");
    assert_eq!(
        chain(&authored, &tail.key)["blocked"][0]["owner"],
        "limb overlay"
    );
    assert_eq!(chain(&authored, &tail.key)["blend"], 0.0);
}
