//! `copy` clips: a mirror image, another pace, or part of a clip, read back from the exported file.
use gb_core::{math::*, Recipe};
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};
use std::collections::BTreeMap;
#[path = "common/bodies.rs"]
mod bodies;
#[path = "common/authored_bodies.rs"]
mod authored_bodies;
#[path = "common/legacy_motion.rs"]
mod legacy_motion;
mod common;

/// A body with a pair of arms and a tail, and one arm that strikes. Nothing here is any one animal.
fn recipe(clips: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("striker", "blank").unwrap();
    let ids: Vec<Value> = r["spine"].as_array().unwrap().iter().map(|s| s["id"].clone()).collect();
    let bind = |t: f64| json!([ids[0], ids[ids.len() - 1], t]);
    r["clay"]["voxel"] = json!(0.025);
    r["limbs"] = json!([
        {"uid": "tail", "generator": "chain", "role": "tail", "mirror": false, "mount": {"bind": bind(0.05), "theta": 90}, "segments": [[0, 0, -0.15], [0, 0, -0.15], [0, 0, -0.15]], "radii": [0.05, 0.05, 0.04, 0.03]},
        {"uid": "feeler", "generator": "chain", "role": "appendage", "mirror": true, "mount": {"bind": bind(0.95), "theta": 60}, "segments": [[0.08, 0.05, 0.08], [0.02, 0.05, 0.08], [0, 0, 0.1]], "radii": [0.03, 0.03, 0.025, 0.02]}]);
    // The mirrored-copy control intentionally drives both opposing
    // shoulders, though the source only animates the left. Translation
    // boxes mirror in X and the two central rotations permit either sign.
    r["limbs"][1]["articulation"]["first"]=common::swing([1.,0.,0.],[0.,1.,0.],80.,[-50.,50.]);
    common::intent(&mut r,"feeler_1_L",json!({"translation":[[0,0.03],[0,0.02],[0,0.01]]}));
    common::intent(&mut r,"feeler_1_R",json!({"translation":[[-0.03,0],[0,0.02],[0,0.01]]}));
    common::intent(&mut r,"chest",common::swing([0.,0.,1.],[0.,1.,0.],40.,[-20.,20.]));
    common::intent(&mut r,"tail_1",json!({"type":"hinge","axis":[0,1,0],"min":-30,"max":30}));
    r["motion"] = json!({"clips": {"strike": {"length": 1.0, "tracks": {
        "bone:feeler_0_L.rotation": [[0, 0, 0, 0], [0.4, -20, 60, 10], [0.6, 30, -40, 0], [1, 10, 0, 0]],
        "bone:feeler_1_L.translation": [[0, 0, 0, 0], [0.5, 0.03, 0.02, 0.01], [1, 0, 0, 0]],
        "bone:chest.rotation": [[0, 0, 0, 0], [0.5, 5, 25, 8], [1, 0, 0, 0]],
        "bone:tail_1.rotation": [[0, 0, 0, 0], [0.5, 0, 30, 0], [1, 0, 5, 0]]}}}});
    if clips.as_object().unwrap().values().any(|c|c["copy"]=="idle"){r["motion"]["clips"]["idle"]=json!({"from":"rest","length":1,"loop":true,"ground":false,"tracks":{}});}
    for (k, v) in clips.as_object().unwrap() { r["motion"]["clips"][k] = v.clone(); }
    let names: Vec<&String> = r["motion"]["clips"].as_object().unwrap().keys().collect();
    r["motion"]["include"] = json!(names);
    r
}

struct Built { glb: GlbAsset, report: Value }
fn build(r: Value) -> anyhow::Result<Built> {
    let b = gb_tools::pipeline::build_asset(&Recipe::from_value(r)?, &gb_tools::BuildOptions { texture: 64, ao_rays: 4, ..Default::default() })?;
    Ok(Built { glb: GlbAsset::load(&b.glb)?, report: b.report })
}
impl Built {
    fn pose(&self, clip: &str, t: f64) -> BTreeMap<String, V3> { self.glb.joint_positions(Some(clip), t).unwrap().into_iter().collect() }
    fn lasts(&self, clip: &str) -> f64 { self.glb.animation_duration(clip).unwrap() }
    fn row(&self, clip: &str) -> &Value { self.report["clips"].as_array().unwrap().iter().find(|c| c["name"] == clip).unwrap() }
    /// The largest distance between two poses.
    fn apart(&self, a: (&str, f64), b: (&str, f64), flip: bool) -> f64 {
        let (p, q) = (self.pose(a.0, a.1), self.pose(b.0, b.1));
        p.iter().map(|(n, x)| {
            if !flip { return len(sub(*x, q[n])); }
            let y = q[&swapped(n)];
            len(sub(*x, [-y[0], y[1], y[2]]))
        }).fold(0.0, f64::max)
    }
}
fn swapped(n: &str) -> String {
    if let Some(s) = n.strip_suffix("_L") { format!("{s}_R") } else if let Some(s) = n.strip_suffix("_R") { format!("{s}_L") } else { n.replace("_L_", "_#_").replace("_R_", "_L_").replace("_#_", "_R_") }
}

