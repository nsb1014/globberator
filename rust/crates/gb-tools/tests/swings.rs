//! `motion swing`, read from the exported file.
mod common;
#[path = "common/bodies.rs"]
mod bodies;
use common::{build, cli, glb_clip_times, glb_world_at, scratch, seal, write_json};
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
    // The driver translates along Z; the hanging rod is an explicitly
    // mobile pendulum with a down axis, not a guessed unrestricted joint.
    r["rig"]["constraints"]["pelvis"]=json!({"translation":[[0,0],[0,0],[0,0.02]]});
    r["rig"]["constraints"]["rod"]=json!({"type":"swing","axis":[0,-1,0],"up":[0,0,1],"cone":150,"twist":[-30,30]});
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

/// A purely authored periodic carrier excitation: intentionally not a gait.
fn tail_excitation(period:f64) -> Value {
    let keys:Vec<_>=(0..=16).map(|i|{
        let u=i as f64/16.;
        let a=std::f64::consts::TAU*u;
        json!([u*period,0.07*a.sin(),0.018*(1.-a.cos()),0.025*a.sin()])
    }).collect();
    json!({"from":"rest","length":period,"loop":true,"ground":false,
        "tracks":{"bone:pelvis.translation":keys}})
}
fn opt_in_tail_spring(r:&mut Value) {
    let tail=r["limbs"].as_array_mut().unwrap().iter_mut().find(|l|l["uid"]=="tail").unwrap();
    tail["dynamics"]=json!({"freq":1.2,"damping":0.75,"inertia":0.6,"drag":1.0,"stiffen":1.0,"maxDeg":10.0,"gravity":0.0});
}
/// The spring explicitly chosen for a tail isn't applied twice: with or without it, the file is the same. Nothing else moves,
/// a loop closes, and a second run takes the place of the first.
#[test]
fn it_replaces_the_spring_and_leaves_the_rest_alone() {
    let mut r = bodies::walker("swing");
    r["motion"] = json!({"include":["walk","idle"],"clips":{"walk":tail_excitation(0.8),"idle":{"from":"rest","length":1,"loop":true,"ground":false,"tracks":{}}}});
    opt_in_tail_spring(&mut r);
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
    // This scientific control isolates flexion about the actual assembled
    // geometric bend plane. The mount is explicitly world-frame. Resolve
    // the known test spans once (same voxel as swing/build) and author the
    // signed axis, rather than assume rest geometry lies in the world X plane.
    let asset=gb_rig::assemble(&gb_core::Recipe::from_value(r.clone()).unwrap(),
        &gb_rig::AssembleOptions{voxel:Some(0.016),..Default::default()}).unwrap();
    assert_eq!(r["limbs"][1]["mount"]["frame"],"world");
    let at=|n:&str|asset.bones[asset.bone_index[n]].rest;
    let spans=[sub(at("hind_lower_L"),at("hind_upper_L")),
        sub(at("hind_pastern_L"),at("hind_lower_L")),
        sub(at("hind_paw_L"),at("hind_pastern_L"))];
    let axis=|k:usize|{
        let a=norm(cross(spans[k],spans[k+1]));
        assert!(len(a)>0.99&&a[0].abs()>0.1);
        if a[0]<0.{scale(a,-1.)}else{a}
    };
    let (lower_axis,pastern_axis)=(axis(0),axis(1));
    // Positive flexion at the lower link and negative at the pastern use
    // the same sign convention as the original scientific bound control.
    r["rig"]["constraints"]["pelvis"]=json!({"type":"hinge","axis":[1,0,0],"min":0,"max":70});
    r["limbs"][1]["articulation"].as_object_mut().unwrap().remove("each");
    // This scientific control isolates the two inner angular limits; hip
    // and paw are intentionally passive unrestricted ball joints.
    r["limbs"][1]["articulation"]["first"]=json!({"type":"free","forward":[0,-1,0],"up":[0,0,1]});
    r["limbs"][1]["articulation"]["last"]=json!({"type":"free","forward":[0,0,1],"up":[0,1,0]});
    r["limbs"][1]["articulation"]["joints"]=json!([
        {"bend":[0,160],"axis":lower_axis},{"bend":[-150,0],"axis":pastern_axis}]);
    r["motion"] = json!({"include": ["tip"], "clips": {"tip": {"length": 3, "ground": false, "tracks": {"bone:pelvis.rotation": [[0, 0, 0, 0], [1, 70, 0, 0], [3, 70, 0, 0]]}}}});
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
    assert!(lo < 20.0, "{lo} {hi}");
    // Told to keep some bend, it does, in the explicitly declared signed plane.
    r["limbs"][1]["articulation"]["joints"]=json!([
        {"bend":[40,80],"axis":lower_axis},{"bend":[-80,-20],"axis":pastern_axis}]);
    let (lo, hi) = span(&bend(&r, "swing-leg-held"));
    assert!((39.5..45.0).contains(&lo) && hi < 80.5, "{lo} {hi}");
}

