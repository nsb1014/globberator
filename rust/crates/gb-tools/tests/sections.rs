//! Limbs with sections, in the exported file: a walker's haunch, which is deep and has to stay
//! so as it swings, and a swimmer's flipper, which has to be thin, wide and whole across its joints.
mod common;
use common::{cli, scratch, seal, sitter, LodMesh, Skinned};
use gb_core::math::*;
use serde_json::{json, Value};
use std::path::PathBuf;

fn haunch() -> Value {
    let mut r = sitter();
    r["clay"]["weightFalloff"] = json!(0.012);
    r["limbs"][0]["sections"] = json!([{"at": -0.45, "front": 0.11, "back": 0.13, "out": 0.07}, {"at": 0.2, "front": 0.13, "back": 0.17, "out": 0.075},
        {"at": 0.75, "front": 0.08, "back": 0.12, "out": 0.06}, {"at": 1, "front": 0.065, "back": 0.06, "out": 0.05, "in": 0.05}]);
    r
}
fn paddle() -> Value {
    let mut r = seal();
    r["clay"] = json!({"voxel": 0.014, "smoothing": 3, "weightFalloff": 0.012});
    r["limbs"][0]["sections"] = json!([{"at": -0.5, "front": 0.12, "back": 0.12, "out": 0.05, "in": 0.05}, {"at": 0.6, "front": 0.09, "back": 0.13, "out": 0.04, "in": 0.035},
        {"at": 2, "front": 0.06, "back": 0.1, "out": 0.028, "in": 0.028}, {"at": 3, "front": 0.03, "back": 0.05, "out": 0.02, "in": 0.02}]);
    r
}

/// Built and written, with where its bones are and how big a recipe unit is in it.
struct Made { skin: Skinned, path: PathBuf, unit: f64 }
fn made(name: &str, r: &Value) -> Made {
    let dir = scratch(&format!("sections-{name}"));
    std::fs::write(dir.join("r.json"), r.to_string()).unwrap();
    cli(&["build", dir.join("r.json").to_str().unwrap(), "--out", dir.to_str().unwrap(), "--lods", "14000,6000,2500"]).unwrap();
    let path = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).find(|p| p.extension().is_some_and(|e| e == "glb")).unwrap();
    let unit = common::glb_json(&path)["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    Made { skin: common::glb_skinned(&path), path, unit }
}
impl Made {
    fn bone(&self, name: &str) -> V3 { self.skin.binds[self.skin.joints.iter().position(|j| j == name).unwrap()] }
    /// How far the skin is from a point in a direction, in recipe units. The point is inside it.
    fn reach(&self, m: &LodMesh, from: V3, way: V3) -> f64 {
        let at = |v: usize| m.positions[v];
        m.triangles.iter().filter_map(|t| {
            let (a, e, f) = (at(t[0]), sub(at(t[1]), at(t[0])), sub(at(t[2]), at(t[0])));
            let h = cross(way, f);
            let d = dot(e, h);
            if d.abs() < 1e-14 { return None; }
            let s = sub(from, a);
            let (u, q) = (dot(s, h) / d, cross(s, e));
            let (v, t) = (dot(way, q) / d, dot(f, q) / d);
            (u >= -1e-9 && v >= -1e-9 && u + v <= 1.0 + 1e-9 && t > 0.0).then_some(t / self.unit)
        }).fold(f64::INFINITY, f64::min)
    }
}
/// Front and out on a bone that runs this way, worked out here on its own: what a limb that hangs
/// down has, turned with it the shortest way.
fn ways(along: V3, side: f64) -> [V3; 2] {
    let u = [along[0] * side, along[1], along[2]];
    let axis = cross([0.0, -1.0, 0.0], u);
    let (s, c) = (len(axis), -u[1]);
    let k = norm(axis);
    [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0]].map(|v| { let w = add(add(scale(v, c), scale(cross(k, v), s)), scale(k, dot(k, v) * (1.0 - c))); [w[0] * side, w[1], w[2]] })
}