#[test]
fn a_mirror_copy_is_the_other_side() {
    let b = build(recipe(json!({"other": {"copy": "strike", "mirror": true}, "back": {"copy": "other", "mirror": true}}))).unwrap();
    assert!((b.lasts("other") - b.lasts("strike")).abs() < 1e-6);
    // Joints fitted to the clay differ from side to side by a fraction of a voxel.
    for i in 0..=20 {
        let t = i as f64 / 20.0;
        let (flip, twice) = (b.apart(("other", t), ("strike", t), true), b.apart(("back", t), ("strike", t), false));
        assert!(flip < 2e-3 && twice < 1e-5, "{t}: {flip} {twice}");
    }
    // The other arm moves, and the first does not lead.
    assert!(b.apart(("other", 0.4), ("strike", 0.4), false) > 0.02);
    assert_eq!(b.row("other")["copyOf"], "strike");
    assert!(b.row("other")["dispatch"]["diagnostics"].as_array().unwrap().is_empty(), "{}", b.row("other"));
}

#[test]
fn a_copy_runs_at_another_pace_or_backwards() {
    let b = build(recipe(json!({"fast": {"copy": "strike", "speed": 2}, "slow": {"copy": "strike", "length": 2.5}, "undo": {"copy": "strike", "speed": -1},
        "snap": {"copy": "strike", "timing": [[0, 0], [0.8, 0.4], [1.2, 0.4], [1.3, 0.6], [2.0, 1.0]]},
        "part": {"copy": "strike", "timing": [[0, 0.4], [0.4, 0.8]]},
        "wave": {"copy": "strike", "timing": [[0, 0], [0.5, 0.5], [1, 0]], "loop": true}}))).unwrap();
    for (c, t) in [("fast", 0.5), ("slow", 2.5), ("undo", 1.0), ("snap", 2.0), ("part", 0.4), ("wave", 1.0)] { assert!((b.lasts(c) - t).abs() < 1e-5, "{c} {}", b.lasts(c)); }
    for i in 0..=30 {
        let s = i as f64 / 30.0;
        for (c, t) in [("fast", s / 2.0), ("slow", s * 2.5), ("undo", 1.0 - s)] { let d = b.apart((c, t), ("strike", s), false); assert!(d < 1e-4, "{c} {t}: {d}"); }
    }
    for (c, t, s) in [("snap", 0.0, 0.0), ("snap", 0.8, 0.4), ("snap", 1.0, 0.4), ("snap", 1.2, 0.4), ("snap", 1.3, 0.6), ("snap", 2.0, 1.0), ("part", 0.0, 0.4), ("part", 0.4, 0.8), ("wave", 0.5, 0.5), ("wave", 1.0, 0.0)] {
        let d = b.apart((c, t), ("strike", s), false);
        assert!(d < 1e-3, "{c} {t}: {d}");
    }
    assert_eq!((b.row("wave")["loop"].clone(), b.row("snap")["loop"].clone()), (json!(true), json!(false)));
}