#[test]
fn it_says_what_it_cannot_swing() {
    let mut r = bodies::walker("swing-no");
    r["motion"] = json!({"include":["walk"],"clips":{"walk":tail_excitation(0.8)}});
    let dir = scratch("swing-no");
    for (more,code,path,id,value) in [
        (vec!["--clip","walk","--part","trunk"],"swing.unknownSelection","--part","trunk",None),
        (vec!["--clip","walk","--part","root"],"swing.rootBone","--part","root",None),
        (vec!["--clip","fly","--part","tail"],"motion.unavailable","/motion/clips/fly","fly",None),
        (vec!["--clip","walk","--part","tail_0,tail_2"],"swing.disconnectedSelection","--part","tail_1",None),
        (vec!["--clip","walk","--part","tail","--limp","--freq","2"],"swing.limpFrequency","--freq","motion swing",Some(2.)),
        (vec!["--clip","walk","--part","tail","--freq","0"],"swing.frequencyRange","--freq","motion swing",Some(0.)),
        (vec!["--clip","walk","--part","tail","--damping","0"],"swing.dampingRange","--damping","motion swing",Some(0.)),
        (vec!["--clip","walk"],"swing.selection","--part/--held","motion swing",None),
    ]{
        let err=swing(&dir,&r,&more).unwrap_err();
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(||panic!("{more:?}: {err:#}"));
        assert_eq!((d.code,d.path.as_str(),d.id.as_str()),(code,path,id),"{more:?}: {err:#}");
        if let Some(value)=value{
            let numbers:Vec<_>=d.message.split_whitespace().filter_map(|word|word.trim_matches(|c:char|!c.is_ascii_digit()&&c!='.').parse::<f64>().ok()).collect();
            assert_eq!(numbers.first().copied(),Some(value),"{more:?}: {d:?}");
        }
        assert!(!dir.join("out/recipe.json").exists()&&!dir.join("out/report.json").exists(),"refused swing wrote output");
        assert_eq!(std::fs::read(dir.join("r.json")).unwrap(),(gb_tools::jsfmt::pretty(&r)+"\n").into_bytes());
    }
    let glb=dir.join("a.glb"); let out=dir.join("refused");
    let err=cli(&["motion","swing",glb.to_str().unwrap(),"--clip","walk","--part","tail","--out",out.to_str().unwrap()]).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("swing.inputKind",glb.to_str().unwrap()));
    assert!(!out.exists());
}

/// The skin goes with the bones at every detail level, each side as the other, and the report's word on the ground is what
/// the file shows.
#[test]
fn both_sides_swing_at_every_detail_level_and_the_ground_is_told() {
    let mut r = bodies::walker("swing-sides");
    r["motion"] = json!({"include": ["hang"], "clips": {"hang": {"length": 2, "loop": false, "ground":true, "tracks": {"bone:pelvis.rotation": [[0, 0, 0, 0], [0.6, -25, 0, 0], [2, -25, 0, 0]]}}}});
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
    let (time, low)=(0..=60).map(|k| {let t=k as f64/30.;(t,skin(&a,0,Some("hang"),t).iter().map(|p|p[1]).fold(f64::MAX,f64::min))}).min_by(|a,b|a.1.total_cmp(&b.1)).unwrap();
    assert_eq!(v["contact"]["status"],"notMeasured");
    let src=gb_tools::render::Source::Glb{glb:a,lod:0,textures:false,scenes:Default::default()};
    let args=gb_tools::render::RenderArgs{clip:Some("hang".into()),views:vec![],width:240,height:160,..Default::default()};
    let show=gb_tools::show::ShowArgs{mode:"floor".into(),time:Some(time),between:None};
    let picture=gb_tools::show::render_views(&src,&dir.join("floor"),&args,"",&show).unwrap();
    let depth=picture["show"]["measurement"]["deepest"].as_f64().unwrap();
    assert!((low.min(0.)+depth).abs()<0.006,"{low} {picture}");
}

/// A trunk with a rod on a joint that may lean 20 degrees and twist 10, held 12 degrees off its middle and shaken round and round.
fn coned() -> Value {
    let mut r = rod(1.0);
    r["parts"] = json!([]);
    r["rig"]["constraints"].as_object_mut().unwrap().remove("rod");
    r["rig"]["constraints"]["pelvis"]=json!({"translation":[[-0.35,0.35],[0,0],[-0.35,0.35]]});
    r["skeleton"] = json!({"joints": [
        {"id": "ball", "parent": "pelvis", "at": [0, -0.35, 0.5], "radius": 0.035, "constraint": {"type": "swing", "axis": [0, -1, 0], "up":[0,0,1], "cone": 20, "twist": [-10, 10]}},
        {"id": "ball_end", "parent": "ball", "at": [0, -0.25, 0.03], "radius": 0.03}]});
    let round: Vec<Value> = (0..=24).map(|k| { let a = std::f64::consts::TAU * k as f64 / 24.0; json!([k as f64 / 24.0, 0.35 * a.sin(), 0, 0.35 * a.cos()]) }).collect();
    r["motion"] = json!({"include": ["jerk"], "clips": {"jerk": {"length": 1, "loop": true, "ground": false, "tracks": {"bone:pelvis.translation": round, "bone:ball.rotation": [[0, 12, 0, 0], [1, 12, 0, 0]]}}}});
    r
}
/// The lean of the axis and the twist about it, worked out from where the axis and a line across it go.
fn lean_of(q: Quat) -> (f64, f64) {
    let down = quat_rotate(q, [0.0, -1.0, 0.0]);
    let off = (-down[1]).clamp(-1.0, 1.0).acos();
    // Straighten it the shortest way, and see how far round it still is.
    let back = quat_from_unit_vectors(down, [0.0, -1.0, 0.0]);
    let x = quat_rotate(back, quat_rotate(q, [1.0, 0.0, 0.0]));
    (off.to_degrees(), x[2].atan2(x[0]).abs().to_degrees())
}

