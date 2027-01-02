//! `hold` ops on skin: a grip that stays on a surface that bends, swells and
//! turns, and one that slides. Read from the exported file.
#[path = "common/bodies.rs"]
mod bodies;
mod common;
use common::point_triangle;
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

/// A trunk with two arms, a boneless tail, and a bar and a ball that move.
fn recipe(ops: Value, more: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("holder", "blank").unwrap();
    let ids: Vec<Value> = r["spine"].as_array().unwrap().iter().map(|s| s["id"].clone()).collect();
    let bind = |t: f64| json!([ids[0], ids[ids.len() - 1], t]);
    r["clay"]["voxel"] = json!(0.02);
    r["limbs"] = json!([
        {"uid": "arm", "generator": "chain", "role": "arm", "mirror": true, "mount": {"bind": bind(0.8), "theta": 0},
         "segments": [[0.12, -0.2, 0.05], [0.02, -0.05, 0.24], [0, 0, 0.06]], "radii": [0.045, 0.035, 0.025, 0.02], "articulation":{"first":{"type":"free","forward":[0,0,1],"up":[0,1,0]},
         "joints":[{"bend":[5,150],"axis":[-0.0455,-0.0278,-0.002]},{"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":110,"twist":[-150,150]}],
         "last":{"type":"free","forward":[0,0,1],"up":[0,1,0]}}},
        {"uid": "tail", "generator": "chain", "role": "tail", "mirror": false, "mount": {"bind": bind(0.05), "theta": 90},
         "segments": [[0, 0.05, -0.15], [0, 0, -0.15], [0, 0, -0.15], [0, 0, -0.15], [0, 0, -0.15]], "radii": [0.04, 0.035, 0.03, 0.025, 0.02, 0.015],
         "articulation":{"each":{"type":"swing","axis":[0,0,-1],"up":[0,1,0],"cone":150,"twist":[-180,180]}}}]);
    // Deliberate authored bar movement plus rigid carries along the skin.
    // The cage and sliding path can carry the ball across the trunk.
    r["rig"]["constraints"]=json!({
        "bar":{"type":"free","forward":[0,0,1],"up":[0,1,0],"translation":[[-0.20,0.20],[-0.20,0.20],[-0.20,0.20]]},
        "ball":{"type":"free","forward":[0,0,1],"up":[0,1,0],"translation":[[-0.65,0.65],[-0.65,0.65],[-0.65,0.65]]},
        "chest":{"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":35,"twist":[-45,45]}
    });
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


struct Clip { glb: GlbAsset, row: Vec<Value>, scale: f64 }

fn build(r: Value) -> anyhow::Result<Clip> {
    let opts = gb_tools::BuildOptions { texture: 64, ao_rays: 4, clips: Some(vec!["grip".into()]), ..Default::default() };
    let b = gb_tools::pipeline::build_asset(&Recipe::from_value(r)?, &opts)?;
    let glb = GlbAsset::load(&b.glb)?;
    let row = b.report["clips"].as_array().unwrap().iter().find(|c| c["name"] == "grip").unwrap()["holds"].as_array().cloned().unwrap_or_default();
    let scale = glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap_or(1.0);
    Ok(Clip { glb, row, scale })
}

impl Clip {
    fn at(&self, bone: &str, t: f64) -> (V3, [V3; 3]) {
        let j = self.glb.joint_transforms(Some("grip"), t).unwrap();
        let j = j.iter().find(|j| j.name == bone).unwrap_or_else(|| panic!("no {bone}"));
        (j.position, j.basis)
    }
    /// Every triangle of the finest skin at `t`, in recipe units. None is the rest pose.
    fn faces(&self, t: Option<f64>) -> Vec<[V3; 3]> {
        let s = self.glb.scene(0, t.map(|_| "grip"), t.unwrap_or(0.0), false).unwrap();
        s.meshes.iter().flat_map(|m| {
            let at = |i: u32| { let k = 3 * i as usize; [0, 1, 2].map(|c| m.positions[k + c] as f64 / self.scale) };
            m.indices.chunks_exact(3).map(|f| [at(f[0]), at(f[1]), at(f[2])]).collect::<Vec<_>>()
        }).collect()
    }
    /// How far a point of `bone`, `out` from its joint in recipe units at rest, is
    /// from the skin that rests where `there` says, at each of 40 moments.
    fn off(&self, bone: &str, out: V3, span: (f64, f64), there: &dyn Fn(V3) -> bool) -> Vec<f64> {
        let on: Vec<usize> = self.faces(None).iter().enumerate().filter(|(_, f)| f.iter().all(|p| there(*p))).map(|f| f.0).collect();
        assert!(!on.is_empty());
        (0..=40).map(|i| {
            let t = span.0 + (span.1 - span.0) * i as f64 / 40.0;
            let (p, b) = self.at(bone, t);
            let p = add(scale(p, 1.0 / self.scale), add(add(scale(b[0], out[0]), scale(b[1], out[1])), scale(b[2], out[2])));
            let f = self.faces(Some(t));
            on.iter().map(|&i| point_triangle(p, f[i][0], f[i][1], f[i][2])).fold(f64::INFINITY, f64::min)
        }).collect()
    }
}

/// How far the ground is under the creature in its recipe, where a hold's
/// places count from the ground and a mask's do not.
const LOW: f64 = 0.229;

fn most(v: &[f64]) -> f64 { v.iter().copied().fold(0.0, f64::max) }
fn near(at: V3, r: f64) -> impl Fn(V3) -> bool { move |p| len(sub(p, at)) < r }

/// Places on the creature are written as if there were no cage, and go with it.
/// The cage also lifts the body, and a place in the scene stays put.
#[test]
fn a_cage_carries_what_a_hold_names_on_the_creature() {
    let place = [0.13, 0.2, 0.15];
    let caged = |ops: Value, looped: bool| {
        let mut r = recipe(ops, json!({"loop": looped}));
        r["cages"] = json!({"wide": {"box": [[-0.3, 0, -0.1], [0.3, 0.6, 0.35]], "points": [{"scale": [1.6, 1, 1]}, {"y": 0, "by": [0, -0.1, 0]}], "falloff": 0.3}});
        let b = gb_rig::assemble(&Recipe::from_value(r.clone()).unwrap(), &Default::default()).unwrap();
        (build(r).unwrap(), b.reshape.unwrap())
    };
    let hold = |to: &str, at: Value| json!([{"id": "h", "op": "hold", "limb": "arm_L", "to": to, "at": at, "end": 2}]);
    let reached = |c: &Clip| assert!(c.row[0]["reached"] == true && c.row[0].get("jumps").is_none(), "{:?}", c.row);
    // One place, on the skin and on the bone under it.
    for to in ["skin:body", "bone:chest"] {
        let (c, cage) = caged(hold(to, json!(place)), true);
        let there = cage.carry(place);
        assert!(len(sub(there, place)) > 0.05, "{there:?}");
        reached(&c);
        let (p, _) = c.at("arm_end_L", 0.0);
        assert!(len(sub(scale(p, 1.0 / c.scale), there)) < 0.04, "{to} {p:?} {there:?}");
        if to == "skin:body" { let off = most(&c.off("arm_end_L", [0.0; 3], (0.0, 2.0), &near(there, 0.09))); assert!(off < 0.004, "{off}"); }
    }
    // A slide goes along the skin where the cage has taken it.
    let (from, to) = ([0.13, 0.2, 0.0], [0.13, 0.22, 0.2]);
    let row = |t: f64, p: V3| json!([t, p[0], p[1], p[2]]);
    let slide = || json!([{"id": "h", "op": "hold", "bone": "ball", "to": "skin:body", "at": [row(0.0, from), row(2.0, to)], "end": 2}]);
    let seam = caged(slide(), true).0.row;
    assert!(seam[0]["reason"].as_str().unwrap().contains("does not end where it began"), "{seam:?}");
    let (c, cage) = caged(slide(), false);
    reached(&c);
    for (t, at) in [(0.0, from), (2.0, to)] {
        let p = scale(c.at("ball", t).0, 1.0 / c.scale);
        assert!(len(sub(p, cage.carry(at))) < 0.04 && len(sub(cage.carry(at), at)) > 0.05, "{t} {p:?} {:?}", cage.carry(at));
    }
    // The gripping point goes with it too. The scene does not.
    let (point, scene) = ([0.0, 0.47, 0.42], [0.05, 0.5, 0.5]);
    let (c, cage) = caged(json!([{"id": "h", "op": "hold", "bone": "ball", "to": "scene", "at": scene, "point": point, "end": 2}]), true);
    let rest = c.glb.joint_transforms(None, 0.0).unwrap().iter().find(|j| j.name == "ball").unwrap().position;
    let (p, b) = c.at("ball", 1.0);
    let d = sub(scale(cage.carry(point), c.scale), rest);
    let grip = (0..3).fold(p, |s, k| add(s, scale(b[k], d[k])));
    assert!(len(sub(scale(grip, 1.0 / c.scale), scene)) < 1e-4, "{grip:?}");
}

/// The side of the belly, halfway between the two bones that bend it.
#[test]
fn a_grip_stays_on_skin_that_bends_and_swells() {
    let place = [0.13, 0.2, 0.15];
    let on = |to: &str| {
        let mut r = recipe(json!([{"id": "h", "op": "hold", "limb": "arm_L", "to": to, "at": place, "end": 2}]), json!({}));
        r["shapes"] = json!({"swell": {"ops": [{"op": "inflate", "mask": {"sphere": [0.12, 0.2 + LOW, 0.15]}, "radius": 0.1, "falloff": 0.15, "strength": 0.05}]}});
        let t = &mut r["motion"]["clips"]["grip"]["tracks"];
        t["bone:chest.rotation"] = json!([[0, 0, 0, 0], [1, 12, 25, 15], [2, 0, 0, 0]]);
        t["shape:swell"] = json!([[0, 0], [0.7, 1], [2, 0]]);
        build(r).unwrap()
    };
    let c = on("skin:body");
    let off = most(&c.off("arm_end_L", [0.0; 3], (0.0, 2.0), &near(place, 0.09)));
    assert!(off < 0.004 && c.row[0]["reached"] == true, "{off} {:?}", c.row);
    assert_eq!(c.row[0]["rides"], json!(["pelvis", "chest"]));
    // One bone is not the skin.
    let bone = on("bone:chest");
    let off = most(&bone.off("arm_end_L", [0.0; 3], (0.0, 2.0), &near(place, 0.09)));
    assert!(off > 0.02, "{off}");
}

#[test]
fn a_hand_slides_along_a_bar_that_moves() {
    let way = json!([[0, 0.05, 0.55, 0.38], [0.8, 0.1, 0.55, 0.38], [2, 0.22, 0.55, 0.38]]);
    for (to, gap) in [("skin:bar", 0.02), ("bone:bar", 0.0)] {
        let mut op = json!({"id": "h", "op": "hold", "limb": "arm_L", "to": to, "at": way, "end": 2});
        if gap > 0.0 { op["gap"] = json!(gap); }
        let c = build(recipe(json!([op]), json!({"loop": false}))).unwrap();
        assert_eq!(c.row[0]["reached"], true, "{:?}", c.row);
        assert!(c.row[0].get("jumps").is_none(), "{:?}", c.row);
        // How far along the bar it is, in the bar's own axes.
        let along = |t: f64| { let ((p, _), (o, b)) = (c.at("arm_end_L", t), c.at("bar", t)); dot(sub(p, o), b[0]) / c.scale };
        for (t, x) in [(0.0, 0.05), (0.8, 0.1), (2.0, 0.22)] { assert!((along(t) - x).abs() < 0.006, "{to} {t}: {} for {x}", along(t)); }
        let went: Vec<f64> = (0..=40).map(|i| along(i as f64 / 20.0)).collect();
        assert!(went.windows(2).all(|w| w[1] >= w[0] - 1e-4), "{went:?}");
        // It passes the middle row without stopping there.
        assert!(along(0.85) - along(0.75) > 0.004, "{went:?}");
        if gap > 0.0 {
            let off = c.off("arm_end_L", [0.0; 3], (0.0, 2.0), &|p| (p[1] - 0.521).abs() < 0.03 && (p[2] - 0.4).abs() < 0.03);
            assert!(off.iter().all(|d| (d - gap).abs() < 0.004), "{off:?}");
        }
    }
}

#[test]
fn what_slides_round_a_body_turns_with_its_surface() {
    let still = json!({"loop": false, "tracks": {"bone:chest.rotation": [[0, 0, 0, 0]]}});
    // From the top of the trunk to its side.
    let c = build(recipe(json!([{"id": "h", "op": "hold", "bone": "ball", "to": "skin:body", "at": [[0, 0, 0.45, 0], [1, 0.13, 0.39, 0], [2, 0.18, 0.271, 0]], "end": 2}]), still)).unwrap();
    assert!(c.row[0]["finalTurnErrorDegrees"].is_number() || c.row[0]["facingUnmeasured"].is_string(), "{:?}",c.row);
    for (t, up) in [(0.0, [0.0, 1.0, 0.0]), (2.0, [1.0, 0.0, 0.0])] {
        let b = c.at("ball", t).1;
        assert!(dot(b[1], up) > 0.97, "{t}: {b:?}");
    }
}

/// The skin's own tilt, not its bones': a shape lifts one side of the back, or
/// two bones bend it between them.
#[test]
fn a_gap_and_a_turn_follow_skin_that_tilts() {
    for (shaped, place) in [(true, [0.0, 0.45, 0.1]), (false, [0.0, 0.45, 0.25])] {
        let mut r = recipe(json!([{"id": "h", "op": "hold", "bone": "ball", "to": "skin:body", "at": place, "gap": 0.05, "end": 2}]), json!({"loop": false, "tracks": {}}));
        let t = &mut r["motion"]["clips"]["grip"]["tracks"];
        if shaped {
            t["shape:lift"] = json!([[0, 0], [1, 1], [2, 1]]);
            r["shapes"] = json!({"lift": {"ops": [{"op": "grab", "mask": {"sphere": [0.12, 0.42 + LOW, 0.1]}, "radius": 0.02, "falloff": 0.2, "vector": [0, 0.12, 0]}]}});
        } else {
            t["bone:chest.rotation"] = json!([[0, 0, 0, 0], [1, 10, 0, 40], [2, 10, 0, 40]]);
        }
        let c = build(r).unwrap();
        assert!(c.row[0].get("noClearSide").is_none(), "{:?}", c.row);
        assert!(c.row[0]["finalTurnErrorDegrees"].as_f64().unwrap() < 1.0, "{:?}", c.row);
        // The exported triangles round the grip, at rest and at `t`.
        let rest = c.faces(None);
        let far = |i: usize| point_triangle(place, rest[i][0], rest[i][1], rest[i][2]);
        let least = (0..rest.len()).map(far).fold(f64::INFINITY, f64::min);
        let on: Vec<usize> = (0..rest.len()).filter(|&i| far(i) < least + 0.004).collect();
        let normal = |f: &[[V3; 3]]| norm(on.iter().fold([0.0; 3], |n, &i| add(n, cross(sub(f[i][1], f[i][0]), sub(f[i][2], f[i][0])))));
        let (up, t0) = (normal(&rest), c.at("ball", 0.0));
        for t in [0.5, 1.0, 1.7] {
            let (f, (p, b)) = (c.faces(Some(t)), c.at("ball", t));
            let (n, p) = (normal(&f), scale(p, 1.0 / c.scale));
            // Which way the ball's first up now points.
            let own = [0, 1, 2].map(|k| dot(up, t0.1[k]));
            let now = (0..3).fold([0.0; 3], |s, k| add(s, scale(b[k], own[k])));
            let near = on.iter().min_by(|&&a, &&b| point_triangle(p, f[a][0], f[a][1], f[a][2]).total_cmp(&point_triangle(p, f[b][0], f[b][1], f[b][2]))).unwrap();
            // Signed: out of the skin, not into it.
            let clear = dot(sub(p, f[*near][0]), n);
            assert!(dot(n, now) > 0.99 && (clear - 0.05).abs() < 0.006, "{shaped} {t}: facing {} clear {clear}", dot(n, now));
            if t == 1.0 { assert!(dot(n, up) < 0.95, "it tilts: {}", dot(n, up)); }
        }
    }
}

/// Without `at`, the place is the nearest before other holds move the skin.
#[test]
fn an_unplaced_grip_is_found_before_other_holds() {
    let bar = json!({"id": "a", "op": "hold", "bone": "bar", "to": "scene", "at": [0.1, 0.45, 0.4], "end": 2});
    let hand = |at: Value| { let mut h = json!({"id": "b", "op": "hold", "limb": "arm_L", "to": "skin:bar", "end": 2}); if !at.is_null() { h["at"] = at; } h };
    let still = || json!({"loop": false, "tracks": {}});
    // How far along the bar the hand is.
    let along = |ops: Value| { let c = build(recipe(ops, still())).unwrap(); assert!(c.row.iter().all(|h| h["reached"] == true), "{:?}", c.row); let ((p, _), (o, b)) = (c.at("arm_end_L", 1.0), c.at("bar", 1.0)); dot(sub(p, o), b[0]) / c.scale };
    let (alone, moved) = (along(json!([hand(Value::Null)])), along(json!([bar, hand(Value::Null)])));
    assert!((alone - moved).abs() < 0.002, "{alone} {moved}");
    let chosen = along(json!([bar, hand(json!([-0.06, 0.55, 0.38]))]));
    assert!((chosen + 0.06).abs() < 0.01 && alone > 0.05, "{chosen} {alone}");
}

#[test]
fn a_foot_stands_on_another_back_and_two_limbs_can_share_a_skin() {
    let mut r = bodies::walker("rider");
    let legs: Vec<String> = r["limbs"].as_array().unwrap().iter().filter(|l| l["mirror"] != false).map(|l| l["uid"].as_str().unwrap().to_string()).collect();
    let spine: Vec<Value> = r["spine"].as_array().unwrap().iter().map(|s| s["id"].clone()).collect();
    r["parts"].as_array_mut().unwrap().push(json!({"uid": "log", "part": "prims", "surface": "separate", "orient": "surface", "mount": {"bind": [spine[0], spine[spine.len() - 1], 0.8], "theta": -90},
        "params": {"joint": true, "shapes": [{"type": "ellipsoid", "center": [0, 0.35, 0], "radii": [0.3, 0.05, 0.12]}]}}));
    let ops: Vec<Value> = ["L", "R"].iter().map(|s| json!({"id": s, "op": "hold", "limb": format!("{}_{s}", legs[0]), "to": "skin:log", "at": [if *s == "L" { 0.1 } else { -0.1 }, 0.57, 0.68], "turn": true, "end": 2})).collect();
    r["rig"]["constraints"]["log"]=json!({"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":15,"twist":[-10,10]});
    r["motion"] = json!({"include": ["grip"], "clips": {"grip": {"length": 2, "ops": ops, "tracks": {"bone:log.rotation": [[0, 0, 0, 0], [1, 12, 0, 10], [2, 0, 0, 0]]}}}});
    let c = build(r).unwrap();
    for h in &c.row { assert_eq!((&h["reached"], &h["rides"]), (&json!(true), &json!(["log"])), "{h}"); }
    // The sole is on it, not the ankle: that stays as far above it as it stands above the ground.
    let foot = c.glb.joint_positions(None, 0.0).unwrap().into_iter().find(|j| j.0 == "fore_paw_L").unwrap().1;
    let from = |out: V3| c.off("fore_paw_L", out, (0.0, 2.0), &|p| p[1] < 0.6 && p[2] > 0.3)[0];
    // The middle of the sole can be a little ahead of the ankle.
    let sole = (-2..=5).map(|i| from([0.0, -foot[1] / c.scale, 0.02 * i as f64])).fold(f64::INFINITY, f64::min);
    let ankle = from([0.0; 3]);
    assert!(sole < 0.005 && ankle > 0.04, "{sole} {ankle}");
}

#[test]
fn mistakes_are_named() {
    let hold = |more: Value| { let mut op = json!({"id": "h", "op": "hold", "limb": "arm_L", "to": "skin:body", "end": 2}); for (k, v) in more.as_object().unwrap() { op[k] = v.clone(); } op };
    for (more,code,suffix,received) in [
        (json!({"to":"skin:back"}),"motion.holdUnknownSkin","to",json!("skin:back")),
        (json!({"to":"skin:arm_L"}),"motion.holdSelfSkin","to",json!({"target":"skin:arm_L","triangles":0})),
        (json!({"to":"bone:bar","gap":0.1}),"motion.holdGap","gap",json!(0.1)),
        (json!({"at":[[1,0,0,0],[0.5,0,0,0]]}),"motion.holdPathOrder","at/1/0",json!(0.5)),
        (json!({"at":[[1,0,0,0],[3,0,0,0]]}),"motion.holdPathTime","at",json!({"first":1.0,"last":3.0})),
        (json!({"at":[1,2]}),"motion.holdPath","at",json!([1,2])),
    ] {
        let e=build(recipe(json!([hold(more)]),json!({}))).err().unwrap();
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,code);
        assert_eq!(d.path,format!("/motion/clips/grip/ops/0/{suffix}"));assert_eq!(d.received,Some(received));
    }
}

