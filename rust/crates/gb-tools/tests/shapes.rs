//! `shapes`: skin that moves to another form and back, read from the exported file.
mod common;
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

/// A plain trunk with two blunt horns. One shape fills a pouch under it, and
/// a paired one lifts and widens the skin beside its front end.
fn recipe(shapes: Value, clip: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("shaped", "blank").unwrap();
    let ids: Vec<Value> = r["spine"].as_array().unwrap().iter().map(|s| s["id"].clone()).collect();
    r["clay"]["voxel"] = json!(0.02);
    r["parts"] = json!([{"uid": "horn", "part": "prims", "orient": "surface", "mirror": true, "mount": {"bind": [ids[0], ids[ids.len() - 1], 0.6], "theta": 60}, "params": {"shapes": [{"type": "cone", "a": [0, 0, 0], "b": [0, 0.15, 0], "r": [0.04, 0.02]}]}}]);
    r["shapes"] = shapes;
    r["motion"] = json!({"include": ["act"], "drivers": {"smile": {"pair": true, "moves": {"shape:cheek": [[0, 0], [1, 1]]}}}, "clips": {"act": clip}});
    r
}

fn shapes() -> Value {
    json!({
        "pouch": {"ops": [{"op": "inflate", "mask": {"sphere": UNDER}, "radius": 0.08, "falloff": 0.12, "strength": 0.09}]},
        "cheek": {"pair": true, "ops": [
            {"op": "inflate", "mask": {"sphere": SIDE}, "radius": 0.05, "falloff": 0.08, "strength": 0.03},
            {"op": "grab", "mask": {"sphere": SIDE}, "radius": 0.05, "falloff": 0.08, "vector": [0, 0.04, 0]}]}})
}

/// Points on the bottom and the left side of the plain trunk.
const UNDER: V3 = [0.0, 0.38, 0.1];
const SIDE: V3 = [0.12, 0.5, 0.3];

struct Built { glb: GlbAsset, plain: GlbAsset, report: Value, scale: f64 }

fn build(r: Value) -> anyhow::Result<Built> {
    let opts = gb_tools::BuildOptions { texture: 64, ao_rays: 4, ..Default::default() };
    let b = gb_tools::build_asset(&Recipe::from_value(r)?, &opts)?;
    assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
    let glb = GlbAsset::load(&b.glb)?;
    // The same file with its shapes never turned on.
    let mut plain = GlbAsset::load(&b.glb)?;
    for a in plain.glb.json["animations"].as_array_mut().unwrap() { a["channels"].as_array_mut().unwrap().retain(|c| c["target"]["path"] != "weights"); }
    let scale = glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    let report = b.report["clips"].as_array().unwrap().iter().find(|c| c["name"] == "act").unwrap().clone();
    Ok(Built { glb, plain, report, scale })
}

impl Built {
    /// Where each vertex rests, and how far the shapes move it at time t.
    fn moved(&self, lod: usize, t: f64) -> Vec<(V3, V3)> {
        let skin = |g: &GlbAsset, clip: Option<&str>| -> Vec<V3> {
            g.scene(lod, clip, t, false).unwrap().meshes[0].positions.chunks_exact(3).map(|p| [p[0], p[1], p[2]].map(|x| x as f64 / self.scale)).collect()
        };
        let (on, off) = (skin(&self.glb, Some("act")), skin(&self.plain, Some("act")));
        skin(&self.glb, None).into_iter().zip(on.iter().zip(off).map(|(a, b)| sub(*a, b))).collect()
    }
}

fn most(m: &[(V3, V3)], here: impl Fn(V3) -> bool) -> f64 { m.iter().filter(|(p, _)| here(*p)).map(|(_, d)| len(*d)).fold(0.0, f64::max) }