/// The exact logical duration of a timed copy can differ from its f32 final
/// key in either direction. Reversing and retiming it must not write negative
/// keys or shift the first/last pose in the serialized clip.
#[test]
fn nested_copies_keep_exact_clock_endpoints() {
    let short = 0.6_f64 - 0.4;
    let long = 0.7_f64;
    assert!((short as f32 as f64) > short && (long as f32 as f64) < long);
    let b = build(recipe(json!({
        "short": {"copy":"strike", "timing":[[0,0.4],[short,0.6]]},
        "long": {"copy":"strike", "timing":[[0,0.1],[long,0.8]]},
        "backShort": {"copy":"short", "speed":-1},
        "backLong": {"copy":"long", "speed":-1.7},
        "forward": {"copy":"short", "length":0.19},
        "curve": {"copy":"short", "timing":[[0,short],[0.3,0]]}
    }))).unwrap();
    assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
    for (clip, source, duration, source_duration, backwards) in [
        ("backShort", "short", short, short, true),
        ("backLong", "long", long/1.7, long, true),
        ("forward", "short", 0.19, short, false),
        ("curve", "short", 0.3, short, true)
    ] {
        let glb = &b.glb.glb;
        let anim = glb.json["animations"].as_array().unwrap().iter()
            .find(|a| a["name"] == clip).unwrap();
        for sampler in anim["samplers"].as_array().unwrap() {
            let (keys, n) = glb.read(sampler["input"].as_u64().unwrap() as usize).unwrap();
            assert_eq!(n, 1);
            assert_eq!(keys.first(), Some(&0.), "{clip}");
            assert_eq!(keys.last(), Some(&(duration as f32 as f64)), "{clip}");
            assert!(keys.windows(2).all(|w| w[0] >= 0. && w[1] > w[0]), "{clip}: {keys:?}");
        }
        assert!((b.row(clip)["duration"].as_f64().unwrap() - duration).abs() < 1e-12);
        // Even copies retain all source keys, so their interpolated poses
        // agree too. Drawn timing is resampled; compare its actual baked keys
        // (including both endpoints), rather than asserting an exact match
        // between differing sample grids for a sharply moving limb.
        let times = if clip == "curve" {
            glb.read(anim["samplers"][0]["input"].as_u64().unwrap() as usize).unwrap().0
        } else {
            (0..=20).map(|i| i as f64/20.*duration).collect()
        };
        for t in times {
            let phase = (t/duration).min(1.);
            let source_phase = if backwards { 1.-phase } else { phase };
            let d = b.apart((clip,t), (source, source_phase*source_duration), false);
            assert!(d < 1e-6, "{clip} {phase}: {d}");
        }
    }
}

fn add_turn(r:&mut Value){
    r["motion"]["clips"]["turn_left_90"]=json!({"from":"rest","ground":false,"length":1,
        "rootMotion":[[0,0,0,0,0],[0.5,0.06,0,0.15,45],[1,0.2,0,0.2,90]],"tracks":{}});
}

#[test]
fn a_walk_keeps_its_footing_when_it_is_copied() {
    let mut r = bodies::walker("walker");
    r["motion"]["clips"]["walk"]=authored_bodies::authored_cycle(&r,&[("fore_L",0.),("hind_R",0.),("fore_R",0.5),("hind_L",0.5)],1.1,0.75,[0.,0.,0.16],0.062,-0.045,true);
    add_turn(&mut r);
    let new_clips = json!({"stroll": {"copy": "walk", "speed": 0.7}, "mirrored": {"copy": "walk", "mirror": true}, "later": {"copy": "walk", "timing": [[0, 0.2], [1, 1.2]]},
        "turn_R": {"copy": "turn_left_90", "mirror": true}, "return": {"copy": "turn_left_90", "speed": -1}});
    for (name,v) in new_clips.as_object().unwrap(){r["motion"]["clips"][name]=v.clone();}
    let walk = { let mut p = r.clone(); p["motion"]["include"] = json!(["walk"]); build(p).unwrap().lasts("walk") };
    r["motion"]["clips"]["later"]["timing"] = json!([[0, 0.25 * walk], [walk, 1.25 * walk]]);
    r["motion"]["include"] = json!(["walk", "stroll", "mirrored", "later", "turn_left_90", "turn_R", "return"]);
    let b = build(r).unwrap();
    let meta = |c: &str| b.glb.glb.json["animations"].as_array().unwrap().iter().find(|a| a["name"] == c).unwrap()["extras"]["globberator"].clone();
    let (w, s, m, l) = (meta("walk"), meta("stroll"), meta("mirrored"), meta("later"));
    let speed = |name:&str| {
        let length=b.lasts(name);
        let a=b.pose(name,0.)["root"];let z=b.pose(name,length)["root"];
        len(sub(z,a))/length
    };
    let ws=speed("walk");
    assert!(ws>0.0 && (speed("stroll")/ws-0.7).abs()<1e-3 && (speed("mirrored")-ws).abs()<1e-6 && (speed("later")-ws).abs()<1e-6);
    assert!(!w["events"].as_array().unwrap().is_empty());
    for v in [&s, &m, &l] { assert_eq!(v["loop"], true); assert_eq!(v["events"].as_array().unwrap().len(), w["events"].as_array().unwrap().len(), "{v}"); }
    // Each footfall lands where the walk has it: later in seconds, on the other foot, or earlier in the cycle.
    for e in w["events"].as_array().unwrap() {
        let (ph, foot) = (e["phase"].as_f64().unwrap(), e["foot"].as_str().unwrap());
        for (v, foot, ph) in [(&s, foot.to_string(), ph), (&m, swapped(foot), ph), (&l, foot.to_string(), ph - 0.25)] {
            assert!(v["events"].as_array().unwrap().iter().any(|x| { let d = (x["phase"].as_f64().unwrap() - ph).rem_euclid(1.0); x["type"] == e["type"] && x["foot"] == foot.as_str() && d.min(1.0 - d) < 1e-3 }), "{foot} {ph} {v}");
        }
    }
    // A turn goes the other way in the mirror, and back again in reverse, from where it stands.
    let way = |c: &str| { let t = b.row(c)["travel"].as_array().unwrap().clone(); [&t[0], &t[t.len() - 1]].map(|r| [0, 1, 2, 3].map(|k| r[k].as_f64().unwrap())) };
    let (l, r, back) = (way("turn_left_90"), way("turn_R"), way("return"));
    assert!(l[1][3].abs() > 80.0 && (l[1][3] + r[1][3]).abs() < 1e-5 && (l[1][0] + r[1][0]).abs() < 1e-5, "{l:?} {r:?}");
    assert!((l[1][3] + back[1][3]).abs() < 1e-5 && back[0].iter().all(|x| x.abs() < 1e-6), "{l:?} {back:?}");
    let names = ["walk", "stroll", "mirrored", "later", "turn_left_90", "turn_R", "return"].map(String::from);
    let gates = gb_tools::gates::export_clip_gates(&b.glb, &names).unwrap();
    for n in &names { assert_eq!(gates["clips"][n]["pass"], true, "{n}: {}", gates["clips"][n]); }
}

