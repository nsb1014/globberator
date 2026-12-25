//! `motion swing`, read from the exported file.
mod common;
#[path = "common/bodies.rs"]
mod bodies;
use common::{build, cli, glb_clip_times, glb_world_at, scratch, write_json};
use gb_core::math::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn swing(dir: &Path, r: &Value, more: &[&str]) -> anyhow::Result<Value> {
    let path = dir.join("r.json");
    write_json(&path, r);
    let out = dir.join("out");
    let mut all = vec!["motion", "swing", path.to_str().unwrap(), "--out", out.to_str().unwrap(), "--voxel", "0.016"];
    all.extend(more);
    let before = std::fs::read(&path)?;
    let v = cli(&all)?;
    assert_eq!(std::fs::read(&path)?, before, "the recipe it was given is changed");
    Ok(v)
}
/// The file made from what it wrote.
fn made(dir: &Path) -> PathBuf { build(&dir.join("out/recipe.json"), &dir.join("glb")) }
fn world(glb: &Path, clip: &str, t: f64) -> std::collections::BTreeMap<String, (Quat, V3)> { glb_world_at(glb, Some(clip), t).into_iter().map(|(k, w)| (k, (quat(w.1), w.0))).collect() }
fn quat(m: [[f64; 3]; 3]) -> Quat {
    // From the turned axes, by the largest of the four.
    let (a, b, c) = (m[0].map(|x| x / len(m[0])), m[1].map(|x| x / len(m[1])), m[2].map(|x| x / len(m[2])));
    let four = [1.0 + a[0] - b[1] - c[2], 1.0 - a[0] + b[1] - c[2], 1.0 - a[0] - b[1] + c[2], 1.0 + a[0] + b[1] + c[2]];
    let k = (0..4).max_by(|&x, &y| four[x].total_cmp(&four[y])).unwrap();
    quat_normalize(match k { 0 => [four[0], a[1] + b[0], c[0] + a[2], b[2] - c[1]], 1 => [a[1] + b[0], four[1], b[2] + c[1], c[0] - a[2]], 2 => [c[0] + a[2], b[2] + c[1], four[2], a[1] - b[0]], _ => [b[2] - c[1], c[0] - a[2], a[1] - b[0], four[3]] })
}
/// A bone's turn in its parent, at each key.
fn turns(glb: &Path, clip: &str, bone: &str, parent: &str) -> Vec<Quat> { glb_clip_times(glb, clip).iter().map(|t| { let w = world(glb, clip, *t); quat_mul(quat_conj(w[parent].0), w[bone].0) }).collect() }
fn apart(a: &[Quat], b: &[Quat]) -> f64 { assert_eq!(a.len(), b.len()); a.iter().zip(b).map(|(a, b)| 2.0 * a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>().abs().min(1.0).acos()).fold(0.0, f64::max).to_degrees() }

const LONG: f64 = 0.3;
/// A plain trunk with a rod that hangs beside it, and a clip that jerks the body along it and stops.
fn rod(units: f64) -> Value {
    let mut r = gb_tools::ops::new_recipe("rod", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.02);
    r["scale"] = json!({"metersPerUnit": units});
    r["parts"] = json!([{"uid": "rod", "part": "prims", "orient": "native", "mirror": false, "mount": {"bind": ["r0", "r1", 0.5], "theta": -90}, "params": {"chain": [[0, -0.1, 0], [0, -0.1 - LONG, 0]],
        "shapes": [{"type": "cone", "a": [0, -0.1, 0], "b": [0, -0.1 - LONG, 0], "r": [0.03, 0.03]}]}}]);
    r["motion"] = json!({"include": ["jerk"], "clips": {"jerk": {"length": 6, "ground": false, "tracks": {"bone:pelvis.translation": [[0, 0, 0, 0], [0.2, 0, 0, 0.02], [6, 0, 0, 0.02]]}}}});
    r
}

/// Limp, it swings as often as a rod of its length does under gravity, at the size the recipe gives it.
#[test]
fn a_hanging_rod_swings_at_the_pace_of_its_length_in_the_file() {
    for units in [0.5, 2.0] {
        let dir = scratch(&format!("swing-rod-{units}"));
        let v = swing(&dir, &rod(units), &["--clip", "jerk", "--part", "rod", "--limp", "--damping", "0.02"]).unwrap();
        assert_eq!(v["changed"], true, "{v}");
        let glb = made(&dir);
        let q = turns(&glb, "jerk", "rod", "pelvis");
        let times = glb_clip_times(&glb, "jerk");
        // About the axis across the jerk.
        let a: Vec<(f64, f64)> = times.iter().zip(&q).filter(|(t, _)| **t > 0.4).map(|(t, q)| (*t, 2.0 * q[0].atan2(q[3]))).collect();
        assert!(a.iter().map(|x| x.1.abs()).fold(0.0, f64::max) > 0.01, "{a:?}");
        let up: Vec<f64> = a.windows(2).filter(|w| w[0].1 < 0.0 && w[1].1 >= 0.0).map(|w| w[0].0 - w[0].1 * (w[1].0 - w[0].0) / (w[1].1 - w[0].1)).collect();
        let took = (up[up.len() - 1] - up[0]) / (up.len() - 1) as f64;
        // A round rod about its end: its inertia over its weight's lever.
        let want = std::f64::consts::TAU * ((LONG * LONG / 3.0 + 0.03 * 0.03 / 4.0) / (LONG / 2.0) * units / 9.81).sqrt();
        assert!((took / want - 1.0).abs() < 0.04, "{units}: {took} s and not {want} s");
    }
}

