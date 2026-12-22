//! `hold` ops: grips that stay put in the exported file, at and between keys.
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

/// A trunk on nothing, with two arms, a boneless tail, a bar in front that
/// moves and turns, and a ball beside it. Nothing here is any one animal.
fn recipe(ops: Value, more: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("holder", "blank").unwrap();
    let ids: Vec<Value> = r["spine"].as_array().unwrap().iter().map(|s| s["id"].clone()).collect();
    let bind = |t: f64| json!([ids[0], ids[ids.len() - 1], t]);
    r["clay"]["voxel"] = json!(0.02);
    r["limbs"] = json!([
        {"uid": "arm", "generator": "chain", "role": "arm", "mirror": true, "mount": {"bind": bind(0.8), "theta": 0},
         "segments": [[0.12, -0.2, 0.05], [0.02, -0.05, 0.24], [0, 0, 0.06]], "radii": [0.045, 0.035, 0.025, 0.02], "bendLimits": [[5, 150], null]},
        {"uid": "tail", "generator": "chain", "role": "tail", "mirror": false, "mount": {"bind": bind(0.05), "theta": 90},
         "segments": [[0, 0.05, -0.15], [0, 0, -0.15], [0, 0, -0.15], [0, 0, -0.15], [0, 0, -0.15]], "radii": [0.04, 0.035, 0.03, 0.025, 0.02, 0.015]}]);
    let solid = |uid: &str, shape: Value| json!({"uid": uid, "part": "prims", "orient": "surface", "mount": {"bind": bind(0.9), "theta": 90}, "params": {"joint": true, "shapes": [shape]}});
    r["parts"] = json!([solid("bar", json!({"type": "cone", "a": [0.3, 0.1, 0], "b": [-0.3, 0.1, 0], "r": [0.02, 0.02]})), solid("ball", json!({"type": "ellipsoid", "center": [0, 0.05, 0], "radii": [0.04, 0.04, 0.04]}))]);
    let mut clip = json!({"length": 2, "loop": true, "ops": ops, "tracks": {
        "bone:bar.translation": [[0, 0, 0, 0], [0.7, 0.06, 0.05, 0.03], [1.4, -0.05, 0.08, -0.04], [2, 0, 0, 0]],
        "bone:bar.rotation": [[0, 0, 0, 0], [0.5, 10, 25, 15], [1.2, -10, -20, -15], [2, 0, 0, 0]],
        "bone:chest.rotation": [[0, 0, 0, 0], [1, 6, 8, 0], [2, 0, 0, 0]]}});
    for (k, v) in more.as_object().unwrap() { clip[k] = v.clone(); }
    r["motion"] = json!({"include": ["grip"], "clips": {"grip": clip}});
    r
}

struct Clip { glb: GlbAsset, row: Vec<Value>, rest: Vec<(String, V3)>, scale: f64 }

/// Build the clip and read it back from the exported bytes.
fn build(r: Value) -> anyhow::Result<Clip> {
    let opts = gb_tools::BuildOptions { texture: 64, ao_rays: 4, clips: Some(vec!["grip".into()]), ..Default::default() };
    let b = gb_tools::pipeline::build_asset(&Recipe::from_value(r)?, &opts)?;
    let glb = GlbAsset::load(&b.glb)?;
    let row = b.report["clips"].as_array().unwrap().iter().find(|c| c["name"] == "grip").unwrap()["holds"].as_array().cloned().unwrap_or_default();
    let scale = glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap_or(1.0);
    Ok(Clip { rest: glb.joint_positions(None, 0.0)?, glb, row, scale })
}

impl Clip {
    /// A bone's place and axes at time `t`.
    fn at(&self, bone: &str, t: f64) -> (V3, [V3; 3]) {
        let j = self.glb.joint_transforms(Some("grip"), t).unwrap();
        let j = j.iter().find(|j| j.name == bone).unwrap_or_else(|| panic!("no {bone}"));
        (j.position, j.basis)
    }
    fn rest(&self, bone: &str) -> V3 { self.rest.iter().find(|r| r.0 == bone).unwrap().1 }
    /// Where `bone` sits in the axes of `on`, sampled at and between keys.
    fn on(&self, bone: &str, on: &str, from: f64, to: f64) -> Vec<V3> {
        (0..=97).map(|i| {
            let t = from + (to - from) * i as f64 / 97.0;
            let (p, (o, b)) = (self.at(bone, t).0, self.at(on, t));
            b.map(|a| dot(sub(p, o), a))
        }).collect()
    }
}

fn spread(p: &[V3]) -> f64 { p.iter().map(|q| len(sub(*q, p[0]))).fold(0.0, f64::max) }

const ARM: f64 = 0.55;