/// The same for a limb of several bones, where each turns on from the one before it.
fn ways_along(j: &[V3], side: f64) -> Vec<[V3; 2]> {
    let u: Vec<V3> = j.windows(2).map(|w| norm(sub(w[1], w[0]))).collect();
    let mut out = vec![ways(u[0], side)];
    for w in u.windows(2) {
        let (axis, c) = (cross(w[0], w[1]), dot(w[0], w[1]));
        let (s, k) = (len(axis), norm(axis));
        out.push(out[out.len() - 1].map(|v| add(add(scale(v, c), scale(cross(k, v), s)), scale(k, dot(k, v) * (1.0 - c)))));
    }
    out
}

/// As built, and with the thigh swung forward and back.
#[test]
fn a_haunch_reaches_as_far_as_it_says_on_both_sides_and_every_level_and_keeps_it_as_it_swings() {
    let mut r = haunch();
    common::clip(&mut r, json!({"bone:hind_0_L.rotation": common::press(-40.0, 0.0, 0.0), "bone:hind_0_R.rotation": common::press(35.0, 0.0, 0.0)}));
    let m = made("haunch", &r);
    assert_eq!(m.skin.meshes.len(), 3);
    for (when, clip) in [("rest", None), ("swung", Some("press"))] {
        let pose = common::glb_world_at(&m.path, clip, 1.0);
        for (lod, mesh) in m.skin.meshes.iter().enumerate() {
            let posed: Vec<V3> = (0..mesh.positions.len()).map(|i| m.skin.posed(mesh, i, &pose)).collect();
            for (s, side) in [("L", 1.0), ("R", -1.0)] {
                let (hip, knee) = (m.bone(&format!("hind_0_{s}")), m.bone(&format!("hind_1_{s}")));
                // Front, out and the place are the bone's own, and go where it goes. The hip may
                // have been moved within its flesh, and the knee is where it was.
                let (at, axes) = &pose[&format!("hind_0_{s}")];
                let turn = |v: V3| [0, 1, 2].map(|k| (0..3).map(|a| axes[a][k] * v[a]).sum::<f64>());
                let [front, out] = ways(norm(sub(knee, hip)), side).map(turn);
                let from = add(*at, turn(scale(sub(knee, hip), 0.75)));
                // The thigh's own skin. A bent knee lays the calf against it.
                let bone = m.skin.joints.iter().position(|j| *j == format!("hind_0_{s}")).unwrap();
                let own = |v: usize| (0..4).filter(|c| mesh.joints[v][*c] == bone).map(|c| mesh.weights[v][c]).sum::<f64>() > 0.5;
                let thigh = LodMesh { name: String::new(), positions: posed.clone(), joints: vec![], weights: vec![], regions: vec![], triangles: mesh.triangles.iter().filter(|t| t.iter().all(|v| own(*v))).copied().collect() };
                for (way, far) in [(scale(front, -1.0), 0.12), (out, 0.06)] {
                    let d = m.reach(&thigh, from, way);
                    println!("{when}, lod {lod} {s}: {d:.3} of {far}");
                    assert!((d - far).abs() < 0.015, "{when}, lod {lod} {s}: {d} and not {far}");
                }
            }
        }
    }
}

/// Wide and thin all along, with no notch where one bone meets the next, as built and swung.
#[test]
fn a_paddle_is_whole_across_its_joints() {
    let mut r = paddle();
    common::clip(&mut r, json!({"bone:fin_0_L.rotation": common::press(0.0, 25.0, 20.0), "bone:fin_0_R.rotation": common::press(0.0, 20.0, -25.0)}));
    r["motion"]["clips"]["press"]["from"]=json!("rest");
    let m = made("paddle", &r);
    for (when, clip) in [("rest", None), ("swung", Some("press"))] {
        let pose = common::glb_world_at(&m.path, clip, 1.0);
        for (lod, mesh) in m.skin.meshes.iter().enumerate() {
            let posed = LodMesh { name: String::new(), positions: (0..mesh.positions.len()).map(|i| m.skin.posed(mesh, i, &pose)).collect(), joints: vec![], weights: vec![], regions: vec![], triangles: mesh.triangles.clone() };
            for (s, side) in [("L", 1.0), ("R", -1.0)] {
                let j: Vec<V3> = (0..3).map(|i| m.bone(&format!("fin_{i}_{s}"))).chain([m.bone(&format!("fin_end_{s}"))]).collect();
                let frames = ways_along(&j, side);
                let mut rows = vec![];
                for (i, t) in [(1, 0.15), (1, 0.4), (1, 0.65), (1, 0.9), (2, 0.1), (2, 0.35)] {
                    let (at, axes) = &pose[&format!("fin_{i}_{s}")];
                    let turn = |v: V3| [0, 1, 2].map(|k| (0..3).map(|a| axes[a][k] * v[a]).sum::<f64>());
                    let [front, out] = frames[i].map(turn);
                    let from = add(*at, turn(scale(sub(j[i + 1], j[i]), t)));
                    let r = |w: V3, k: f64| m.reach(&posed, from, scale(w, k));
                    rows.push((r(front, 1.0) + r(front, -1.0), r(out, 1.0) + r(out, -1.0)));
                }
                println!("{when}, lod {lod} {s}: {rows:.3?}");
                for (wide, thick) in &rows { assert!(*wide > 2.0 * thick && *thick > 0.03, "{when}, lod {lod} {s}: {rows:?}"); }
                for w in rows.windows(2) { assert!(w[1].0 < w[0].0 + 0.025 && w[1].0 > w[0].0 - 0.05, "{when}, lod {lod} {s}: {rows:?}"); }
            }
        }
    }
}

