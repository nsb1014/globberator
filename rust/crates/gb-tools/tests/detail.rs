//! `clay.detail`: finer clay in places. What the finer clay holds is measured in the exported
//! file at every detail level and on both sides, against the shapes built small all over.
mod common;
use common::{blank, limb};
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use gb_rig::{assemble, Asset, AssembleOptions};
use serde_json::{json, Value};

/// A walker with a face too small for its clay: nostrils and a mouth, all on the head.
fn faced() -> Value {
    let mut r = blank(&[[0.6, -0.5, 0.15, 0.15], [0.6, 0.0, 0.17, 0.17], [0.6, 0.5, 0.12, 0.12]], &["pelvis", "chest"]);
    r["limbs"] = json!([limb("leg", "leg", json!(["r1", "r2", 0.4]), 80.0, 0.7, json!([[0.05, -0.25, 0], [0, -0.25, 0]]), json!([0.06, 0.05, 0.04]))]);
    let nostril = |s: f64| json!({"type": "ellipsoid", "center": [s * 0.03, 0.0, 0.225], "radii": [0.011, 0.009, 0.025], "subtract": true, "blend": 0.003});
    r["parts"] = json!([{"uid": "face", "part": "prims", "mount": {"bind": ["r1", "r2", 1]}, "params": {"offset": [0, 0.05, 0.1], "shapes": [
        {"type": "ellipsoid", "center": [0, 0, 0], "radii": [0.11, 0.1, 0.13]},
        {"type": "ellipsoid", "center": [0, -0.02, 0.13], "radii": [0.075, 0.055, 0.1], "blend": 0.05},
        nostril(1.0), nostril(-1.0),
        {"type": "sweep", "path": [[-0.072, -0.035, 0.12], [-0.05, -0.045, 0.2], [0, -0.047, 0.228], [0.05, -0.045, 0.2], [0.072, -0.035, 0.12]], "r": 0.006, "subtract": true, "blend": 0.003}]}}]);
    r["clay"]["voxel"] = json!(0.014);
    r
}
/// A round body with a hand on each side whose fingers are thinner than its clay.
fn handed() -> Value {
    let mut r = blank(&[[0.4, -0.35, 0.2, 0.2], [0.4, 0.35, 0.2, 0.2]], &["pelvis", "chest"]);
    let mut shapes = vec![json!({"type": "ellipsoid", "center": [0, 0.05, 0], "radii": [0.05, 0.055, 0.02]})];
    for i in -2..=2 {
        let x = i as f64;
        shapes.push(json!({"type": "cone", "a": [0.014 * x, 0.08, 0], "b": [0.03 * x, 0.18 - 0.012 * x.abs(), 0.004], "r": [0.009, 0.0065], "blend": 0.006}));
    }
    r["parts"] = json!([{"uid": "hand", "part": "prims", "mirror": true, "mount": {"bind": ["r0", "r1", 0.6]}, "params": {"offset": [0.18, 0, 0], "roll": -90, "shapes": shapes}}]);
    r["clay"]["voxel"] = json!(0.014);
    r
}
fn with(mut r: Value, clay: Value) -> Value { for (k, v) in clay.as_object().unwrap() { r["clay"][k] = v.clone(); } r }
fn clay(r: &Value) -> Asset { assemble(&Recipe::from_value(r.clone()).unwrap(), &AssembleOptions::default()).unwrap() }