/// The spring that a tail has by default isn't in it twice: with it or without, the file is the same. Nothing else moves,
/// a loop closes, and a second run takes the place of the first.
#[test]
fn it_replaces_the_spring_and_leaves_the_rest_alone() {
    let mut r = bodies::walker("swing");
    r["motion"] = json!({"include": ["walk", "idle"]});
    let with = scratch("swing-with");
    let v = swing(&with, &r, &["--clip", "walk", "--part", "tail"]).unwrap();
    assert_eq!(v["insteadOf"], json!(["tail"]), "{v}");
    let (a, was) = (made(&with), build(&with.join("r.json"), &with.join("was")));
    let mut bare = r.clone();
    for l in bare["limbs"].as_array_mut().unwrap() { if l["uid"] == "tail" { l["dynamics"] = json!(false); } }
    let without = scratch("swing-without");
    assert!(swing(&without, &bare, &["--clip", "walk", "--part", "tail"]).unwrap().get("insteadOf").is_none());
    let b = made(&without);
    let mut moved = 0.0f64;
    for (k, bone) in ["tail_0", "tail_1", "tail_2"].iter().enumerate() {
        let on = if k == 0 { "pelvis" } else { ["tail_0", "tail_1"][k - 1] };
        let (x, y, old) = (turns(&a, "walk", bone, on), turns(&b, "walk", bone, on), turns(&was, "walk", bone, on));
        assert!(apart(&x, &y) < 0.25, "{bone}: {}", apart(&x, &y));
        assert!(apart(&x[..1], &x[x.len() - 1..]) < 0.01, "{bone} doesn't close");
        moved = moved.max(apart(&x, &old));
    }
    assert!(moved > 2.0, "{moved}");
    for clip in ["walk", "idle"] {
        for t in glb_clip_times(&was, clip) {
            let (x, y) = (world(&was, clip, t), world(&a, clip, t));
            for (n, (q, p)) in &x { if clip == "idle" || !n.contains("tail") { assert!(len(sub(*p, y[n].1)) < 1e-6 && apart(&[*q], &[y[n].0]) < 1e-3, "{clip} {n}"); } }
        }
    }
    let first = common::read_json(&with.join("out/recipe.json"));
    swing(&with, &first, &["--clip", "walk", "--part", "tail"]).unwrap();
    assert_eq!(common::read_json(&with.join("out/recipe.json")), first);
}

/// A leg that hangs keeps to the limits the recipe gives its knee, and only bends there.
#[test]
fn a_limp_leg_keeps_to_its_limits() {
    let mut r = bodies::walker("swing-leg");
    r["motion"] = json!({"include": ["idle"], "clips": {"tip": {"length": 3, "ground": false, "tracks": {"bone:pelvis.rotation": [[0, 0, 0, 0], [1, 70, 0, 0], [3, 70, 0, 0]]}}}});
    r["motion"]["include"] = json!(["tip"]);
    let bend = |r: &Value, name: &str| {
        let dir = scratch(name);
        swing(&dir, r, &["--clip", "tip", "--part", "hind", "--limp", "--damping", "0.6"]).unwrap();
        let glb = made(&dir);
        glb_clip_times(&glb, "tip").iter().map(|t| {
            let w = world(&glb, "tip", *t);
            let (u, l) = (sub(w["hind_lower_L"].1, w["hind_upper_L"].1), sub(w["hind_pastern_L"].1, w["hind_lower_L"].1));
            // Off its own plane, too.
            let q = quat_mul(quat_conj(w["hind_upper_L"].0), w["hind_lower_L"].0);
            ((dot(norm(u), norm(l))).clamp(-1.0, 1.0).acos().to_degrees(), q)
        }).collect::<Vec<_>>()
    };
    let free = bend(&r, "swing-leg-free");
    let span = |v: &[(f64, Quat)]| v.iter().fold((180.0f64, 0.0f64), |m, x| (m.0.min(x.0), m.1.max(x.0)));
    let (lo, hi) = span(&free);
    // Its turns are all about one axis.
    let axes: Vec<V3> = free.iter().map(|x| [x.1[0], x.1[1], x.1[2]]).filter(|v| len(*v) > 0.05).map(norm).collect();
    assert!(axes.len() > 10 && axes.iter().all(|a| dot(*a, axes[0]).abs() > 0.999), "{axes:?}");
    r["limbs"][1]["bendLimits"] = json!([[-20, 20], [-20, 20]]);
    assert!(lo < 20.0, "{lo} {hi}");
    // Told to keep some bend, it does.
    r["limbs"][1]["bendLimits"] = json!([[40, 80], [-80, -20]]);
    let (lo, hi) = span(&bend(&r, "swing-leg-held"));
    println!("free limits {lo} {hi}");
    assert!((39.5..45.0).contains(&lo) && hi < 80.5, "{lo} {hi}");
}

