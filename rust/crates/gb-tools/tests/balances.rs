//! `motion balance`, against the exported file and sums on paper.
mod common;
#[path = "common/bodies.rs"]
mod bodies;
#[path = "common/authored_bodies.rs"]
mod authored_bodies;
use common::{build, cli, glb_clip_times, scratch, write_json};
use gb_core::math::*;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};
use std::path::Path;

fn balance(dir: &Path, r: &Value, more: &[&str]) -> anyhow::Result<Value> {
    let path = dir.join("r.json");
    write_json(&path, r);
    let mut all = vec!["motion", "balance", path.to_str().unwrap(), "--voxel", "0.016"];
    all.extend(more);
    let before = std::fs::read(&path)?;
    let v = cli(&all)?;
    assert_eq!(std::fs::read(&path)?, before);
    Ok(v)
}
fn n(v: &Value) -> f64 { v.as_f64().unwrap_or_else(|| panic!("{v}")) }
fn near(a: f64, b: f64, by: f64, what: &str) { assert!((a - b).abs() <= by, "{what}: {a} is not {b}"); }
fn carry(v: &Value, by: &str) -> Value { v["carries"].as_array().unwrap().iter().find(|c| c["by"] == by).unwrap_or_else(|| panic!("no {by}: {v}")).clone() }

/// The volume and middle of the exported skin at each key.
fn middles(glb: &Path, clip: &str) -> (Vec<f64>, Vec<(f64, V3)>) {
    let g = GlbAsset::load(&std::fs::read(glb).unwrap()).unwrap();
    let times = glb_clip_times(glb, clip);
    let all = times.iter().map(|t| {
        let (mut v, mut c) = (0.0, [0.0; 3]);
        for m in g.scene(0, Some(clip), *t, false).unwrap().meshes {
            let p = |i: u32| [0, 1, 2].map(|k| m.positions[3 * i as usize + k] as f64);
            for f in m.indices.chunks_exact(3) { let [x, y, z] = [p(f[0]), p(f[1]), p(f[2])]; let d = dot(x, cross(y, z)) / 6.0; v += d; c = add(c, scale(add(add(x, y), z), d / 4.0)); }
        }
        (v, scale(c, 1.0 / v))
    }).collect();
    (times, all)
}

/// A walker with a clip of its own in which the feet stay where they are.
fn stands(name: &str, length: f64, pelvis: Value) -> Value {
    let mut r = bodies::walker(name);
    let ops: Vec<Value> = ["fore_L", "fore_R", "hind_L", "hind_R"].iter().map(|k| json!({"id": k, "op": "hold", "limb": k, "to": "scene", "end": length})).collect();
    r["motion"] = json!({"include": ["act"], "clips": {"act": {"from":"rest","length": length, "loop": false, "ground": true, "tracks": {"bone:pelvis.translation": pelvis}, "ops": ops}}});
    r
}

/// Over a grounded rest or an explicit support loop the ground gives just the weight, both sides alike.
#[test]
fn a_walk_is_carried_by_the_ground() {
    for clip in ["idle", "walk"] {
        let mut r = bodies::walker("bal");
        r["motion"]["include"] = json!([clip]);
        if clip=="idle" { r["motion"]["clips"]["idle"]=json!({"from":"rest","length":1,"loop":true,"ground":true,"tracks":{}}); }
        else {r["motion"]["clips"]["walk"]=authored_bodies::authored_cycle(&r,&[("fore_L",0.),("hind_R",0.25),("fore_R",0.5),("hind_L",0.75)],1.1,0.75,[0.,0.,0.16],0.04,-0.045,true);}
        let v = balance(&scratch(&format!("bal-{clip}")), &r, &["--clip", clip]).unwrap();
        near(n(&v["heldUpBy"]["ground"]), 1.0, 0.005, "ground");
        assert!(n(&v["footing"]["leastInsideM"]) > 0.0 && v["footing"]["pastItsFeet"] == json!([]) && v.get("missing").is_none(), "{v}");
        for limb in ["fore", "hind"] { let [l, o] = ["_L", "_R"].map(|s| n(&carry(&v, &format!("{limb}{s}"))["shareOfWeight"])); near(l, o, 0.02, limb); }
        let four: f64 = v["carries"].as_array().unwrap().iter().map(|c| n(&c["shareOfWeight"])).sum();
        near(four, 1.0, 0.01, "all four");
    }
}