#[test]
fn a_grip_comes_along() {
    let b = build(recipe(json!({
        "grab": {"length": 2, "ops": [{"op": "hold", "limb": "feeler_L", "to": "scene", "start": 0.5, "end": 1.5, "ramp": 0.1}]},
        "grab_R": {"copy": "grab", "mirror": true, "speed": 2}}))).unwrap();
    let (l, r) = (&b.row("grab")["holds"][0], &b.row("grab_R")["holds"][0]);
    assert_eq!(swapped(l["by"].as_str().unwrap()), r["by"].as_str().unwrap());
    for (x, y) in [(0, 0), (0, 1)] {
        let (a, c) = (l["firmKeys"][x][y].as_f64().unwrap(), r["firmKeys"][x][y].as_f64().unwrap());
        assert!((a / 2.0 - c).abs() < 1e-6, "{l} {r}");
    }
    assert!((l["firmAt"].as_f64().unwrap() / 2.0 - r["firmAt"].as_f64().unwrap()).abs() < 1e-6);
}

#[test]
fn what_cannot_be_mirrored_is_told() {
    let mut r = recipe(json!({"other": {"copy": "strike", "mirror": true}}));
    r["limbs"][1]["mirror"] = json!(false);
    // Preserve the single arm's declared local translation, while removing
    // only the two actual names that no longer exist in this fixture.
    let defs=r["rig"]["constraints"].as_object_mut().unwrap();
    let mut left=defs.shift_remove("feeler_1_L").unwrap();
    defs.shift_remove("feeler_1_R").unwrap();
    // A mirrored copy on this intentionally unpaired bone reflects the
    // authored X displacement on the same bone. Author that exact range.
    left["translation"][0]=json!([-0.03,0.03]);
    defs.insert("feeler_1".into(),left);
    // One arm alone, off to the side, has nothing to give its motion to.
    for t in ["bone:feeler_0", "bone:feeler_1"] {
        let kind = if t.ends_with('0') { "rotation" } else { "translation" };
        let v = r["motion"]["clips"]["strike"]["tracks"].as_object_mut().unwrap().shift_remove(&format!("{t}_L.{kind}")).unwrap();
        r["motion"]["clips"]["strike"]["tracks"][format!("{t}.{kind}")] = v;
    }
    let b = build(r).unwrap();
    let told = b.row("other")["dispatch"]["diagnostics"].as_array().unwrap();
    assert!(told.iter().any(|d| d["code"] == "motion.mirrorUneven" && d["names"].as_array().unwrap().iter().any(|n| n == "feeler_0")), "{told:?}");
}

