//! `motion swing --held`, read from the exported file and weighed by `motion balance`, which shares no physics with it.
mod common;
#[path = "common/bodies.rs"]
mod bodies;
use common::{build, cli, glb_clip_times, glb_world_at, scratch, write_json};
use gb_core::math::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn n(v: &Value) -> f64 { v.as_f64().unwrap_or_else(|| panic!("{v} is no number")) }
fn run(dir: &Path, r: &Value, more: &[&str]) -> anyhow::Result<Value> {
    let path = dir.join("r.json");
    write_json(&path, r);
    let mut all = vec!["motion", "swing", path.to_str().unwrap(), "--out", dir.to_str().unwrap(), "--voxel", "0.016"];
    all.extend(more);
    cli(&all)
}
/// The file made from what it wrote, and from what it was given.
fn both(dir: &Path) -> [PathBuf; 2] { [build(&dir.join("recipe.json"), &dir.join("glb")), build(&dir.join("r.json"), &dir.join("was"))] }
fn at(glb: &Path, clip: &str, t: f64, bone: &str) -> ([V3; 3], V3) { let w = glb_world_at(glb, Some(clip), t); (w[bone].1, w[bone].0) }
/// How far a bone is from where it was, in the file's own metres, and how far its axes are turned, at every key and between.
fn strays(glb: &[PathBuf; 2], clip: &str, bone: &str) -> (f64, f64) {
    let times = glb_clip_times(&glb[0], clip);
    times.iter().copied().chain(times.windows(2).map(|w| 0.5 * (w[0] + w[1]))).map(|t| {
        let ((a, p), (b, q)) = (at(&glb[0], clip, t, bone), at(&glb[1], clip, t, bone));
        (len(sub(p, q)), (0..3).map(|k| len(sub(norm(a[k]), norm(b[k])))).fold(0.0, f64::max))
    }).fold((0.0, 0.0), |m, x| (m.0.max(x.0), m.1.max(x.1)))
}
/// Held up high, and then lifted aside.
fn lifted(name: &str) -> Value {
    let mut r = bodies::walker(name);
    // The authored lift raises the body almost two recipe units and
    // carries it 0.3 forward. No other bone can translate.
    r["rig"]["constraints"]["pelvis"]["translation"][1][1] = json!(1.9);
    r["rig"]["constraints"]["pelvis"]["translation"][2][1] = json!(0.3);
    r["motion"] = json!({"include": ["lift"], "clips": {"lift": {"length": 3, "ground": false, "tracks": {"bone:pelvis.translation": [[0, 0, 1.6, 0], [0.6, 0, 1.6, 0], [1, 0, 1.9, 0.3], [3, 0, 1.9, 0.3]]}}}});
    r
}
/// A static held anchor permits the root carrier to move around it. Use
/// the authored skeleton path length (before any physics solve) as the
/// reach radius. Both the source and refined root must be within this
/// sphere about the same anchor, so their separation is at most twice
/// that reach. With multiple anchors use the shortest bound. Expand only
/// the physically relevant carrier axes, keeping every local joint range
/// and every held-contact assertion unchanged.
fn carried(r: &mut Value, anchors: &[&str], axes: &[usize]) {
    let draft=gb_rig::asset::draft(&gb_core::Recipe::from_value(r.clone()).unwrap()).unwrap();
    let root=draft.bone_index["pelvis"];
    let radius=anchors.iter().map(|&name| {
        let mut bone=draft.bone_index[name];
        let mut reach=0.;
        while bone!=root {
            let parent=draft.bones[bone].parent.expect("anchor descends from pelvis");
            reach+=len(sub(draft.bones[bone].rest,draft.bones[parent].rest));
            bone=parent;
        }
        reach
    }).fold(f64::INFINITY,f64::min);
    assert!(radius.is_finite() && radius>0.);
    let d=2.*radius;
    let t=&mut r["rig"]["constraints"]["pelvis"]["translation"];
    for &k in axes {
        t[k]=json!([n(&t[k][0])-d,n(&t[k][1])+d]);
    }
}