#[test]
fn two_hands_keep_their_place_on_a_bar_that_moves_and_turns() {
    let free = build(recipe(json!([{"op": "lock", "chain": "arm"}]), json!({}))).unwrap();
    assert!(spread(&free.on("arm_end_L", "bar", 0.0, 2.0)) > 0.1 * ARM * free.scale, "the hands already follow, so this proves nothing");
    let c = build(recipe(json!([
        {"id": "left", "op": "hold", "limb": "arm_L", "to": "bone:bar", "end": 2, "turn": true},
        {"id": "right", "op": "hold", "limb": "arm_R", "to": "bone:bar", "end": 2}]), json!({}))).unwrap();
    for (hand, row) in ["arm_end_L", "arm_end_R"].iter().zip(&c.row) {
        assert_eq!(row["reached"], true, "{row}");
        let off = spread(&c.on(hand, "bar", 0.0, 2.0));
        assert!(off < 0.01 * ARM * c.scale, "{hand} slid {off}");
    }
    // `turn` keeps the hand's direction on the bar as well.
    let facing = |hand: &str| (0..=40).map(|i| {
        let (h, b) = (c.at(hand, i as f64 / 20.0).1, c.at("bar", i as f64 / 20.0).1);
        dot(h[2], b[0]).clamp(-1.0, 1.0).acos().to_degrees()
    }).fold((f64::MAX, f64::MIN), |(a, z), x| (a.min(x), z.max(x)));
    let (l, r) = (facing("arm_end_L"), facing("arm_end_R"));
    assert!(l.1 - l.0 < 1.0 && r.1 - r.0 > 3.0, "{l:?} {r:?}");
    // The arm turns at its joints. No bone gets longer.
    for pair in [["arm_0_L", "arm_1_L"], ["arm_1_L", "arm_2_L"]] {
        let long = |t: Option<f64>| t.map_or(len(sub(c.rest(pair[1]), c.rest(pair[0]))), |t| len(sub(c.at(pair[1], t).0, c.at(pair[0], t).0)));
        for i in 0..=20 { assert!((long(Some(i as f64 / 10.0)) - long(None)).abs() < 1e-5); }
    }
}

#[test]
fn a_grip_can_be_on_the_scene_another_limb_or_for_part_of_a_clip() {
    let c = build(recipe(json!([
        {"id": "wall", "op": "hold", "limb": "arm_L", "to": "scene", "end": 2},
        {"id": "wrist", "op": "hold", "limb": "arm_R", "to": "arm_L", "start": 0.5, "end": 1.5, "ramp": 0.25}]), json!({}))).unwrap();
    let still: Vec<V3> = (0..=97).map(|i| c.at("arm_end_L", i as f64 / 48.5).0).collect();
    assert!(spread(&still) < 0.01 * ARM * c.scale, "{}", spread(&still));
    assert_eq!(c.row[1]["reached"], true, "{}", c.row[1]);
    assert!(spread(&c.on("arm_end_R", "arm_end_L", 0.75, 1.25)) < 0.01 * ARM * c.scale);
    // Taking hold and letting go are gradual.
    let hand: Vec<V3> = (0..=240).map(|i| c.at("arm_end_R", i as f64 / 120.0).0).collect();
    let step = hand.windows(2).map(|w| len(sub(w[1], w[0]))).fold(0.0, f64::max);
    assert!(step < 0.06 * ARM * c.scale, "jumps {step}");
}

#[test]
fn a_carried_object_and_a_boneless_limb_hold_too() {
    let c = build(recipe(json!([
        {"id": "carry", "op": "hold", "bone": "ball", "to": "arm_R", "end": 2},
        {"id": "coil", "op": "hold", "limb": "tail", "to": "scene", "at": [0.25, 0.5, -0.75], "end": 2}]), json!({}))).unwrap();
    assert!(c.row.iter().all(|r| r["reached"] == true), "{:?}", c.row);
    assert!(spread(&c.on("ball", "arm_end_R", 0.0, 2.0)) < 0.01 * ARM * c.scale);
    let tip: Vec<V3> = (0..=97).map(|i| c.at("tail_end", i as f64 / 48.5).0).collect();
    assert!(spread(&tip) < 0.01 * 0.75 * c.scale, "{}", spread(&tip));
}