/// A cone is a cone in the file: between two axes too, at each key and between them. So is the most it may leave the clip.
#[test]
fn a_ball_joint_stays_in_its_cone_in_the_file() {
    let r = coned();
    let look = |glb: &Path| -> Vec<Quat> {
        let t = glb_clip_times(glb, "jerk");
        (0..2 * t.len() - 1).map(|k| if k % 2 == 0 { t[k / 2] } else { 0.5 * (t[k / 2] + t[k / 2 + 1]) }).map(|t| { let w = world(glb, "jerk", t); quat_mul(quat_conj(w["pelvis"].0), w["ball"].0) }).collect()
    };
    let max = |a: &mut dyn Iterator<Item = f64>| a.fold(0.0, f64::max);
    let mut wide = r.clone();
    // The comparison is an explicitly free ball, not undeclared motion.
    wide["skeleton"]["joints"][0]["constraint"]=json!({"type":"free","forward":[0,-1,0],"up":[0,0,1]});
    let dir = scratch("swing-cone-free");
    swing(&dir, &wide, &["--clip", "jerk", "--part", "ball", "--freq", "1.5", "--damping", "0.2", "--most", "90"]).unwrap();
    let free = look(&made(&dir));
    assert!(max(&mut free.iter().map(|q| lean_of(*q).0)) > 30.0);
    let dir = scratch("swing-cone");
    let v = swing(&dir, &r, &["--clip", "jerk", "--part", "ball", "--freq", "1.5", "--damping", "0.2", "--most", "90"]).unwrap();
    let q = look(&made(&dir));
    let (off, twist) = (max(&mut q.iter().map(|q| lean_of(*q).0)), max(&mut q.iter().map(|q| lean_of(*q).1)));
    assert!((19.0..20.3).contains(&off) && twist < 10.3, "{off} {twist}");
    assert!(v["pieces"][0]["atLimit"].as_f64().unwrap() > 0.1 && v["saved"]["pastLimitDeg"].as_f64().unwrap() < 0.3, "{v}");
    // The whole of its turn from the clip's own, in any direction.
    let dir = scratch("swing-most");
    swing(&dir, &wide, &["--clip", "jerk", "--part", "ball", "--freq", "1.5", "--damping", "0.2", "--most", "15"]).unwrap();
    let held = quat_axis_angle([1.0, 0.0, 0.0], 12f64.to_radians());
    let far = max(&mut look(&made(&dir)).iter().map(|q| apart(&[held], &[*q])));
    assert!((14.5..15.3).contains(&far), "{far}");
}

/// The end of a tail that swings on a spring rides on that spring, and not on the clip without it.
#[test]
fn the_end_of_a_springy_tail_rides_on_what_is_left_of_it() {
    let mut r = bodies::walker("swing-end");
    r["motion"] = json!({"include":["walk"],"clips":{"walk":tail_excitation(0.8)}});
    opt_in_tail_spring(&mut r);
    let tail = ["pelvis", "tail_0", "tail_1", "tail_2"];
    let ask = ["--clip", "walk", "--part", "tail_2", "--freq", "4"];
    let dir = scratch("swing-end");
    swing(&dir, &r, &ask).unwrap();
    let (a, was) = (made(&dir), build(&dir.join("r.json"), &dir.join("was")));
    for k in 1..3 { assert!(apart(&turns(&a, "walk", tail[k], tail[k - 1]), &turns(&was, "walk", tail[k], tail[k - 1])) < 0.01, "{}", tail[k]); }
    // The same tail with no spring, and with what the spring did written down as keys.
    let mut bare = r.clone();
    for l in bare["limbs"].as_array_mut().unwrap() { if l["uid"] == "tail" { l["dynamics"] = json!(false); } }
    let plain = scratch("swing-end-plain");
    write_json(&plain.join("r.json"), &bare);
    let stiff = build(&plain.join("r.json"), &plain.join("glb"));
    let times = glb_clip_times(&was, "walk");
    let mut keys = serde_json::Map::new();
    for k in 1..3 {
        let (on, off) = (turns(&was, "walk", tail[k], tail[k - 1]), turns(&stiff, "walk", tail[k], tail[k - 1]));
        let mut rows: Vec<[f64; 4]> = on.iter().zip(&off).zip(&times).map(|((a, b), t)| {
            let q = quat_mul(*a, quat_conj(*b));
            let q = if q[3] < 0.0 { q.map(|x| -x) } else { q };
            let v = scale([q[0], q[1], q[2]], 2.0).map(f64::to_degrees);
            [*t, v[0], v[1], v[2]]
        }).collect();
        let first = rows[0];
        let last = rows.len() - 1;
        rows[last] = [times[last], first[1], first[2], first[3]];
        keys.insert(tail[k].into(), json!(rows));
    }
    let mut written = bare.clone();
    written["motion"]["corrections"] = json!([{"id": "spring", "clip": "walk", "bones": keys}]);
    let (one, two) = (scratch("swing-end-written"), scratch("swing-end-stiff"));
    swing(&one, &written, &ask).unwrap();
    swing(&two, &bare, &ask).unwrap();
    let end = |glb: &Path| turns(glb, "walk", "tail_2", "tail_1");
    let (it, same, other) = (end(&a), end(&made(&one)), end(&made(&two)));
    assert!(apart(&it, &same) < 1.0 && apart(&it, &other) > 4.0, "{} {}", apart(&it, &same), apart(&it, &other));
}