/// The push it finds is the one that the middle of the exported skin asks for, and the place where that has to be too.
#[test]
fn the_push_is_what_the_exported_skin_asks_for() {
    let mut r = stands("bal-shift", 2.0, json!([[0, 0, 0, 0], [0.5, 0, 0, 0], [1.0, 0.16, -0.03, 0], [1.5, 0, 0, 0], [2, 0, 0, 0]]));
    // The deliberately larger X shift tests measured momentum, not a
    // translation beyond the control's own declared range.
    r["rig"]["constraints"]["pelvis"]["translation"][0][1] = json!(0.16);
    let dir = scratch("bal-shift");
    let v = balance(&dir, &r, &["--clip", "act", "--over", "0.1"]).unwrap();
    let glb = build(&dir.join("r.json"), &dir.join("glb"));
    let (times, all) = middles(&glb, "act");
    let fps = 1.0 / (times[1] - times[0]);
    let (kg, high) = (n(&v["kg"]), n(&v["heightM"]));
    near(1000.0 * all[0].0, kg, 0.03 * kg, "weight");
    // The same mean over the same time: three frames.
    assert_eq!(v["overS"], json!(0.1));
    let at = |f: usize| all[f].1;
    let push: Vec<V3> = (2..times.len() - 2).map(|f| { let a = scale(sub(sub(at(f + 2), at(f + 1)), sub(at(f - 1), at(f - 2))), fps * fps / 3.0); scale(add(a, [0.0, 9.81, 0.0]), kg) }).collect();
    let rub = push.iter().map(|p| p[0].hypot(p[2]) / p[1]).fold(0.0, f64::max);
    println!("{} against {rub}: {v}", v["gripNeeded"]);
    near(n(&v["gripNeeded"]["friction"]), rub, 0.05 * rub, "friction");
    // Without its own turning, the push from the ground points at the middle. The feet hold it back at the far end, so it leans out there.
    let f = (n(&v["footing"]["time"]) * fps).round() as usize;
    let p = push[f - 2];
    let m = (0..3).fold([0.0; 3], |s, k| add(s, scale(at(f + k - 1), 1.0 / 3.0)));
    let press = m[0] - m[1] * p[0] / p[1];
    // The outer edge of the soles, from the file.
    let g = GlbAsset::load(&std::fs::read(&glb).unwrap()).unwrap();
    let edge = g.scene(0, Some("act"), times[f], false).unwrap().meshes.iter().flat_map(|m| m.positions.chunks_exact(3).filter(|c| (c[1] as f64) < 0.01 * high).map(|c| c[0] as f64).collect::<Vec<_>>()).fold(f64::NEG_INFINITY, f64::max);
    println!("presses at {press}, edge {edge}");
    near(n(&v["footing"]["leastInsideM"]), edge - press, 0.012 * high, "footing");
}

/// It says which way it leans, as the creature faces, and by how much to move it back. Moved by that, it stands.
#[test]
fn it_tips_where_the_weight_is_past_the_feet() {
    let dir = scratch("bal-tip");
    let run = |x: f64, z: f64, narrow: bool| {
        // Explicit flexion provides support reach: a large translation
        // from neutral extended legs would lift the feet instead of testing
        // a body leaning over its fixed support polygon.
        let y = if narrow { -0.16 } else { -0.08 };
        let mut r = stands("bal-tip", 1.5, json!([[0, 0, y, 0], [0.5, x, y, z], [1.5, x, y, z]]));
        // For a rearward lean, bring the rear support pair nearer the
        // weight so the static body can cross that edge without overreaching
        // the legs. The same geometry must stand under a smaller shift.
        if narrow { r["limbs"][1]["mount"]["bind"] = json!(["r4", "r5", 0]); }
        r["rig"]["constraints"]["pelvis"]["translation"][0] = json!([x.min(-0.15), x.max(0.15)]);
        r["rig"]["constraints"]["pelvis"]["translation"][2] = json!([z.min(-0.15), z.max(0.15)]);
        balance(&dir, &r, &["--clip", "act"]).unwrap()
    };
    let (left, right, back) = (run(0.26, 0.0, false), run(-0.26, 0.0, false), run(0.0, -0.3, true));
    for (v, side) in [(&left, "left"), (&right, "right"), (&back, "back")] {
        println!("{side} {}", v["footing"]);
        assert!(v["footing"]["toward"] == side && n(&v["footing"]["leastInsideM"]) < 0.0 && v["next"].as_str().unwrap().contains(&format!("outside the effective support area toward the {side}")), "{v}");
        assert!(v["footing"]["pastItsFeet"].as_array().unwrap().last().unwrap()[1] == 1.5 && v.get("missing").is_some(), "{v}");
        // The warning is a moment about the support, not a false positive
        // caused by the original feet losing reach.
        assert_eq!(v["footing"]["feetChange"], false);
        near(n(&v["heldUpBy"]["ground"]), 1.0, 0.005, "ground");
    }
    near(n(&left["footing"]["leastInsideM"]), n(&right["footing"]["leastInsideM"]), 0.01, "both sides");
    // Far less stands without them, on each of the two support layouts.
    for v in [run(0.05, 0.0, false), run(0.0, -0.05, true)] {
        assert!(n(&v["footing"]["leastInsideM"]) > 0.0 && v.get("missing").is_none(), "{v}");
    }
}

