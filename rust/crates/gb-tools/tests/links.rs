//! `rig.links`: bars pinned into closed loops, read from the exported file.
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

/// A jaw of four bars in front of a plain trunk. The trunk is one, `crank` is
/// turned by the clip, `rod` hangs on the crank and `beak` on the trunk, and the
/// two meet at a pin the skeleton can't hold.
fn jaw(most: f64) -> Value {
    let mut r = gb_tools::ops::new_recipe("jaw", "blank").unwrap();
    r["version"] = json!(2);
    r["clay"]["voxel"] = json!(0.02);
    r["skeleton"] = json!({"joints": [
        {"id": "crank", "parent": "chest", "at": [0, -0.1, 0.1]},
        {"id": "rod", "parent": "crank", "at": [0, -0.12, 0.02]},
        {"id": "beak", "parent": "chest", "at": [0, 0.05, 0.2]}]});
    r["rig"]["links"] = json!({"jaw": {"axis": [1, 0, 0], "follow": ["rod", "beak"], "pins": [{"at": PIN, "joins": ["rod", "beak"]}]}});
    r["motion"] = json!({"include": ["bite"], "clips": {"bite": {"length": 1, "loop": true, "tracks": {"bone:crank.rotation": [[0, 0, 0, 0], [0.5, most, 0, 0], [1, 0, 0, 0]]}}}});
    r
}
const PIN: V3 = [0.0, 0.33, 0.78];

struct Built { glb: GlbAsset, report: Value, scale: f64, ground: f64, cages: Vec<gb_rig::cage::Cage> }

fn build(r: Value) -> anyhow::Result<Built> {
    let b = gb_tools::build_asset(&Recipe::from_value(r)?, &gb_tools::BuildOptions { texture: 64, ao_rays: 4, ..Default::default() })?;
    assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
    let glb = GlbAsset::load(&b.glb)?;
    let scale = glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    let clip = b.report["clips"][0].clone();
    Ok(Built { glb, report: clip, scale, ground: b.asset.ground, cages: b.asset.layout.cages })
}

impl Built {
    fn joint(&self, name: &str, clip: Option<&str>, t: f64) -> (V3, [V3; 3]) {
        let j = self.glb.joint_transforms(clip, t).unwrap().into_iter().find(|j| j.name == name).unwrap();
        (scale(j.position, 1.0 / self.scale), j.basis)
    }
    /// Where a bone carries a point of the recipe's space.
    fn carried(&self, bone: &str, at: V3, t: f64) -> V3 {
        let clip = self.report["name"].as_str().unwrap();
        let (rest, now) = (self.joint(bone, None, 0.0), self.joint(bone, Some(clip), t));
        let d = sub(add(at, [0.0, self.ground, 0.0]), rest.0);
        (0..3).fold(now.0, |p, k| add(p, scale(now.1[k], dot(d, rest.1[k]))))
    }
}

#[test]
fn a_four_bar_jaw_opens_with_its_pins_together_and_its_bars_as_long() { opens(jaw(40.0)); }

/// A cage takes the joints and the pin with it, and the loop closes on them.
#[test]
fn a_loop_closes_after_a_cage_has_moved_it() {
    let mut r = jaw(40.0);
    r["cages"] = json!({"long": {"box": [[-0.3, 0, 0.5], [0.3, 0.8, 0.9]], "points": [{"z": 1, "by": [0, -0.05, 0.12]}], "falloff": 0.3}});
    let pin = opens(r);
    assert!(len(sub(pin, PIN)) > 0.05, "{pin:?}");
}