#[test]
fn a_pouch_fills_the_same_at_every_detail_level() {
    let b = build(recipe(shapes(), json!({"length": 2, "loop": true, "tracks": {"shape:pouch": [[0, 0], [1, 1], [2, 0]]}}))).unwrap();
    assert_eq!(b.glb.glb.json["meshes"][0]["extras"]["targetNames"], json!(["pouch", "cheek_L", "cheek_R"]));
    assert_eq!(b.glb.mesh_nodes().len(), 3);
    for lod in 0..3 {
        assert!(most(&b.moved(lod, 0.0), |_| true) < 1e-6);
        let (half, full) = (b.moved(lod, 0.5), b.moved(lod, 1.0));
        let peak = most(&full, |_| true);
        assert!((peak - 0.09).abs() < 0.002, "level {lod} moves {peak}");
        assert!((most(&half, |_| true) / peak - 0.5).abs() < 0.01);
        // Down and out, and nothing on top moves.
        assert!(full.iter().any(|(_, d)| d[1] < -0.085) && most(&full, |p| p[1] > 0.25) < 1e-6);
    }
    // Only what moves is written.
    let doc = &b.glb.glb.json;
    let t = &doc["accessors"][doc["meshes"][0]["primitives"][0]["targets"][1]["POSITION"].as_u64().unwrap() as usize];
    assert!(t["sparse"]["count"].as_u64().unwrap() * 4 < t["count"].as_u64().unwrap(), "{t}");
    assert_eq!(b.report["shapes"]["pouch"], json!([0.0, 1.0]));
}

#[test]
fn two_expressions_come_from_drivers_and_each_side_is_its_own() {
    let b = build(recipe(shapes(), json!({"from": "rest", "length":1, "loop":true, "tracks": {"driver:smile_R": [[0, 0], [0.5, 1], [1, 0]], "shape:pouch": [[0, 0.5]]}}))).unwrap();
    assert_eq!((&b.report["shapes"]["cheek_R"], &b.report["shapes"]["pouch"]), (&json!([0.0, 1.0]), &json!([0.5, 0.5])));
    assert!(b.report["shapes"].get("cheek_L").is_none());
    let both = build(recipe(shapes(), json!({"length": 1, "tracks": {"driver:smile": [[0, 1]]}}))).unwrap();
    let m = both.moved(0, 0.5);
    let (left, right) = (most(&m, |p| p[0] > 0.02), most(&m, |p| p[0] < -0.02));
    assert!(left > 0.04 && (left - right).abs() < 0.004, "{left} {right}");
    assert!(m.iter().filter(|(p, _)| p[0] < 0.0).all(|(_, d)| d[0] <= 0.005), "the right cheek goes right");
}

#[test]
fn a_driver_can_give_one_shape_way_to_another() {
    let at = |v: f64| {
        let mut r = recipe(shapes(), json!({"length": 1, "tracks": {"driver:mood": [[0, v]]}}));
        r["motion"]["drivers"]["mood"] = json!({"moves": {"shape:pouch": [[0, 1], [0.5, 0]], "shape:cheek_L": [[0.5, 0], [1, 1]]}});
        build(r).unwrap().moved(0, 0.5)
    };
    let (start, end) = (at(0.0), at(1.0));
    assert!(most(&start, |p| p[1] < 0.42) > 0.05 && most(&end, |p| p[0] > 0.02) > 0.04);
    assert!(most(&start, |p| p[1] > 0.6) < 1e-6);
}