/// In the air only a throw needs nothing. One that is too low for its time is told how high a ball would go, and so is right.
#[test]
fn a_jump_falls_as_a_ball_does() {
    let hop = |high: f64| {
        let mut r = bodies::walker("bal-hop");
        // The comparison explicitly changes the ballistic rise; permit
        // the control's requested height, keeping other axes unchanged.
        r["rig"]["constraints"]["pelvis"]["translation"][1][1] = json!(high.max(0.3));
        let mut rows = vec![json!([0, 0, 0, 0])];
        let up = |t: f64| high * 4.0 * t * (1.0 - t);
        for k in 0..=24 { let t = k as f64 / 24.0; rows.push(json!([0.4 + 0.4 * t, 0, up(t), 0])); }
        rows.push(json!([1.2, 0, 0, 0]));
        r["motion"] = json!({"fps": 60, "include": ["act"], "clips": {"act": {"from":"rest","length": 1.2, "loop": false, "ground": true, "tracks": {"bone:pelvis.translation": rows}}}});
        r
    };
    let dir = scratch("bal-hop");
    let first = balance(&dir, &hop(0.2), &["--clip", "act"]).unwrap();
    let s = n(&first["metersPerUnit"]);
    // As high as a ball that is up for 0.4 s, in recipe units.
    // Off the ground from just after it leaves to just before it lands, whatever the means around that say.
    let air = &first["air"][0];
    assert!((0.38..0.5).contains(&n(&air["from"])) && (0.7..0.82).contains(&n(&air["to"])), "{first}");
    assert!(n(&first["support"]["changingShare"]) > 0.05 && n(&first["support"]["shareOfClip"]) < 0.8, "{first}");
    let right = 9.81 * 0.4 * 0.4 / 8.0 / s;
    let words = first["next"].as_str().unwrap();
    let times: f64 = words.split("departure-to-landing line scales by ").nth(1).unwrap().split(' ').next().unwrap().trim_end_matches('.').parse().unwrap();
    println!("{times} for {}: {words}", right / 0.2);
    near(times, right / 0.2, 0.15 * times, "how much higher");
    assert!(n(&first["missing"]["way"][1]) > 0.3 * n(&first["weightN"]), "{first}");
    let v = balance(&dir, &hop(right), &["--clip", "act"]).unwrap();
    // Clear of the ground by the time a mean is taken over.
    assert!(v.get("missing").is_none() || n(&v["missing"]["timesItsWeight"]) < 0.15, "{v}");
    assert!(!v["next"].as_str().unwrap_or("").contains("no support was measured") && n(&v["air"][0]["offMPerS2"]) < 1.0, "{v}");
    // While it is up the ground gives nothing, so it gave more before and after.
    assert!(n(&carry(&v, "fore_L")["timesItsWeight"]) > 0.6, "{v}");
}

