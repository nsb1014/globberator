//! Exact body/limb field facts and measured direction, size and units.
//! Joints are read from the exported file.
#[path = "common/bodies.rs"]
mod bodies;
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

/// The walker with a pair of arms on its chest.
fn body() -> Value {
    let mut r = bodies::walker("controls");
    r["clay"]["voxel"] = json!(0.03);
    r["limbs"].as_array_mut().unwrap().push(json!({"uid": "arm", "role": "arm", "generator": "chain", "mirror": true, "mount": {"bind": ["r5", "r6", 0.2], "theta": 10, "depth": 0.8},
        "segments": [[0.14, -0.08, 0.02], [0.04, -0.12, 0.06], [0, -0.03, 0.03]], "radii": [0.05, 0.04, 0.035, 0.03],
        // This is the fixture for arbitrary hand targets, raised arms,
        // elbow swivel and wrist orientation. Give those joints deliberate
        // angular authority in a stable mount frame; spans cannot stretch.
        "articulation":{
            "first":{"type":"swing","axis":[1,0,0],"up":[0,1,0],"cone":130,"twist":[-100,100]},
            "each":{"type":"swing","axis":[0,-1,0],"up":[0,0,1],"cone":140,"twist":[-100,100]},
            "last":{"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":100,"twist":[-90,90]}
        }}));
    r["expectations"] = json!({});
    r
}
fn export(r: Value) -> (GlbAsset, f64) {
    let b = gb_tools::build_asset(&Recipe::from_value(r).unwrap(), &gb_tools::BuildOptions { texture: 64, ao_rays: 1, triangles: vec![3000], ..Default::default() }).unwrap();
    let g = GlbAsset::load(&b.glb).unwrap();
    let s = g.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    (g, s)
}
/// Clips that hold one control each.
fn posed(rows: &[(&str, Value)]) -> (GlbAsset, f64) {
    let mut r = body();
    let mut clips = serde_json::Map::new();
    for (i, (track, value)) in rows.iter().enumerate() {
        let key = |t: f64| { let mut k = vec![json!(t)]; k.extend(value.as_array().cloned().unwrap_or_else(|| vec![value.clone()])); json!(k) };
        clips.insert(format!("c{i}"), json!({"from":"rest","ground":*track!="jump","length": 1, "loop": true, "tracks": if track.is_empty() { json!({}) } else { json!({*track: [key(0.0), key(1.0)]}) }}));
    }
    r["motion"] = json!({"include": clips.keys().collect::<Vec<_>>(), "clips": clips});
    export(r)
}

/// What each control does to each joint: how far it goes, and where it was.
fn effects(rows: &[(&str, Value)]) -> impl Fn(&str, &str) -> (V3, V3) {
    let all: Vec<(&str, Value)> = [("", json!(0))].into_iter().chain(rows.iter().cloned()).collect();
    let (g, s) = posed(&all);
    let at = |i: usize| -> Vec<(String, V3)> { g.joint_transforms(Some(&format!("c{i}")), 0.5).unwrap().into_iter().map(|j| (j.name, scale(j.position, 1.0 / s))).collect() };
    let base = at(0);
    let moved: Vec<(String, Vec<(String, V3)>)> = all.iter().enumerate().skip(1).map(|(i, r)| (r.0.to_string(), at(i))).collect();
    move |track, joint| {
        let of = |row: &[(String, V3)]| row.iter().find(|j| j.0 == joint).unwrap_or_else(|| panic!("no {joint}")).1;
        let was = of(&base);
        (sub(of(&moved.iter().find(|m| m.0 == track).unwrap().1), was), was)
    }
}