#[test]
fn a_moment_between_two_frames_is_not_lost() {
    // A stop, a flick back and a dash, all between frames 1/30 s apart.
    let rows = json!([[0, 0], [0.1011, 0.4], [0.1072, 0.4], [0.1133, 0.2], [0.1207, 0.6], [0.5, 1.0]]);
    let b = build(recipe(json!({"flick": {"copy": "strike", "timing": rows},
        "grab": {"length": 2, "ops": [{"op": "hold", "limb": "feeler_L", "to": "scene", "start": 0.5, "end": 1.5, "ramp": 0.1}]},
        "clutch": {"copy": "grab", "timing": [[0, 0], [0.2, 2]]}}))).unwrap();
    for r in rows.as_array().unwrap() {
        let d = b.apart(("flick", r[0].as_f64().unwrap()), ("strike", r[1].as_f64().unwrap()), false);
        assert!(d < 1e-3, "{r}: {d}");
    }
    // A grip begins and ends when the source's does, not on the nearest frame.
    let (l, r) = (&b.row("grab")["holds"][0]["firmKeys"][0], &b.row("clutch")["holds"][0]["firmKeys"][0]);
    for k in [0, 1] { assert!((l[k].as_f64().unwrap() / 10.0 - r[k].as_f64().unwrap()).abs() < 1e-5, "{l} {r}"); }
}

#[test]
fn a_turn_retimes_with_crowded_keys() {
    let mut r = bodies::walker("turner");
    add_turn(&mut r);
    r["motion"]["include"] = json!(["turn_left_90"]);
    let lasts = build(r.clone()).unwrap().lasts("turn_left_90");
    // A slow start, five rows within a few hundredths of a second, then the rest.
    let rows: Vec<[f64; 2]> = vec![[0.0, 0.0], [1.0, 0.2 * lasts], [1.011, 0.22 * lasts], [1.017, 0.22 * lasts], [1.023, 0.25 * lasts], [1.05, 0.27 * lasts], [1.0 + lasts, lasts]];
    let whole = 1.0 + lasts;
    let new_clips = json!({"uneven": {"copy": "turn_left_90", "timing": rows}, "again": {"copy": "uneven", "timing": [[0, 0], [0.5, 1.017], [0.507, 1.023], [2, whole]]}});
    for (name,v) in new_clips.as_object().unwrap(){r["motion"]["clips"][name]=v.clone();}
    r["motion"]["include"] = json!(["turn_left_90", "uneven", "again"]);
    let b = build(r).unwrap();
    // A joint on the ground, as a reader of the file works it out: rows of travel are at `travelTimes`, or evenly spaced.
    let ground = |c: &str, t: f64| -> BTreeMap<String, V3> {
        let meta = b.glb.glb.json["animations"].as_array().unwrap().iter().find(|a| a["name"] == c).unwrap()["extras"]["globberator"].clone();
        if meta["rootMotion"]==true {return b.pose(c,t);}
        let way: Vec<[f64; 4]> = serde_json::from_value(meta["travel"].clone()).unwrap();
        let n = way.len() - 1;
        let when: Vec<f64> = serde_json::from_value(meta["travelTimes"].clone()).unwrap_or_else(|_| (0..=n).map(|i| b.lasts(c) * i as f64 / n as f64).collect());
        let i = (1..n).find(|&i| when[i] > t).unwrap_or(n) - 1;
        let f = ((t - when[i]) / (when[i + 1] - when[i])).clamp(0.0, 1.0);
        let w = [0, 1, 2, 3].map(|k| way[i][k] + (way[i + 1][k] - way[i][k]) * f);
        let q = quat_axis_angle([0.0, 1.0, 0.0], w[3].to_radians());
        b.pose(c, t).into_iter().map(|(n, p)| (n, add(quat_rotate(q, p), [w[0], w[1], w[2]]))).collect()
    };
    let apart = |a: (&str, f64), c: (&str, f64)| { let (p, q) = (ground(a.0, a.1), ground(c.0, c.1)); p.iter().map(|(n, x)| len(sub(*x, q[n]))).fold(0.0, f64::max) };
    for [t, s] in &rows { let d = apart(("uneven", *t), ("turn_left_90", *s)); assert!(d < 2e-4, "{t}: {d}"); }
    for (t, s) in [(0.0, 0.0), (0.5, 1.017), (0.507, 1.023), (2.0, whole)] { let d = apart(("again", t), ("uneven", s)); assert!(d < 2e-4, "{t}: {d}"); }
    let names = ["turn_left_90", "uneven"].map(String::from);
    let gates = gb_tools::gates::export_clip_gates(&b.glb, &names).unwrap();
    for n in &names { assert_eq!(gates["clips"][n]["pass"], true, "{n}: {}", gates["clips"][n]); }
}


