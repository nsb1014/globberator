//! A limb's joint limits, axes, named poses and flight come from the recipe.
use gb_core::Recipe;
use gb_motion::Clip;
use serde_json::{json, Value};

/// A plain winged body: two chain legs and a three-bone wing.
fn bird(wing: Value) -> Recipe {
    let mut r = gb_tools::ops::new_recipe("bird", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.02);
    let mut w = json!({"uid": "wing", "role": "wing", "mirror": true, "mount": {"bind": ["r1", "r1", 0], "theta": 60, "depth": 0.8},
        "segments": [[0.16, 0.025, -0.095], [0.18, 0.024, 0.09], [0.12, 0.003, -0.05]], "radii": [0.045, 0.035, 0.028, 0.02]});
    for (k, v) in wing.as_object().unwrap() { w[k] = v.clone(); }
    r["limbs"] = json!([
        {"uid": "leg", "role": "leg", "mirror": true, "mount": {"bind": ["r0", "r1", 0.5], "theta": 150, "depth": 0.7},
         "segments": [[0.0, -0.17, 0.05], [0.0, -0.17, -0.05]], "radii": [0.05, 0.04, 0.035]},
        w]);
    r["motion"] = json!({"locomotion": "flight", "include": ["idle", "fly", "glide"]});
    Recipe::from_value(r).unwrap()
}
fn clips(r: &Recipe) -> anyhow::Result<(gb_rig::Asset, Vec<Clip>)> {
    let asset = gb_rig::assemble(r, &Default::default())?;
    let clips = gb_motion::build_clips(&asset, r, None)?;
    Ok((asset, clips))
}
/// The angle between the wing's first two bones in a clip's first frame.
fn elbow(asset: &gb_rig::Asset, clip: &Clip) -> f64 {
    let scene = gb_render::from_asset(asset, Some(clip), 0.0, None).unwrap();
    let at = |n: &str| scene.joint(n).unwrap();
    let names = &asset.layout.limbs.iter().find(|(k, _)| k == "wing_L").unwrap().1.bones;
    let (a, b, c) = (at(&names[0]), at(&names[1]), at(&names[2]));
    let (u, v) = (gb_core::norm(gb_core::sub(b, a)), gb_core::norm(gb_core::sub(c, b)));
    gb_core::dot(u, v).clamp(-1.0, 1.0).acos().to_degrees()
}
fn folding() -> Value {
    json!({"articulation": {"root": [0, 150], "joints": [{"bend": [10, 115]}, {"bend": [0, 115]}],
        "poses": {"stand": "stowed", "move": "stowed", "stowed": [100, 90], "air": "rest"}, "sweptFlight": true}})
}

#[test]
fn a_standing_pose_folds_the_wing_by_the_authored_bends_and_flight_opens_it() {
    let idle = |stowed: Value| {
        let mut w = folding();
        w["articulation"]["poses"]["stowed"] = stowed;
        let (asset, c) = clips(&bird(w)).unwrap();
        let find = |n: &str| elbow(&asset, c.iter().find(|c| c.name == n).unwrap_or_else(|| panic!("no {n}")));
        (find("idle"), find("glide"))
    };
    let (closed, open) = idle(json!([100, 90]));
    assert!((closed - 100.0).abs() < 1.0, "idle elbow {closed}");
    assert!(open < closed - 25.0, "glide elbow {open}, idle {closed}");
    assert!((idle(json!([60, 40])).0 - 60.0).abs() < 1.0, "the pose's own bends are followed");
    // The engine's own fold, held at the joint limit.
    let flank = idle(json!("flank")).0;
    assert!(flank > 100.0 && flank < 115.5, "flank fold {flank}");
}

/// Each pose keeps its own bends: standing, walking and swimming differ on one wing.
#[test]
fn standing_moving_and_swimming_each_use_their_own_bends() {
    let mut r = bird(json!({"articulation": {"joints": [{"bend": [10, 115]}, {"bend": [0, 115]}],
        "poses": {"stand": [45, 30], "move": [80, 50], "water": "stowed", "stowed": [100, 90]}}}));
    r.0["motion"]["include"] = json!(["idle", "walk"]);
    let (asset, c) = clips(&r).unwrap();
    let at = |n: &str| elbow(&asset, c.iter().find(|c| c.name == n).unwrap_or_else(|| panic!("no {n}")));
    assert!((at("idle") - 45.0).abs() < 1.0, "idle {}", at("idle"));
    assert!((at("walk") - 80.0).abs() < 1.0, "walk {}", at("walk"));
    // One pose may use the engine's fold while the other has its own bends.
    r.0["limbs"][1]["articulation"]["poses"]["move"] = json!("flank");
    let (asset, c) = clips(&r).unwrap();
    let at = |n: &str| elbow(&asset, c.iter().find(|c| c.name == n).unwrap());
    assert!((at("idle") - 45.0).abs() < 1.0 && at("walk") > 100.0, "idle {}, walk {}", at("idle"), at("walk"));
    r.0["motion"] = json!({"locomotion": "axial_lateral", "include": ["swim"]});
    let (asset, c) = clips(&r).unwrap();
    assert!((elbow(&asset, &c[0]) - 100.0).abs() < 1.0, "swim {}", elbow(&asset, &c[0]));
}