#[test]
fn a_slide_across_a_hollow_says_where_it_jumps_and_a_mirror_copy_names_the_other_side() {
    // Straight under the bar from one end to the other hand's side, well off the skin.
    let mut r = recipe(json!([{"id": "h", "op": "hold", "limb": "tail", "to": "skin", "at": [[0, 0.1, 0.47, 0.3], [2, 0.1, 0.47, 0.5]], "end": 2}]), json!({"loop": false}));
    r["parts"][0]["params"]["shapes"] = json!([{"type": "cone", "a": [0.3, 0.1, -0.05], "b": [-0.3, 0.1, -0.05], "r": [0.02, 0.02]}]);
    let sliding=Recipe::from_value(r.clone()).unwrap();
    let a=gb_rig::assemble(&sliding,&Default::default()).unwrap();
    let clips=gb_motion::build_clips(&a,&sliding,None).unwrap();
    assert!(clips[0].skin_anchor_triangles.is_empty(),"a changing material path is not a fixed LOD anchor");
    let c = build(r).unwrap();
    let j = &c.row[0]["jumps"];
    assert!(j["by"].as_f64().unwrap() > 0.03 && (0.0..2.0).contains(&j["at"].as_f64().unwrap()), "{:?}", c.row);

    let mut r = recipe(json!([{"id": "h", "op": "hold", "limb": "arm_L", "to": "skin:arm_R", "turn": true, "end": 2}]), json!({"loop": false}));
    r["motion"]["clips"]["other"] = json!({"copy": "grip", "mirror": true});
    r["motion"]["include"] = json!(["grip", "other"]);
    let rr=Recipe::from_value(r).unwrap();
    let a=gb_rig::assemble(&rr,&Default::default()).unwrap();
    let clips=gb_motion::build_clips(&a,&rr,None).unwrap();
    for (name,region) in [("grip","arm_R"),("other","arm_L")] {
        let clip=clips.iter().find(|c|c.name==name).unwrap();
        assert_eq!(clip.skin_anchor_triangles.len(),1,"actual fixed hold {name}: {:?}",clip.report["holds"]);
        let tri=clip.skin_anchor_triangles[0];
        assert!(tri.iter().all(|&v|a.regions[a.region[v] as usize]==region),"actual material side {name}");
        assert!(a.indices.chunks_exact(3).any(|f|tri.iter().all(|v|f.contains(&(*v as u32)))),"actual dense face identity");
    }
    let b = gb_tools::build_asset(&rr, &gb_tools::BuildOptions { texture: 64, ao_rays: 4, ..Default::default() }).unwrap();
    let row = b.report["clips"].as_array().unwrap().iter().find(|c| c["name"] == "other").unwrap()["holds"][0].clone();
    assert!(row["facingUnmeasured"].is_string() && row["finalTurnErrorDegrees"].is_null(),"{row}");
    assert_eq!((&row["holds"], &row["by"]), (&json!("skin:arm_L"), &json!("arm_end_R")), "{row}");
    assert!(row["rides"].as_array().unwrap().iter().all(|n| n.as_str().unwrap().ends_with("_L")), "{row}");
}