#[test]
fn nonlinear_in_place_retime_reports_its_actual_stance_slip() {
    let mut r=bodies::walker("crowded support clock");
    r["motion"]["clips"]["walk"]=authored_bodies::authored_cycle(&r,&[("fore_L",0.),("hind_R",0.),("fore_R",0.5),("hind_L",0.5)],1.1,0.75,[0.,0.,0.16],0.062,-0.045,true);
    let mut one=r.clone();one["motion"]["include"]=json!(["walk"]);
    let length=build(one).unwrap().lasts("walk");
    r["motion"]["clips"]["uneven"]=json!({"copy":"walk","timing":[[0,0],[0.3,0.2*length],[0.311,0.22*length],[0.317,0.22*length],[0.323,0.25*length],[0.35,0.27*length],[1.0+length,length]]});
    r["motion"]["include"]=json!(["walk","uneven"]);
    let mut b=build(r).unwrap();
    legacy_motion::legacy_in_place(&mut b.glb);
    let names=["walk","uneven"].map(String::from);
    let gates=gb_tools::gates::export_clip_gates(&b.glb,&names).unwrap();
    assert_eq!(gates["clips"]["walk"]["pass"],true);
    assert_eq!(gates["clips"]["uneven"]["pass"],false);
    assert!(gates["clips"]["uneven"]["failures"].as_array().unwrap().iter().any(|f|
        f["gate"]=="planted feet neither slide nor sink"&&f["detail"]["slide"].as_f64().is_some_and(|v|v>0.005)));
}

/// A known-answer scene journey: the root translates, the body carries an
/// equal opposite finite local displacement, and the planted supports stay
/// at their actual world coordinates. The head gesture stays independent.
/// Copying an explicit scene clock is not restricted to uniform speed.
#[test]
fn explicitly_authored_scene_travel_preserves_stance_through_a_crowded_retime() {
    let mut r=bodies::walker("authored scene clock");
    let ops:Vec<_>=["fore_L","fore_R","hind_L","hind_R"].iter().flat_map(|foot|[
        json!({"id":format!("plant_{foot}"),"op":"plant","limb":foot,"at":0.}),
        json!({"id":format!("release_{foot}"),"op":"release","limb":foot,"at":1.})
    ]).collect();
    let timing=json!([[0.,0.],[0.3,0.2],[0.311,0.22],[0.317,0.22],[0.323,0.25],[0.35,0.27],[2.,1.]]);
    r["motion"]=json!({"include":["act","uneven"],"clips":{
        "act":{"from":"rest","ground":true,"length":1,"loop":false,
            "rootMotion":[[0,0,0,0,0],[1,0,0,0.04,0]],
            "tracks":{"bone:pelvis.translation":{"interpolation":"continuous","keys":[[0,0,0,0],[1,0,0,-0.04]]},
                "bone:head.rotation":[[0,0,0,0],[0.5,0,12,0],[1,0,0,0]]},"ops":ops},
        "uneven":{"copy":"act","timing":timing}
    }});
    let b=build(r).unwrap();
    let names=["act","uneven"].map(String::from);
    let gates=gb_tools::gates::export_clip_gates(&b.glb,&names).unwrap();
    for n in names {
        assert_eq!(gates["clips"][&n]["pass"],true,"{n}: {}",gates["clips"][&n]);
        let first=b.pose(&n,0.);
        let last=b.pose(&n,b.lasts(&n));
        assert!(len(sub(last["root"],first["root"]))>0.01);
        for i in 0..=40 {
            let at=b.pose(&n,b.lasts(&n)*i as f64/40.);
            for (name,p) in &first {if name.starts_with("contact_"){
                assert!(len(sub(at[name],*p))<2e-4,"{n} {name} at {i}");
            }}
        }
    }
}