#[test]
fn exact_lookup_lists_every_control() {
    let lookup = |path: &str| {
        let result = gb_tools::cmd::dispatch(&["describe".into(), "--field".into(), path.into()]).unwrap();
        assert_eq!(result["field"], path);
        assert!(result["fact"].as_str().is_some_and(|s| !s.is_empty()), "{result}");
    };
    for t in gb_motion::anim::record::BODY_TRACKS {
        lookup(&format!("motion.clips.tracks.{t}"));
    }
    for c in gb_motion::anim::record::LIMB_CHANNELS {
        lookup(&format!("motion.clips.tracks.LIMB.{c}"));
    }
}

#[test]
fn body_control_direction_and_units() {
    let go = effects(&[("crouch", json!(0.1)), ("body_lift", json!(0.1)), ("jump", json!(0.5)), ("body_pitch", json!(10)), ("body_roll", json!(10)), ("spine_arch", json!(20)), ("spine_bend", json!(20)),
        ("spine_twist", json!(20)), ("tail_lift", json!(30)), ("head_pitch", json!(20)), ("head_yaw", json!(20)), ("head_tilt", json!(20)), ("arms_up", json!(1)), ("reach", json!(1))]);
    let d = |t: &str, j: &str| go(t, j).0;
    let (left, up, forward) = (0, 1, 2);
    // Leg lengths, with the feet where they were.
    let leg = -d("crouch", "pelvis")[up] / 0.1;
    let stands = go("crouch", "fore_upper_L").1[up];
    assert!((leg / stands - 1.0).abs() < 0.25, "{leg} against {stands}");
    assert!((d("body_lift", "pelvis")[up] - 0.1 * leg).abs() < 2e-3);
    // A neutral authored bind has no hidden stock standing crouch. The
    // same positive body_lift from bind can exceed the available arc
    // length; this negative controls the honest IK reach residual.
    let names=["fore_upper_L","fore_lower_L","fore_pastern_L","fore_paw_L"];
    let before=names.map(|n|go("body_lift",n).1);
    let after=names.map(|n|add(go("body_lift",n).1,d("body_lift",n)));
    let chain_length=before.windows(2).map(|w|len(sub(w[1],w[0]))).sum::<f64>();
    let moved_length=after.windows(2).map(|w|len(sub(w[1],w[0]))).sum::<f64>();
    let shortage=len(sub(after[0],before[3]))-chain_length;
    assert!(shortage>0.03,"expected impossible bind lift, minimum shortage {shortage}");
    assert!((moved_length-chain_length).abs()<2e-3,"limb must not stretch: {chain_length} vs {moved_length}");
    assert!(len(sub(after[3],before[3]))>=shortage-2e-3,"endpoint miss must be at least the geometric shortage");
    for t in ["crouch", "body_pitch", "spine_bend", "head_yaw"] { for foot in ["fore_paw_L", "hind_paw_R"] { assert!(len(d(t, foot)) < 2e-3, "{t} {foot}"); } }
    // With no hidden crouch, jump is scaled from neutral geometry, not the
    // formerly crouched hip height. Off-ground motion carries all supports.
    let recipe=Recipe::from_value(body()).unwrap();
    let asset=gb_rig::assemble(&recipe,&Default::default()).unwrap();
    let rig=gb_motion::anim::rig::AnimRig::from_asset(&asset,&recipe).unwrap();
    assert!((leg-rig.leg_len).abs()<2e-3);
    let rise=0.5*(0.6*rig.leg_len).max(0.8*rig.body_h);
    assert!(rise>0.1);
    assert!(len(sub(d("jump","pelvis"),[0.,rise,0.]))<2e-3,"{:?}, expected {rise}",d("jump","pelvis"));
    for foot in ["fore_paw_L","fore_paw_R","hind_paw_L","hind_paw_R"]{
        assert!(len(sub(d("jump",foot),[0.,rise,0.]))<2e-3,"{foot}: {:?}",d("jump",foot));
    }
    // About the hips, so far ahead of them the front goes down by the sine.
    let (p, c) = (d("body_pitch", "pelvis"), d("body_pitch", "chest"));
    let apart = go("body_pitch", "chest").1[forward] - go("body_pitch", "pelvis").1[forward];
    assert!(p[up] > 0.0 && c[up] < 0.0 && ((p[up] - c[up]) / apart - 10f64.to_radians().sin()).abs() < 0.01, "{p:?} {c:?}");
    for t in ["body_roll", "spine_twist", "head_tilt"] { assert!(d(t, "arm_1_L")[up] > 0.01 && d(t, "arm_1_R")[up] < -0.01, "{t}"); }
    assert!(len(d("spine_twist", "hind_upper_L")) < 2e-3 && d("body_roll", "hind_upper_L")[up] > 0.01);
    assert!(d("spine_arch", "pelvis")[up] < -0.01 && d("spine_arch", "head")[up] < -0.01 && d("spine_arch", "chest")[up].abs() < 5e-3);
    assert!(d("spine_bend", "pelvis")[left] > 0.01 && d("spine_bend", "head")[left] > 0.01 && d("spine_bend", "chest")[left].abs() < 5e-3);
    assert!(d("head_pitch", "socket_mouth")[up] < -0.1 && d("head_yaw", "socket_mouth")[left] > 0.1 && d("head_yaw", "pelvis")[left] < 0.0);
    // This tail stands, so up is on over the back.
    assert!(d("tail_lift", "tail_tip")[forward] > 0.05);
    for side in ["L", "R"] {
        let (hand, root) = (format!("arm_end_{side}"), go("reach", &format!("arm_0_{side}")).1);
        let at = |t: &str| { let (d, was) = go(t, &hand); sub(add(was, d), root) };
        assert!(at("arms_up")[up] > 0.2 && at("reach")[forward] > 0.15, "{:?} {:?}", at("arms_up"), at("reach"));
    }
}