/// In a pose that is still, a joint works as hard as the weight below it turns it, which `rig mass` says too. A leg that stands works
/// against the ground as well.
#[test]
fn a_joint_carries_what_hangs_on_it() {
    let dir = scratch("bal-joints");
    let mut r = stands("bal-joints", 1.0, json!([[0, 0, 0, 0], [1, 0, 0, 0]]));
    // Compare the same discretized body: balance's voxel override was
    // otherwise coarser than the rig-mass recipe's voxel.
    r["clay"]["voxel"] = json!(0.016);
    let v = balance(&dir, &r, &["--clip", "act", "--out", dir.join("out").to_str().unwrap()]).unwrap();
    assert_eq!(v["joints"].as_array().unwrap().len(), 12);
    // All of them are in the saved report.
    let v = common::read_json(&dir.join("out/report.json"));
    let w = cli(&["rig", "mass", dir.join("r.json").to_str().unwrap(), "--columns", "240"]).unwrap();
    let hangs = |b: &str| n(&w["bones"].as_array().unwrap().iter().find(|x| x["bone"] == b).unwrap()["weightTurnsNm"]);
    let works = |b: &str| v["joints"].as_array().unwrap().iter().find(|x| x["bone"] == b).map(|x| n(&x["mostNm"]));
    near(works("tail_0").unwrap(), hangs("tail_0"), 0.03 * hangs("tail_0"), "tail");
    // Its foot is ahead of its elbow, and carries far more than the leg weighs.
    assert!(works("fore_lower_L").unwrap() > 5.0 * hangs("fore_lower_L"), "{v}");
}

/// A swimmer is carried by what isn't there, and says so. Held by its fins, they carry it, and only while they are held.
#[test]
fn what_is_held_carries_the_rest() {
    let dir = scratch("bal-held");
    let r = bodies::swimmer("bal-held");
    let free = balance(&dir, &r, &["--clip", "cruise"]).unwrap();
    near(n(&free["heldUpBy"]["nothing"]), 1.0, 0.01, "water");
    assert!(free["joints"] == json!([]) && free["next"].as_str().unwrap().contains("No ground or held support was measured"), "{free}");
    let held = balance(&dir, &r, &["--clip", "cruise", "--held", "fin", "--out", dir.join("out").to_str().unwrap()]).unwrap();
    near(n(&held["heldUpBy"]["held"]), 1.0, 0.01, "fins");
    assert!(held.get("missing").is_none() && held.get("footing").is_none(), "{held}");
    let c = held["carries"].as_array().unwrap();
    assert_eq!(c.len(), 2, "{held}");
    near(n(&c[0]["shareOfWeight"]), 0.5, 0.02, "each fin");
    assert!(held["joints"].as_array().unwrap().iter().any(|j| j["bone"].as_str().unwrap().starts_with("fin")), "{held}");
    assert!(dir.join("out/balance.png").exists() && dir.join("out/report.json").exists());
    // Named twice, a fin still has one grip, and what each carries adds up.
    // Use the actual authored two-second cruise, not the retired stock duration.
    let length = n(&r["motion"]["clips"]["cruise"]["length"]);
    let duplicate = format!("fin,fin_L@0-{:.4},fin_L@{:.4}-{length}", length * 2.0 / 3.0, length / 3.0);
    let twice = balance(&dir, &r, &["--clip", "cruise", "--held", &duplicate]).unwrap();
    assert_eq!(twice["carries"].as_array().unwrap().len(), 2, "{twice}");
    near(twice["carries"].as_array().unwrap().iter().map(|c| n(&c["shareOfWeight"])).sum(), n(&twice["heldUpBy"]["held"]), 0.003, "sum");
    // A grip between two frames counts as one frame, also at the seam of the loop.
    for at in ["0.503-0.507".to_owned(), format!("{:.3}-{:.3}", length - 0.004, length - 0.001)] {
        let v = balance(&dir, &r, &["--clip", "cruise", "--held", &format!("fin@{at}")]).unwrap();
        assert!(v["carries"].as_array().unwrap().len() == 2 && n(&v["heldUpBy"]["held"]) > 0.0 && n(&v["heldUpBy"]["held"]) < 0.1, "{v}");
        assert!(n(&v["support"]["shareOfClip"]) > 0.0 && n(&v["support"]["shareOfClip"]) < 0.02 && !v["air"].as_array().unwrap().is_empty(), "{v}");
    }
    let part = balance(&dir, &r, &["--clip", "cruise", "--held", &format!("fin@0-{}", length / 2.0)]).unwrap();
    near(n(&part["heldUpBy"]["held"]), 0.5, 0.03, "half the time");
    for (held, says) in [("wing", "nothing is called"), ("fin@2-1", "Write NAME@"), ("fin@0-99", "seconds up to")] {
        let e = format!("{:#}", balance(&dir, &r, &["--clip", "cruise", "--held", held]).unwrap_err());
        assert!(e.contains("--held") && e.contains(says), "{e}");
    }
}