type Faces = Vec<[V3; 3]>;
/// The exported surface of one detail level, in the recipe's units.
fn exported(r: &Value) -> Vec<Faces> {
    let b = gb_tools::build_asset(&Recipe::from_value(r.clone()).unwrap(), &gb_tools::BuildOptions { texture: 64, ao_rays: 4, triangles: vec![14000, 6000, 2500], ..Default::default() }).unwrap();
    assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
    let g = GlbAsset::load(&b.glb).unwrap();
    // Feet of coarser clay stand a little differently, so heights are from the recipe's own zero.
    let ground = clay(r).ground;
    let by = 1.0 / g.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    (0..3).map(|lod| {
        let m = g.scene(lod, None, 0.0, false).unwrap().meshes.remove(0);
        let at = |i: u32| [0, 1, 2].map(|k| m.positions[3 * i as usize + k] as f64 * by - if k == 1 { ground } else { 0.0 });
        m.indices.chunks_exact(3).map(|t| [at(t[0]), at(t[1]), at(t[2])]).collect()
    }).collect()
}
fn off(p: V3, f: &Faces) -> f64 { f.iter().map(|t| len(sub(p, gb_clay::mesh_sdf::on_triangle(p, t[0], t[1], t[2])))).fold(f64::INFINITY, f64::min) }
/// How far the skin of `a` is from the exported one, over the places `keep` picks: the mean and the worst.
fn missed(a: &Asset, f: &Faces, keep: &dyn Fn(V3) -> bool) -> (f64, f64) {
    let all: Vec<V3> = a.positions.chunks_exact(3).map(|p| [p[0] as f64, p[1] as f64 - a.ground, p[2] as f64]).filter(|p| keep(*p)).collect();
    let some: Vec<f64> = all.iter().step_by((all.len() / 400).max(1)).map(|p| off(*p, f)).collect();
    assert!(some.len() > 100, "{}", some.len());
    (some.iter().sum::<f64>() / some.len() as f64, some.iter().copied().fold(0.0, f64::max))
}

/// Every edge of the clay has two faces.
fn closed(a: &Asset) {
    let mut sides = std::collections::HashSet::new();
    for t in a.indices.chunks_exact(3) { for k in 0..3 { assert!(sides.insert((t[k], t[(k + 1) % 3])), "an edge is used twice the same way"); } }
    assert!(sides.iter().all(|(a, b)| sides.contains(&(*b, *a))), "an open edge");
}

#[test]
fn a_face_and_two_hands_come_out_as_if_all_the_clay_was_fine() {
    let halves: [(&str, &dyn Fn(V3) -> bool); 2] = [("on the left", &|p| p[0] > 0.0), ("on the right", &|p| p[0] < 0.0)];
    for (r, on, there) in [(faced(), "face", (&|p: V3| p[2] > 0.72) as &dyn Fn(V3) -> bool), (handed(), "hand", &|p: V3| p[0].abs() > 0.27)] {
        let (small, some) = (with(r.clone(), json!({"voxel": 0.0035})), with(r.clone(), json!({"detail": {"close": {"on": on, "voxel": 0.0035}}})));
        let (truth, mixed) = (clay(&small), clay(&some));
        closed(&mixed);
        // Most of the clay stays coarse.
        assert!(3 * mixed.vertex_count() < truth.vertex_count(), "{on}: {} of {}", mixed.vertex_count(), truth.vertex_count());
        let [coarse, mixed, fine] = [exported(&r), exported(&some), exported(&small)];
        for lod in 0..3 { for (side, half) in halves {
            let [a, b, c] = [&coarse, &mixed, &fine].map(|f| missed(&truth, &f[lod], &|p| there(p) && half(p)));
            println!("{on} {side} lod {lod}: coarse {a:.5?}, finer there {b:.5?}, fine all over {c:.5?}");
            assert!(b.0 < 1.35 * c.0 + 1e-4 && b.0 < 0.75 * a.0, "{on} {side} lod {lod}: coarse {a:?}, finer there {b:?}, fine all over {c:?}");
        } }
    }
}

#[test]
fn a_mask_marks_a_place_and_its_pair() {
    let r = with(handed(), json!({"detail": {"tips": {"mask": {"sphere": [0.38, 0.4, 0.07]}, "radius": 0.06, "pair": true, "voxel": 0.0035}}}));
    let a = clay(&r);
    closed(&a);
    assert!(a.report["finerClay"].as_array().unwrap().len() >= 2, "{}", a.report["finerClay"]);
}

/// Regression fixture for a mask.
#[test]
fn a_place_can_be_given_from_a_part() {
    let eyes = |v: f64| json!({"detail": {"eyes": {"mask": {"sphere": [0.08, 0.1, 0.2]}, "radius": 0.05, "frame": {"joint": "chest"}, "pair": true, "voxel": v}}});
    let a = clay(&with(faced(), eyes(0.0035)));
    closed(&a);
    let joint = a.bones[a.bone_index["chest"]].rest;
    let near = |x: f64| a.positions.chunks_exact(3).filter(|p| len(sub([p[0] as f64, p[1] as f64, p[2] as f64], add(joint, [x, 0.1, 0.2]))) < 0.06).count();
    assert!(near(0.08).abs_diff(near(-0.08)) < near(0.08) / 20 && near(0.08) > 300, "{} {}", near(0.08), near(-0.08));
}