#[test]
fn it_says_what_it_cannot_swing() {
    let mut r = bodies::walker("swing-no");
    r["motion"] = json!({"include": ["walk"]});
    let dir = scratch("swing-no");
    let no = |more: &[&str]| format!("{:#}", swing(&dir, &r, more).unwrap_err());
    for (more, says) in [
        (vec!["--clip", "walk", "--part", "trunk"], "nothing is called \"trunk\""),
        (vec!["--clip", "walk", "--part", "root"], "carries the whole creature"),
        (vec!["--clip", "fly", "--part", "tail"], "fly"),
        (vec!["--clip", "walk", "--part", "tail_0,tail_2"], "tail_1 is between"),
        (vec!["--clip", "walk", "--part", "tail", "--limp", "--freq", "2"], "no --freq"),
        (vec!["--clip", "walk", "--part", "tail", "--freq", "0"], "--limp"),
        (vec!["--clip", "walk", "--part", "tail", "--damping", "0"], "0.02 to 5"),
        (vec!["--clip", "walk"], "--part"),
    ] { let e = no(&more); assert!(e.contains(says), "{more:?}: {e}"); }
    let e = format!("{:#}", cli(&["motion", "swing", "a.glb", "--clip", "walk", "--part", "tail"]).unwrap_err());
    assert!(e.contains("exported file"), "{e}");
}

/// The skin goes with the bones at every detail level, each side as the other, and the report's word on the ground is what
/// the file shows.
#[test]
fn both_sides_swing_at_every_detail_level_and_the_ground_is_told() {
    let mut r = bodies::walker("swing-sides");
    r["motion"] = json!({"include": ["hang"], "clips": {"hang": {"length": 2, "loop": false, "tracks": {"bone:pelvis.rotation": [[0, 0, 0, 0], [0.6, -25, 0, 0], [2, -25, 0, 0]]}}}});
    let dir = scratch("swing-sides");
    let v = swing(&dir, &r, &["--clip", "hang", "--part", "fore", "--limp", "--damping", "0.4"]).unwrap();
    let read = |p: PathBuf| gb_core::Recipe::load(&p).unwrap();
    let make = |p: PathBuf| gb_render::scene::GlbAsset::load(&gb_tools::build_asset(&read(p), &gb_tools::BuildOptions { voxel: Some(0.016), texture: 64, ao_rays: 1, ..Default::default() }).unwrap().glb).unwrap();
    let (a, was) = (make(dir.join("out/recipe.json")), make(dir.join("r.json")));
    let skin = |g: &gb_render::scene::GlbAsset, lod: usize, clip: Option<&str>, t: f64| -> Vec<V3> { g.scene(lod, clip, t, false).unwrap().meshes[0].positions.chunks_exact(3).map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]).collect() };
    let mut all = vec![];
    for lod in 0..3 {
        let (x, y, rest) = (skin(&a, lod, Some("hang"), 1.6), skin(&was, lod, Some("hang"), 1.6), skin(&a, lod, None, 0.0));
        // How far the feet of each side go, on the mean: the lowest skin at the front.
        let front = rest.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
        let far = [-1.0, 1.0].map(|side| {
            let own: Vec<V3> = (0..rest.len()).filter(|&i| rest[i][1] < 0.03 && rest[i][0] * side > 0.0 && rest[i][2] > front * 0.1).map(|i| sub(x[i], y[i])).collect();
            assert!(own.len() > 3, "lod {lod}: {}", own.len());
            scale(own.iter().fold([0.0; 3], |m, p| add(m, *p)), 1.0 / own.len() as f64)
        });
        assert!(len(far[0]) > 0.03, "lod {lod}: {far:?}");
        assert!((far[0][0] + far[1][0]).abs() < 0.01 && (far[0][1] - far[1][1]).abs() < 0.01 && (far[0][2] - far[1][2]).abs() < 0.01, "lod {lod}: {far:?}");
        all.push(far[0]);
    }
    assert!(all.iter().all(|f| len(sub(*f, all[0])) < 0.1 * len(all[0])), "{all:?}");
    let low = (0..=60).map(|k| skin(&a, 0, Some("hang"), k as f64 / 30.0).iter().map(|p| p[1]).fold(f64::MAX, f64::min)).fold(f64::MAX, f64::min);
    let said = v["belowGround"]["byM"].as_f64().unwrap_or(0.0);
    println!("free feet {all:?} low {low} said {said}");
    assert!((low.min(0.0) + said).abs() < 0.006, "{low} {}", v["belowGround"]);
}