fn works(path: &Path, clip: &str, held: &str) -> Value {
    let out = path.parent().unwrap().join("balance");
    cli(&["motion", "balance", path.to_str().unwrap(), "--clip", clip, "--held", held, "--out", out.to_str().unwrap()]).unwrap();
    common::read_json(&out.join("report.json"))
}
fn works_at(v: &Value, bone: &str) -> f64 { n(&v["joints"].as_array().unwrap().iter().find(|j| j["bone"] == bone).unwrap()["mostNm"]) }

/// The same authored hold, with either a freely hanging chest or its
/// original anatomical stop, to distinguish unloaded motion from load.
fn hang_paw_recipe(free_chest:bool)->Value {
    let mut r=lifted("hang-paw");
    carried(&mut r,&["fore_paw_L"],&[0,1,2]);
    let translation=r["rig"]["constraints"]["pelvis"]["translation"].clone();
    r["rig"]["constraints"]["pelvis"]=common::free();
    r["rig"]["constraints"]["pelvis"]["translation"]=translation;
    if free_chest {r["rig"]["constraints"]["chest"]=common::free();}
    r
}

/// The paw stays where it was and the body hangs below it. Unloaded
/// joints should not need the reaction torque of a joint stop.
#[test]
fn a_limp_body_hangs_from_its_paw_in_the_file() {
    let dir = scratch("hang-paw");
    let r=hang_paw_recipe(true);
    let v = run(&dir, &r, &["--clip", "lift", "--held", "fore_L", "--limp", "--most", "170", "--damping", "0.05"]).unwrap();
    assert_eq!(v["held"][0]["bone"], "fore_paw_L", "{v}");
    let glb = both(&dir);
    let (far, turned) = strays(&glb, "lift", "fore_paw_L");
    assert!(far < 5e-4 && turned < 0.004, "{far} {turned}");
    let (paw, hip) = (at(&glb[0], "lift", 0.0, "fore_paw_L").1, at(&glb[0], "lift", 0.0, "pelvis").1);
    assert!(paw[1] - hip[1] > 0.3 && (paw[0] - hip[0]).hypot(paw[2] - hip[2]) < 0.1, "{paw:?} {hip:?}");
    let (before, after) = (works(&dir.join("r.json"), "lift", "fore_L"), works(&dir.join("recipe.json"), "lift", "fore_L"));
    for bone in ["chest", "spine2", "spine1", "fore_pastern_L"] { let (a, b) = (works_at(&before, bone), works_at(&after, bone)); assert!(b < 0.06 * a, "{bone}: {b} Nm, and {a} before"); }
    // It pulls as hard as Newton says, which the other command works out from the saved clip.
    let (a, b) = (n(&v["pull"]["savedMost"]), n(&after["carries"][0]["mostN"]));
    assert!((a - b).abs() < 0.08 * a, "{a} {b}");
}

/// An anatomical stop can hold up a passive load while the paw stays
/// exactly in its authored frame. This is not unwanted active motion.
#[test]
fn a_limp_body_at_a_chest_stop_has_a_measured_reaction() {
    let dir=scratch("hang-paw-chest-stop");
    let r=hang_paw_recipe(false);
    let v=run(&dir,&r,&["--clip","lift","--held","fore_L","--limp","--most","170","--damping","0.05"]).unwrap();
    let glb=both(&dir);
    let (far,turned)=strays(&glb,"lift","fore_paw_L");
    assert!(far<5e-4&&turned<0.004,"{far} {turned}");
    let (paw,hip)=(at(&glb[0],"lift",0.,"fore_paw_L").1,at(&glb[0],"lift",0.,"pelvis").1);
    assert!(paw[1]-hip[1]>0.3&&(paw[0]-hip[0]).hypot(paw[2]-hip[2])<0.1,"{paw:?} {hip:?}");
    let after=works(&dir.join("recipe.json"),"lift","fore_L");
    let row=after["joints"].as_array().unwrap().iter().find(|j|j["bone"]=="chest").unwrap();
    let t=n(&row["time"]);
    let forward=|name|norm(at(&glb[0],"lift",t,name).0[2]);
    let cone=dot(forward("chest"),forward("spine2")).clamp(-1.,1.).acos().to_degrees();
    assert!((cone-40.).abs()<0.05&&n(&row["mostNm"])>0.,"actual chest stop {cone}deg {row}");
    let chest=v["pieces"].as_array().unwrap().iter().find(|p|p["bone"]=="chest").unwrap();
    assert!(n(&chest["atLimit"])>0.99,"{chest}");
    let (a,b)=(n(&v["pull"]["savedMost"]),n(&after["carries"][0]["mostN"]));
    assert!((a-b).abs()<0.08*a,"{a} {b}");
}

