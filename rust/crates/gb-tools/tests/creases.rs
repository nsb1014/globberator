//! `crease`, `ridge` and `pinch`, and the `path` they are drawn along.
use gb_clay::sculpt::Mask;
use gb_core::math::*;
use gb_core::Recipe;
use gb_rig::{assemble, Asset};
use serde_json::{json, Value};

/// A plain round trunk.
fn recipe(ops: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("lined", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.01);
    if !ops.is_null() { r["sculpt"] = json!({"ops": ops}); }
    r
}
fn built(r: Value) -> anyhow::Result<Asset> { assemble(&Recipe::from_value(r)?, &Default::default()) }
fn faces(a: &Asset) -> Vec<[V3; 3]> {
    let at = |i: u32| { let i = 3 * i as usize; [a.positions[i] as f64, a.positions[i + 1] as f64 - a.ground, a.positions[i + 2] as f64] };
    a.indices.chunks_exact(3).map(|f| [at(f[0]), at(f[1]), at(f[2])]).collect()
}
fn off(p: V3, f: &[[V3; 3]]) -> f64 { f.iter().map(|t| len(sub(p, gb_clay::mesh_sdf::on_triangle(p, t[0], t[1], t[2])))).fold(f64::INFINITY, f64::min) }
fn line(m: &Mask) -> &[V3] { let Mask::Path { points, .. } = m else { panic!("not a path") }; points }
/// Over the back from one flank to the other, given a little off the skin.
fn over() -> Value { json!([[0.3, 0.45, 0.1], [0.15, 0.68, 0.12], [0, 0.75, 0.1], [-0.15, 0.68, 0.12], [-0.3, 0.45, 0.1]]) }

#[test]
fn a_crease_follows_the_skin_and_goes_as_deep_as_it_says() {
    let plain = built(recipe(Value::Null)).unwrap();
    let skin = faces(&plain);
    for (op, sign) in [("crease", -1.0), ("ridge", 1.0)] {
        let r = recipe(json!([{"id": "line", "op": op, "mask": {"path": over()}, "strength": 0.03, "falloff": 0.06}]));
        let a = built(r.clone()).unwrap();
        let path = line(&a.layout.sculpt[0].op.mask);
        assert!(path.len() > 15 && path.iter().all(|p| off(*p, &skin) < 1e-6));
        let now = faces(&a);
        // Along the middle of the line, clear of its ends.
        let (n, middle) = (path.len(), path[path.len() / 2]);
        for p in &path[n / 4..3 * n / 4] {
            let d = off(*p, &now);
            assert!((0.02..0.034).contains(&d), "{op} {d} at {p:?}");
        }
        // Up on the back: which way it went.
        let top = (0..a.vertex_count()).map(|i| [a.positions[3 * i] as f64, a.positions[3 * i + 1] as f64 - a.ground, a.positions[3 * i + 2] as f64])
            .filter(|p| p[1] > 0.5 && (p[0] - middle[0]).hypot(p[2] - middle[2]) < 0.01).map(|p| p[1] - middle[1]).fold(0.0, |m: f64, d| if d.abs() > m.abs() { d } else { m });
        assert!(top * sign > 0.02, "{op} {top}");
        let fix = gb_tools::sculpt::repair(&Recipe(r), &a, None, None).unwrap().unwrap();
        assert_eq!(fix["faults"], json!([]), "{fix}");
        // It fades to nothing at its ends.
        assert!(off(path[0], &now) < 0.008, "{}", off(path[0], &now));
    }
}

#[test]
fn a_pinch_draws_a_bump_together() {
    let bump = json!({"id": "bump", "op": "inflate", "mask": {"capsule": [[0, 0.68, 0], [0, 0.68, 0.2]]}, "radius": 0.02, "falloff": 0.06, "strength": 0.05});
    let pinch = json!({"id": "tight", "op": "pinch", "mask": {"path": [[0, 0.75, -0.1], [0, 0.75, 0.3]]}, "strength": 0.6, "falloff": 0.12});
    // How wide the bump is halfway up, across the back.
    let wide = |a: &Asset| {
        let near: Vec<V3> = (0..a.vertex_count()).map(|i| [a.positions[3 * i] as f64, a.positions[3 * i + 1] as f64 - a.ground, a.positions[3 * i + 2] as f64]).filter(|p| (p[2] - 0.1).abs() < 0.02 && p[1] > 0.5).collect();
        let top = near.iter().map(|p| p[1]).fold(0.0, f64::max);
        near.iter().filter(|p| p[1] > top - 0.02).map(|p| p[0].abs()).fold(0.0, f64::max)
    };
    let (a, b) = (built(recipe(json!([bump]))).unwrap(), built(recipe(json!([bump, pinch]))).unwrap());
    assert!(wide(&b) < 0.8 * wide(&a), "{} {}", wide(&a), wide(&b));
}