/// The turn of one bone in its parent's frame, away from rest, as an axis and
/// degrees, at the start of a clip.
fn turn(clip: &Clip, bone: usize) -> ([f64; 3], f64) {
    let keys = clip.tracks.iter().find_map(|t| match &t.channel { gb_motion::Channel::Rotation(k) if t.bone == bone => Some(k), _ => None });
    let q = keys.map_or([0.0, 0.0, 0.0, 1.0], |k| k[0].map(f64::from));
    let v = [q[0], q[1], q[2]];
    let a = 2.0 * gb_core::len(v).atan2(q[3].abs());
    (gb_core::scale(gb_core::norm(v), if q[3] < 0.0 { -1.0 } else { 1.0 }), a.to_degrees())
}

/// An authored axis is what the joint turns about, whatever the rest chain's
/// own bend suggests, and its partner is the mirror image.
#[test]
fn an_authored_axis_decides_how_a_bent_chain_turns_on_both_sides() {
    let axis = gb_core::norm([0.25, 0.9, 0.2]);
    let same = |got: [f64; 3], want: [f64; 3], what: &str| assert!(gb_core::len(gb_core::sub(got, want)) < 1e-3, "{what}: {got:?}, not {want:?}");
    // The wing's elbow is already bent at rest, about nearly -Y: the other way.
    let r = bird(json!({"articulation": {"joints": [{"axis": axis}, {}], "poses": {"stand": [70, 20]}}}));
    let (asset, c) = clips(&r).unwrap();
    let idle = c.iter().find(|c| c.name == "idle").unwrap();
    // Measured at the joints as built, on the left.
    let rest = |asset: &gb_rig::Asset, uid: &str, axis: [f64; 3]| {
        let limb = &asset.layout.limbs.iter().find(|(k, _)| *k == format!("{uid}_L")).unwrap().1;
        let p: Vec<_> = limb.bones[..3].iter().map(|b| asset.bones[asset.bone_index[b]].rest).collect();
        gb_motion::anim::bend_about(axis, gb_core::sub(p[1], p[0]), gb_core::sub(p[2], p[1])).to_degrees()
    };
    let from = rest(&asset, "wing", axis);
    assert!(from < 0.0, "the control needs a chain bent the other way: {from}");
    for (key, limb) in &asset.layout.limbs {
        if limb.uid != "wing" { continue; }
        let (a, angle) = turn(idle, asset.bone_index[&limb.bones[1]]);
        let want = if key.ends_with("_R") { [axis[0], -axis[1], -axis[2]] } else { axis };
        same(a, want, key);
        assert!((angle - (70.0 - from)).abs() < 0.1, "{key} turned {angle}");
    }
    // A leg trailing in flight takes its axis the same way.
    let mut r = bird(json!({}));
    let axis = gb_core::norm([-0.95, 0.1, 0.25]);
    r.0["limbs"][0]["articulation"] = json!({"joints": [{"axis": axis}], "poses": {"air": [50]}});
    let (asset, c) = clips(&r).unwrap();
    let glide = c.iter().find(|c| c.name == "glide").unwrap();
    let want = 50.0 - rest(&asset, "leg", axis);
    for (key, limb) in &asset.layout.limbs {
        if limb.uid != "leg" { continue; }
        let (a, angle) = turn(glide, asset.bone_index[&limb.bones[1]]);
        let sign = want.signum() * if key.ends_with("_R") { -1.0 } else { 1.0 };
        same(a, [axis[0] * want.signum(), axis[1] * sign, axis[2] * sign], key);
        assert!((angle - want.abs()).abs() < 0.1, "{key} turned {angle}, not {want}");
    }
}

#[test]
fn a_mistake_names_the_limb_and_field_before_anything_is_built() {
    let e = clips(&bird(json!({"articulation": {"poses": {"stowed": [100]}}}))).err().unwrap();
    let d = e.downcast_ref::<gb_core::diagnostic::Diagnostic>().expect("a diagnostic");
    assert!(e.to_string().contains("wing.articulation.poses.stowed"), "{e}");
    assert!(json!(d).to_string().contains("/limbs/1/articulation"), "{}", json!(d));
}

#[test]
fn authored_articulation_moves_exactly_like_the_library_card() {
    let mut r = bird(json!({"family": "wing_feathered"}));
    let old = clips(&r).unwrap().1;
    r.0["limbs"][1].as_object_mut().unwrap().remove("family");
    r.0["limbs"][1]["articulation"] = json!({"root": [0, 150], "joints": [{"bend": [10, 115]}, {"bend": [0, 115]}],
        "poses": {"stand": "stowed", "move": "stowed", "stowed": "flank", "air": "rest", "water": "stowed"}, "sweptFlight": true});
    let new = clips(&r).unwrap().1;
    assert_eq!(old.len(), new.len());
    for (a, b) in old.iter().zip(&new) { assert!(a.name == b.name && format!("{:?}", a.tracks) == format!("{:?}", b.tracks), "{}", a.name); }
}