/// A held position is not enough: the original narrow 35-degree torso
/// cone prevents this hanging solve from retaining the paw's orientation.
/// Keep the same geometric translation authority and held tolerance as
/// the freely oriented control above, so only the carrier frame differs.
#[test]
fn a_limp_body_with_a_narrow_carrier_refuses_a_false_held_orientation() {
    let dir=scratch("hang-paw-narrow-carrier");
    let mut r=lifted("hang-paw-narrow-carrier");
    carried(&mut r,&["fore_paw_L"],&[0,1,2]);
    let e=run(&dir,&r,&["--clip", "lift", "--held", "fore_L", "--limp", "--most", "170", "--damping", "0.05"])
        .unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str(),d.id.as_str()),("swing.heldPoseLimit","--held","fore_paw_L"));
    let got=d.received.as_ref().unwrap();
    let (far,turn,within)=(n(&got["straysM"]),n(&got["straysDeg"]),n(&d.allowed["properties"]["straysM"]["maximum"]));
    assert!(far<=within && turn>1., "the refusal must concern the actual held basis, even when the point is within range: {d:?}");
    assert_eq!(d.allowed["properties"]["straysDeg"]["maximum"],1.0);
    assert!(!dir.join("recipe.json").exists(),"refused motion must not save a candidate");
}

/// Both sides, every detail level, and a loop that goes on as it came. Springs let it give way, but not far.
#[test]
fn a_loop_on_both_wings_closes_and_keeps_their_skin_at_every_level() {
    let mut r = bodies::flyer("hang-wings");
    // Two held wing tips allow the whole body to give way around them;
    // the declared root-carrier envelope covers that supported bob.
    r["rig"]["constraints"]["pelvis"]["translation"][1] = json!([-0.4,0.4]);
    r["rig"]["constraints"]["pelvis"]["translation"][2] = json!([-0.3,0.3]);
    r["motion"] = json!({"include": ["bob"], "clips": {"bob": {"length": 1.2, "loop": true, "ground": false, "tracks": {"bone:pelvis.translation": [[0, 0, 0, 0], [0.3, 0, 0.12, 0], [0.9, 0, -0.12, 0], [1.2, 0, 0, 0]]}}}});
    let dir = scratch("hang-wings");
    let v = run(&dir, &r, &["--clip", "bob", "--held", "forewing", "--freq", "1.5"]).unwrap();
    assert_eq!(v["held"].as_array().unwrap().len(), 2, "{v}");
    assert!(v["insteadOf"].as_array().is_some_and(|a| !a.is_empty()), "the hind wings had springs: {v}");
    let glb = both(&dir);
    let d = *glb_clip_times(&glb[0], "bob").last().unwrap();
    for bone in ["forewing_1_L", "forewing_1_R"] { let (far, turned) = strays(&glb, "bob", bone); assert!(far < 2e-4 && turned < 0.004, "{bone} {far} {turned}"); }
    let hips = |g: &Path, t: f64| at(g, "bob", t, "pelvis").1;
    assert!(len(sub(hips(&glb[0], 0.0), hips(&glb[0], d))) < 1e-5);
    let gave = (0..=24).map(|k| len(sub(hips(&glb[0], d * k as f64 / 24.0), hips(&glb[1], d * k as f64 / 24.0)))).fold(0.0, f64::max);
    assert!(gave > 1e-3 && gave < 0.05, "{gave}");
    let read = |p: PathBuf| gb_core::Recipe::load(&p).unwrap();
    let make = |p: PathBuf| gb_render::scene::GlbAsset::load(&gb_tools::build_asset(&read(p), &gb_tools::BuildOptions { voxel: Some(0.016), texture: 64, ao_rays: 1, ..Default::default() }).unwrap().glb).unwrap();
    let (a, was) = (make(dir.join("recipe.json")), make(dir.join("r.json")));
    let skin = |g: &gb_render::scene::GlbAsset, lod: usize, clip: Option<&str>, t: f64| -> Vec<V3> { g.scene(lod, clip, t, false).unwrap().meshes[0].positions.chunks_exact(3).map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]).collect() };
    let mut moved = [0.0; 3];
    // Also when it says that the hands stray and turn most, and their skin moves most.
    let times: Vec<f64> = v["held"].as_array().unwrap().iter().flat_map(|h| ["time", "turnTime", "skinTime"].map(|k| n(&h[k]))).chain([0.0, 0.4, 0.8, d]).collect();
    for (lod, t) in (0..3).flat_map(|l| times.iter().map(move |t| (l, *t))) {
        let (x, y, rest) = (skin(&a, lod, Some("bob"), t), skin(&was, lod, Some("bob"), t), skin(&a, lod, None, 0.0));
        let wide = rest.iter().map(|p| p[0]).fold(0.0, f64::max);
        for side in [-1.0, 1.0] {
            let tips: Vec<f64> = (0..rest.len()).filter(|i| rest[*i][0] * side > 0.93 * wide).map(|i| len(sub(x[i], y[i]))).collect();
            assert!(!tips.is_empty() && tips.iter().all(|f| *f < 5e-4), "lod {lod}: {:?}", tips.iter().fold(0.0, |a: f64, b| a.max(*b)));
        }
        moved[lod] = (0..rest.len()).map(|i| len(sub(x[i], y[i]))).fold(moved[lod], f64::max);
    }
    assert!(moved.iter().all(|m| *m > 2e-3), "{moved:?}");
}