/// Explicit plant/release keys declare ground both here and for a part that swings.
#[test]
fn an_explicit_support_schedule_is_on_the_ground() {
    let mut r = bodies::walker("bal-trot");
    r["motion"]["include"] = json!(["trot"]);
    let mut trot=authored_bodies::authored_cycle(&r,&[("fore_L",0.),("hind_R",0.),("fore_R",0.5),("hind_L",0.5)],0.8,0.62,[0.,0.,0.18],0.062,-0.045,true);
    trot.as_object_mut().unwrap().shift_remove("ground");
    r["motion"]["clips"]["trot"]=trot;
    let dir = scratch("bal-trot");
    let v = balance(&dir, &r, &["--clip", "trot"]).unwrap();
    near(n(&v["heldUpBy"]["ground"]), 1.0, 0.02, "ground");
    let v = cli(&["motion", "swing", dir.join("r.json").to_str().unwrap(), "--clip", "trot", "--part", "tail", "--hits", "ground", "--voxel", "0.016", "--out", dir.join("swing").to_str().unwrap()]).unwrap();
    assert!(v["hits"]["skin"].as_array().unwrap().iter().any(|s| s["between"][1] == "ground"), "{v}");
}

/// Ground that is there for a moment between two frames gives a push then, and the rest of the time is still told as in the air.
#[test]
fn ground_for_a_moment_hides_nothing() {
    let mut r = stands("bal-moment", 1.0, json!([[0, 0, 0, 0], [1, 0, 0, 0]]));
    r["motion"]["clips"]["act"].as_object_mut().unwrap().remove("ops");
    r["motion"]["clips"]["act"]["ground"] = json!([[0.503, 0.507]]);
    let v = balance(&scratch("bal-moment"), &r, &["--clip", "act"]).unwrap();
    assert!(n(&v["support"]["shareOfClip"]) < 0.05 && n(&v["heldUpBy"]["ground"]) > 0.0 && n(&v["heldUpBy"]["ground"]) < 0.2, "{v}");
    let air = v["air"].as_array().unwrap();
    assert_eq!(air.len(), 2, "{v}");
    for a in air { near(n(&a["offMPerS2"]), 9.81, 0.3, "it hangs in the air"); }
    assert!(v["next"].as_str().unwrap().contains("no support was measured"), "{v}");
}

/// What rests on its elbow spares the hand: below the ground's push a joint carries only what hangs on it.
#[test]
fn an_elbow_on_the_ground_spares_the_hand() {
    let mut r = gb_tools::ops::new_recipe("bal-elbow", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.02);
    let leg = |uid: &str, bind: Value| json!({"uid": uid, "part": "prims", "orient": "native", "mirror": true, "mount": {"bind": bind, "theta": -20}, "params": {"chain": [[0, 0, 0], [0.02, -0.4, 0], [0.02, -0.25, 0.22]],
        "shapes": [{"type": "cone", "a": [0, 0, 0], "b": [0.02, -0.4, 0], "r": [0.05, 0.04], "bone": 0}, {"type": "cone", "a": [0.02, -0.4, 0], "b": [0.02, -0.25, 0.22], "r": [0.035, 0.035], "bone": 1}]}});
    r["parts"] = json!([leg("a", json!(["r0", "r1", 0.05])), leg("b", json!(["r0", "r1", 0.95]))]);
    // The elbow support is a static load control; no idle slither or
    // inferred trunk movement is part of its authored rigid pose.
    r["motion"] = json!({"include": ["act"], "clips": {"act": {"from":"rest","length": 1, "ground": true, "tracks": {"bone:pelvis.translation": [[0, 0, 0, 0], [1, 0, 0, 0]]}}}});
    let dir = scratch("bal-elbow");
    let v = balance(&dir, &r, &["--clip", "act", "--out", dir.join("out").to_str().unwrap()]).unwrap();
    let w = cli(&["rig", "mass", dir.join("r.json").to_str().unwrap()]).unwrap();
    for part in ["a", "b"] { for side in ["_L", "_R"] {
        let hangs = n(&w["bones"].as_array().unwrap().iter().find(|b| b["bone"] == format!("{part}_1{side}")).unwrap()["weightTurnsNm"]);
        let works = |b: String| n(&v["joints"].as_array().unwrap().iter().find(|j| j["bone"] == b).unwrap()["mostNm"]);
        let foot = carry(&v, &format!("{part}{side}"));
        // A quarter of the whole, on the elbow. With that on it too, the hand's joint would work ten times as hard.
        near(n(&foot["shareOfWeight"]), 0.25, 0.02, "each leg");
        near(works(format!("{part}_1{side}")), hangs, 0.15 * hangs, "the hand");
        assert!(works(format!("{part}{side}")) > 5.0 * hangs, "{v}");
    } }
}