/// Paths work wherever a mask does, on the skin that place reads.
#[test]
fn a_path_can_mark_a_shape_a_loose_area_and_a_cover() {
    let mut r = recipe(json!([{"id": "bump", "op": "inflate", "mask": {"sphere": [0, 0.68, 0.1]}, "radius": 0.05, "falloff": 0.1, "strength": 0.04}]));
    r["shapes"] = json!({"frown": {"ops": [{"op": "crease", "mask": {"path": over()}, "strength": 0.02, "falloff": 0.05}]}});
    r["loose"] = json!({"fold": {"host": "chest", "mask": {"path": over()}, "radius": 0.03, "falloff": 0.1, "freq": 2.0, "damping": 0.2}});
    r["material"] = json!({"stripe": {"mask": {"path": over()}, "radius": 0.02, "color": [0.3, 0.15, 0.05]}});
    let a = built(r).unwrap();
    let skin = faces(&a);
    for m in [&a.layout.shapes[0].ops[0].mask, &a.layout.loose[0].mask, &a.layout.material[0].masks[0]] {
        assert!(line(m).iter().all(|p| off(*p, &skin) < 1e-6));
    }
    let deep = a.shapes[0].moves.iter().map(|m| len(m.map(|x| x as f64))).fold(0.0, f64::max);
    assert!((0.015..0.03).contains(&deep), "{deep}");
}

#[test]
fn a_pair_is_mirrored() {
    let a = built(recipe(json!([{"id": "side", "op": "crease", "mirror": "pair", "mask": {"path": [[0.3, 0.6, 0], [0.3, 0.5, 0.2]]}, "strength": 0.02}]))).unwrap();
    let (l, r) = (line(&a.layout.sculpt[0].op.mask), line(&a.layout.sculpt[1].op.mask));
    assert!(l[0][0] > 0.05 && l.len() == r.len() && l.iter().zip(r).all(|(l, r)| len(sub(*l, [-r[0], r[1], r[2]])) < 0.004), "{l:?} {r:?}");
}

#[test]
fn mistakes_are_named() {
    let two = json!([{"uid": "ball", "part": "prims", "orient": "surface", "surface": "separate", "mount": {"bind": ["r0", "r1", 0.5], "theta": 90}, "params": {"joint": true, "shapes": [{"type": "ellipsoid", "center": [0, 0.5, 0], "radii": [0.1, 0.1, 0.1]}]}}]);
    for (want, op) in [
        ("toward a point or a line", json!({"op": "crease", "mask": {"region": "body"}})),
        ("a union of only those", json!({"op": "pinch", "mask": {"union": [{"path": over()}, {"sphere": [0, 0.5, 0]}, {"intersect": [{"region": "body"}, {"plane": [0, 0, 0], "normal": [0, 0, 1]}]}]}})),
        ("wider than it is deep", json!({"op": "ridge", "mask": {"path": over()}, "strength": 0.05, "falloff": 0.04})),
        ("pinch is for crease and ridge", json!({"op": "inflate", "pinch": 0.5, "mask": {"path": over()}})),
        ("path needs 2 or more points", json!({"op": "crease", "mask": {"path": [[0, 0, 0]]}}))] {
        let mut op = op;
        op["id"] = json!("a");
        let e = built(recipe(json!([op]))).err().unwrap_or_else(|| panic!("{want}: built"));
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();let (code,path)=match want{"toward a point or a line"|"a union of only those"=>("sculpt.invalidMask","/sculpt/ops/0/mask"),"wider than it is deep"=>("recipe.invalidField","/sculpt/ops/0/strength"),"pinch is for crease and ridge"=>("recipe.invalidField","/sculpt/ops/0/pinch"),_=>("sculpt.invalidMask","/sculpt/ops/0/mask/path")};assert_eq!((d.code,d.path.as_str()),(code,path));assert!(d.received.is_some());assert!(d.allowed.is_object());
    }
    // Two pieces of skin with nothing between them.
    let mut r = recipe(Value::Null);
    r["parts"] = two;
    r["shapes"] = json!({"s": {"ops": [{"op": "crease", "mask": {"path": [[0, 0.7, 0], [0, 1.3, 0]]}}]}});
    let e = built(r).err().unwrap();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("sculpt.pathJumps","/shapes/s/ops/0/mask/path/1"));let got=d.received.as_ref().unwrap();assert_eq!((got["firstSurface"].as_str(),got["pointSurface"].as_str(),got["pointIndex"].as_u64()),(Some("body"),Some("ball"),Some(1)));
}