/// Check the opening jaw, and say where its pin rests.
fn opens(r: Value) -> V3 {
    let b = build(r).unwrap();
    let pin = gb_rig::cage::carry(&b.cages, PIN);
    let rod = |t: f64| len(sub(b.carried("rod", pin, t), b.joint("rod", Some("bite"), t).0));
    let beak = |t: f64| len(sub(b.carried("beak", pin, t), b.joint("beak", Some("bite"), t).0));
    let crank = |t: f64| len(sub(b.joint("rod", Some("bite"), t).0, b.joint("crank", Some("bite"), t).0));
    let (r0, b0, c0) = (rod(0.0), beak(0.0), crank(0.0));
    // On the keys and between them, in the exported file.
    for i in 0..=240 {
        let t = i as f64 / 240.0;
        let gap = len(sub(b.carried("rod", pin, t), b.carried("beak", pin, t)));
        assert!(gap < 2e-4, "{gap} at {t}");
        assert!((rod(t) - r0).abs() < 1e-5 && (beak(t) - b0).abs() < 1e-5 && (crank(t) - c0).abs() < 1e-5);
    }
    let row = &b.report["links"]["jaw"];
    let swing = row["moves"]["beak"][1].as_f64().unwrap() - row["moves"]["beak"][0].as_f64().unwrap();
    assert!(swing > 10.0 && row.get("open").is_none(), "{row}");
    pin
}

#[test]
fn a_bar_driven_out_of_reach_keeps_its_length_and_is_reported() {
    // The crank folds back until the rod is too long for the beak to meet.
    let mut r = jaw(157.0);
    r["skeleton"]["joints"][1]["at"] = json!([0, -0.1, -0.15]);
    let b = build(r).unwrap();
    let row = &b.report["links"]["jaw"];
    assert!(row["open"] == true && row["gap"].as_f64().unwrap() > 0.01, "{row}");
    let t = row["time"].as_f64().unwrap();
    let long = |t: f64| len(sub(b.carried("beak", PIN, t), b.joint("beak", Some("bite"), t).0));
    assert!((long(t) - long(0.0)).abs() < 1e-5);
    let flags = gb_tools::gates::link_flags(&json!([b.report]));
    assert_eq!((flags.len(), &flags[0]["link"], &flags[0]["blocking"]), (1, &json!("jaw"), &json!(false)));
    // It comes back together, bent the way it was.
    assert!(len(sub(b.carried("rod", PIN, 1.0), b.carried("beak", PIN, 1.0))) < 1e-4);
    assert!(len(sub(b.carried("beak", PIN, 1.0), b.carried("beak", PIN, 0.0))) < 1e-4);
}

#[test]
fn a_hinge_keeps_its_limits() {
    let mut r = jaw(40.0);
    r["skeleton"]["joints"][2]["constraint"] = json!({"type": "hinge", "axis": [1, 0, 0], "min": -4, "max": 4});
    let row = build(r).unwrap().report["links"]["jaw"].clone();
    let went = [0, 1].map(|i| row["moves"]["beak"][i].as_f64().unwrap());
    assert!(went[0] >= -4.0 && went[1] <= 4.0 && row["open"] == true, "{row}");
}

/// A wheel turned all the way round pushes a piston along its line.
fn piston() -> Value {
    let mut r = jaw(0.0);
    r["skeleton"]["joints"] = json!([
        {"id": "crank", "parent": "pelvis", "at": [0, 0.3, 0.6]},
        {"id": "rod", "parent": "crank", "at": [0, 0.05, 0]}]);
    r["parts"] = json!([{"uid": "rider", "part": "prims", "orient": "native", "mirror": false, "mount": {"bind": ["r0", "r1", 0.98], "theta": 90},
        "params": {"slide": {"axis": [0, 0, 1], "range": [-0.2, 0.2]}, "shapes": [{"type": "cone", "a": [0, -0.05, 0], "b": [0, 0.1, 0], "r": [0.03, 0.03]}]}}]);
    r["rig"]["links"] = json!({"engine": {"axis": [1, 0, 0], "follow": ["rod", "rider"], "pins": [{"at": "rider", "joins": ["rod", "rider"]}]}});
    r["motion"]["clips"]["bite"]["tracks"] = json!({"bone:crank.rotation": [[0, 0, 0, 0], [0.25, 90, 0, 0], [0.5, 180, 0, 0], [0.75, 270, 0, 0], [1, 360, 0, 0]]});
    r
}

