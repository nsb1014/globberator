//! A leg seated well in a trunk: the surface swells over it, and swinging it keeps the shoulder
//! whole. Read from the exported file, against the same leg stuck on the outside.
mod common;
use common::{cli, scratch, LodMesh, Skinned};
use gb_core::math::*;
use serde_json::{json, Value};

fn body(depth: f64, radii: Value) -> Value {
    let mut r = common::blank(&[[0.6, -0.45, 0.16, 0.18], [0.6, -0.1, 0.18, 0.21], [0.61, 0.25, 0.17, 0.2], [0.66, 0.55, 0.1, 0.12]], &["pelvis", "belly", "ribs", "head"]);
    r["clay"] = json!({"voxel": 0.012, "smoothing": 3, "weightFalloff": 0.03});
    r["limbs"] = json!([common::limb("fore", "leg", json!(["r2", "r3", 0.1]), -10.0, depth, json!([[0.05, -0.2, -0.06], [0, -0.2, 0.07], [0, -0.15, 0.03]]), radii)]);
    // This comparison was explicitly authored over a standing pose,
    // then swung 30° relative to it. Restore the same finite support-body
    // and leg articulation used by the matched standing sitter fixture.
    let standing=common::sitter();
    r["rig"]["constraints"]=standing["rig"]["constraints"].clone();
    r["limbs"][0]["articulation"]=standing["limbs"][1]["articulation"].clone();
    let swing = |a: f64| json!([[0, 0, 0, 0], [1, a, 0, 0], [2, 0, 0, 0]]);
    common::clip(&mut r, json!({"bone:fore_0_L.rotation": swing(-30.0), "bone:fore_0_R.rotation": swing(-30.0)}));
    r
}
fn seated() -> Value { body(0.5, json!([0.1, 0.07, 0.045, 0.035])) }

fn volume(p: &[V3], m: &LodMesh) -> f64 { m.triangles.iter().map(|t| dot(p[t[0]], cross(p[t[1]], p[t[2]]))).sum::<f64>() / 6.0 }

/// How far out the skin reaches at the height of the shoulder, on one side, between two places
/// along the body.
fn reach(m: &LodMesh, hip: V3, side: f64, z: [f64; 2]) -> f64 {
    m.positions.iter().filter(|p| (p[1] - hip[1]).abs() < 0.05 && (z[0]..z[1]).contains(&(p[2] - hip[2]))).map(|p| side * p[0]).fold(0.0, f64::max)
}

#[test]
fn a_seated_shoulder_swells_from_the_ribs_and_swings_whole() {
    let made = |name: &str, r: &Value| {
        let dir = scratch(&format!("shoulder-{name}"));
        std::fs::write(dir.join("r.json"), r.to_string()).unwrap();
        cli(&["build", dir.join("r.json").to_str().unwrap(), "--name", "c", "--out", dir.to_str().unwrap(), "--lods", "14000,6000,2500"]).unwrap();
        dir.join("c.glb")
    };
    let hip = |s: &Skinned, side: &str| s.binds[s.joints.iter().position(|j| *j == format!("fore_0_{side}")).unwrap()];
    let ratio = |s: &Skinned, m: &LodMesh, side: (&str, f64)| {
        let h = hip(s, side.0);
        reach(m, h, side.1, [-0.03, 0.09]) / reach(m, h, side.1, [-0.2, -0.12])
    };
    let sides = [("L", 1.0), ("R", -1.0)];
    let (file, stuck) = (made("seated", &seated()), common::glb_skinned(&made("stuck", &body(0.95, json!([0.06, 0.05, 0.045, 0.035])))));
    let (skin, pose) = (common::glb_skinned(&file), common::glb_world_at(&file, Some("press"), 1.0));
    let start = common::glb_world_at(&file, Some("press"), 0.0);
    assert_eq!(skin.meshes.len(), 3);
    for (lod, (m, out)) in skin.meshes.iter().zip(&stuck.meshes).enumerate() {
        // The clip plays on the standing pose, which is a little lower. Take that off.
        let down = sub(pose["pelvis"].0, skin.binds[skin.joints.iter().position(|j| j == "pelvis").unwrap()]);
        let posed: Vec<V3> = (0..m.positions.len()).map(|v| sub(skin.posed(m, v, &pose), down)).collect();
        let kept = volume(&posed, m) / volume(&m.positions, m);
        println!("lod {lod}: volume {kept:.3}");
        assert!((kept - 1.0).abs() < 0.03, "lod {lod}: the swing left {kept} of the volume");
        for side in sides {
            let (good, bad) = (ratio(&skin, m, side), ratio(&stuck, out, side));
            println!("lod {lod} {}: {good:.3}, stuck on {bad:.3}", side.0);
            assert!((0.95..1.13).contains(&good) && bad > 1.2, "lod {lod} {}: {good} {bad}", side.0);
            // The outside of the upper leg goes with the bone, which carries it 0.06 or more, and the belly behind stays put.
            let h = hip(&skin, side.0);
            let bone = format!("fore_0_{}", side.0);
            let (from, (at, axes)) = (&start[&bone].1, &pose[&bone]);
            // The angle between the two: the trace of one's inverse times the other is 1 + 2 cos.
            let swung = ((0..3).map(|k| dot(from[k], axes[k])).sum::<f64>() * 0.5 - 0.5).acos().to_degrees();
            assert!((swung - 30.0).abs() < 0.5, "{bone} swung {swung}");
            let turned = |p: V3| { let d = sub(p, h); sub((0..3).fold(*at, |q, k| add(q, scale(axes[k], d[k]))), down) };
            let (mut seen, mut worst) = ([0; 2], 0.0f64);
            for ((p, q), on) in m.positions.iter().zip(&posed).zip(&m.regions) {
                if *on == format!("fore_{}", side.0) && side.1 * (p[0] - h[0]) > 0.03 && (0.12..0.18).contains(&(h[1] - p[1])) { seen[0] += 1; worst = worst.max(len(sub(*q, turned(*p)))); assert!(worst < 0.03, "lod {lod} {}: {p:?} went to {q:?}", side.0); }
                if p[2] - h[2] < -0.3 { seen[1] += 1; assert!(len(sub(*q, *p)) < 0.002, "lod {lod} {}: {p:?} went to {q:?}", side.0); }
            }
            println!("lod {lod} {}: {seen:?} worst {worst:.4}", side.0);
            assert!(seen.iter().all(|n| *n > 5), "{seen:?}");
        }
    }
    // Bent every way it can go, neither shoulder loses or folds enough to be warned about.
    let opts = gb_tools::BuildOptions { anim: false, texture: 256, ao_rays: 4, ..Default::default() };
    let built = gb_tools::build_asset(&gb_core::Recipe::from_value(seated()).unwrap(), &opts).unwrap();
    for bone in ["fore_0_L", "fore_0_R"] {
        let row = built.report["rom"]["joints"].as_array().unwrap().iter().find(|j| j["bone"] == bone).unwrap().clone();
        assert!(row["worst"]["loss"].as_f64().unwrap().abs() < gb_tools::gates::ROM_WARN_VOLUME, "{row}");
        assert!(row["worstFold"]["share"].as_f64().unwrap() < gb_tools::gates::ROM_WARN_FOLD, "{row}");
    }
}