#[test]
fn normals_follow_the_new_surface() {
    let b = build(recipe(shapes(), json!({"length": 1, "tracks": {"shape:pouch": [[0, 1]]}}))).unwrap();
    let full = b.glb.scene(0, Some("act"), 0.5, false).unwrap().meshes.remove(0);
    let rest = b.plain.scene(0, Some("act"), 0.5, false).unwrap().meshes.remove(0);
    // The stored normals against the ones the moved triangles have.
    let off = |m: &gb_render::raster::RenderMesh, stored: &[f32]| {
        let mut own = vec![[0.0; 3]; m.positions.len() / 3];
        let p = |i: u32| [0, 1, 2].map(|k| m.positions[3 * i as usize + k] as f64);
        for t in m.indices.chunks_exact(3) { let n = cross(sub(p(t[1]), p(t[0])), sub(p(t[2]), p(t[0]))); for &i in t { own[i as usize] = add(own[i as usize], n); } }
        let moved: Vec<usize> = (0..own.len()).filter(|&i| (0..3).any(|k| (rest.positions[3 * i + k] - full.positions[3 * i + k]).abs() > 0.01)).collect();
        moved.iter().map(|&i| dot(norm(own[i]), [0, 1, 2].map(|k| stored[3 * i + k] as f64)).clamp(-1.0, 1.0).acos().to_degrees()).sum::<f64>() / moved.len() as f64
    };
    let (kept, new) = (off(&full, &rest.normals), off(&full, &full.normals));
    assert!(new < 0.5 * kept && new < 8.0, "{new} degrees off, {kept} with the old normals");
}

#[test]
fn a_renamed_limb_keeps_its_shapes_and_sculpting() {
    let mut r = recipe(json!({"flex": {"pair": true, "ops": [{"op": "inflate", "frame": {"joint": "arm_0"}, "mask": {"intersect": [{"bone": "arm_0"}, {"sphere": [0.1, 0, 0]}]}, "radius": 0.05, "strength": 0.02}]}}), json!({"length": 1, "tracks": {}}));
    let ids: Vec<Value> = r["spine"].as_array().unwrap().iter().map(|s| s["id"].clone()).collect();
    r["limbs"] = json!([{"uid": "arm", "generator": "chain", "role": "arm", "mirror": true, "mount": {"bind": [ids[0], ids[ids.len() - 1], 0.4], "theta": 20}, "segments": [[0.3, 0, 0], [0.3, 0, 0]], "radii": [0.06, 0.05, 0.04]}]);
    r["sculpt"] = json!({"protect": [{"region": "arm_L"}, {"region": "arm_R"}], "ops": [{"id": "puff", "op": "inflate", "mask": {"sphere": UNDER}, "radius": 0.05, "strength": 0.01}]});
    build(r.clone()).unwrap();
    let next = gb_tools::ops::apply_ops(&r, &[json!({"op": "rename", "uid": "arm", "to": "leg"})]).unwrap().0;
    assert_eq!((&next["shapes"]["flex"]["ops"][0]["frame"]["joint"], &next["shapes"]["flex"]["ops"][0]["mask"]["intersect"][0]["bone"], &next["sculpt"]["protect"][1]["region"]),
        (&json!("leg_0"), &json!("leg_0"), &json!("leg_R")));
    build(next).unwrap();
}

#[test]
fn mistakes_are_named() {
    let still = json!({"length": 1, "tracks": {}});
    let fails = |r: Value| build(r).err().expect("built").downcast::<gb_core::diagnostic::Diagnostic>().unwrap();
    let op = |o: Value| json!({"s": {"ops": [o]}});
    let d=fails(recipe(op(json!({"op":"smooth","mask":{"sphere":UNDER}})),still.clone()));assert_eq!((d.code,d.path.as_str()),("shape.unsupportedOp","/shapes/s/ops/0/op"));assert_eq!(d.received.as_ref(),Some(&json!("smooth")));
    let d=fails(recipe(op(json!({"op":"inflate","mask":{"sphere":[3,3,3]}})),still));assert_eq!((d.code,d.path.as_str()),("shape.missesSkin","/shapes/s"));assert!(d.received.is_some());
    let e = fails(recipe(shapes(), json!({"length": 1, "tracks": {"shape:grin": [[0, 1]]}})));
    assert_eq!(e.code,"motion.unknownShape");assert!(e.path.ends_with("/shape:grin"));assert_eq!(e.received.as_ref(),Some(&json!("grin")));
    let d=fails(recipe(shapes(),json!({"length":1,"tracks":{"shape:pouch":[[0,1.5]]}})));assert_eq!(d.code,"motion.shapeTrackRange");assert!(d.path.ends_with("/shape:pouch/0/1"));assert_eq!(d.received.as_ref().unwrap().as_f64(),Some(1.5));assert_eq!(d.allowed["maximum"].as_f64(),Some(1.));
}