/// Two moving wing anchors can be held for an authored stroke, but not
/// necessarily for a more demanding carrier turn with the same joint limits.
#[test]
fn hands_that_stray_are_refused_with_what_would_help() {
    let dir = scratch("hang-strays");
    let mut r = bodies::flyer("hang-strays");
    // The flight stroke intentionally raises the body for wing clearance;
    // the held-wing refinement may shift the body around those anchors.
    r["rig"]["constraints"]["pelvis"]["translation"][1] = json!([-0.4,0.7]);
    r["rig"]["constraints"]["pelvis"]["translation"][2] = json!([-0.3,0.3]);
    carried(&mut r,&["hindwing_1_L","hindwing_1_R"],&[0,1,2]);
    // The neutral authored wing stroke is now a feasible hold rather
    // than inheriting extra turns from an implicit stock flight clip.
    let feasible = run(&dir, &r, &["--clip", "flap", "--held", "hindwing"]).unwrap();
    for h in feasible["held"].as_array().unwrap() {
        assert!(n(&h["straysM"]) <= n(&feasible["heldWithin"]["m"]) && n(&h["straysDeg"]) <= 1.0, "{feasible}");
    }
    r["motion"]["fps"] = json!(60);
    let v = run(&dir, &r, &["--clip", "flap", "--held", "hindwing"]).unwrap();
    for h in v["held"].as_array().unwrap() { assert!(n(&h["straysM"]) <= n(&v["heldWithin"]["m"]) && n(&h["straysDeg"]) <= 1.0, "{v}"); }
    assert_eq!((&v["loop"]["settled"], n(&v["loop"]["savedSeam"]["m"]) < 1e-5), (&json!(true), true), "{v}");
    let strict = scratch("hang-strays-strict");
    let e=run(&strict,&r,&["--clip","flap","--held","hindwing","--within","0.00001"]).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("swing.heldPoseLimit","--within"));
    assert_eq!(d.allowed["properties"]["straysM"]["maximum"],0.00001);
    assert!(n(&d.received.as_ref().unwrap()["straysM"])>0.00001 || n(&d.received.as_ref().unwrap()["straysDeg"])>1.0);
    assert!(!strict.join("recipe.json").exists(), "an unsafe correction must not be saved");
    // A compound carrier turn (inside its authored rotation cone)
    // requires preserving both moving wing frames, not just their points.
    r["motion"]["clips"]["flap"]["tracks"]["bone:pelvis.rotation"] =
        json!([[0,0,0,0],[0.5,25,0,20],[1.5,-25,0,-20],[2,0,0,0]]);
    let blocked = scratch("hang-strays-carrier");
    let e=run(&blocked,&r,&["--clip","flap","--held","hindwing"]).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("swing.heldPoseLimit","--held"));
    assert!(matches!(d.id.as_str(),"hindwing_1_L"|"hindwing_1_R"));
    assert!(n(&d.received.as_ref().unwrap()["straysDeg"])>1.);
    assert_eq!(d.received.as_ref().unwrap()["allFrameSamplesWithin"],false);
    assert!(!blocked.join("recipe.json").exists(), "an unsafe correction must not be saved");
}