/// It is thrown the same whether the body moves or the joint moves on the body. A joint that slides between two pieces is refused.
#[test]
fn a_joint_that_is_moved_carries_it_and_one_between_two_pieces_is_refused() {
    let ask = ["--clip", "jerk", "--part", "rod", "--limp"];
    let (r, dir) = (rod(1.0), scratch("swing-moved"));
    swing(&dir, &r, &ask).unwrap();
    let a = turns(&made(&dir), "jerk", "rod", "pelvis");
    let mut own = r.clone();
    let tracks = own["motion"]["clips"]["jerk"]["tracks"].as_object_mut().unwrap();
    let t = tracks.remove("bone:pelvis.translation").unwrap();
    tracks.insert("bone:rod.translation".into(), t);
    // The same .02u stroke is expressed in the part's mounted frame.
    // Its rotated components each lie within that finite length.
    own["rig"]["constraints"]["rod"]["translation"]=json!([[-0.02,0.02],[-0.02,0.02],[-0.02,0.02]]);
    let dir = scratch("swing-moved-own");
    swing(&dir, &own, &ask).unwrap();
    let b = turns(&made(&dir), "jerk", "rod", "pelvis");
    // A track of a part's own bone goes along its mount, which isn't quite the scene's way. How far it swings is the same.
    let far = |q: &[Quat]| q.iter().map(|q| apart(&[QID], &[*q])).collect::<Vec<_>>();
    let off = far(&a).iter().zip(far(&b)).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
    assert!(off < 0.15 && apart(&a, &vec![QID; a.len()]) > 1.0, "{off}");
    let mut r = coned();
    r["skeleton"]["joints"].as_array_mut().unwrap().push(json!({"id": "ball_tip", "parent": "ball_end", "at": [0, -0.1, 0], "radius": 0.02}));
    r["rig"]["constraints"]["ball_end"]=json!({"translation":[[0,0],[-0.05,0],[0,0]],
        "type":"swing","axis":[0,-1,0],"up":[0,0,1],"cone":90,"twist":[-30,30]});
    r["motion"]["clips"]["jerk"]["tracks"]["bone:ball_end.translation"] = json!([[0, 0, 0, 0], [0.5, 0, -0.05, 0], [1, 0, 0, 0]]);
    let dir=scratch("swing-slid");
    let e=swing(&dir,&r,&["--clip","jerk","--part","ball,ball_end"]).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("swing.translationResidual","/motion/clips/jerk"));
    let got=d.received.as_ref().unwrap();
    assert_eq!(got["bone"],"ball_end");assert_eq!(got["parent"],"ball");
    assert!(got["residualM"].as_f64().unwrap()>d.allowed["residualM"]["maximum"].as_f64().unwrap());
}

/// A root that glides over the body throws the limb by that alone, on both sides.
#[test]
fn a_root_that_glides_is_where_the_file_has_it() {
    let mut r = seal();
    // This control is thrown solely by the authored carrier glide.
    // Independent fin joints may swing; the native carrier itself is
    // still exclusively driven by its validated surface coordinates.
    r["motion"]["clips"]["press"]["from"]=json!("rest");
    r["limbs"][0]["articulation"]["joints"]=json!([
        {"type":"swing","axis":[1,0,-0.5],"up":[0,1,0],"cone":90,"twist":[-30,30]},
        {"type":"swing","axis":[1,0,-1],"up":[0,1,0],"cone":90,"twist":[-30,30]}]);
    r["rig"]["glides"] = json!({"girdle": {"bone": "fin_0", "pair": true, "along": {"way": [0, 1, 0], "range": [-0.1, 0.1]}}});
    r["motion"]["clips"]["press"]["tracks"] = json!({"bone:fin_0_L.glide": [[0, 0], [0.5, 0.08], [1.5, -0.08], [2, 0]], "bone:fin_0_R.glide": [[0, 0], [0.5, 0.08], [1.5, -0.08], [2, 0]]});
    let dir = scratch("swing-glide");
    let v = swing(&dir, &r, &["--clip", "press", "--part", "fin", "--freq", "1.5"]).unwrap();
    assert!(v["body"]["withinDeg"].as_f64().unwrap() < 0.2 && v["body"]["withinM"].as_f64().unwrap() < 0.004, "{v}");
    let glb = made(&dir);
    // It does glide in the file.
    let at = |t: f64| { let w = world(&glb, "press", t); quat_rotate(quat_conj(w["chest"].0), sub(w["fin_0_L"].1, w["chest"].1)) };
    let moved = glb_clip_times(&glb, "press").iter().map(|t| len(sub(at(*t), at(0.0)))).fold(0.0, f64::max);
    assert!(moved > 0.05, "{moved}");
    let far = |bone: &str| v["pieces"].as_array().unwrap().iter().find(|p| p["bone"] == bone).unwrap()["mostDeg"].as_f64().unwrap();
    assert!(far("fin_0_L") > 1.0 && (far("fin_0_L") - far("fin_0_R")).abs() < 0.1 * far("fin_0_L"), "{v}");
}

/// Skin that can't be weighed is refused by name, and not left to weigh nothing. So is a loop that never settles.
#[test]
fn it_refuses_what_it_would_have_to_guess() {
    let mut r = rod(1.0);
    r["parts"][0]["params"]["shapes"].as_array_mut().unwrap().push(json!({"type": "mesh", "keep": true, "mesh": gb_parts::mesh_shape::MeshShape { verts: vec![[0.03, -0.2, 0.0], [0.13, -0.2, 0.0], [0.03, -0.3, 0.0]], tris: vec![[0, 1, 2]] }.to_json()}));
    let ask = ["--clip", "jerk", "--part", "rod", "--limp"];
    let e=swing(&scratch("swing-open"), &r, &ask).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str(),d.received.clone()),("swing.massRequired","--part",Some(json!("rod"))));
    assert_eq!(d.allowed["massKnown"],true);
    // Its mass can be given instead.
    r["physics"] = json!({"parts": [{"on": "rod", "mass": 0.4}]});
    assert_eq!(swing(&scratch("swing-open-given"), &r, &ask).unwrap()["pieces"][0]["kg"], 0.4);
    let mut r = bodies::walker("swing-never");
    r["motion"] = json!({"include":["walk"],"clips":{"walk":tail_excitation(1./1.76)}});
    let e=swing(&scratch("swing-never"),&r,&["--clip","walk","--part","tail","--freq","1.76","--damping","0.02"]).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("physics.unsettled","/drive/round"));
    let v=d.received.as_ref().unwrap();
    assert_eq!(v["contact"],false);
    assert!(v["rotationDegrees"].as_f64().unwrap()>d.allowed["x-noContactRotationDegrees"].as_f64().unwrap() || v["angularVelocityDegreesPerSecond"].as_f64().unwrap()>d.allowed["x-noContactAngularVelocityDegreesPerSecond"].as_f64().unwrap());
}