#[test]
fn a_preview_with_coarser_clay_keeps_the_same_share() {
    let r = Recipe::from_value(with(faced(), json!({"detail": {"face": {"on": ["face"], "voxel": 0.007}}}))).unwrap();
    let size = |voxel: Option<f64>| assemble(&r, &AssembleOptions { voxel, ..Default::default() }).unwrap().report["finerClay"][0]["voxel"].as_f64().unwrap();
    assert!((size(None) - 0.007).abs() < 1e-9 && (size(Some(0.028)) - 0.014).abs() < 1e-9);
}

#[test]
fn a_sculpted_face_keeps_its_wrinkle_where_the_clay_is_finer() {
    let mut r = faced();
    r["sculpt"] = json!({"ops": [{"id": "brow", "op": "crease", "mask": {"path": [[-0.05, 0.74, 0.62], [0, 0.755, 0.62], [0.05, 0.74, 0.62]]}, "strength": 0.012, "falloff": 0.016}]});
    let [some, fine] = [with(r.clone(), json!({"detail": {"face": {"on": "face", "voxel": 0.0035}}})), with(r, json!({"voxel": 0.0035}))].map(|r| clay(&r));
    closed(&some);
    // How low the skin is in the middle of the line, next to beside it.
    let deep = |a: &Asset| {
        let top = |lo: f64, hi: f64| a.positions.chunks_exact(3).filter(|p| p[0].abs() < 0.008 && (p[2] as f64) > lo && (p[2] as f64) < hi).map(|p| p[1] as f64 - a.ground).fold(f64::MIN, f64::max);
        0.5 * (top(0.592, 0.602) + top(0.638, 0.648)) - top(0.6175, 0.6225).max(top(0.616, 0.624))
    };
    assert!((deep(&some) - deep(&fine)).abs() < 0.0015 && deep(&some) > 0.006, "{} {}", deep(&some), deep(&fine));
}

/// A part's place goes with its clay, wherever sculpting takes that.
#[test]
fn sculpted_clay_that_leaves_its_part_stays_fine() {
    let mut r = faced();
    // The snout pulled well out, past where any shape of the face ends.
    r["sculpt"] = json!({"ops": [{"id": "snout", "op": "grab", "mask": {"sphere": [0, 0.63, 0.83]}, "radius": 0.06, "falloff": 0.16, "vector": [0, 0, 0.12]}]});
    let fine = clay(&with(r.clone(), json!({"voxel": 0.0035})));
    let some = clay(&with(r, json!({"detail": {"face": {"on": "face", "voxel": 0.0035}}})));
    closed(&some);
    let count = |a: &Asset| a.positions.chunks_exact(3).filter(|p| p[2] > 0.85).count();
    let tip = |a: &Asset| a.positions.chunks_exact(3).map(|p| p[2]).fold(0.0, f32::max);
    assert!(tip(&fine) > 0.9 && (tip(&fine) - tip(&some)).abs() < 0.002, "{} {}", tip(&fine), tip(&some));
    // Fine clay has about as many vertices there as when all of it is fine.
    assert!(count(&some) as f64 > 0.9 * count(&fine) as f64, "{} {}", count(&some), count(&fine));
}

