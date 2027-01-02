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
    r["clay"]["voxel"] = json!(0.02);
    r["skeleton"] = json!({"joints": [
        {"id": "crank", "parent": "chest", "at": [0, -0.1, 0.1]},
        {"id": "rod", "parent": "crank", "at": [0, -0.12, 0.02]},
        {"id": "beak", "parent": "chest", "at": [0, 0.05, 0.2]}]});
    r["rig"]["links"] = json!({"jaw": {"axis": [1, 0, 0], "follow": ["rod", "beak"], "pins": [{"at": PIN, "joins": ["rod", "beak"]}]}});
    // All three bars are revolute in the link's declared X plane; only
    // the crank is directly authored. A full orientation circle permits
    // the followers' continuous winding through the quaternion seam.
    for bone in ["crank","rod","beak"] {
        r["rig"]["constraints"][bone]=json!({"type":"hinge","axis":[1,0,0],"min":-180,"max":180});
    }
    r["rig"]["constraints"]["crank"]["min"]=json!(0.0_f64.min(most));
    r["rig"]["constraints"]["crank"]["max"]=json!(0.0_f64.max(most));
    r["motion"] = json!({"include": ["bite"], "clips": {"bite": {"from": "rest", "length": 1, "loop": true, "tracks": {"bone:crank.rotation": [[0, 0, 0, 0], [0.5, most, 0, 0], [1, 0, 0, 0]]}}}});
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
    let links=b.report["links"].as_object().unwrap();
    assert_eq!(links.iter().filter(|(_,row)|row["open"]==true||row["flipped"]==true).map(|(name,_)|name.as_str()).collect::<Vec<_>>(),vec!["jaw"]);
    // It comes back together, bent the way it was.
    assert!(len(sub(b.carried("rod", PIN, 1.0), b.carried("beak", PIN, 1.0))) < 1e-4);
    assert_eq!(row["driverRetraced"],true,"{row}");
    assert!(len(sub(b.carried("beak",PIN,1.0),b.carried("beak",PIN,0.0)))<1e-4,"{row}");
    for i in 0..=30{let t=i as f64/60.;
        for bone in ["beak","rod"]{assert!(len(sub(b.carried(bone,PIN,t),b.carried(bone,PIN,1.-t)))<1e-4,"{bone} at {t}: {row}");}}

}

#[test]
fn a_hinge_keeps_its_limits() {
    let mut r = jaw(40.0);
    r["rig"]["constraints"].as_object_mut().unwrap().remove("beak");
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
    r["rig"]["constraints"].as_object_mut().unwrap().remove("beak");
    r["rig"]["constraints"]["crank"]=json!({"type":"hinge","axis":[1,0,0],"min":-180,"max":180});
    // This particular control deliberately checks the piston in the
    // coordinates of an explicitly swaying torso rather than world space.
    r["motion"]["clips"]["bite"]["from"]=json!("rest");
    r["rig"]["constraints"]["pelvis"]=json!({"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":20,"twist":[-10,10],
        "translation":[[-0.15,0.15],[-0.05,0.05],[-0.04,0.04]]});
    r["rig"]["constraints"]["chest"]=json!({"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":50,"twist":[-10,10],
        "translation":[[-0.20,0.20],[-0.02,0.02],[-0.04,0.04]]});
    r["rig"]["links"] = json!({"engine": {"axis": [1, 0, 0], "follow": ["rod", "rider"], "pins": [{"at": "rider", "joins": ["rod", "rider"]}]}});
    r["motion"]["clips"]["bite"]["tracks"] = json!({"bone:crank.rotation": [[0, 0, 0, 0], [0.25, 90, 0, 0], [0.5, 180, 0, 0], [0.75, 270, 0, 0], [1, 360, 0, 0]],
        "bone:pelvis.rotation": [[0,0,0,0],[0.5,5,8,0],[1,0,0,0]],
        "bone:pelvis.translation": [[0,0,0,0],[0.5,0.06,0.015,0],[1,0,0,0]]});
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
    r["rig"]["constraints"]=json!({});
    for side in ["L","R"] {
        r["rig"]["constraints"][format!("crank_{side}")]=json!({"type":"hinge","axis":[1,0,0],"min":0,"max":30});
        for bone in ["rod","beak","lid_rod","lid"] {
            r["rig"]["constraints"][format!("{bone}_{side}")]=json!({"type":"hinge","axis":[1,0,0],"min":-180,"max":180});
        }
    }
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
    let change = |ptr: &str, to: Value| { let mut r = jaw(10.0); *r["rig"]["links"]["jaw"].pointer_mut(ptr).unwrap() = to; build(r).err().unwrap().downcast::<gb_core::diagnostic::Diagnostic>().unwrap() };
    for (ptr, to, says) in [("/follow/0", json!("nothing"), "no bone"), ("/pins/0/joins/1", json!("rod"), "pinned to itself"),
        ("/axis", json!([0, 0, 0]), "an axis is"), ("/pins", json!([]), "needs bones that follow and pins")] {
        let d=change(ptr,to);let suffix=match ptr{"/pins/0/joins/1"=>"/pins/0/joins","/pins"=>"",_=>ptr};assert_eq!(d.code,"rig.invalidLink");assert_eq!(d.path,format!("/rig/links/jaw{suffix}"));assert!(d.received.is_some());assert!(d.allowed.is_object(),"{says}");
    }
    let mut both = jaw(10.0);
    let mut twice = jaw(10.0);
    twice["rig"]["links"]["jaw"]["follow"] = json!(["rod", "beak", "rod"]);
    let e=build(twice).err().unwrap();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("rig.invalidLink","/rig/links/jaw/follow/2"));assert_eq!(d.received.as_ref(),Some(&json!("rod")));
    both["rig"]["links"]["again"] = both["rig"]["links"]["jaw"].clone();
    let e=build(both).err().unwrap();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"rig.invalidLink");assert!(d.path.starts_with("/rig/links/"));assert!(d.received.is_some());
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
        r["rig"]["constraints"]["crank"]=json!({"type":"hinge","axis":[1,0,0],"min":-180,"max":180});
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
    // The actual turn, retrace and gap observations above replace the retired synthetic advice row.
}