/// The ground is looked at only while the clip says it is on it. Where 0 is means nothing to what swims or flies.
#[test]
fn it_says_when_it_looked_at_the_ground() {
    let mut r = bodies::walker("swing-ground");
    // It is thrown down at once, and hangs on.
    let tip = json!({"bone:pelvis.rotation": [[0, 0, 0, 0], [0.4, -25, 0, 0], [3, -25, 0, 0]]});
    let mut run = |ground:Value, hits:bool| {
        r["motion"]=json!({"include":["hang"],"clips":{"hang":{"length":3,"loop":false,"ground":ground,"tracks":tip}}});
        let mut args=vec!["--clip","hang","--part","fore","--limp","--damping","0.6"];
        if hits {args.extend(["--hits","ground"]);}
        swing(&scratch("swing-ground"),&r,&args)
    };
    let whole=run(json!(true),true).unwrap();
    assert_eq!(whole["contact"]["status"],"selectedHits");
    let coverage=&whole["hits"]["groundCoverage"];
    assert!(coverage["sampleCount"].as_u64().unwrap()>0 && coverage["from"].as_f64().unwrap()<2.0,"{whole}");
    let some=run(json!([[2,3]]),true).unwrap();
    let coverage=&some["hits"]["groundCoverage"];
    assert_eq!(coverage["declaredGroundTimes"],json!([[2.0,3.0]]),"{some}");
    assert!(coverage["sampleCount"].as_u64().unwrap()>0 && coverage["from"].as_f64().unwrap()>=2.0 && coverage["to"].as_f64().unwrap()<=3.0,"{some}");
    for row in some["hits"]["skin"].as_array().into_iter().flatten().filter(|r|r["between"][1]=="ground") {
        assert!(row.get("time").is_none_or(|t|t.as_f64().unwrap()>=2.0),"{row}");
    }
    let free=run(json!(false),false).unwrap();
    assert_eq!(free["contact"]["status"],"notMeasured");
    assert!(free["hits"]["groundCoverage"].is_null());
    assert!(run(json!(false),true).is_err(),"explicit ground review requires selected grounded samples");
}

/// Round a bend, a limp tail hangs out from the turn as far as a plumb line would, to one side as to the other.
#[test]
fn a_turning_loop_throws_it_outwards() {
    let mut r = bodies::walker("swing-turn");
    declare_limp_tail(&mut r);
    // A traveling authored loop must close its orientation. Use a full
    // circular lap (rather than a net turn), matched to the straight clip
    // at the same speed, with a known 1 rad/s angular speed.
    let period=std::f64::consts::TAU;
    let speed=3.;
    let path=|turn:f64| {
        let keys:Vec<_>=(0..=180).map(|i|{
            let t=period*i as f64/180.;
            let a=t*turn;
            let (x,z)=if turn==0. {(0.,speed*t)}else{(speed/turn*(1.-a.cos()),speed/turn*a.sin())};
            let yaw=if i==180{360.*turn}else{a.to_degrees()};
            json!([t,x,0,z,yaw])
        }).collect();
        json!({"from":"rest","length":period,"loop":true,"ground":false,"rootMotion":keys})
    };
    r["motion"]=json!({"include":["run","run_turn_left","run_turn_right"],"clips":{
        "run":path(0.),"run_turn_left":path(1.),"run_turn_right":path(-1.)}});
    let weights = scratch("swing-turn-scale");
    write_json(&weights.join("r.json"), &r);
    let m = cli(&["rig", "mass", weights.join("r.json").to_str().unwrap()]).unwrap()["metersPerUnit"].as_f64().unwrap();
    // How far sideways the tail hangs for each unit down in the carrier
    // frame, versus the centripetal acceleration of the actual root path.
    let lean = |clip: &str| {
        let dir = scratch(&format!("swing-{clip}"));
        let v = swing(&dir, &r, &["--clip", clip, "--part", "tail", "--limp"]).unwrap();
        assert_eq!(v["body"]["goes"], "along the clip's own path");
        let glb = made(&dir);
        let hang = glb_clip_times(&glb, clip).iter().map(|t| { let w = world(&glb, clip, *t); quat_rotate(quat_conj(w["pelvis"].0),sub(w["tail_3"].1,w["tail_0"].1)) }).fold([0.0; 3], add);
        let file = std::fs::read_dir(dir.join("glb")).unwrap().map(|f| f.unwrap().path()).find(|p| p.to_string_lossy().ends_with(".report.json")).unwrap();
        let said: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        let c = said["clips"].as_array().unwrap().iter().find(|c| c["name"] == clip).unwrap();
        // Full lap displacement is zero: use its actual sampled arc length
        // and its signed unwrapped yaw, not the chord between endpoints.
        let travel=c["travel"].as_array().unwrap();
        let distance=travel.windows(2).map(|w| {
            let p=|r:&Value|[r[0].as_f64().unwrap(),r[1].as_f64().unwrap(),r[2].as_f64().unwrap()];
            len(sub(p(&w[1]),p(&w[0])))
        }).sum::<f64>();
        let yaw=travel.last().unwrap()[3].as_f64().unwrap().to_radians();
        let s = c["duration"].as_f64().unwrap();
        (hang[0] / -hang[1], -m * (distance/s) * (yaw/s) / 9.81)
    };
    // Compare both authored turns to the straight path at equal speed.
    let (on, left, right) = (lean("run").0, lean("run_turn_left"), lean("run_turn_right"));
    assert!((left.0 + right.0 - 2.0 * on).abs() < 0.1 * right.0 && right.1 > 0.08, "{on} {left:?} {right:?}");
    for (it, should) in [left, right] { assert!((0.7..1.1).contains(&((it - on) / should)), "{on} {left:?} {right:?}"); }
}

