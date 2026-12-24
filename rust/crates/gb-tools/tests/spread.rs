//! `skinSpread` in the exported file, against the same creature without it: a walker's haunch
//! swung well forward and back, and a swimmer's flipper raised and lowered.
mod common;
use common::{cli, scratch, seal, sitter, LodMesh, Skinned, WorldPose};
use gb_core::math::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn haunch() -> Value {
    let mut r = sitter();
    r["clay"]["weightFalloff"] = json!(0.012);
    r["limbs"][0]["sections"] = json!([{"at": -0.45, "front": 0.11, "back": 0.13, "out": 0.07}, {"at": 0.2, "front": 0.13, "back": 0.17, "out": 0.075},
        {"at": 0.75, "front": 0.08, "back": 0.12, "out": 0.06}, {"at": 1, "front": 0.065, "back": 0.06, "out": 0.05, "in": 0.05}]);
    common::clip(&mut r, json!({"bone:hind_0_L.rotation": common::press(-30.0, 0.0, 0.0), "bone:hind_0_R.rotation": common::press(55.0, 0.0, 0.0)}));
    r
}
fn flipper() -> Value {
    let mut r = seal();
    r["clay"] = json!({"voxel": 0.016, "smoothing": 3, "weightFalloff": 0.012});
    common::clip(&mut r, json!({"bone:fin_0_L.rotation": common::press(0.0, 0.0, 40.0), "bone:fin_0_R.rotation": common::press(0.0, 0.0, 40.0)}));
    r
}

struct Made { skin: Skinned, pose: BTreeMap<String, WorldPose> }
fn made(name: &str, r: &Value) -> Made {
    let dir = scratch(&format!("spread-{name}"));
    std::fs::write(dir.join("r.json"), r.to_string()).unwrap();
    cli(&["build", dir.join("r.json").to_str().unwrap(), "--out", dir.to_str().unwrap(), "--lods", "14000,6000,2500"]).unwrap();
    let path = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).find(|p| p.extension().is_some_and(|e| e == "glb")).unwrap();
    Made { skin: common::glb_skinned(&path), pose: common::glb_world_at(&path, Some("press"), 1.0) }
}
impl Made {
    fn bone(&self, name: &str) -> V3 { self.skin.binds[self.skin.joints.iter().position(|j| j == name).unwrap()] }
    /// How much of a vertex turns with the limb on one side.
    fn share(&self, m: &LodMesh, v: usize, uid: &str, side: &str) -> f64 {
        (0..4).filter(|c| { let n = &self.skin.joints[m.joints[v][*c]]; n.starts_with(uid) && n.ends_with(side) }).map(|c| m.weights[v][c]).sum()
    }
    /// Of the skin near a joint, how far the most stretched tenth is drawn out, along the way it
    /// is drawn furthest.
    fn drawn(&self, m: &LodMesh, joint: V3, near: f64) -> f64 {
        let posed: Vec<V3> = (0..m.positions.len()).map(|i| self.skin.posed(m, i, &self.pose)).collect();
        let mut rows: Vec<(f64, f64)> = m.triangles.iter().filter(|t| len(sub(m.positions[t[0]], joint)) < near).filter_map(|t| {
            let edges = |p: &[V3]| (sub(p[t[1]], p[t[0]]), sub(p[t[2]], p[t[0]]));
            let ((a, b), (c, d)) = (edges(&m.positions), edges(&posed));
            let (aa, ab, bb) = (dot(a, a), dot(a, b), dot(b, b));
            let det = aa * bb - ab * ab;
            if det < 1e-16 { return None; }
            let (cc, cd, dd) = (dot(c, c), dot(c, d), dot(d, d));
            // The stretches squared are the eigenvalues of G^-1 G', whose trace and determinant are:
            let trace = (bb * cc - 2.0 * ab * cd + aa * dd) / det;
            let both = (cc * dd - cd * cd) / det;
            Some(((0.5 * trace + (0.25 * trace * trace - both).max(0.0).sqrt()).sqrt(), 0.5 * det.sqrt()))
        }).collect();
        rows.sort_by(|a, b| b.0.total_cmp(&a.0));
        let all: f64 = rows.iter().map(|r| r.1).sum();
        let (mut sum, mut area) = (0.0, 0.0);
        for (s, a) in rows { if area > 0.1 * all { break; } sum += s * a; area += a; }
        sum / area
    }
}