#[test]
fn a_grip_out_of_reach_is_reported_and_impossible_ones_are_refused() {
    let c = build(recipe(json!([{"id": "far", "op": "hold", "limb": "arm_L", "to": "scene", "at": [0.2, 2.5, 0.5], "end": 2}]), json!({}))).unwrap();
    assert_eq!((&c.row[0]["reached"], &c.row[0]["code"]), (&json!(false), &json!("motion.holdOutOfReach")));
    let arm = |t: f64| len(sub(c.at("arm_1_L", t).0, c.at("arm_0_L", t).0));
    assert!((arm(1.0) - len(sub(c.rest("arm_1_L"), c.rest("arm_0_L")))).abs() < 1e-5);
    for (want, ops) in [
        ("holdCycle", json!([{"op": "hold", "limb": "arm_L", "to": "arm_R", "end": 2}, {"op": "hold", "limb": "arm_R", "to": "arm_L", "end": 2}])),
        ("same time", json!([{"op": "hold", "limb": "arm_L", "to": "scene", "end": 2}, {"op": "hold", "limb": "arm_L", "to": "bone:bar", "end": 1}])),
        ("moves with", json!([{"op": "hold", "limb": "arm_L", "to": "arm_L", "end": 2}])),
        ("two sides", json!([{"op": "hold", "limb": "arm", "to": "scene", "end": 2}])),
        ("unknown bone", json!([{"op": "hold", "limb": "arm_L", "to": "bone:rope", "end": 2}])),
    ] {
        let e = format!("{:#}", build(recipe(ops, json!({}))).err().unwrap());
        assert!(e.contains(want), "wanted {want:?}: {e}");
    }
}

#[test]
fn a_held_limb_moves_smoothly_and_stays_inside_its_limits() {
    let c = build(recipe(json!([
        {"id": "left", "op": "hold", "limb": "arm_L", "to": "bone:bar", "end": 2},
        {"id": "coil", "op": "hold", "limb": "tail", "to": "scene", "at": [0.25, 0.5, -0.75], "end": 2}]), json!({}))).unwrap();
    // A limb that could bend two ways must not swap between them.
    for joint in ["arm_1_L", "arm_2_L", "tail_1", "tail_2", "tail_3", "tail_4"] {
        let p: Vec<V3> = (0..=240).map(|i| c.at(joint, i as f64 / 120.0).0).collect();
        let step = p.windows(2).map(|w| len(sub(w[1], w[0]))).fold(0.0, f64::max);
        assert!(step < 0.01 * c.scale, "{joint} jumps {step}");
        assert!(len(sub(p[240], p[0])) < 1e-5, "{joint} does not loop");
    }
    for i in 0..=120 {
        let p = ["arm_0_L", "arm_1_L", "arm_2_L"].map(|b| c.at(b, i as f64 / 60.0).0);
        let bend = dot(norm(sub(p[1], p[0])), norm(sub(p[2], p[1]))).clamp(-1.0, 1.0).acos().to_degrees();
        assert!((4.9..150.1).contains(&bend), "elbow at {bend}");
    }
}

#[test]
fn one_hand_can_lead_a_prop_that_the_other_follows_also_over_a_base_clip() {
    // Listed last first: the order comes from what depends on what.
    let ops = |end: f64| json!([
        {"id": "follow", "op": "hold", "limb": "arm_L", "to": "bone:ball", "end": end},
        {"id": "lead", "op": "hold", "bone": "ball", "to": "arm_R", "end": end}]);
    let mut r = recipe(ops(2.0), json!({}));
    r["motion"]["clips"]["grip"]["tracks"]["bone:arm_0_R.rotation"] = json!([[0, 0, 0, 0], [1, -12, 0, 0], [2, 0, 0, 0]]);
    let mut over = recipe(ops(1.0), json!({}));
    over["motion"]["clips"]["grip"] = json!({"base": "idle", "ops": ops(1.0), "overlay": {"bone:arm_0_R.rotation": [[0, 0, 0, 0], [0.5, -12, 0, 0], [1, 0, 0, 0]]}});
    for r in [r, over] {
        let c = build(r).unwrap();
        assert!(c.row.iter().all(|r| r["reached"] == true), "{:?}", c.row);
        let long = c.glb.animation_duration("grip").unwrap();
        let hand: Vec<V3> = (0..=20).map(|i| c.at("arm_end_R", long * i as f64 / 20.0).0).collect();
        assert!(spread(&hand) > 0.05 * ARM * c.scale, "the leading hand never moved");
        for (a, b) in [("ball", "arm_end_R"), ("arm_end_L", "ball")] {
            let off = spread(&c.on(a, b, 0.0, long));
            assert!(off < 0.01 * ARM * c.scale, "{a} slid {off} on {b}");
        }
    }
}