/// A shape that follows a bend comes on in any clip that makes it, tracks or not.
#[test]
fn a_following_shape_comes_on_with_the_bend_and_adds_to_its_own_track() {
    let folds = |tracks: Value| {
        let mut s = json!({"rolls": {"follow": {"bones": ["chest"], "by": [40, 0, 0]}, "ops": [
            {"op": "folds", "mask": {"capsule": [[0, 0.5, 0.0], [0, 0.5, 0.3]]}, "radius": 0.2, "falloff": 0.02, "size": 0.1, "strength": 0.03, "uneven": 0}]},
            "side": {"pair": true, "follow": {"bones": ["chest"], "by": [0, 30, 0]}, "ops": shapes()["cheek"]["ops"]}});
        s["rolls"]["note"] = json!("neck");
        let mut r = recipe(s, json!({"length": 2, "loop": false, "tracks": tracks}));
        // The following-shape control intentionally bends both ways about X
        // and Y (40° and 30°). Keep the rotation range independent of weights.
        common::intent(&mut r,"chest",common::swing([0.,0.,1.],[0.,1.,0.],45.,[-5.,5.]));
        build(r).unwrap()
    };
    let b = folds(json!({"bone:chest.rotation": [[0, 0, 0, 0], [1, 40, 0, 0], [2, 40, 0, 0]]}));
    for lod in 0..3 {
        // An action plays over an idle that already looks 2 degrees to one side.
        assert!(most(&b.moved(lod, 0.0), |_| true) < 0.005);
        let full = most(&b.moved(lod, 1.5), |_| true);
        assert!((full - 0.03).abs() < 0.003, "level {lod}: {full}");
        let half = most(&b.moved(lod, 0.5), |_| true);
        assert!((0.3..0.7).contains(&(half / full)), "level {lod}: {half}");
    }
    let range = |b: &Built, name: &str| -> [f64; 2] { serde_json::from_value(b.report["shapes"].get(name).cloned().unwrap_or(json!([0, 0]))).unwrap() };
    let whole = |r: [f64; 2]| r[0] < 0.08 && r[1] > 0.92;
    assert!(whole(range(&b, "rolls")), "{}", b.report["shapes"]);
    // The other way is not this bend.
    assert!(range(&folds(json!({"bone:chest.rotation": [[0, 0, 0, 0], [1, -40, 0, 0], [2, 0, 0, 0]]})), "rolls")[1] < 0.03);
    // Turning to one side brings on that side alone, and the other way the other.
    let left = folds(json!({"bone:chest.rotation": [[0, 0, 0, 0], [1, 0, 30, 0], [2, 0, 30, 0]]}));
    let right = folds(json!({"bone:chest.rotation": [[0, 0, 0, 0], [1, 0, -30, 0], [2, 0, -30, 0]]}));
    for (b, on, off) in [(&left, "side_L", "side_R"), (&right, "side_R", "side_L")] {
        assert!(whole(range(b, on)) && range(b, off)[1] < 0.08, "{}", b.report["shapes"]);
    }
    // Half by its own track and half by the bend.
    let both = folds(json!({"shape:rolls": [[0, 0.5], [2, 0.5]], "bone:chest.rotation": [[0, 0, 0, 0], [1, 20, 0, 0], [2, 20, 0, 0]]}));
    let [low, high] = range(&both, "rolls");
    assert!((low - 0.5).abs() < 0.03 && high > 0.97, "{low} {high}");
}