#[test]
fn finite_scene_skin_support_without_holds_and_no_false_air_support() {
    let mut r=bodies::walker("scene_balance");
    r["scale"]=json!({"metersPerUnit":0.5});
    r["motion"]=json!({"include":["act"],"clips":{"act":{"from":"rest","length":1,"loop":false,"ground":false,"tracks":{},"scene":{"objects":{"platform":{"shape":{"type":"box","size":[2.,0.08,2.]},"keys":[{"time":0,"position":[0,-0.04,0]}]}}}}}});
    let dir=scratch("scene-balance");
    let v=balance(&dir,&r,&["--clip","act"]).unwrap();
    eprintln!("scene skin support {v}");
    near(n(&v["heldUpBy"]["ground"]),1.,0.02,"feet on scene");
    near(n(&v["heldUpBy"]["held"]),0.,0.001,"push only");
    assert!(v.get("missing").is_none());
    for y in [-0.25,0.0] {
        // At y=0 the platform extends to +4cm: the skin is inside,
        // not standing on its upper face.
        r["motion"]["clips"]["act"]["scene"]["objects"]["platform"]["keys"][0]["position"][1]=json!(y);
        let v=balance(&dir,&r,&["--clip","act"]).unwrap();
        eprintln!("no support at {y}: {v}");
        near(n(&v["heldUpBy"]["nothing"]),1.,0.01,"no invented support");
    }
}

#[test]
fn held_soles_support_on_slopes_and_two_heights_not_as_grips() {
    let mut r=bodies::walker("sloped_bal");
    r["scale"]=json!({"metersPerUnit":0.5});
    r["motion"]=json!({"include":["act"],"clips":{"act":{"from":"rest","length":1,"loop":false,"ground":false,"tracks":{}}}});
    let dir=scratch("sloped_bal");
    let path=dir.join("r.json");write_json(&path,&r);
    let glb=GlbAsset::load(&std::fs::read(build(&path,&dir.join("rest"))).unwrap()).unwrap();
    let joints=glb.joint_positions(None,0.).unwrap();
    let angle=20f64.to_radians();let q=quat_axis_angle([1.,0.,0.],angle);
    let mut objects=serde_json::Map::new();let mut ops=vec![];
    for limb in ["fore_L","fore_R","hind_L","hind_R"] {
        let p=joints.iter().find(|(name,_)|name==&format!("socket_{limb}")).unwrap().1;
        let elevated=if limb.starts_with("hind") {0.015} else {0.};
        let sole=add(p,[0.,elevated,0.]);
        let center=sub(sole,quat_rotate(q,[0.,0.04,0.]));
        objects.insert(limb.into(),json!({"shape":{"type":"box","size":[0.1,0.08,0.18]},"keys":[{"time":0,"position":center,"rotation":[20,0,0]}]}));
        ops.push(json!({"op":"hold","limb":limb,"to":format!("scene:{limb}"),"at":{"face":"+y","point":[0,0]},"end":1,"turn":"sole"}));
    }
    r["motion"]["clips"]["act"]["scene"]=json!({"objects":objects});
    r["motion"]["clips"]["act"]["ops"]=json!(ops);
    let v=balance(&dir,&r,&["--clip","act","--friction","0.5"]).unwrap();
    eprintln!("slope high friction {v}");
    near(n(&v["heldUpBy"]["ground"]),1.,0.04,"scene slope held soles");
    near(n(&v["heldUpBy"]["held"]),0.,0.001,"held feet push only");
    near(n(&v["gripNeeded"]["friction"]),angle.tan(),0.025,"slope friction threshold");
    assert!(v.get("missing").is_none());
    let v=balance(&dir,&r,&["--clip","act","--friction","0.2"]).unwrap();
    eprintln!("slope low friction {v}");
    assert!(v["missing"]["timesItsWeight"].as_f64().unwrap_or(0.)>0.08);
}