/// Reaching the held spot says nothing about touching: the report gives the gap.
#[test]
fn the_report_says_how_far_the_hand_is_from_what_it_holds() {
    let on = |at: Value| {
        let mut op = json!({"id": "h", "op": "hold", "limb": "arm_L", "to": "bone:bar", "end": 2});
        if !at.is_null() { op["at"] = at; }
        build(recipe(json!([op]), json!({}))).unwrap()
    };
    let short = on(Value::Null);
    let gap = short.row[0]["surfaceGapM"].as_f64().unwrap_or_else(|| panic!("{:?}", short.row));
    assert!(short.row[0]["reached"] == true && gap > 0.02, "{:?}", short.row);
    let bar = short.rest("bar").map(|x| x / short.scale);
    let touching = on(json!([bar[0] + 0.15, bar[1] + 0.1, bar[2]]));
    assert_eq!((&touching.row[0]["reached"], &touching.row[0]["surfaceGapM"]), (&json!(true), &json!(0.0)), "{:?}", touching.row);
}

/// Only what was measured at full strength on the final clip may claim a grip.
#[test]
fn a_hold_claims_only_the_grip_it_has() {
    let hold = |id: &str, limb: &str, more: Value| { let mut op = json!({"id": id, "op": "hold", "limb": limb, "to": "bone:bar"}); for (k, v) in more.as_object().unwrap() { op[k] = v.clone(); } op };
    // Between two keys, both of them have to grip.
    let c = build(recipe(json!([hold("brief", "arm_L", json!({"start": 0.505, "end": 0.525})),
        hold("ramps", "arm_R", json!({"start": 0.2, "end": 0.6, "ramp": 0.3})), hold("light", "arm_R", json!({"start": 1, "end": 1.5, "weight": 0.5}))]), json!({}))).unwrap();
    let row = |id: &str| c.row.iter().find(|r| r["id"] == id).unwrap();
    assert_eq!((&row("brief")["reached"], &row("brief")["firmAt"]), (&json!(true), &json!(0.505)), "{:?}", c.row);
    assert!(spread(&c.on("arm_end_L", "bar", 0.505, 0.525)) < 0.01 * ARM * c.scale);
    for r in [row("ramps"), row("light")] { assert_eq!((&r["reached"], &r["partial"]), (&Value::Null, &json!(true)), "{r}"); }
    // The keys it took are told: here the window lies just after one, and between two.
    assert_eq!(row("brief")["firmKeys"], json!([[0.5, 0.533333]]), "{:?}", c.row);
    let c = build(recipe(json!([hold("after", "arm_L", json!({"start": 0.5005, "end": 0.501})), hold("exact", "arm_L", json!({"start": 1, "end": 1.5})),
        hold("equal", "arm_R", json!({"start": 0.2, "end": 0.6, "ramp": 0.2}))]), json!({}))).unwrap();
    let row = |id: &str| c.row.iter().find(|r| r["id"] == id).unwrap();
    assert_eq!((&row("after")["reached"], &row("after")["firmKeys"]), (&json!(true), &json!([[0.5, 0.533333]])), "{:?}", c.row);
    assert!(spread(&c.on("arm_end_L", "bar", 0.5005, 0.501)) < 0.01 * ARM * c.scale);
    assert_eq!(row("exact")["firmKeys"], json!([[1.0, 1.5]]), "a hold on keys takes no others");
    assert_eq!((&row("equal")["reached"], &row("equal")["partial"]), (&Value::Null, &json!(true)));
    // A loop ends on its first pose, which does not have this grip.
    let c = build(recipe(json!([hold("late", "arm_L", json!({"start": 1.2, "end": 2}))]), json!({}))).unwrap();
    assert_eq!((&c.row[0]["reached"], &c.row[0]["worstAt"]), (&json!(false), &json!(2.0)), "{:?}", c.row);
    assert!(c.row[0]["reason"].as_str().unwrap().contains("loops"));
}

/// Times in the report are seconds, though these ops are written in phases.
#[test]
fn the_gap_over_a_base_clip_is_read_at_the_right_moment() {
    let mut r = recipe(json!([]), json!({}));
    r["motion"]["clips"]["grip"] = json!({"base": "idle", "ops": [{"id": "h", "op": "hold", "limb": "arm_L", "to": "bone:bar", "start": 0.4, "end": 0.7, "ramp": 0.1}],
        "overlay": {"bone:bar.translation": [[0, 0, 0, 0], [0.2, 0, 0, 0], [0.5, 0, 0.1, 0.05], [1, 0, 0, 0]]}});
    let c = build(r).unwrap();
    let long = c.glb.animation_duration("grip").unwrap();
    assert!(long > 1.5, "{long}");
    let row = &c.row[0];
    assert!((row["firmAt"].as_f64().unwrap() - 0.5 * long).abs() < 1e-4 && row["phase"] == true && row["reached"] == true, "{row}");
    assert!(spread(&c.on("arm_end_L", "bar", 0.5 * long, 0.6 * long)) < 0.01 * ARM * c.scale);
}