/// A deliberate crouch supplies room before asking the body to rise while
/// the footprint stays parked. This replaces the stock idle's hidden
/// stance drop without changing the explicit requested rise or tolerance.
#[test]
fn a_body_rises_from_an_authored_crouch_without_moving_its_feet() {
    let mut r=body();
    r["motion"]=json!({"clips":{
        "bind":{"from":"rest","ground":true,"length":1,"tracks":{}},
        "crouched":{"from":"rest","ground":true,"length":1,"tracks":{"crouch":[[0,0.15],[1,0.15]]}},
        "rise":{"from":"rest","ground":true,"length":1,"tracks":{"crouch":[[0,0.15],[1,0.15]],"body_lift":[[0,0.1],[1,0.1]]}}
    }});
    let (g,s)=export(r);
    let at=|clip:&str,joint:&str|scale(g.joint_transforms(Some(clip),0.5).unwrap().into_iter().find(|j|j.name==joint).unwrap().position,1./s);
    let leg=(at("bind","pelvis")[1]-at("crouched","pelvis")[1])/0.15;
    assert!(leg>0.5);
    let rise=at("rise","pelvis")[1]-at("crouched","pelvis")[1];
    assert!((rise-0.1*leg).abs()<2e-3,"requested rise {} actual {rise}",0.1*leg);
    for foot in ["fore_paw_L","fore_paw_R","hind_paw_L","hind_paw_R"]{
        for clip in ["crouched","rise"]{
            let error=len(sub(at(clip,foot),at("bind",foot)));
            assert!(error<2e-3,"{clip} {foot} moved {error}");
        }
    }
}