#[test]
fn a_mistake_in_a_follow_or_a_fold_is_named() {
    for (shape, says) in [
        (json!({"follow": {"bones": ["nope"], "by": [30, 0, 0]}, "ops": shapes()["pouch"]["ops"]}), "no bone nope"),
        (json!({"follow": {"bones": ["chest"]}, "ops": shapes()["pouch"]["ops"]}), "/follow/by"),
        (json!({"follow": {"bones": ["chest"], "by": [0, 0, 0]}, "ops": shapes()["pouch"]["ops"]}), "1 to 180"),
        (json!({"ops": [{"op": "folds", "mask": {"sphere": UNDER}, "size": 0.1}]}), "side by side along a line"),
        (json!({"ops": [{"op": "folds", "mask": {"capsule": [UNDER, SIDE]}, "size": 0.1, "strength": 0.06}]}), "half as high"),
        (json!({"ops": [{"op": "inflate", "mask": {"sphere": UNDER}, "uneven": 0.3}]}), "uneven is for folds"),
    ] {
        let e=build(recipe(json!({"x":shape}),json!({"length":1}))).err().expect("it built");let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();let (code,path)=match says{"no bone nope"=>("recipe.invalidField","/shapes/x/follow/bones/0"),"/follow/by"|"1 to 180"=>("recipe.invalidField","/shapes/x/follow/by"),"side by side along a line"=>("sculpt.invalidMask","/shapes/x/ops/0/mask"),"half as high"=>("recipe.invalidField","/shapes/x/ops/0/strength"),_=>("recipe.invalidField","/shapes/x/ops/0/uneven")};assert_eq!((d.code,d.path.as_str()),(code,path));assert!(d.allowed.is_object());
    }
    let shape = json!({"follow":{"bones":["chest"],"by":[30,0,0]},"stretch":{"bones":["chest"],"by":1.2}});
    let error = build(recipe(json!({"x":shape}),json!({"length":1}))).err().expect("incompatible shape built");
    let diagnostic = error.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((diagnostic.code,diagnostic.path.as_str()),("shape.incompatibleFollowStretch","/shapes/x/follow"));
}

/// How far on `shape` is at each key, beside how far the exported turn of `bone` says.
fn follows(r: Value, shape: &str, bone: &str) -> (Vec<f64>, Vec<f64>) {
    let by: V3 = serde_json::from_value(r["shapes"][shape]["follow"]["by"].clone()).unwrap();
    let r = Recipe::from_value(r).unwrap();
    let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    let clip = gb_motion::build_clips(&asset, &r, None).unwrap().into_iter().find(|c| c.name == "act").unwrap();
    let k = asset.layout.shapes.iter().position(|s| s.name == shape).unwrap();
    let on = clip.shapes.iter().find(|s| s.0 == k).map_or(vec![0.0; clip.times.len()], |s| s.1.iter().map(|x| *x as f64).collect());
    let want = clip.times.iter().map(|t| {
        let n = asset.bones.len();
        let (mut q, mut p, mut s) = (vec![QID; n], vec![[0.0; 3]; n], vec![[1.0; 3]; n]);
        clip.sample(*t as f64, &mut q, &mut p, &mut s);
        let q = q[asset.bone_index[bone]];
        let half = q[3].clamp(-1.0, 1.0).acos();
        let v = if half.sin().abs() < 1e-9 { [0.0; 3] } else { scale([q[0], q[1], q[2]], (2.0 * half / half.sin()).to_degrees()) };
        (dot(v, by) / dot(by, by)).clamp(0.0, 1.0)
    }).collect();
    (on, want)
}