/// What moves on a piece that swings is named, as it was weighed where it was when the clip began. Named too, it swings by itself.
#[test]
fn it_says_what_moves_on_a_piece_it_took_as_fixed() {
    let mut r = coned();
    r["skeleton"]["joints"].as_array_mut().unwrap().push(json!({"id": "ball_tip", "parent": "ball_end", "at": [0, -0.2, 0], "radius": 0.03}));
    let ask = |r: &Value, part: &str| swing(&scratch("swing-fixed"), r, &["--clip", "jerk", "--part", part, "--freq", "3"]).unwrap();
    let still = ask(&r, "ball");
    assert!(still["pieces"][0].get("takenAsFixed").is_none(), "{still}");
    assert!((0.0..5.0).contains(&still["saved"]["solverPutBackDeg"].as_f64().unwrap()), "{still}");
    // The moving descendant is itself a selected swinging link in the
    // second solve; its explicit X key and multidirectional response
    // both have a finite ball-joint range.
    r["rig"]["constraints"]["ball_end"]=json!({"type":"swing","axis":[0,-1,0],"up":[0,0,1],"cone":110,"twist":[-45,45]});
    r["motion"]["clips"]["jerk"]["tracks"]["bone:ball_end.rotation"] = json!([[0, 0, 0, 0], [0.5, 80, 0, 0], [1, 0, 0, 0]]);
    let v = ask(&r, "ball");
    let row = &v["pieces"][0]["takenAsFixed"];
    assert_eq!(row["bones"], json!(["ball_end"]), "{v}");
    assert!((row["time"].as_f64().unwrap() - 0.5).abs() < 0.05 && v["fixedToSwingingPieces"].as_array().unwrap().contains(&json!("ball_end")), "{v}");
    let v = ask(&r, "ball,ball_end");
    assert!(v["pieces"].as_array().unwrap().len() == 2 && v["pieces"].as_array().unwrap().iter().all(|p| p.get("takenAsFixed").is_none()), "{v}");
}

/// How deep two parts go into each other in the file at the worst, by the tool that measures files, at every detail level.
fn depths(glb: &Path, clip: &str, a: &str, b: &str) -> Vec<f64> {
    let v = cli(&["motion", "touch", glb.to_str().unwrap(), "--between", &format!("{a},{b}"), "--clips", clip, "--lod", "all"]).unwrap();
    let rows = v["pairs"].as_array().unwrap();
    assert_eq!(rows.len(), v["lods"].as_array().unwrap().len(), "{v}");
    rows.iter().map(|r| r["worst"]["depthM"].as_f64().unwrap()).collect()
}
/// The same recipe swung without and with something in the way, and both files.
fn with_and_without(name: &str, r: &Value, args: &[&str], hits: &[&str]) -> (Value, [PathBuf; 2]) {
    let (a, b) = (scratch(&format!("hits-{name}-off")), scratch(&format!("hits-{name}-on")));
    swing(&a, r, args).unwrap();
    let v = swing(&b, r, &[args, hits].concat()).unwrap();
    (v, [&a, &b].map(|d| build_all(&d.join("out/recipe.json"), &d.join("glb"))))
}
/// At three detail levels.
fn build_all(recipe: &Path, dir: &Path) -> PathBuf {
    cli(&["build", recipe.to_str().unwrap(), "--out", dir.to_str().unwrap(), "--voxel", "0.016", "--lods", "6000,3000,1200"]).unwrap();
    std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()).find(|f| f.extension().is_some_and(|e| e == "glb")).unwrap()
}

/// Two limp fins lie against the body that they went through, on both sides. The room it asks for clears what is left.
#[test]
fn what_hangs_on_both_sides_lies_against_the_body_in_the_file() {
    let r = bodies::swimmer("hits");
    let args = ["--clip", "cruise", "--part", "fin", "--limp"];
    let (v, [off, on]) = with_and_without("fins", &r, &args, &["--hits", "body", "--gap", "0.03"]);
    let pushes = v["hits"]["pushes"].as_array().unwrap();
    for side in ["_L", "_R"] {
        assert!(pushes.iter().any(|p| p["bone"].as_str().unwrap().ends_with(side) && p["mostFrameN"].as_f64().unwrap() > 10.0), "{v}");
        let (was, now) = (depths(&off, "cruise", &format!("fin{side}"), "body"), depths(&on, "cruise", &format!("fin{side}"), "body"));
        assert!(was[0] > 0.02 && now.iter().all(|d| *d < 0.004), "{side}: {was:?} {now:?}");
    }
    assert!(Path::new(v["hits"]["sheet"].as_str().unwrap()).exists());
}

/// A limp tail in a trot falls onto the rump and not through it. Something on it slips a little each round, and it is a loop still.
#[test]
fn a_limp_tail_comes_to_lie_on_the_body_in_the_file() {
    let mut r = bodies::walker("hits");
    declare_limp_tail(&mut r);
    // Drive the carrier with an explicit continuous cycle, not locomotion.
    // Gravity and the contact solve itself determine the limp tail.
    r["motion"] = json!({"include":["sway"],"clips":{"sway":{"from":"rest","length":2,"loop":true,"ground":false,
        "tracks":{"bone:pelvis.translation":[[0,0,0,0],[0.5,0,0,0.02],[1,0,0,0],[1.5,0,0,-0.02],[2,0,0,0]]}}}});
    let (v, [off, on]) = with_and_without("tail", &r, &["--clip", "sway", "--part", "tail", "--limp"], &["--hits", "body,hind"]);
    let (was, now) = (depths(&off, "sway", "tail", "body"), depths(&on, "sway", "tail", "body"));
    assert!(was.iter().zip(&now).all(|(w, n)| *w > 0.03 && *n < 0.4 * w), "{was:?} {now:?} {v}");
    assert!(v["loop"]["lastRoundsApartDeg"].as_f64().unwrap() <= 0.5 && v["loop"]["settled"].as_bool() == Some(v["loop"].get("note").is_none()), "{v}");
    let q = turns(&on, "sway", "tail_0", "pelvis");
    assert!(apart(&q[..1], &q[q.len() - 1..]) < 0.02);
    // It says how deep the skin still goes, as the file has it.
    let told = v["hits"]["skin"][0]["deepestM"].as_f64().unwrap();
    assert!((told - now[0]).abs() < 0.004, "{told} {now:?}");
}