#[test]
fn hand_control_coordinates_and_units() {
    let to = [0.6, 0.2, 0.5];
    let go = effects(&[("arm.hand", json!(to)), ("arm_L.hand", json!(to)), ("arm.swivel", json!(30)), ("fore.swivel", json!(20)), ("hind.swivel", json!(20)), ("arm.hand_pitch", json!(30))]);
    // The limb as it was built: its segments one after the other.
    let long: f64 = [[0.14, -0.08, 0.02], [0.04, -0.12, 0.06], [0.0, -0.03, 0.03]].map(len).iter().sum();
    let hand = |t: &str, side: &str| { let (d, was) = go(t, &format!("arm_end_{side}")); scale(sub(add(was, d), go(t, &format!("arm_0_{side}")).1), 1.0 / long) };
    for (side, out) in [("L", 1.0), ("R", -1.0)] {
        let at = hand("arm.hand", side);
        println!("{side}: {at:?}");
        assert!(len(sub(at, [out * to[0], to[1], to[2]])) < 0.02, "{side}: {at:?}");
        // The elbow of a foreleg points back and the knee of a hind leg forward.
        let outward = |t: &str, joint: &str| out * go(t, &format!("{joint}_{side}")).0[0];
        println!("{side}: {} {}", outward("fore.swivel", "fore_lower"), outward("hind.swivel", "hind_lower"));
        assert!(outward("fore.swivel", "fore_lower") < -0.02 && outward("hind.swivel", "hind_lower") > 0.01);
        assert!(len(go("arm.swivel", &format!("arm_end_{side}")).0) < 2e-3 && len(go("arm.swivel", &format!("arm_1_{side}")).0) > 0.02);
    }
    assert!(len(go("arm_L.hand", "arm_end_R").0) < 1e-6);
}

/// The first sample of a clip is what its own keys say at 0, and a loop ends on the same.
#[test]
fn a_clip_starts_on_its_own_first_key() {
    let lowered = json!([0.25, -0.9, 0.1]);
    let mut r = body();
    let hand = |t: f64| json!([t, lowered[0], lowered[1], lowered[2]]);
    r["motion"] = json!({"include": ["stand", "once", "still", "over"], "clips": {
        "stand": {"from":"rest","ground":true,"length": 4, "loop": true, "tracks": {"arm.hand": [hand(0.0), hand(4.0)], "crouch": [[0, 0.1], [4, 0.1]]}},
        "once": {"from":"rest","ground":true,"length": 1, "tracks": {"arm.hand": [hand(0.0), hand(1.0)], "crouch": [[0, 0.1], [1, 0.1]]}},
        "still": {"from":"rest","ground":true,"length": 4, "loop": true, "tracks": {}},
        "over": {"from":"rest","ground":false,"length":4,"loop":true,"tracks": {"arm.hand": [hand(0.0), hand(4.0)]}}}});
    let (g, s) = export(r);
    let at = |clip: &str, t: f64, joint: &str| scale(g.joint_transforms(Some(clip), t).unwrap().into_iter().find(|j| j.name == joint).unwrap().position, 1.0 / s);
    for side in ["L", "R"] {
        let hand = |clip: &str, t: f64| sub(at(clip, t, &format!("arm_end_{side}")), at(clip, t, &format!("arm_0_{side}")));
        for (clip, last) in [("stand", 4.0), ("once", 1.0), ("over", 4.0)] {
            // One frame on, a breath has hardly moved it.
            let (first, next, end) = (hand(clip, 0.0), hand(clip, 1.0 / 30.0), hand(clip, last));
            println!("{clip} {side}: {:.4} {:.4}", len(sub(first, next)), len(sub(first, end)));
            assert!(len(sub(first, next)) < 5e-3 && len(sub(first, end)) < 5e-3, "{clip} {side}: {first:?} {next:?} {end:?}");
            assert!(len(sub(first, hand("still", 0.0))) > 0.1, "the arms are built out: {clip} {side}");
        }
    }
    for clip in ["stand", "once"] {
        let down = |t: f64| at(clip, t, "pelvis")[1];
        assert!((down(0.0) - down(1.0 / 30.0)).abs() < 3e-3 && down(0.0) < at("still", 0.0, "pelvis")[1] - 0.05, "{clip}: {} {}", down(0.0), down(1.0 / 30.0));
        for foot in ["fore_paw_L", "hind_paw_R"] { assert!(len(sub(at(clip, 0.0, foot), at("still", 0.0, foot))) < 3e-3, "{clip} {foot}"); }
    }
}