/// A mask stays where it is put, so it can wait where there is no clay until sculpting brings some.
#[test]
fn a_mask_past_the_clay_is_fine_once_clay_gets_there() {
    let detail = json!({"detail": {"tip": {"mask": {"sphere": [0, 0.63, 0.94]}, "radius": 0.04, "margin": 0.0, "voxel": 0.0035}}});
    let top = |a: &Asset| a.positions.chunks_exact(3).map(|p| p[2]).fold(0.0, f32::max);
    let still = clay(&with(faced(), detail.clone()));
    assert!(top(&still) < 0.86, "the mask starts with no clay in it: {}", top(&still));
    assert!(still.report["finerClay"].as_array().is_none_or(|a| a.is_empty()), "{}", still.report["finerClay"]);
    let mut r = faced();
    r["sculpt"] = json!({"ops": [{"id": "snout", "op": "grab", "mask": {"sphere": [0, 0.63, 0.83]}, "radius": 0.06, "falloff": 0.16, "vector": [0, 0, 0.12]}]});
    let [some, fine] = [detail, json!({"voxel": 0.0035})].map(|c| clay(&with(r.clone(), c)));
    closed(&some);
    assert!(some.report["finerClay"].as_array().is_some_and(|a| !a.is_empty()), "{}", some.report);
    let count = |a: &Asset| a.positions.chunks_exact(3).filter(|p| p[2] > 0.91).count();
    assert!((top(&fine) - top(&some)).abs() < 0.002 && count(&some) as f64 > 0.9 * count(&fine) as f64, "{} {}, {} {}", top(&some), top(&fine), count(&some), count(&fine));
}

/// The arm bends at its elbow, which is where the finer clay ends. Its skin blends widely and gives way.
fn bent(clay: Value) -> Value {
    let mut r = blank(&[[0.6, -0.4, 0.14, 0.14], [0.6, 0.4, 0.14, 0.14]], &["pelvis", "chest"]);
    let mut arm = limb("arm", "arm", json!(["r0", "r1", 0.5]), 0.0, 0.8, json!([[0.24, 0, 0], [0.24, 0, 0]]), json!([0.07, 0.055, 0.045]));
    arm["skinSpread"] = json!([0.3, 0.5]);
    r["limbs"] = json!([arm]);
    // Preserve the matched legless idle torso underlay of the old
    // fine-clay/soft comparison while the elbows turn independently.
    common::intent(&mut r,"pelvis",json!({"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":20,"twist":[-10,10],
        "translation":[[-0.15,0.15],[-0.05,0.05],[-0.04,0.04]]}));
    common::intent(&mut r,"chest",json!({"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":50,"twist":[-10,10],
        "translation":[[-0.20,0.20],[-0.02,0.02],[-0.04,0.04]]}));
    // Only the two actual elbow hinges carry the explicit opposite turns.
    common::intent(&mut r,"arm_1_L",json!({"type":"hinge","axis":[0,1,0],"min":-70,"max":0}));
    common::intent(&mut r,"arm_1_R",json!({"type":"hinge","axis":[0,1,0],"min":0,"max":70}));
    r["soft"] = json!({"flank": {"depth": 0.03, "by": ["arm"]}});
    r["clay"]["voxel"] = json!(0.014);
    common::clip(&mut r, json!({"bone:arm_1_L.rotation": common::press(0.0, -70.0, 0.0), "bone:arm_1_R.rotation": common::press(0.0, 70.0, 0.0)}));
    with(r, clay)
}