// These comparisons isolate passive unrestricted tail dynamics; preserve
// the fixture's existing finite stock terminal intent, rather than
// introducing a new constraint on an intentionally animated tip.
fn declare_limp_tail(r:&mut Value){
    let tail=r["limbs"].as_array_mut().unwrap().iter_mut().find(|l|l["role"]=="tail").unwrap();
    let last=tail["articulation"]["last"].clone();
    tail["articulation"]=json!({"each":{"type":"free","forward":[0,0,-1],"up":[0,1,0]},"last":last});
}

/// A controlled contact rod, with a noncollinear initial pose for the
/// positive and a perfectly vertical contact-lever singularity for the
/// diagnostic control. Both use the same explicitly lowered carrier.
fn grounding_rod(units:f64, leaned:bool)->Value {
    let mut r=rod(units);
    r["rig"]["constraints"]["rod"]=json!({"type":"free","forward":[0,-1,0],"up":[0,0,1]});
    r["rig"]["constraints"]["pelvis"]=json!({"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":30,"twist":[-20,20],
        "translation":[[-0.12,0.12],[-0.20,0.02],[-0.02,0.07]]});
    r["rig"]["constraints"]["chest"]=json!({"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":50,"twist":[-25,25]});
    // In the positive control the rod already leans against its floor.
    // Lower the carrier and move it forward: a force has a real lever
    // arm without requiring the joint to flip from exact vertical.
    let (initial,angle)=if leaned{(-0.07,45.)}else{(0.,0.)};
    r["motion"]["clips"]["jerk"]=json!({"from":"rest","length":5,"ground":true,
        "tracks":{"bone:pelvis.translation":[[0,0,initial,0],[2,0,-0.18,0.05],[5,0,-0.18,0.05]],
        "bone:rod.rotation":[[0,angle,0,0],[5,angle,0,0]]}});
    r
}
/// The lowest skin at each detail level, whenever that is.
fn rod_low(glb:&Path)->Vec<f64>{
    let g=gb_render::scene::GlbAsset::load(&std::fs::read(glb).unwrap()).unwrap();
    (0..3).map(|lod|glb_clip_times(glb,"jerk").iter().map(|t|
        g.scene(lod,Some("jerk"),*t,false).unwrap().meshes[0].positions.chunks_exact(3).map(|p|p[1] as f64).fold(f64::INFINITY,f64::min)
    ).fold(f64::INFINITY,f64::min)).collect()
}

/// A rod that is let down onto the ground lies on it at any size, and the ground carries what the joint doesn't.
#[test]
fn it_rests_on_the_ground_in_the_file() {
    for units in [0.5,2.] {
        let r=grounding_rod(units,true);
        let (v,[off,on])=with_and_without(&format!("rod-{units}"),&r,&["--clip","jerk","--part","rod","--limp"],&["--hits","ground"]);
        let (was,now)=(rod_low(&off),rod_low(&on));
        assert!(was.iter().all(|y|*y < -0.05*units)&&now.iter().all(|y|*y > -0.004*units),"{units}: {was:?} {now:?} {v}");
        let kg=v["pieces"][0]["kg"].as_f64().unwrap();
        let push=&v["hits"]["pushes"][0];
        assert_eq!(push["on"],"ground");
        assert!(push["mostFrameN"].as_f64().unwrap()>0.3*kg*9.81,"{v}");
        // The physical contact has a lever; it does not need a nearly
        // 180° reversal to fix the rod that already points toward the floor.
        assert!(v["pieces"][0]["mostDeg"].as_f64().unwrap()<45.,"{v}");
    }
}

/// The exact vertical lever can be singular. Whether the solver improves
/// it or leaves residual overlap, the report must tell what the exported
/// mesh actually does, not mark an unresolved correction as clear.
#[test]
fn a_vertical_contact_lever_reports_actual_floor_depth() {
    let units=0.5;
    let r=grounding_rod(units,false);
    let (v,[off,on])=with_and_without("rod-vertical",&r,&["--clip","jerk","--part","rod","--limp"],&["--hits","ground"]);
    let (was,now)=(rod_low(&off),rod_low(&on));
    assert!(was.iter().all(|y|*y < -0.05*units),"{was:?}");
    let row=v["hits"]["skin"].as_array().unwrap().iter().find(|s|s["between"][1]=="ground").unwrap();
    let actual=now[0].min(0.).abs();
    let reported=row["deepestM"].as_f64().unwrap();
    let baseline=row["wasDeepestM"].as_f64().unwrap();
    assert!((reported-actual).abs()<0.004*units&&(baseline-was[0].abs()).abs()<0.004*units,
        "actual {now:?}, baseline {was:?}, reported {row}");
}

