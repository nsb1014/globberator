//! `crease`, `ridge` and `pinch`, and the `path` they are drawn along.
use gb_clay::sculpt::Mask;
use gb_core::math::*;
use gb_core::Recipe;
use gb_rig::{assemble, Asset};
use serde_json::{json, Value};

/// A plain round trunk.
fn recipe(ops: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("lined", "blank").unwrap();
    r["version"] = json!(2);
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
        ("wider than it is deep", json!({"op": "ridge", "mask": {"path": over()}, "strength": 0.05, "falloff": 0.04})),
        ("pinch is for crease and ridge", json!({"op": "inflate", "pinch": 0.5, "mask": {"path": over()}})),
        ("path needs 2 or more points", json!({"op": "crease", "mask": {"path": [[0, 0, 0]]}}))] {
        let mut op = op;
        op["id"] = json!("a");
        let e = built(recipe(json!([op]))).err().unwrap_or_else(|| panic!("{want}: built"));
        assert!(format!("{e:#}").contains(want), "{want}: {e:#}");
    }
    // Two pieces of skin with nothing between them.
    let mut r = recipe(Value::Null);
    r["parts"] = two;
    r["shapes"] = json!({"s": {"ops": [{"op": "crease", "mask": {"path": [[0, 0.7, 0], [0, 1.3, 0]]}}]}});
    let e = built(r).err().unwrap();
    assert!(format!("{e:#}").contains("can't stay on the skin between its points 0 and 1"), "{e:#}");
}