#[test]
fn a_turning_wheel_drives_a_piston_along_its_line() {
    // Five keys a turn are too few, and the report says so.
    let mut few = piston();
    few["motion"]["fps"] = json!(5);
    let coarse = build(few).unwrap().report["links"]["engine"].clone();
    assert!(coarse["betweenKeys"] == true && coarse["open"] == true, "{coarse}");
    let mut r = piston();
    r["motion"]["fps"] = json!(90);
    let b = build(r).unwrap();
    let row = &b.report["links"]["engine"];
    let went = [0, 1].map(|i| row["moves"]["rider"][i].as_f64().unwrap());
    // The stroke of a crank 0.05 long whose centre is 0.15 off the piston's line, by hand.
    let rod = hypot2(0.2, 0.3793);
    let stroke = ((rod + 0.05).powi(2) - 0.15f64.powi(2)).sqrt() - ((rod - 0.05).powi(2) - 0.15f64.powi(2)).sqrt();
    assert!((went[1] - went[0] - stroke).abs() < 5e-4 && row.get("open").is_none(), "{row}");
    // Seen from the bone it slides on, which sways with the body.
    let seen = |clip: Option<&str>, t: f64| { let (p, h) = (b.joint("rider", clip, t).0, b.joint("pelvis", clip, t)); h.1.map(|a| dot(a, sub(p, h.0))) };
    let at = |t: f64| seen(Some("bite"), t);
    let from = seen(None, 0.0);
    for i in 0..40 { let d = sub(at(i as f64 / 40.0), from); assert!(d[0].abs() < 1e-5 && d[1].abs() < 1e-5, "{d:?}"); }
    assert!(len(sub(at(0.0), at(1.0))) < 1e-5);
}

#[test]
fn a_pair_mirrors_and_one_loop_can_drive_the_next() {
    let mut r = jaw(30.0);
    for j in r["skeleton"]["joints"].as_array_mut().unwrap() { if j["parent"] == "chest" { j["mirror"] = json!(true); j["at"][0] = json!(0.08); } }
    r["skeleton"]["joints"].as_array_mut().unwrap().extend([
        json!({"id": "lid_rod", "parent": "beak", "at": [0, 0.08, 0.02]}),
        json!({"id": "lid", "parent": "chest", "at": [0.08, 0.25, 0.1], "mirror": true})]);
    r["rig"]["links"] = json!({
        // Written first, solved second.
        "above": {"pair": true, "axis": [1, 0, 0], "follow": ["lid_rod", "lid"], "pins": [{"at": [0.08, 0.72, 0.8], "joins": ["lid_rod", "lid"]}]},
        "jaw": {"pair": true, "axis": [1, 0, 0], "follow": ["rod", "beak"], "pins": [{"at": [0.08, PIN[1], PIN[2]], "joins": ["rod", "beak"]}]}});
    r["motion"]["clips"]["bite"]["tracks"] = json!({"bone:crank_L.rotation": [[0, 0, 0, 0], [0.5, 30, 0, 0], [1, 0, 0, 0]], "bone:crank_R.rotation": [[0, 0, 0, 0], [0.5, 30, 0, 0], [1, 0, 0, 0]]});
    let b = build(r).unwrap();
    let l = &b.report["links"];
    for side in ["L", "R"] { for name in ["above", "jaw"] { assert!(l[format!("{name}_{side}")]["gap"].as_f64().unwrap() < 2e-4, "{l}"); } }
    let lid = |s: &str| b.joint(&format!("lid_{s}"), Some("bite"), 0.5);
    assert!(l["above_L"]["moves"]["lid_L"] != json!([0.0, 0.0]), "{l}");
    let (left, right) = (lid("L").1, lid("R").1);
    assert!((0..3).all(|k| (left[1][k] - right[1][k]).abs() < 1e-5), "{left:?} {right:?}");
}