#[test]
fn two_joints_never_take_the_same_opposite() {
    let mut r = recipe(json!({"other": {"copy": "strike", "mirror": true}}));
    // Reeds with no side in their names: a clear pair, and two that crowd one place opposite a third.
    let reed = |id: &str, x: f64, z: f64| json!({"id": id, "parent": "chest", "at": [x, 0.15, z], "radius": 0.02});
    r["skeleton"] = json!({"joints": [reed("near", 0.2, 0.0), reed("far", -0.2, 0.0), reed("one", 0.1, 0.1), reed("two", 0.1, 0.101), reed("three", -0.1, 0.1005)]});
    // Both sides of each potential mirror pair deliberately accept signed
    // Z turns. Ambiguous pairing remains a distinct negative test.
    for n in ["near","far","one","two","three"] {
        common::intent(&mut r,n,json!({"type":"hinge","axis":[0,0,1],"min":-40,"max":40}));
    }
    let turn = |d: f64| json!([[0, 0, 0, 0], [0.5, 0, 0, d], [1, 0, 0, 0]]);
    for (n, d) in [("near", 40.0), ("one", 30.0), ("two", 20.0), ("three", 10.0)] { r["motion"]["clips"]["strike"]["tracks"][format!("bone:{n}.rotation")] = turn(d); }
    let b = build(r).unwrap();
    for a in b.glb.glb.json["animations"].as_array().unwrap() {
        let mut seen = std::collections::BTreeSet::new();
        for c in a["channels"].as_array().unwrap() { assert!(seen.insert(c["target"].to_string()), "{} writes {} twice", a["name"], c["target"]); }
    }
    let told = b.row("other")["dispatch"]["diagnostics"].as_array().unwrap();
    let named = told.iter().find(|d| d["code"] == "motion.mirrorAmbiguous").unwrap_or_else(|| panic!("{told:?}"))["names"].clone();
    assert_eq!(named, json!(["one", "three", "two"]));
    // The clear pair swaps: the far one now turns, the other way.
    let turned = |c: &str, n: &str| { let j = b.glb.joint_transforms(Some(c), 0.5).unwrap(); let j = j.iter().find(|j| j.name == n).unwrap(); let chest = b.glb.joint_transforms(Some(c), 0.5).unwrap().iter().find(|j| j.name == "chest").unwrap().basis; dot(j.basis[1], chest[0]).asin().to_degrees() };
    assert!((turned("strike", "near") + 40.0).abs() < 0.5 && (turned("other", "far") - 40.0).abs() < 0.5 && turned("other", "near").abs() < 0.5, "{} {}", turned("other", "far"), turned("other", "near"));
}

#[test]
fn other_events_are_told_whenever_they_are_reached() {
    // Copy handles non-contact events generically. A plain authored clip
    // with synthetic observations exercises that transform without stock
    // species-specific event generation or a new public event API.
    let recipe = Recipe::from_value(recipe(json!({}))).unwrap();
    let asset = gb_rig::assemble(&recipe, &Default::default()).unwrap();
    let mut first = gb_motion::build_clips(&asset, &recipe, Some(&["strike".into()])).unwrap().remove(0);
    let lasts = first.duration;
    let all = vec![0.25, 0.72];
    first.report["events"] = json!(all.iter().map(|&t| json!({"type":"marker","time":t,"phase":t/lasts})).collect::<Vec<_>>());
    let list = |c: &gb_motion::Clip| -> Vec<Value> { c.report["events"].as_array().unwrap().iter().filter(|e| e["type"] == "marker").cloned().collect() };
    let at = |v: &[Value]| v.iter().map(|e| e["time"].as_f64().unwrap()).collect::<Vec<_>>();
    let e = all[0];
    let specs = json!({"quick": {"copy": "strike", "speed": 2, "mirror": true}, "undo": {"copy": "strike", "speed": -1},
        "crop": {"copy": "strike", "timing": [[0, e - 0.1], [0.2, e + 0.1]]}, "miss": {"copy": "strike", "timing": [[0, 0], [0.2, 0.5 * e]]},
        "wait": {"copy": "strike", "timing": [[0, e - 0.1], [0.2, e], [0.6, e], [0.8, e - 0.1]]}, "again": {"copy": "strike", "timing": [[0, e - 0.1], [0.2, e + 0.1], [0.4, e - 0.1]]}});
    let make = |name: &str| gb_motion::reuse::Copy::read(name, &specs[name]).unwrap().make(&asset, name, &first, 30.).unwrap().0;
    let near = |c: &str, want: Vec<f64>| { let got = at(&list(&make(c))); assert!(got.len() == want.len() && got.iter().zip(&want).all(|(x, y)| (x - y).abs() < 1e-4), "{c}: {got:?} {want:?}"); };
    near("quick", all.iter().map(|t| t / 2.0).collect());
    near("undo", all.iter().rev().map(|t| lasts - t).collect());
    near("crop", vec![0.1]);
    near("miss", vec![]);
    near("wait", vec![0.2]);
    // There and back: once each way, as far from the turn as each other.
    let twice = at(&list(&make("again")));
    assert!(twice.len() == 2 && twice[0] < 0.2 && (twice[0] + twice[1] - 0.4).abs() < 1e-4, "{twice:?}");
}