#[test]
fn a_grip_on_a_following_bar_holds_and_one_that_the_loop_breaks_says_so() {
    let grip = |ops: Value| {
        let mut r = jaw(40.0);
        r["limbs"] = json!([{"uid": "arm", "generator": "chain", "role": "arm", "mirror": true, "mount": {"bind": ["r0", "r1", 0.8], "theta": 0},
            "segments": [[0.12, -0.2, 0.05], [0.02, -0.05, 0.24], [0, 0, 0.06]], "radii": [0.045, 0.035, 0.025, 0.02], "articulation": {"first":{"type":"free","forward":[0,0,1],"up":[0,1,0]},
                "joints":[{"bend":[5,150],"axis":[-0.0455,-0.0278,-0.002]},{"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":110,"twist":[-150,150]}],
                "last":{"type":"free","forward":[0,0,1],"up":[0,1,0]}}}]);
        r["motion"]["clips"]["bite"]["ops"] = ops;
        r
    };
    let pushed = |ops: Value| { let mut r = grip(ops);
        // The push hold deliberately carries the crank rigidly with the
        // hand, unlike the ordinary fixed-pivot authored crank turn.
        r["rig"]["constraints"]["crank"]=json!({"type":"free","forward":[0,0,1],"up":[0,1,0],
            "translation":[[-0.2,0.2],[-0.2,0.2],[-0.2,0.2]]});
        r["motion"]["clips"]["bite"]["tracks"] = json!({"bone:arm_end_R.rotation": [[0, 0, 0, 0], [0.5, 12, 0, 0], [1, 0, 0, 0]]}); build(r).unwrap() };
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
    let jaw_report = &two.report["links"]["jaw"];
    assert!(off < 1e-4 && of("grab")["reached"] == true && of("push")["reached"] == true, "{off} {}", two.report["holds"]);
    assert!(jaw_report["moves"]["beak"][0].as_f64().unwrap() < -1.0 && jaw_report.get("open").is_none(), "{jaw_report}");
    // A hold can't carry a bar that the loop places.
    // The detailed error preserves the named hold and unavailable authority.
    let mut r=jaw(40.);
    r["motion"]["clips"]["bite"]["ops"]=json!([{"id":"pull","op":"hold","bone":"beak","to":"scene","at":[0.3,0.9,0.9],"end":1}]);
    let e=build(r).err().unwrap();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.id.as_str()),("motion.jointIntent","beak"));let got=d.received.as_ref().unwrap();assert_eq!(got["hold"],"pull");assert_eq!(got["clip"],"bite");assert!(got["translation"].is_array());assert!(d.allowed["range"].is_array());
}