/// The bend is the one in the file: on a body that faces another way, and on a
/// bar that a linked loop turns.
#[test]
fn a_shape_follows_the_turn_that_is_exported() {
    let ops = json!([{"op": "inflate", "mask": {"sphere": [0, 0.4, 0]}, "radius": 0.08, "falloff": 0.12, "strength": 0.02}]);
    let mut turned = gb_tools::ops::new_recipe("turned", "blank").unwrap();
    turned["clay"]["voxel"] = json!(0.03);
    turned["spine"] = json!((0..5).map(|i| json!({"id": format!("r{i}"), "y": 0.4, "x": -0.6 + 0.3 * i as f64, "z": 0, "w": 0.12, "h": 0.1})).collect::<Vec<_>>());
    turned["rig"] = json!({"spine": [{"name": "pelvis", "station": "r0"}, {"name": "waist", "station": "r1"}, {"name": "ribs", "station": "r2"}, {"name": "chest", "station": "r3"}]});
    turned["limbs"] = json!([0.1, 0.9].map(|u| json!({"uid": format!("leg{}", (u * 10.0) as i32), "role": "leg", "mount": {"bind": ["r0", "r3", u], "theta": -20, "frame": "local"},
        "segments": [[0.08, -0.16, 0.03], [0, -0.2, -0.03]], "radii": [0.04, 0.03, 0.03]})));
    common::intent(&mut turned,"chest",json!({"type":"hinge","axis":[1,0,0],"min":0,"max":30}));
    turned["motion"] = json!({"include": ["act"], "clips": {"act": {"length": 1, "loop": false, "tracks": {"bone:chest.rotation": [[0, 0, 0, 0], [1, 30, 0, 0]]}}}});
    let mut jaw = gb_tools::ops::new_recipe("jaw", "blank").unwrap();
    jaw["clay"]["voxel"] = json!(0.02);
    jaw["skeleton"] = json!({"joints": [
        {"id": "crank", "parent": "chest", "at": [0, -0.1, 0.1], "constraint":{"type":"hinge","axis":[1,0,0],"min":0,"max":30}}, {"id": "rod", "parent": "crank", "at": [0, -0.12, 0.02],"constraint":{"type":"hinge","axis":[1,0,0],"min":-180,"max":180}}, {"id": "beak", "parent": "chest", "at": [0, 0.05, 0.2],"constraint":{"type":"hinge","axis":[1,0,0],"min":-180,"max":180}}]});
    jaw["rig"]["links"] = json!({"jaw": {"axis": [1, 0, 0], "follow": ["rod", "beak"], "pins": [{"at": [0, 0.33, 0.78], "joins": ["rod", "beak"]}]}});
    jaw["motion"] = json!({"include": ["act"], "clips": {"act": {"length": 1, "loop": true, "tracks": {"bone:crank.rotation": [[0, 0, 0, 0], [0.5, 30, 0, 0], [1, 0, 0, 0]]}}}});
    for (mut r, bone, tries) in [(turned, "chest", [[0, 0, 40], [0, 0, -40], [40, 0, 0], [-40, 0, 0]]), (jaw, "beak", [[40, 0, 0], [-40, 0, 0], [20, 0, 0], [-20, 0, 0]])] {
        let mut most = 0.0f64;
        for by in tries {
            r["shapes"] = json!({"bulge": {"follow": {"bones": [bone], "by": by}, "ops": ops}});
            let (on, want) = follows(r.clone(), "bulge", bone);
            let off = on.iter().zip(&want).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
            assert!(off < 2e-3, "{bone} by {by:?}: {off} {on:?} {want:?}");
            most = on.iter().copied().fold(most, f64::max);
        }
        assert!(most > 0.1, "{bone} never turned: {most}");
    }
}