#[test]
fn a_spread_root_tears_less_on_both_sides_and_every_level() {
    for (name, r, uid) in [("haunch", haunch(), "hind"), ("flipper", flipper(), "fin")] {
        let mut wide = r.clone();
        wide["limbs"][0]["skinSpread"] = json!(0.7);
        let (was, now) = (made(&format!("{name}-was"), &r), made(name, &wide));
        assert_eq!(was.skin.binds, now.skin.binds, "{name}: a joint moved");
        assert_eq!(now.skin.meshes.len(), 3);
        for (lod, (a, b)) in was.skin.meshes.iter().zip(&now.skin.meshes).enumerate() {
            for side in ["_L", "_R"] {
                let joint = |i: usize| now.bone(&format!("{uid}_{i}{side}"));
                let (root, next) = (joint(0), joint(1));
                let long = len(sub(next, root));
                let (x, y) = (was.drawn(a, root, 1.3 * long), now.drawn(b, root, 1.3 * long));
                println!("{name} lod {lod} {side}: {x:.2} -> {y:.2}");
                // How much further than it was made, that is.
                assert!(y - 1.0 < 0.8 * (x - 1.0), "{name} lod {lod} {side}: {x} -> {y}");
                // The limb past its next joint is as firm as before, and the far body stays put.
                let mut seen = [0; 2];
                for (v, p) in b.positions.iter().enumerate() {
                    let sum: f64 = b.weights[v].iter().sum();
                    assert!((sum - 1.0).abs() < 0.01, "{sum}");
                    let s = now.share(b, v, uid, side);
                    let tip = now.bone(&format!("{uid}_end{side}"));
                    if len(sub(*p, tip)) < 0.3 * long { seen[0] += 1; assert!(s > 0.995, "{name} lod {lod} {side} {p:?}: {s}"); }
                    if len(sub(*p, root)) > 3.05 * long && len(sub(*p, tip)) > 2.0 * long && p[0] * root[0] < 0.0 { seen[1] += 1; assert!(s < 0.005, "{name} lod {lod} {side} {p:?}: {s}"); }
                }
                assert!(seen.iter().all(|n| *n > 5), "{seen:?}");
            }
        }
    }
}

/// How wide the band is comes from the creature and not from the clay.
#[test]
fn finer_clay_spreads_as_far() {
    let of = |voxel: f64| {
        let mut r = haunch();
        r["clay"]["voxel"] = json!(voxel);
        r["limbs"][0]["skinSpread"] = json!(0.7);
        made(&format!("clay-{voxel}"), &r)
    };
    let (a, b) = (of(0.02), of(0.011));
    let (ma, mb) = (&a.skin.meshes[0], &b.skin.meshes[0]);
    let hip = b.bone("hind_0_L");
    let long = len(sub(b.bone("hind_1_L"), hip));
    let (mut n, mut off, mut most) = (0, 0.0, 0.0f64);
    for (v, p) in ma.positions.iter().enumerate().filter(|(_, p)| len(sub(**p, hip)) < 1.2 * long) {
        let near = (0..mb.positions.len()).min_by(|i, j| len(sub(mb.positions[*i], *p)).total_cmp(&len(sub(mb.positions[*j], *p)))).unwrap();
        let d = (a.share(ma, v, "hind", "_L") - b.share(mb, near, "hind", "_L")).abs();
        n += 1; off += d; most = most.max(d);
    }
    println!("{n} places, {:.3} apart on average and {most:.3} at most", off / n as f64);
    assert!(n > 200 && off / (n as f64) < 0.03, "{n} {off} {most}");
}

#[test]
fn a_spread_that_cant_be_says_why() {
    let dir = scratch("spread-wrong");
    for (value, surface, what) in [(json!(2), None, "from 0 to 1.5"), (json!([0.5, 0.2, 0.1, 0.1]), None, "more spreads than segments"), (json!("wide"), None, "a spread is a number"), (json!(0.5), Some("independent"), "surface of its own")] {
        let mut r = haunch();
        r["limbs"][0]["skinSpread"] = value;
        if let Some(s) = surface { r["limbs"][0]["surface"] = json!(s); }
        std::fs::write(dir.join("r.json"), r.to_string()).unwrap();
        let e = format!("{:?}", cli(&["build", dir.join("r.json").to_str().unwrap(), "--out", dir.to_str().unwrap()]).unwrap_err());
        assert!(e.contains(what) && e.contains("/limbs/0/skinSpread"), "{e}");
    }
}