#[test]
fn a_link_follows_a_new_name_and_mistakes_are_named() {
    let mut r = json!({"rig": {"links": {"jaw": {"pair": true, "follow": ["rod", "beak"], "pins": [{"at": "beak", "joins": ["rod", "beak"]}]}}}});
    let map = [("beak_L".to_string(), "bill_L".to_string()), ("beak_R".to_string(), "bill_R".to_string())].into_iter().collect();
    gb_tools::topology::remap_references(&mut r, &map, false).unwrap();
    assert_eq!(r["rig"]["links"]["jaw"], json!({"pair": true, "follow": ["rod", "bill"], "pins": [{"at": "bill", "joins": ["rod", "bill"]}]}));
    let change = |ptr: &str, to: Value| { let mut r = jaw(10.0); *r["rig"]["links"]["jaw"].pointer_mut(ptr).unwrap() = to; format!("{:#}", build(r).err().unwrap()) };
    for (ptr, to, says) in [("/follow/0", json!("nothing"), "no bone"), ("/pins/0/joins/1", json!("rod"), "pinned to itself"),
        ("/axis", json!([0, 0, 0]), "an axis is"), ("/pins", json!([]), "needs bones that follow and pins")] {
        let e = change(ptr, to);
        assert!(e.contains(says), "{says}: {e}");
    }
    let mut both = jaw(10.0);
    let mut twice = jaw(10.0);
    twice["rig"]["links"]["jaw"]["follow"] = json!(["rod", "beak", "rod"]);
    let e = format!("{:#}", build(twice).err().unwrap());
    assert!(e.contains("rod is listed twice") && e.contains("/rig/links/jaw/follow/2"), "{e}");
    both["rig"]["links"]["again"] = both["rig"]["links"]["jaw"].clone();
    assert!(format!("{:#}", build(both).err().unwrap()).contains("already follows in"));
}

#[test]
fn bars_that_line_up_go_straight_through() {
    // Two pairs of equal bars. Twice a turn they lie in one line, where they could cross.
    let turned = |crank: Value| {
        let mut r = jaw(0.0);
        r["skeleton"]["joints"] = json!([
            {"id": "crank", "parent": "chest", "at": [0, 0, 0.1]},
            {"id": "rod", "parent": "crank", "at": [0, 0.1, 0]},
            {"id": "beak", "parent": "chest", "at": [0, 0, 0.3]}]);
        r["rig"]["links"]["jaw"]["pins"][0]["at"] = json!([0, 0.6, 0.8]);
        r["motion"]["clips"]["bite"]["tracks"] = json!({"bone:crank.rotation": crank});
        build(r).unwrap().report["links"]["jaw"].clone()
    };
    // Kept moving, they go straight through.
    let on = turned(json!([[0, 0, 0, 0], [0.5, 180, 0, 0], [1, 360, 0, 0]]));
    let back = turned(json!([[0, 0, 0, 0], [0.5, 120, 0, 0], [1, 0, 0, 0]]));
    for row in [&on, &back] { assert!(row["gap"].as_f64().unwrap() < 1e-4 && row.get("flipped").is_none(), "{row}"); }
    let beak = [0, 1].map(|i| on["moves"]["beak"][i].as_f64().unwrap());
    assert!(beak[1] - beak[0] > 350.0, "{on}");
    // No such clip turned up, so this row is written by hand.
    let flags = gb_tools::gates::link_flags(&json!([{"name": "bite", "links": {"jaw": {"moves": {}, "gap": 0.0, "flipped": true}}}]));
    assert!(flags.len() == 1 && flags[0]["look"].as_str().unwrap().contains("bend the other way"));
}