/// On fine clay, a ridge between two close sections is built, and a limb that ends in a point
/// tapers to it at every level, down a leg and out along a fin that isn't in one plane.
#[test]
fn a_ridge_and_a_point_reach_the_file() {
    let mut leg = haunch();
    leg["clay"] = json!({"voxel": 0.009, "smoothing": 1, "weightFalloff": 0.012});
    leg["limbs"][0]["radii"][3] = json!(0.0);
    leg["limbs"][0]["sections"] = json!([{"at": 1.40, "front": 0.055}, {"at": 1.503, "front": 0.10}, {"at": 1.61, "front": 0.05}]);
    let mut fin = paddle();
    fin["limbs"][0]["segments"] = json!([[0.13, -0.04, -0.05], [0.12, 0.08, -0.12], [0.08, -0.1, 0.06]]);
    fin["limbs"][0]["radii"][3] = json!(0.0);
    fin["limbs"][0]["sections"].as_array_mut().unwrap().pop();
    leg["motion"]=json!({"include":[]});
    fin["motion"]=json!({"include":[]});
    for (name, r, bone, end, ridge) in [("ridge", leg, "hind_2", "hind_end", true), ("point", fin, "fin_2", "fin_end", false)] {
        let m = made(name, &r);
        for (lod, mesh) in m.skin.meshes.iter().enumerate() { for (s, side) in [("L", 1.0), ("R", -1.0)] {
            assert!(mesh.positions.iter().flatten().all(|x| x.is_finite()));
            let (a, b) = (m.bone(&format!("{bone}_{s}")), m.bone(&format!("{end}_{s}")));
            let w = ways(norm(sub(b, a)), side)[1];
            let [near, far] = [0.2, 0.5].map(|t| m.reach(mesh, lerp3(a, b, t), w));
            assert!(far < 0.75 * near && far > 0.0, "{name} lod {lod} {s}: {near} {far}");
            if ridge {
                let j = [m.bone(&format!("hind_0_{s}")), m.bone(&format!("hind_1_{s}")), a];
                let front = ways_along(&j, side)[1][0];
                let d = [0.35, 0.503, 0.68].map(|t| m.reach(mesh, lerp3(j[1], j[2], t), front));
                println!("lod {lod} {s}: {d:.3?}");
                assert!(d[1] > 0.085 && d[0] < 0.07 && d[2] < 0.065, "lod {lod} {s}: {d:?}");
            }
        } }
    }
}

#[test]
fn a_wrong_section_names_its_path() {
    let dir = scratch("sections-wrong");
    let file = dir.join("r.json");
    for (at, field, v) in [("/limbs/0/sections/1/at", "at", json!(-0.8)), ("/limbs/0/sections/1/back", "back", json!("far")), ("/limbs/0/sections/1/top", "top", json!(0.1))] {
        let mut r = haunch();
        r["limbs"][0]["sections"][1][field] = v.clone();
        std::fs::write(&file, r.to_string()).unwrap();
        let e=cli(&["describe",file.to_str().unwrap()]).unwrap_err();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.path,at);assert!(matches!(d.code,"recipe.invalidField"|"recipe.unknownField"));assert!(d.received.is_some());assert!(d.allowed.is_object());
    }
}