/// A part that is held where it is carries a load, though nothing changes. The body, which is well away, adds none.
#[test]
fn a_load_is_told_though_nothing_moves() {
    let mut r = rod(1.0);
    r["rig"]["constraints"]["pelvis"]["translation"]=json!([[0,0],[-0.18,0],[0,0]]);
    r["motion"]["clips"]["jerk"] = json!({"length": 2, "ground": true, "tracks": {"bone:pelvis.translation": [[0, 0, -0.18, 0], [2, 0, -0.18, 0]], "bone:rod.rotation": [[0, 61.5, 0, 0], [2, 61.5, 0, 0]]}});
    let go = |name: &str, hits: &str| swing(&scratch(name), &r, &["--clip", "jerk", "--part", "rod", "--most", "0.0001", "--hits", hits]).unwrap();
    let (alone, both) = (go("hits-load", "ground"), go("hits-load-both", "ground,body"));
    let push = |v: &Value| v["hits"]["pushes"].as_array().unwrap().iter().find(|p| p["on"] == "ground").unwrap_or_else(|| panic!("{v}"))["mostFrameN"].as_f64().unwrap();
    for v in [&alone, &both] { assert!(v["changed"] == false && push(v) > 0.1 && !v["hits"]["skin"].as_array().unwrap().is_empty() && v["saved"]["withinDeg"].is_number(), "{v}"); }
    assert!((push(&alone) / push(&both) - 1.0).abs() < 0.01, "{alone} {both}");
}

/// Ground that is there for less than half a frame is met, and the skin is measured then.
#[test]
fn ground_between_two_frames_is_measured_too() {
    let mut r = rod(1.0);
    r["rig"]["constraints"]["pelvis"]["translation"]=json!([[0,0],[-0.18,0],[0,0]]);
    r["motion"]["clips"]["jerk"] = json!({"length": 2, "ground": [[1.003, 1.007]], "tracks": {"bone:pelvis.translation": [[0, 0, -0.18, 0], [2, 0, -0.18, 0]], "bone:rod.rotation": [[0, 61.5, 0, 0], [2, 61.5, 0, 0]]}});
    let v = swing(&scratch("hits-short"), &r, &["--clip", "jerk", "--part", "rod", "--most", "0.0001", "--hits", "ground"]).unwrap();
    let row = v["hits"]["skin"].as_array().unwrap().iter().find(|s| s["between"][1] == "ground").unwrap();
    println!("{}", v["hits"]);
    assert_eq!(v["hits"]["pushes"][0]["spans"].as_array().unwrap().len(), 1, "{v}");
    let t = row["time"].as_f64().unwrap();
    assert!(row["deepestM"].as_f64().unwrap() > 1e-4 && (1.0029..=1.0071).contains(&t), "{v}");
}

/// Flat skin can't be made a solid. It is named, though what is beside it can be hit.
#[test]
fn flat_skin_is_told_beside_a_solid() {
    let mut r = rod(1.0);
    r["parts"].as_array_mut().unwrap().push(json!({"uid": "sheet", "part": "prims", "orient": "native", "mirror": false, "mount": {"bind": ["r0", "r1", 0.5], "theta": 90}, "params": {"chain": [[0, -0.1, 0], [0, -0.3, 0]],
        "shapes": [{"type": "mesh", "keep": true, "mesh": gb_parts::mesh_shape::MeshShape { verts: vec![[0.03, -0.2, 0.0], [0.13, -0.2, 0.0], [0.03, -0.3, 0.0]], tris: vec![[0, 1, 2]] }.to_json()}]}}));
    let v = swing(&scratch("hits-flat"), &r, &["--clip", "jerk", "--part", "rod", "--limp", "--hits", "body,sheet"]).unwrap();
    assert_eq!(v["hits"]["passThroughAsThin"], json!(["sheet"]), "{v}");
    assert!(v["hits"]["shapes"]["stand"].as_u64().unwrap() > 0, "{v}");
}

/// It says what it can't do, and what isn't named doesn't push.
#[test]
fn it_says_what_nothing_can_hit() {
    let dir = scratch("hits-no");
    let mut r = bodies::walker("hits");
    r["motion"] = json!({"include":["walk"],"clips":{"walk":tail_excitation(0.8)}});
    let no = |r:&Value,more:&[&str]| {
        let e=swing(&dir,r,more).unwrap_err();
        e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap().clone()
    };
    let tail = ["--clip", "walk", "--part", "tail"];
    let d=no(&r,&[&tail[..],&["--hits","wheel"]].concat());
    assert_eq!((d.code,d.path.as_str(),d.received),("touch.unknownSelection","--hits",Some(json!("wheel"))));
    let d=no(&r,&[&tail[..],&["--gap","0.01"]].concat());
    assert_eq!((d.code,d.path.as_str()),("swing.contactOptions","--hits"));
    assert_eq!(d.received.unwrap()["--gap"],0.01);
    let d=no(&r,&["--clip","walk","--part","tail_0","--hits","tail"]);
    assert_eq!((d.code,d.path.as_str()),("swing.noHitPairs","--hits"));
    assert_eq!(d.received.unwrap()["names"],json!(["tail"]));
    let d=no(&rod(1.0),&["--clip","jerk","--part","rod","--hits","ground"]);
    assert_eq!((d.code,d.path.as_str()),("swing.noGround","/motion/clips/jerk/ground"));
}

#[test]
fn a_swing_with_no_declared_range_reports_why_it_does_not_move() {
    let mut r=rod(1.0);
    r["rig"]["constraints"].as_object_mut().unwrap().remove("rod");
    let v=swing(&scratch("swing-undeclared"),&r,&["--clip","jerk","--part","rod","--limp"]).unwrap();
    assert_eq!(v["changed"], false,"{v}");
    assert_eq!(v["pieces"][0]["rotationIntent"],"undeclared","{v}");
    assert!(v["rotationRangeMissing"].as_array().unwrap().contains(&json!("rod")) && v["rotationRangeMissingReason"].as_str().unwrap().contains("effective allowed range is zero"),"{v}");
}