/// Read and posed by the tests' own reader of the file, not by the engine.
#[test]
fn a_joint_bends_smoothly_across_the_edge_of_finer_clay() {
    let elbow = clay(&bent(json!({}))).bone("arm_1_L").unwrap().rest;
    let dir = common::scratch("detail-bend");
    // From the elbow out, on both sides.
    let edge = json!({"detail": {"hands": {"mask": {"capsule": [[elbow[0] + 0.05, 0.6, 0], [elbow[0] + 0.3, 0.6, 0]]}, "radius": 0.05, "margin": 0.0, "voxel": 0.0035}, "others": {"mask": {"capsule": [[-elbow[0] - 0.05, 0.6, 0], [-elbow[0] - 0.3, 0.6, 0]]}, "radius": 0.05, "margin": 0.0, "voxel": 0.0035}}});
    let [some, fine] = [("some", edge), ("fine", json!({"voxel": 0.0035}))].map(|(name, c)| {
        let b = gb_tools::build_asset(&Recipe::from_value(bent(c)).unwrap(), &gb_tools::BuildOptions { texture: 64, ao_rays: 4, triangles: vec![14000, 6000, 2500], ..Default::default() }).unwrap();
        assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
        let path = dir.join(format!("{name}.glb"));
        std::fs::write(&path, &b.glb).unwrap();
        let by = 1.0 / common::glb_json(&path)["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
        (path, by)
    });
    // The skin of one level round an elbow, at rest and bent, in recipe units from the elbow.
    let faces = |(path, by): &(std::path::PathBuf, f64), lod: usize, side: &str, clip: Option<&str>, t: f64| -> Faces {
        let g = common::glb_skinned(path);
        let world = common::glb_world_at(path, clip, t);
        let from = world[&format!("arm_1_{side}")].0;
        let p: Vec<V3> = (0..g.meshes[lod].positions.len()).map(|i| scale(sub(g.posed(&g.meshes[lod], i, &world), from), *by)).collect();
        g.meshes[lod].triangles.iter().map(|t| t.map(|v| p[v])).filter(|f: &[V3; 3]| f.iter().any(|q| len(*q) < 0.16)).collect()
    };
    for side in ["L", "R"] {
        for t in [0.6, 1.0] {
            let truth = faces(&fine, 0, side, Some("press"), t);
            let all: Vec<V3> = truth.iter().map(|f| scale(add(add(f[0], f[1]), f[2]), 1.0 / 3.0)).filter(|p| len(*p) < 0.12).collect();
            for lod in 0..3 {
                let miss = |a: &(std::path::PathBuf, f64)| { let f = faces(a, lod, side, Some("press"), t); let d: Vec<f64> = all.iter().step_by((all.len() / 300).max(1)).map(|p| off(*p, &f)).collect(); (d.iter().sum::<f64>() / d.len() as f64, d.iter().copied().fold(0.0, f64::max)) };
                let (a, b) = (miss(&some), miss(&fine));
                println!("{side} {t} s lod {lod}: {a:.5?}, fine all over {b:.5?}");
                // Within a small part of a coarse cell of the elbow that is fine all over. A level with
                // few triangles is further off however it was built, so there it has to be no worse.
                assert!(a.0 < b.0.max(0.0008) && a.1 < b.1.max(0.006), "{side} {t} s lod {lod}: {a:?}, fine all over {b:?}");
            }
        }
    }
}

/// Weights are smoothed from neighbour to neighbour, which are nearer each other in finer clay.
#[test]
fn a_bend_is_as_soft_where_the_clay_is_finer() {
    for skin in [json!({"diffusion": {"iterations": 12, "strength": 1.0, "anchor": 0.05}}), json!({"paint": [{"op": "smooth", "iterations": 24, "strength": 0.5}]})] {
        let mut r = blank(&[[0.6, -0.4, 0.12, 0.12], [0.6, 0.4, 0.12, 0.12]], &["pelvis", "chest"]);
        // An arm straight out, whose weights change at once at its elbow.
        r["limbs"] = json!([limb("arm", "arm", json!(["r0", "r1", 0.5]), 0.0, 0.8, json!([[0.3, 0, 0], [0.3, 0, 0]]), json!([0.06, 0.06, 0.06]))]);
        r["clay"]["weightFalloff"] = json!(0.001);
        r["skin"] = skin.clone();
        // How far along the arm the two bones share its skin.
        let wide = |a: &Asset, side: &str| {
            let bone = |n: &str| a.bone_index[&format!("arm_{n}_{side}")];
            let (elbow, lower) = (a.bones[bone("1")].rest, bone("1") as u16);
            let x: Vec<f64> = (0..a.vertex_count()).filter(|&v| {
                let w: f32 = (0..4).filter(|k| a.skin_index[4 * v + k] == lower).map(|k| a.skin_weight[4 * v + k]).sum();
                (a.positions[3 * v] as f64 - elbow[0]).abs() < 0.15 && (0.1..0.9).contains(&w)
            }).map(|v| a.positions[3 * v] as f64).collect();
            x.iter().copied().fold(f64::MIN, f64::max) - x.iter().copied().fold(f64::MAX, f64::min)
        };
        let (plain, some) = (clay(&r), clay(&with(r.clone(), json!({"detail": {"arms": {"on": "arm", "voxel": 0.0045}}}))));
        for side in ["L", "R"] {
            let (a, b) = (wide(&plain, side), wide(&some, side));
            assert!(a > 0.03 && (b / a - 1.0).abs() < 0.25, "{skin} {side}: {a} in coarse clay, {b} in fine");
        }
    }
}

#[test]
fn a_separate_surface_gets_its_own_finer_clay_and_the_rest_none() {
    let mut r = with(handed(), json!({"detail": {"hand": {"on": "hand_L", "voxel": 0.007}}}));
    r["parts"][0]["surface"] = json!("independent");
    let a = clay(&r);
    closed(&a);
    assert_eq!(a.report["finerClay"].as_array().unwrap().len(), 1);
    let count = |name: &str| a.report["independentSurfaces"].as_array().unwrap().iter().find(|s| s["name"] == name).unwrap()["vertices"].as_u64().unwrap();
    assert!(count("hand_L") > 3 * count("hand_R"), "{} {}", count("hand_L"), count("hand_R"));
}

#[test]
fn without_a_place_nothing_changes() {
    let r = faced();
    let (a, b) = (clay(&r), clay(&with(r.clone(), json!({"detail": {}}))));
    assert!(a.positions == b.positions && a.indices == b.indices && a.report.get("finerClay").is_none());
}

#[test]
fn a_wrong_place_says_where_and_what_to_write() {
    for (d, at, says) in [
        (json!([1]), "/clay/detail", "object"),
        (json!({"x": {"on": "face"}}), "/clay/detail/x/voxel", "needs a voxel"),
        (json!({"x": {"on": "face", "voxel": 0.02}}), "/clay/detail/x/voxel", "no finer"),
        (json!({"x": {"on": "face", "voxel": 0.0005}}), "/clay/detail/x/voxel", "more than 8 times"),
        (json!({"x": {"voxel": 0.005}}), "/clay/detail/x", "where the finer clay is"),
        (json!({"x": {"on": "nose", "voxel": 0.005}}), "/clay/detail/x/on", "no region"),
        (json!({"x": {"on": ["face", "nose"], "voxel": 0.005}}), "/clay/detail/x/on/1", "no region"),
        (json!({"x": {"on": "face", "pair": true, "voxel": 0.005}}), "/clay/detail/x/pair", "does nothing"),
        (json!({"x": {"mask": {"plane": {"at": [0, 0, 0], "normal": [0, 0, 1]}}, "voxel": 0.005}}), "/clay/detail/x/mask/plane", ""),
        (json!({"x": {"on": "face", "size": 0.005}}), "/clay/detail/x/size", "size"),
    ] {
        let e=assemble(&Recipe::from_value(with(faced(),json!({"detail":d.clone()}))).unwrap(),&AssembleOptions::default()).err().unwrap_or_else(||panic!("{at} accepted"));let diag=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(diag.path,at);assert!(matches!(diag.code,"recipe.invalidField"|"recipe.unknownField"|"sculpt.invalidMask"));assert!(diag.allowed.is_object());if says=="needs a voxel" {assert!(diag.received.is_none());} if says=="more than 8 times"{assert!(diag.received.as_ref().unwrap().as_f64().unwrap()<diag.allowed["minimum"].as_f64().unwrap());}
    }
}

#[test]
fn thin_shapes_are_judged_by_the_clay_they_are_in() {
    let thin = |r: &Value| clay(r).report["thinFeatures"].as_array().unwrap().iter().any(|t| t["tag"] == "hand");
    let r = handed();
    assert!(thin(&r) && !thin(&with(r, json!({"detail": {"hands": {"on": "hand", "voxel": 0.005}}}))));
}

#[test]
fn a_renamed_part_keeps_its_finer_clay() {
    let dir = common::scratch("detail-rename");
    let r = with(faced(), json!({"detail": {"close": {"on": ["face"], "voxel": 0.007}}}));
    common::write_json(&dir.join("a.json"), &r);
    common::write_json(&dir.join("ops.json"), &json!([{"op": "rename", "uid": "face", "to": "head"}]));
    let out = dir.join("b.json");
    common::cli(&["apply", dir.join("a.json").to_str().unwrap(), dir.join("ops.json").to_str().unwrap(), "--out", out.to_str().unwrap()]).unwrap();
    assert_eq!(common::read_json(&out)["clay"]["detail"]["close"]["on"], json!(["head"]));
}