/// Skin follows a bend after holds are worked out, so where that lifts the skin under a
/// grip, the hold is worked out again and the grip goes out with it.
#[test]
fn a_hold_goes_with_skin_that_follows_a_bend() {
    let go = |reach: V3| {
        let mut r = recipe(json!({"puff": {"follow": {"bones": ["chest"], "by": [0, 0, 20]}, "ops": [{"op": "inflate", "mask": {"sphere": reach}, "radius": 0.1, "falloff": 0.1, "strength": 0.05}]}}),
            json!({"length": 1, "loop": false, "tracks": {"bone:chest.rotation": [[0, 0, 0, 0], [0.6, 0, 0, 20], [1, 0, 0, 20]]},
                "ops": [{"id": "press", "op": "hold", "limb": "arm_L", "to": "skin:body", "at": SIDE, "start": 0, "end": 1, "ramp": 0.1}]}));
        common::intent(&mut r,"chest",json!({"type":"hinge","axis":[0,0,1],"min":0,"max":20}));
        let ids: Vec<Value> = r["spine"].as_array().unwrap().iter().map(|s| s["id"].clone()).collect();
        r["limbs"] = json!([{"uid": "arm", "generator": "chain", "role": "arm", "mirror": true, "mount": {"bind": [ids[0], ids[ids.len() - 1], 0.8], "theta": 0},
            "segments": [[0.12, -0.2, 0.05], [0.02, -0.05, 0.24], [0, 0, 0.06]], "radii": [0.045, 0.035, 0.025, 0.02],
            "articulation":{"each":common::swing([0.,-1.,0.],[0.,0.,1.],100.,[-65.,65.]),"last":{"type":"fixed"}}}]);
        let b = build(r).unwrap();
        // How far the skin under the hand really goes, in the file.
        let hand = b.plain.joint_transforms(Some("act"), 0.9).unwrap().into_iter().find(|j| j.name == "arm_end_L").unwrap().position;
        let mesh = b.glb.scene(0, Some("act"), 0.9, false).unwrap().meshes.remove(0);
        let skin = mesh.positions;
        let away = |i: usize| len(sub([0, 1, 2].map(|k| skin[3 * i + k] as f64), hand));
        let moved = b.moved(0, 0.9);
        // Of the body's own skin, and not the hand's.
        let own = b.plain.glb.read(b.plain.glb.json["meshes"][0]["primitives"][0]["attributes"]["_REGION"].as_u64().unwrap() as usize).unwrap().0;
        let regions = &b.plain.glb.json["scenes"][0]["extras"]["globberator"]["regions"];
        let under = (0..moved.len()).filter(|i| regions[own[*i] as usize] == "body").min_by(|a, c| away(*a).total_cmp(&away(*c))).unwrap();
        (b.report["holds"][0].clone(), len(moved[under].1), mesh.indices.chunks_exact(3).filter(|f| f.iter().all(|i| regions[own[*i as usize] as usize] == "body"))
            .map(|f| { let [a, b, c] = [f[0], f[1], f[2]].map(|i| [0, 1, 2].map(|k| skin[3 * i as usize + k] as f64)); common::point_triangle(hand, a, b, c) }).fold(f64::INFINITY, f64::min))
    };
    let ((on, went, off), (away, _, still)) = (go(SIDE), go([0.0, 0.5, -0.4]));
    assert!(went > 0.01 && off < 0.002 && still < 0.002, "the skin goes out by {went} and leaves the hand {off} away, and {still} when it stays: {on}");
    for row in [&on, &away] { assert!(row["skinFollows"].is_null() && row["reached"] == true, "{row}"); }
    for row in [&on, &away] { assert!(row.as_object().unwrap().keys().all(|k| !k.starts_with('_')), "{row}"); }
}

#[test]
fn folds_need_a_line_with_a_length() {
    let folds = |mask: Value| json!({"op": "folds", "mask": mask, "size": 0.1, "radius": 0.1, "falloff": 0.05});
    for (mask, good) in [
        (json!({"capsule": [UNDER, UNDER]}), false),
        (json!({"curve": [UNDER, UNDER]}), false),
        (json!({"intersect": [{"sphere": UNDER}, {"capsule": [UNDER, UNDER]}]}), false),
        (json!({"capsule": [UNDER, SIDE]}), true),
        (json!({"intersect": [{"sphere": UNDER}, {"capsule": [UNDER, SIDE]}]}), true),
    ] {
        let mut shaped = recipe(json!({"x": {"ops": [folds(mask.clone())]}}), json!({"length": 1, "tracks": {}}));
        let mut sculpted = recipe(json!({}), json!({"length": 1, "tracks": {}}));
        let mut op = folds(mask.clone());
        op["id"] = json!("rolls");
        sculpted["sculpt"] = json!({"ops": [op]});
        for r in [&mut shaped, &mut sculpted] {
            match build(r.take()) {
                Ok(_) => assert!(good, "{mask} built"),
                Err(e)=>{assert!(!good);let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"sculpt.invalidMask");assert!(d.path.ends_with("/mask"));},
            }
        }
    }
}