/// Skin that isn't closed has no sure weight, wherever on the body it is.
#[test]
fn skin_that_cannot_be_weighed_is_not_left_out() {
    let mut r = lifted("hang-open");
    r["parts"].as_array_mut().unwrap().push(json!({"uid": "flag", "part": "prims", "orient": "native", "mirror": false, "mount": {"bind": ["r1", "r2", 0.5], "theta": 90}, "params": {"chain": [[0, 0.1, 0], [0, 0.4, 0]],
        "shapes": [{"type": "mesh", "keep": true, "bone": 0, "mesh": gb_parts::mesh_shape::MeshShape { verts: vec![[0.0, 0.1, 0.0], [0.1, 0.4, 0.0], [-0.1, 0.4, 0.0]], tris: vec![[0, 1, 2]] }.to_json()}]}}));
    let e=run(&scratch("hang-open"),&r,&["--clip","lift","--held","fore_L"]).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str(),d.received.clone()),("swing.massRequired","--held",Some(json!("flag"))));assert_eq!(d.allowed["massKnown"],true);
}

/// Four feet on something that is jerked aside keep to it, and the body comes after.
#[test]
fn a_body_on_its_feet_gives_way() {
    let mut r = bodies::walker("hang-feet");
    // The input's deliberate forward jerk is 0.35. Only the root
    // carrier can follow and give way behind that movement.
    r["rig"]["constraints"]["pelvis"]["translation"][2][1] = json!(0.35);
    r["motion"] = json!({"include": ["jerk"], "clips": {"jerk": {"length": 2, "ground": false, "tracks": {"bone:pelvis.translation": [[0, 0, 0, 0], [0.5, 0, 0, 0], [0.7, 0, 0, 0.35], [2, 0, 0, 0.35]]}}}});
    // This comparison intentionally measures fore/aft overshoot around
    // four fixed paws; keep the other carrier axes at their source bounds.
    carried(&mut r,&["fore_paw_L","fore_paw_R","hind_paw_L","hind_paw_R"],&[2]);
    let dir = scratch("hang-feet");
    run(&dir, &r, &["--clip", "jerk", "--held", "fore,hind", "--freq", "1.2"]).unwrap();
    let glb = both(&dir);
    for bone in ["fore_paw_L", "fore_paw_R", "hind_paw_L", "hind_paw_R"] { let (far, turned) = strays(&glb, "jerk", bone); assert!(far < 1e-3 && turned < 0.01, "{bone} {far} {turned}"); }
    // Late on the way, and then past it.
    let behind = |t: f64| at(&glb[0], "jerk", t, "chest").1[2] - at(&glb[1], "jerk", t, "chest").1[2];
    let late: Vec<f64> = (0..=60).map(|k| behind(0.5 + 1.5 * k as f64 / 60.0)).collect();
    let (least, most) = (late.iter().copied().fold(f64::MAX, f64::min), late.iter().copied().fold(f64::MIN, f64::max));
    assert!(least < -0.002 && most > 0.0005 && late[60].abs() < 0.3 * -least, "{late:?}");
}