#[test]
fn named_scene_grip_is_not_mistaken_for_a_standing_foot() {
    let mut r=bodies::swimmer("scene_grip");
    r["scale"]=json!({"metersPerUnit":0.5});
    r["motion"]=json!({"include":["act"],"clips":{"act":{"from":"rest","length":1,"loop":false,"ground":false,"tracks":{}}}});
    let dir=scratch("scene_grip");
    let path=dir.join("r.json");write_json(&path,&r);
    let g=GlbAsset::load(&std::fs::read(build(&path,&dir.join("rest"))).unwrap()).unwrap();
    let j=g.joint_positions(None,0.).unwrap();
    let p=j.iter().find(|(name,_)|name=="fin_tip_L").unwrap().1;
    let origin=add(p,[0.,0.01,0.]);
    r["motion"]["clips"]["act"]["scene"]=json!({"objects":{"grip":{"shape":{"type":"box","size":[0.02,0.02,0.02]},"keys":[{"time":0,"position":origin}]}}});
    r["motion"]["clips"]["act"]["ops"]=json!([{"op":"hold","limb":"fin_L","to":"scene:grip","at":{"face":"-y","point":[0,0]},"end":1}]);
    let report=balance(&dir,&r,&["--clip","act"]).unwrap();
    eprintln!("named non-leg grip {report}");
    near(n(&report["heldUpBy"]["held"]),1.,0.01,"named grip");
    near(n(&report["heldUpBy"]["ground"]),0.,0.01,"not terrain support");
}

#[test]
fn scene_contact_tolerance_scales_with_creature_not_one_centimetre() {
    let mut r=bodies::walker("scaled_scene_balance");
    let dir=scratch("scaled_scene_balance");
    for scale in [0.05,8.] {
        r["scale"]=json!({"metersPerUnit":scale});
        let half=0.08*scale;
        // Same geometry in recipe units at 160x different physical scales.
        let top=-0.006*scale;
        r["motion"]=json!({"include":["act"],"clips":{"act":{"from":"rest","length":1,"loop":false,"ground":false,"tracks":{},"scene":{"objects":{"platform":{"shape":{"type":"box","size":[4.*scale,2.*half,4.*scale]},"keys":[{"time":0,"position":[0,top-half,0]}]}}}}}});
        let v=balance(&dir,&r,&["--clip","act"]).unwrap();
        eprintln!("scaled {scale}m/unit, high {}m, near {}",v["heightM"],v["sceneSupport"]);
        near(n(&v["heldUpBy"]["ground"]),1.,0.03,"size relative support");
        near(n(&v["heldUpBy"]["held"]),0.,0.001,"push only");
        assert!(v.get("missing").is_none());
        let glb=GlbAsset::load(&std::fs::read(build(&dir.join("r.json"),&dir.join(format!("actual-{scale}")))).unwrap()).unwrap();
        let lowest=glb.scene(0,Some("act"),0.5,false).unwrap().meshes.iter().flat_map(|m|m.positions.chunks_exact(3)).map(|p|p[1] as f64).fold(f64::INFINITY,f64::min);
        let gap=lowest-top;
        eprintln!("actual scaled GLB lowest {lowest}m, gap {gap}m");
        assert!(gap.abs()<0.01*n(&v["heightM"]));
        if scale>1. {assert!(gap>0.01,"old centimetre cap must miss actual support");}
        // A much lower scene surface must be airborne at either scale.
        r["motion"]["clips"]["act"]["scene"]["objects"]["platform"]["keys"][0]["position"][1]=json!(-0.04*scale-half);
        let v=balance(&dir,&r,&["--clip","act"]).unwrap();
        near(n(&v["heldUpBy"]["nothing"]),1.,0.01,"no invented support");
    }
}