#[test]
fn a_loop_closes_with_scaled_bars_and_a_scaled_body() {
    use gb_motion::clip::{Channel, Track};
    // Inject deliberate scale tracks as an external clip would, within
    // explicitly declared local scale factors; resolve the same table for
    // the actual animation-producing link solve.
    let mut r=jaw(30.0);
    r["rig"]["constraints"]["rod"]["scale"]=json!([[1,1.1],[1,1.25],[1,1.3]]);
    r["rig"]["constraints"]["chest"]=json!({"scale":[[1,1],[1,1.2],[0.9,1]]});
    let recipe = Recipe::from_value(r).unwrap();
    let asset = gb_rig::assemble(&recipe, &Default::default()).unwrap();
    let mut clip = gb_motion::build_clips(&asset, &recipe, None).unwrap().remove(0);
    let n = clip.times.len();
    for (bone, most) in [("rod", [1.1f32, 1.25, 1.3]), ("chest", [1.0, 1.2, 0.9])] {
        let on = |i: usize| (std::f32::consts::PI * i as f32 / (n - 1) as f32).sin();
        clip.tracks.retain(|t| !(t.bone == asset.bone_index[bone] && matches!(t.channel, Channel::Scale(_))));
        clip.tracks.push(Track { bone: asset.bone_index[bone], channel: Channel::Scale((0..n).map(|i| most.map(|m| 1.0 + (m - 1.0) * on(i))).collect()) });
    }
    let table=gb_rig::joint_limits::JointTable::new(&asset,&recipe).unwrap();
    gb_motion::links::Links::with_table(&asset,&table).finish(&asset, &mut clip);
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

#[test]
fn passive_link_and_driven_link_without_follower_authority() {
    let unavailable=|angle:f64|{
        let mut r=jaw(angle);
        for n in ["rod","beak"]{r["rig"]["constraints"].as_object_mut().unwrap().remove(n);}
        build(r).unwrap()
    };
    // No authority is required to leave an already coincident pin alone.
    let still=unavailable(0.);
    let row=&still.report["links"]["jaw"];
    assert!(row["gap"].as_f64().unwrap()<1e-5 && row.get("open").is_none() && row.get("blockedFollowers").is_none(),"{row}");
    let driven=unavailable(40.);
    let row=&driven.report["links"]["jaw"];
    assert!(row["open"]==true && row["gap"].as_f64().unwrap()>0.01 && row["blockedFollowers"]["rod"].is_string() && row["blockedFollowers"]["beak"].is_string(),"{row}");
    // The exported bars really stay locally at bind, even when the crank
    // carries the rod in world space and the pin no longer meets.
    for (b,parent) in [("rod","crank"),("beak","chest")] {
        let local=|clip,t|{let (x,h)=(driven.joint(b,clip,t),driven.joint(parent,clip,t));
            (h.1.map(|a|dot(a,sub(x.0,h.0))),x.1.map(|a|h.1.map(|v|dot(a,v))))};
        let (p,q)=local(None,0.);
        for t in [0.,0.25,0.5,0.75,1.]{
            let (x,y)=local(Some("bite"),t);
            assert!(len(sub(x,p))<1e-5 && (0..3).all(|k|len(sub(y[k],q[k]))<1e-5),"{b} at {t}");
        }
    }
    let gap=len(sub(driven.carried("rod",PIN,0.5),driven.carried("beak",PIN,0.5)));
    assert!(gap>0.01,"actual pin gap {gap}");

    // A finite declared hinge is not frozen, but does not become an
    // unrestricted following bar merely because closure still needs more.
    let mut r=jaw(40.);
    r["rig"]["constraints"]["beak"]=json!({"type":"hinge","axis":[1,0,0],"min":-4,"max":4});
    let limited=build(r).unwrap();
    assert!(limited.report["links"]["jaw"]["open"]==true,"{}",limited.report);
    let a=limited.joint("beak",None,0.).1;
    let most=(0..=60).map(|i| {
        let b=limited.joint("beak",Some("bite"),i as f64/60.).1;
        ((0..3).map(|k|dot(a[k],b[k])).sum::<f64>()*0.5-0.5).clamp(-1.,1.).acos().to_degrees()
    }).fold(0.,f64::max);
    assert!(most>0.1 && most<4.05,"actual hinge turn {most}");
}