/// A plate held just over the back, as clay of its own or as an imported mesh.
#[test]
fn a_path_stays_on_the_surface_it_starts_on_or_the_one_named() {
    let clay = json!({"joint": true, "shapes": [{"type": "ellipsoid", "center": [0, 0.05, 0], "radii": [0.12, 0.012, 0.12]}]});
    // A plate laid flat, a little off the back.
    let plate = json!({"joint": true, "pitch": 90, "shapes": [{"type": "plate", "length": 0.24, "width": 0.2, "thickness": 0.004, "center": [0, 0, 0.03]}]});
    for (params, import) in [(clay, false), (plate, true)] {
        let with = |points: Value, on: Value| {
            let mut r = recipe(Value::Null);
            r["parts"] = json!([{"uid": "lid", "part": "prims", "orient": "surface", "surface": "separate", "mount": {"bind": ["r0", "r1", 0.5], "theta": 90}, "params": params.clone()}]);
            r["shapes"] = json!({"s": {"ops": [{"op": "ridge", "mask": {"path": points, "radius": 0.004}, "falloff": 0.03, "strength": 0.01}]}});
            if !on.is_null() { r["shapes"]["s"]["ops"][0]["mask"]["on"] = on; }
            built(r)
        };
        let plain = with(json!([[0, 0.3, -0.3], [0, 0.3, -0.2]]), Value::Null).unwrap();
        let top = |name: &str| {
            let r = plain.regions.iter().position(|r| r == name).unwrap() as u32;
            (0..plain.vertex_count()).filter(|&i| plain.region[i] == r).map(|i| [plain.positions[3 * i] as f64, plain.positions[3 * i + 1] as f64 - plain.ground, plain.positions[3 * i + 2] as f64]).filter(|p| p[0].abs() < 0.03 && p[2].abs() < 0.08).map(|p| p[1]).fold(0.0, f64::max)
        };
        let (body, lid) = (top("body"), top("lid"));
        assert!(lid > body + 0.003 && lid - body < 0.09, "{import} {body} {lid}");
        // The regions a ridge between these points moves.
        let moved = |points: Value, on: Value| -> Vec<String> {
            let a = with(points, on).unwrap();
            let mut out: Vec<String> = a.shapes[0].moves.iter().enumerate().filter(|m| m.1.iter().any(|x| x.abs() > 5e-3)).map(|m| a.regions[a.region[m.0] as usize].clone()).collect();
            out.sort(); out.dedup(); out
        };
        let above = json!([[0, lid + 0.01, -0.09], [0, lid + 0.01, -0.03]]);
        assert_eq!(moved(above.clone(), Value::Null), ["lid"], "{import}");
        assert_eq!(with(above.clone(), json!("body")).unwrap().layout.shapes[0].ops[0].mask.distance([0.0, body, -0.06]) < 0.004, true);
        // One point over each.
        let both = json!([[0, lid + 0.01, -0.06], [0, body + 0.01, 0.3]]);
        let e = with(both.clone(), Value::Null).err().unwrap();
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"sculpt.pathJumps");assert!(d.path.ends_with("/mask/path/1"));assert_eq!(d.received.as_ref().unwrap()["pointSurface"],"body");
        assert_eq!(moved(both, json!("lid")), ["lid"]);
    }
}

/// A sculpt op stays on the clay it edits.
#[test]
fn a_sculpt_path_ignores_a_plate_over_its_clay() {
    let mut r = recipe(json!([{"id": "line", "op": "ridge", "mask": {"path": [[0, 0.8, -0.1], [0, 0.8, 0.1]]}, "strength": 0.02, "falloff": 0.05}]));
    let line_of = |r: &Value| line(&built(r.clone()).unwrap().layout.sculpt[0].op.mask).to_vec();
    let bare = line_of(&r);
    r["parts"] = json!([{"uid": "lid", "part": "prims", "orient": "surface", "surface": "separate", "mount": {"bind": ["r0", "r1", 0.5], "theta": 90}, "params": {"shapes": [{"type": "plate", "length": 0.24, "width": 0.2, "thickness": 0.004}]}}]);
    let under = line_of(&r);
    assert!(bare.len() == under.len() && bare.iter().zip(&under).all(|(a, b)| len(sub(*a, *b)) < 1e-6));
    r["sculpt"]["ops"][0]["mask"]["on"] = json!("lid");
    let e = built(r).err().unwrap();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("sculpt.pathNoSkin","/sculpt/ops/0/mask/on"));assert_eq!(d.received.as_ref(),Some(&json!("lid")));
}