#[test]
fn a_grip_on_a_following_bar_holds_and_one_that_the_loop_breaks_says_so() {
    let grip = |ops: Value| {
        let mut r = jaw(40.0);
        r["limbs"] = json!([{"uid": "arm", "generator": "chain", "role": "arm", "mirror": true, "mount": {"bind": ["r0", "r1", 0.8], "theta": 0},
            "segments": [[0.12, -0.2, 0.05], [0.02, -0.05, 0.24], [0, 0, 0.06]], "radii": [0.045, 0.035, 0.025, 0.02], "bendLimits": [[5, 150], null]}]);
        r["motion"]["clips"]["bite"]["ops"] = ops;
        r
    };
    let pushed = |ops: Value| { let mut r = grip(ops); r["motion"]["clips"]["bite"]["tracks"] = json!({"bone:arm_end_R.rotation": [[0, 0, 0, 0], [0.5, 12, 0, 0], [1, 0, 0, 0]]}); build(r).unwrap() };
    let grip = |ops: Value| build(grip(ops)).unwrap();
    let b = grip(json!([{"id": "grab", "op": "hold", "limb": "arm_L", "to": "bone:beak", "at": [0.1, 0.4, 0.72], "end": 1}]));
    let hold = &b.report["holds"][0];
    let hand = |t: f64| { let (p, h) = (b.joint(hold["by"].as_str().unwrap(), Some("bite"), t).0, b.joint("beak", Some("bite"), t)); h.1.map(|a| dot(a, sub(p, h.0))) };
    let off = (0..=60).map(|i| len(sub(hand(i as f64 / 60.0), hand(0.0)))).fold(0.0, f64::max);
    assert!(hold["reached"] == true && off < 0.01 && b.report["links"]["jaw"].get("open").is_none(), "{off} {hold}");
    assert!(len(sub(b.joint("beak", Some("bite"), 0.5).1[1], b.joint("beak", Some("bite"), 0.0).1[1])) > 0.1);
    // One hold pushes the crank round and a second grips the beak that it drives,
    // written in the other order.
    let two = pushed(json!([
        {"id": "grab", "op": "hold", "limb": "arm_L", "to": "bone:beak", "at": [0.1, 0.4, 0.72], "end": 1},
        {"id": "push", "op": "hold", "bone": "crank", "to": "arm_R", "end": 1}]));
    let of = |id: &str| two.report["holds"].as_array().unwrap().iter().find(|h| h["id"] == id).unwrap().clone();
    let seen = |t: f64| { let (p, h) = (two.joint(of("grab")["by"].as_str().unwrap(), Some("bite"), t).0, two.joint("beak", Some("bite"), t)); h.1.map(|a| dot(a, sub(p, h.0))) };
    let off = (0..=60).map(|i| len(sub(seen(i as f64 / 60.0), seen(0.0)))).fold(0.0, f64::max);
    let jaw = &two.report["links"]["jaw"];
    assert!(off < 1e-4 && of("grab")["reached"] == true && of("push")["reached"] == true, "{off} {}", two.report["holds"]);
    assert!(jaw["moves"]["beak"][0].as_f64().unwrap() < -1.0 && jaw.get("open").is_none(), "{jaw}");
    // A hold can't carry a bar that the loop places.
    let b = grip(json!([{"id": "pull", "op": "hold", "bone": "beak", "to": "scene", "at": [0.3, 0.9, 0.9], "end": 1}]));
    let hold = &b.report["holds"][0];
    assert!(hold["reached"] == false && hold["reason"].as_str().unwrap().contains("a link places"), "{hold}");
}

#[test]
fn a_loop_closes_with_scaled_bars_and_a_scaled_body() {
    use gb_motion::clip::{Channel, Track};
    // A recipe can't scale a bone, but clips made elsewhere can.
    let recipe = Recipe::from_value(jaw(30.0)).unwrap();
    let asset = gb_rig::assemble(&recipe, &Default::default()).unwrap();
    let mut clip = gb_motion::build_clips(&asset, &recipe, None).unwrap().remove(0);
    let n = clip.times.len();
    for (bone, most) in [("rod", [1.1f32, 1.25, 1.3]), ("chest", [1.0, 1.2, 0.9])] {
        let on = |i: usize| (std::f32::consts::PI * i as f32 / (n - 1) as f32).sin();
        clip.tracks.retain(|t| !(t.bone == asset.bone_index[bone] && matches!(t.channel, Channel::Scale(_))));
        clip.tracks.push(Track { bone: asset.bone_index[bone], channel: Channel::Scale((0..n).map(|i| most.map(|m| 1.0 + (m - 1.0) * on(i))).collect()) });
    }
    gb_motion::links::Links::new(&asset).finish(&asset, &mut clip);
    let pin = add(PIN, [0.0, asset.ground, 0.0]);
    let at = |bone: &str, p: V3, t: f64| {
        let b = asset.bone_index[bone];
        let (m, w) = gb_motion::pose_at(&asset, Some(&clip), t);
        let d = sub(p, asset.bones[b].rest);
        add(w[b], [0, 1, 2].map(|r| m[b][r] * d[0] + m[b][3 + r] * d[1] + m[b][6 + r] * d[2]))
    };
    for i in 0..n {
        let t = clip.times[i] as f64;
        let gap = len(sub(at("rod", pin, t), at("beak", pin, t)));
        assert!(gap < 1e-4, "{gap} at {t}");
    }
    let long = |t: f64| len(sub(at("rod", pin, t), at("rod", asset.bones[asset.bone_index["rod"]].rest, t)));
    assert!(long(0.5) > 1.1 * long(0.0), "{} {}", long(0.5), long(0.0));
}