/// A row may move a bone as well as turn it, by hand too, and `amount` takes a part of both.
#[test]
fn a_row_moves_a_bone_and_says_what_is_wrong_with_it() {
    let dir = scratch("hang-moves");
    let mut r = lifted("hang-moves");
    let row = |moves: Value| json!([{"id": "by-hand", "clip": "lift", "amount": 0.5, "moves": moves}]);
    r["motion"]["corrections"] = row(json!({"pelvis": [[0, 0, 0, 0], [1.5, 0.2, 0, -0.1], [3, 0, 0, 0]]}));
    write_json(&dir.join("recipe.json"), &r);
    write_json(&dir.join("r.json"), &lifted("hang-moves"));
    let glb = both(&dir);
    let s = n(&cli(&["rig", "mass", dir.join("r.json").to_str().unwrap()]).unwrap()["metersPerUnit"]);
    let by = sub(at(&glb[0], "lift", 1.5, "pelvis").1, at(&glb[1], "lift", 1.5, "pelvis").1);
    assert!(len(sub(by, scale([0.1, 0.0, -0.05], s))) < 1e-4, "{by:?} {s}");
    for (moves,code,path,received) in [
        (json!({"nobody":[[0,0,0,0]]}),"rig.orphanBinding","/motion/corrections/0/moves/nobody",json!("nobody")),
        (json!({"pelvis":[[0,0,0]]}),"motion.correctionRows","/motion/corrections/0/moves/pelvis",json!([[0,0,0]])),
        (json!({"pelvis":[[0,0,0,0],[9,0,0,0]]}),"motion.correctionTime","/motion/corrections/0/moves/pelvis/1/0",json!(9.0)),
        (json!([]),"motion.correctionMoves","/motion/corrections/0/moves",json!([])),
    ] {
        r["motion"]["corrections"]=row(moves);write_json(&dir.join("bad.json"),&r);
        let e=cli(&["build",dir.join("bad.json").to_str().unwrap(),"--out",dir.join("bad").to_str().unwrap()]).unwrap_err();
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str(),d.received.clone()),(code,path,Some(received)));
    }
}

#[test]
fn it_says_what_it_cannot_hold() {
    let dir = scratch("hang-refuse");
    let mut r = lifted("hang-refuse");
    for (args, code, path, id, values) in [
        (vec!["--held","fore_L","--part","tail"],"swing.selection","--part/--held","motion swing",vec!["1","1"]),
        (vec![],"swing.selection","--part/--held","motion swing",vec!["0","0"]),
        (vec!["--held","fore_L","--hits","ground"],"swing.heldHits","--hits","motion swing",vec!["ground"]),
        (vec!["--held","fore_L@0-1"],"swing.heldInterval","--held","fore_L@0-1",vec![]),
        (vec!["--held","nobody"],"swing.unknownSelection","--held","nobody",vec![]),
        (vec!["--held","root"],"swing.heldNoWeight","--held","root",vec![]),
    ] {
        let mut all=vec!["--clip","lift"]; all.extend(args);
        let err=run(&dir,&r,&all).unwrap_err();
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(||panic!("{all:?}: {err:#}"));
        assert_eq!((d.code,d.path.as_str(),d.id.as_str()),(code,path,id),"{all:?}: {err:#}");
        match code {
            "swing.selection"=>{
                let got=d.received.as_ref().unwrap();
                assert_eq!(got["--part"].as_array().unwrap().len(),values[0].parse::<usize>().unwrap());
                assert_eq!(got["--held"].as_array().unwrap().len(),values[1].parse::<usize>().unwrap());
            },
            "swing.heldHits"=>assert_eq!(d.received,Some(json!(["ground"]))),
            _=>assert_eq!(d.received,Some(json!(id))),
        }
        assert!(!dir.join("recipe.json").exists()&&!dir.join("report.json").exists(),"refused swing wrote output");
        assert_eq!(std::fs::read(dir.join("r.json")).unwrap(),(gb_tools::jsfmt::pretty(&r)+"\n").into_bytes());
    }
    // The same question again takes the place of its own row.
    // Only this positive fixed-head carry needs the full root envelope.
    carried(&mut r,&["head"],&[0,1,2]);
    run(&dir, &r, &["--clip", "lift", "--held", "head"]).unwrap();
    let once = common::read_json(&dir.join("recipe.json"));
    run(&dir, &once, &["--clip", "lift", "--held", "head"]).unwrap();
    assert_eq!(common::read_json(&dir.join("recipe.json"))["motion"]["corrections"], once["motion"]["corrections"]);
}