#[test]
fn a_body_with_no_spine_takes_copies_too() {
    let mut r = json!({"format": "globberator.recipe", "body": common::star(6, false), "clay": {"voxel": 0.02}, "scale": {"metersPerUnit": 0.5},
        "motion": {"include": ["crawl", "slow", "back"], "clips": {"slow": {"copy": "crawl", "length": 4}, "back": {"copy": "slow", "speed": -2, "mirror": true}}}});
    for n in ["arm_0","arm_1","arm_2","arm_3","arm_4","arm_5"] {
        common::intent(&mut r,n,json!({"type":"hinge","axis":[0,1,0],"min":-20,"max":20}));
    }
    let tracks: serde_json::Map<String, Value>=(0..6).map(|i|(format!("bone:arm_{i}.rotation"),json!([[0,0,0,0],[0.5,0,12,0],[1,0,0,0]]))).collect();
    r["motion"]["clips"]["crawl"]=json!({"from":"rest","ground":false,"loop":true,"length":1,"tracks":tracks});
    let b = build(r).unwrap();
    assert!((b.lasts("slow") - 4.0).abs() < 1e-6 && (b.lasts("back") - 2.0).abs() < 1e-6, "{}", b.report["clips"]);
    // The arms turn where they stand, so follow a point out along each; `x` is the side it leans to.
    let tips = |c: &str, t: f64, x: f64| -> Vec<V3> {
        b.glb.joint_transforms(Some(c), t).unwrap().iter().map(|j| add(j.position, scale(add(scale(j.basis[0], x), add(scale(j.basis[1], 0.7), scale(j.basis[2], 0.4))), 0.2))).collect()
    };
    let apart = |p: &[V3], q: &[V3]| p.iter().zip(q).map(|(x, y)| len(sub(*x, *y))).fold(0.0, f64::max);
    let mut moved = 0f64;
    for i in 0..=8 {
        let s = i as f64 / 8.0;
        let (slow, back) = (tips("slow", 4.0 * s, 0.3), tips("back", 2.0 - 2.0 * s, -0.3));
        assert!(apart(&slow, &tips("crawl", b.lasts("crawl") * s, 0.3)) < 1e-4);
        // Arms with no side in their names give their motion to the arm that stands opposite.
        for x in &slow { let near = back.iter().map(|y| len(sub([-x[0], x[1], x[2]], *y))).fold(f64::MAX, f64::min); assert!(near < 1e-3, "{s} {x:?}: {near}"); }
        moved = moved.max(apart(&slow, &tips("slow", 0.0, 0.3)));
    }
    assert!(moved > 0.005, "{moved}");
}

#[test]
fn mistakes_are_named() {
    for (spec, say) in [
        (json!({"copy": "nothing"}), "nothing"),
        (json!({"copy": "bad"}), "circle"),
        (json!({"copy": "strike", "speed": 0}), "speed"),
        (json!({"copy": "strike", "speed": 2, "length": 1}), "one of speed, length and timing"),
        (json!({"copy": "strike", "timing": [[0, 0], [0, 1]]}), "must go up"),
        (json!({"copy": "strike", "timing": [[0, 0], [1, 3]]}), "does not loop"),
        (json!({"copy": "strike", "loop": true}), "another pose"),
        // Each of these is refused at once, before any work in proportion to it.
        (json!({"copy": "idle", "timing": [[0, 0], [1, 1e9]]}), "Play less of it"),
        (json!({"copy": "strike", "length": 1e-7}), "too short"),
        (json!({"copy": "strike", "length": 1e8}), "8 million"),
        (json!({"copy": "strike", "timing": [[0, 0], [1e-6, 1]]}), "too close"),
        (json!({"copy": "strike", "ops": []}), "takes only"),
    ] {
        let e = format!("{:#}", build(recipe(json!({"bad": spec}))).err().unwrap());
        assert!(e.contains(say), "{say}: {e}");
    }
}