/// Between two pieces that only the stack joins, the finished skin has a way.
#[test]
fn a_path_can_cross_what_sculpting_joined() {
    let mut r = recipe(Value::Null);
    r["parts"] = json!([{"uid": "ball", "part": "prims", "orient": "surface", "mount": {"bind": ["r0", "r1", 0.5], "theta": 90}, "params": {"shapes": [{"type": "ellipsoid", "center": [0, 0.12, 0], "radii": [0.06, 0.06, 0.06]}]}}]);
    r["shapes"] = json!({"s": {"ops": [{"op": "crease", "mask": {"path": [[0.15, 0.5, 0], [0.09, 0.7, 0], [0.05, 0.78, 0]]}, "strength": 0.01}]}});
    let pieces = |r: &Value| built(r.clone()).map(|a| gb_tools::sculpt::pieces(&a));
    let apart = pieces(&r);
    r["sculpt"] = json!({"ops": [{"id": "neck", "op": "inflate", "mask": {"capsule": [[0, 0.68, 0], [0, 0.8, 0]]}, "radius": 0.05, "falloff": 0.02, "strength": 0.05}]});
    let joined = pieces(&r).unwrap();
    assert_eq!(joined, 1);
    assert!(apart.is_err(), "{apart:?}");
}

/// The line search looks where it must and nowhere else: the same answers as every piece in turn.
#[test]
fn a_long_line_is_measured_as_its_pieces_are() {
    let r = recipe(json!([{"id": "line", "op": "ridge", "mask": {"path": over()}, "strength": 0.02, "falloff": 0.05}]));
    let a = built(r).unwrap();
    let long = &a.layout.sculpt[0].op.mask;
    let slow = Mask::Curve { points: line(long).to_vec(), r: { let p = line(long)[3]; -long.distance(p) } };
    for i in 0..500 {
        let p = [0.7, 0.9, 1.3].map(|k| ((i as f64 * k * 12.9898).sin() * 43758.5453).fract() * 0.5);
        let p = [p[0], p[1] + 0.5, p[2]];
        assert!((long.distance(p) - slow.distance(p)).abs() < 1e-12);
        assert!(len(sub(long.core(p).unwrap().0, slow.core(p).unwrap().0)) < 1e-9);
    }
}

/// A few huge triangles and a fine line: found, and without filling the space between.
#[test]
fn a_path_lies_on_a_coarse_mesh_at_a_fine_voxel() {
    let mut r = recipe(Value::Null);
    r["clay"]["voxel"] = json!(0.006);
    let sheet = gb_parts::mesh_shape::MeshShape { verts: vec![[-6.0, 1.0, -5.0], [6.0, 2.0, -4.0], [0.0, 9.0, 6.0]], tris: vec![[0, 1, 2]] }.to_json();
    r["parts"] = json!([{"uid": "sail", "part": "prims", "surface": "separate", "mount": {"bind": ["r0", "r1", 0.5], "theta": 90}, "params": {"shapes": [
        {"type": "mesh", "keep": true, "mesh": sheet}]}}]);
    r["material"] = json!({"stripe": {"mask": {"path": [[-1, 3, -2], [1, 5, 1]], "on": "sail"}, "radius": 0.02, "color": [0.3, 0.15, 0.05]}});
    let t = std::time::Instant::now();
    let a = built(r).unwrap();
    let skin = faces(&a);
    let l = line(&a.layout.material[0].masks[0]).to_vec();
    assert!(l.len() > 100 && l.iter().step_by(20).all(|p| off(*p, &skin) < 1e-5), "{}", l.len());
    assert!(t.elapsed().as_secs_f64() < 20.0);
}

/// Of two lines, the one whose part of the mask is nearest does the pinching.
#[test]
fn a_clipped_line_does_not_pull_what_another_line_marks() {
    let clipped = Mask::Intersect(vec![Mask::Curve { points: vec![[0.0, 0.0, -1.0], [0.0, 0.0, 1.0]], r: 0.01 }, Mask::Plane { p: [-0.1, 0.0, 0.0], n: [1.0, 0.0, 0.0] }]);
    let other = Mask::Curve { points: vec![[0.3, 0.0, -1.0], [0.3, 0.0, 1.0]], r: 0.01 };
    // Nearer to the first line, but on the side where it is cut away.
    let p = [0.14, 0.0, 0.0];
    assert_eq!(Mask::Union(vec![clipped.clone(), other.clone()]).core(p).unwrap().0[0], 0.3);
    assert_eq!(Mask::Union(vec![other, clipped]).core(p).unwrap().0[0], 0.3);
}
