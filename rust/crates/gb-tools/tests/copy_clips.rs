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
// Explicit exported structure, motion contracts and measured support data.
fn assert_exported_motion(glb:&GlbAsset,names:&[String]) {
    assert!(gb_tools::validate::socket_findings(glb).is_empty());
    let limits=gb_tools::behavior::declared_joint_motion(glb,None,Some(names));
    assert_eq!(limits["blocking"],false,"{limits}");
    let (lo,hi)=glb.scene(0,None,0.,false).unwrap().bounds();
    let bound=0.01*(hi[1]-lo[1]).max(0.5*(hi[0]-lo[0]).max(hi[2]-lo[2])).max(1e-6);
    for n in names {
        let d=glb.animation_duration(n).unwrap();
        assert!(d>0.);
        for t in [0.,d] { assert!(glb.scene(0,Some(n),t,false).is_ok(),"{n} at {t}"); }
        let support=gb_tools::support_measurements::measure(glb,None,Some(n)).unwrap();
        for row in support["clips"][n].as_object().unwrap().values().filter(|v|v.is_object()) {
            assert_ne!(row["measured"],false,"{n}: {row}");
            assert!(row["slide"].as_f64().is_none_or(|v|v<=bound) && row["sink"].as_f64().is_some_and(|v|v<=bound),"{n}: {row}");
        }
        let floor=gb_tools::floor_measurements::measure(glb,Some(n)).unwrap();
        assert!(floor["clips"].as_array().unwrap().iter().all(|r|r["grounded"]==false||r["thirdDepthM"].as_f64().unwrap()<=0.003),"{n}: {floor}");
    }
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
    let source = r["motion"]["clips"]["walk"].clone();
    let walk = { let mut p = r.clone(); p["motion"]["include"] = json!(["walk"]); build(p).unwrap().lasts("walk") };
    r["motion"]["clips"]["later"]["timing"] = json!([[0, 0.25 * walk], [walk, 1.25 * walk]]);
    let d = source["length"].as_f64().unwrap();
    let uneven = [[0., 0.], [0.3, 0.2*d], [0.311, 0.22*d],
        [0.317, 0.22*d], [0.323, 0.25*d], [0.35, 0.27*d], [d+1., d]];
    r["motion"]["clips"]["backward"] = json!({"copy":"walk","speed":-1});
    r["motion"]["clips"]["uneven"] = json!({"copy":"walk","timing":uneven});
    r["motion"]["clips"]["twoLaps"] = json!({"copy":"walk","timing":[[0.,0.],[2.*d,2.*d]]});
    r["motion"]["include"] = json!(["walk", "stroll", "mirrored", "later", "turn_left_90", "turn_R", "return", "backward", "uneven", "twoLaps"]);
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
    // The paw fixture has actual anatomical sole sockets: read them from the
    // destination GLB at keys and midpoints, not the copied source report.
    let baseline = planted_slip(&b, "walk", &source, &CopyClock {
        name: "walk", start: 0., end: d, duration: d, mirror: false, timing: &[],
    }, true);
    assert!(baseline < 0.005, "source sole slip {baseline}");
    for clock in [
        CopyClock { name:"stroll", start:0., end:d, duration:d/0.7, mirror:false, timing:&[] },
        CopyClock { name:"mirrored", start:0., end:d, duration:d, mirror:true, timing:&[] },
        CopyClock { name:"later", start:0.25*d, end:1.25*d, duration:d, mirror:false, timing:&[] },
        CopyClock { name:"backward", start:d, end:0., duration:d, mirror:false, timing:&[] },
        CopyClock { name:"uneven", start:0., end:d, duration:1.+d, mirror:false, timing:&uneven },
        CopyClock { name:"twoLaps", start:0., end:2.*d, duration:2.*d, mirror:false, timing:&[] },
    ] {
        source_floor_holds(&b, "walk", clock.name);
        let error = planted_slip(&b, "walk", &source, &clock, true);
        assert!(error < 0.005 && error <= baseline + 0.0015,
            "{}: sole slip {error} vs original {baseline}", clock.name);
    }
    let (reverse, twice) = (meta("backward"), meta("twoLaps"));
    for event in w["events"].as_array().unwrap() {
        let phase = event["phase"].as_f64().unwrap();
        let opposite = match event["type"].as_str().unwrap() {
            "footdown" => "footup", "footup" => "footdown", _ => continue,
        };
        let near = |x: &Value, want: f64| {
            let gap = (x["phase"].as_f64().unwrap() - want).rem_euclid(1.);
            gap.min(1. - gap) < 1e-3
        };
        assert!(reverse["events"].as_array().unwrap().iter().any(|e|
            e["foot"] == event["foot"] && e["type"] == opposite && near(e, 1.-phase)),
            "reverse event {event}");
        for lap in [0., 1.] {
            assert!(twice["events"].as_array().unwrap().iter().any(|e|
                e["foot"] == event["foot"] && e["type"] == event["type"] && near(e, (lap+phase)/2.)),
                "two-lap event {event} on {lap}");
        }
    }
    // A turn goes the other way in the mirror, and back again in reverse, from where it stands.
    let way = |c: &str| { let t = b.row(c)["travel"].as_array().unwrap().clone(); [&t[0], &t[t.len() - 1]].map(|r| [0, 1, 2, 3].map(|k| r[k].as_f64().unwrap())) };
    let (l, r, back) = (way("turn_left_90"), way("turn_R"), way("return"));
    assert!(l[1][3].abs() > 80.0 && (l[1][3] + r[1][3]).abs() < 1e-5 && (l[1][0] + r[1][0]).abs() < 1e-5, "{l:?} {r:?}");
    assert!((l[1][3] + back[1][3]).abs() < 1e-5 && back[0].iter().all(|x| x.abs() < 1e-6), "{l:?} {back:?}");
    let names = ["walk", "stroll", "mirrored", "later", "turn_left_90", "turn_R", "return"].map(String::from);
    assert_exported_motion(&b.glb,&names);
}

/// Read the actual exported animation clocks, including the points halfway
/// between keys where a copied pose and its travel can interpolate differently.
fn copied_samples(b: &Built, clip: &str) -> Vec<(f64, BTreeMap<String, V3>)> {
    let glb = &b.glb.glb;
    let anim = glb.json["animations"].as_array().unwrap().iter()
        .find(|a| a["name"] == clip).unwrap();
    let mut inputs = std::collections::BTreeSet::new();
    let mut times = Vec::new();
    for sampler in anim["samplers"].as_array().unwrap() {
        let input = sampler["input"].as_u64().unwrap() as usize;
        if !inputs.insert(input) { continue; }
        let (keys, n) = glb.read(input).unwrap();
        assert_eq!(n, 1);
        assert_eq!(keys.first(), Some(&0.));
        assert!((keys.last().unwrap() - b.lasts(clip)).abs() < 1e-5);
        assert!(keys.windows(2).all(|w| w[0].is_finite() && w[1] > w[0]), "{clip}");
        times.extend(keys.iter().copied());
        times.extend(keys.windows(2).map(|w| (w[0] + w[1]) * 0.5));
    }
    times.sort_by(f64::total_cmp);
    times.dedup_by(|a, c| (*a - *c).abs() < 1e-9);
    assert!(times.len() >= 129, "{clip}: need both baked keys and between-key samples");
    times.into_iter().map(|t| (t, b.pose(clip, t))).collect()
}

/// Floor-hold source measurements are provenance, not destination solve
/// results. In particular a mirror must not rewrite the source goal/limb.
fn source_floor_holds(b: &Built, source: &str, copy: &str) {
    let original: Vec<Value> = b.row(source)["holds"].as_array().unwrap().iter()
        .filter(|h| h["holds"] == "scene").cloned().collect();
    assert!(!original.is_empty(), "{source}: no source floor holds");
    let row = b.row(copy);
    assert!(row["holds"].as_array().is_none_or(|hs| hs.iter().all(|h| h["holds"] != "scene")),
        "{copy}: source goals masquerade as active destination holds: {row}");
    let saved = &row["sourceSceneHolds"];
    assert_eq!(saved["sourceClip"], source, "{copy}");
    assert_eq!(saved["holds"], json!(original.iter().map(|h| &h["id"]).collect::<Vec<_>>()), "{copy}: source holds");
    let spans = saved["mappedSourceFirmSpans"].as_array().unwrap();
    assert_eq!(spans.len(), original.len(), "{copy}");
    let lasts = row["duration"].as_f64().unwrap();
    for (h, mapped) in original.iter().zip(spans) {
        let got: Vec<[f64; 2]> = serde_json::from_value(mapped.clone()).unwrap();
        assert!(got.iter().all(|[a, z]| a.is_finite() && z.is_finite() &&
            *a >= -1e-6 && *z >= *a && *z <= lasts + 1e-6), "{copy}: {mapped}");
        assert!(got.windows(2).all(|w| w[0][1] <= w[1][0] + 1e-6), "{copy}: {mapped}");
        // These moving paths hold for the entire source clip. Their mapped
        // spans must still cover the entire destination, including two laps.
        let firm: Vec<[f64; 2]> = serde_json::from_value(h["firmKeys"].clone()).unwrap();
        if firm.len() == 1 && firm[0][0].abs() < 1e-6 &&
            (firm[0][1] - b.row(source)["duration"].as_f64().unwrap()).abs() < 1e-6 {
            assert_eq!(got.len(), 1, "{copy}: {mapped}");
            assert!(got[0][0].abs() < 1e-6 && (got[0][1] - lasts).abs() < 1e-6, "{copy}: {mapped}");
        }
    }
}

/// A test clock is specified independently of the clip's report. For the
/// uneven case, check its authored timing knots against the exported root
/// and use that actual root's progress to identify planted intervals between
/// knots; do not reimplement the copy solver's interpolation.
struct CopyClock<'a> {
    name: &'a str,
    start: f64,
    end: f64,
    duration: f64,
    mirror: bool,
    timing: &'a [[f64; 2]],
}

fn planted_slip(
    b: &Built, source: &str, c: &Value, clock: &CopyClock<'_>, named_sole: bool,
) -> f64 {
    let length = c["length"].as_f64().unwrap();
    let src_start = b.pose(source, 0.)["root"];
    let src_end = b.pose(source, length)["root"];
    let stride = src_end[2] - src_start[2];
    assert!(stride > 0.01, "{source}: source did not travel");
    assert!((b.lasts(clock.name) - clock.duration).abs() < 1e-5, "{}", clock.name);
    assert_eq!(b.glb.animation_loops(clock.name), Some(true), "{}", clock.name);
    let root = |t: f64| b.pose(clock.name, t)["root"];
    let home = root(0.);
    let travel = |t: f64| root(t)[2] - home[2];
    let want = |s: f64| (s - clock.start) / length * stride;
    assert!((travel(clock.duration) - want(clock.end)).abs() < 1e-5, "{}", clock.name);
    for &[t, s] in clock.timing {
        assert!((travel(t) - want(s)).abs() < 1e-5, "{}: root at authored retime knot {t}", clock.name);
    }
    let samples = copied_samples(b, clock.name);
    let mut clocked = Vec::new();
    let mut previous = clock.start;
    for (t, pose) in &samples {
        let d = sub(pose["root"], home);
        assert!(d[0].abs() < 1e-5 && d[1].abs() < 1e-5, "{}: unexpected root at {t}: {d:?}", clock.name);
        let s = if clock.timing.is_empty() {
            let s = clock.start + (clock.end - clock.start) * (t / clock.duration).clamp(0., 1.);
            assert!((d[2] - want(s)).abs() < 1e-5, "{}: root at {t}", clock.name);
            s
        } else {
            // Source travel is a straight line at constant pace. Reading its
            // inverse here is an independent observation of destination progress.
            clock.start + d[2] / stride * length
        };
        let sign = (clock.end - clock.start).signum();
        assert!(sign * (s - previous) >= -1e-5, "{}: time ran the wrong way at {t}", clock.name);
        assert!(s >= clock.start.min(clock.end) - 1e-5 &&
            s <= clock.start.max(clock.end) + 1e-5, "{}: time outside copy at {t}", clock.name);
        previous = s;
        let s = s.clamp(clock.start.min(clock.end), clock.start.max(clock.end));
        // At an exact displaced seam either adjacent representation agrees.
        let lap = (s / length).floor();
        clocked.push((lap, s - lap * length, pose));
    }
    let mut worst: f64 = 0.;
    let mut feet = 0;
    for op in c["ops"].as_array().unwrap().iter().filter(|op| op["op"] == "hold") {
        let foot = op["limb"].as_str().unwrap();
        let point = if named_sole {
            // The real anatomical sole marker exported for a paw.
            format!("socket_{foot}")
        } else {
            // The public #287 examples have bare terminal supports rather
            // than named soles. Measure their authored support point itself.
            let (uid, side) = foot.rsplit_once('_').unwrap();
            format!("{uid}_end_{side}")
        };
        let other = if clock.mirror { swapped(&point) } else { point.clone() };
        let rows = op["at"].as_array().unwrap();
        let mut measured = 0;
        let mut low = f64::INFINITY;
        let mut high = -f64::INFINITY;
        for (_, _, pose) in &clocked {
            let y = pose[&other][1];
            low = low.min(y); high = high.max(y);
        }
        assert!(high - low > 0.01, "{}: {other} never lifts", clock.name);
        for w in rows.windows(2) {
            let (lo, hi) = (w[0].as_array().unwrap(), w[1].as_array().unwrap());
            if lo[1..] != hi[1..] { continue; } // authored passing point, not stance
            let (a, z) = (lo[0].as_f64().unwrap(), hi[0].as_f64().unwrap());
            // Bare #287 footpoints have unit-metre coordinates and known
            // absolute goals. The paw fixture has measured scaling/fitting:
            // its actual exported sole at the start of this stance is the
            // reference, not a hold report or presumed ankle position.
            let target: V3 = if named_sole {
                b.pose(source, a)[&point]
            } else { std::array::from_fn(|k| lo[k + 1].as_f64().unwrap()) };
            for (lap, s, pose) in &clocked {
                if *s < a || *s > z { continue; }
                let mut want = add(target, [0., 0., (lap - clock.start / length) * stride]);
                if clock.mirror { want[0] = -want[0]; }
                let error = len(sub(pose[&other], want));
                worst = worst.max(error);
                measured += 1;
            }
        }
        assert!(measured >= 12, "{}: {other} no meaningful planted coverage", clock.name);
        feet += 1;
    }
    assert!(feet >= 4, "{}: no authored multi-foot stance", clock.name);
    worst
}

/// The #287 authored four- and six-legged examples have actual translating
/// floor holds, not a procedural walk. They also exercise a plant at the
/// displaced seam and a passing foot at that seam respectively.
#[test]
fn authored_floor_holds_copy_real_exported_footing_and_travel() {
    for fixture in [
        include_str!("fixtures/hold_loop_four_planted.json"),
        include_str!("fixtures/hold_loop_six_cross.json"),
    ] {
        let mut r: Value = serde_json::from_str(fixture).unwrap();
        let source = r["motion"]["clips"]["walk"].clone();
        let d = source["length"].as_f64().unwrap();
        let uneven = [[0., 0.], [0.3, 0.2*d], [0.311, 0.22*d],
            [0.317, 0.22*d], [0.323, 0.25*d], [0.35, 0.27*d], [d+1., d]];
        let copies = json!({
            "slow":{"copy":"walk","speed":0.6},
            "mirror":{"copy":"walk","mirror":true},
            "quarter":{"copy":"walk","timing":[[0.,0.25*d],[d,1.25*d]]},
            "back":{"copy":"walk","speed":-1},
            "uneven":{"copy":"walk","timing":uneven},
            "twoLaps":{"copy":"walk","timing":[[0.,0.],[2.*d,2.*d]]},
            "mirrorTwice":{"copy":"mirror","mirror":true}
        });
        for (name, v) in copies.as_object().unwrap() {
            r["motion"]["clips"][name] = v.clone();
        }
        r["motion"]["include"] = json!(["walk","slow","mirror","quarter","back","uneven","twoLaps","mirrorTwice"]);
        let b = build(r).unwrap();
        let baseline = planted_slip(&b, "walk", &source, &CopyClock {
            name: "walk", start: 0., end: d, duration: d, mirror: false, timing: &[],
        }, false);
        assert!(baseline < 0.003, "original #287 stance {baseline}");
        let stride = source["rootMotion"][1][3].as_f64().unwrap();
        assert!((b.pose("walk", d)["root"][2] - b.pose("walk", 0.)["root"][2] - stride).abs() < 1e-5);
        let clocks = [
            CopyClock { name:"slow", start:0., end:d, duration:d/0.6, mirror:false, timing:&[] },
            CopyClock { name:"mirror", start:0., end:d, duration:d, mirror:true, timing:&[] },
            CopyClock { name:"quarter", start:0.25*d, end:1.25*d, duration:d, mirror:false, timing:&[] },
            CopyClock { name:"back", start:d, end:0., duration:d, mirror:false, timing:&[] },
            CopyClock { name:"uneven", start:0., end:d, duration:1.+d, mirror:false, timing:&uneven },
            CopyClock { name:"twoLaps", start:0., end:2.*d, duration:2.*d, mirror:false, timing:&[] },
            CopyClock { name:"mirrorTwice", start:0., end:d, duration:d, mirror:false, timing:&[] },
        ];
        for clock in &clocks {
            source_floor_holds(&b, "walk", clock.name);
            let error = planted_slip(&b, "walk", &source, clock, false);
            // Same absolute 3 mm plant bound as the #287 source fixture,
            // plus a comparison to its own measured exported original.
            // Reviewer's most uneven copy added about 1.35 mm.
            assert!(error < 0.003 && error <= baseline + 0.0015,
                "{}: exported plant error {error} m vs source {baseline} m", clock.name);
        }
        // The exported sampler clock is shared by every skin; no LOD has
        // an independent, stale foot trajectory.
        let nodes = b.glb.glb.json["nodes"].as_array().unwrap();
        let meshes: Vec<_> = nodes.iter().filter(|n| n["mesh"].is_u64()).collect();
        assert_eq!(meshes.len(), 3);
        assert!(meshes.iter().all(|n| n["skin"] == meshes[0]["skin"]));
    }
}

/// For a partial floor hold the mapped spans really move to the copy clock,
/// even though the measured goal/limb/error rows remain the original's.
#[test]
fn source_floor_hold_spans_are_remapped_through_nested_copies() {
    let mut r: Value = serde_json::from_str(include_str!("fixtures/hold_loop_four_planted.json")).unwrap();
    let source = &mut r["motion"]["clips"]["walk"];
    let length = source["length"].as_f64().unwrap();
    source["loop"] = json!(false);
    source["ops"][0]["start"] = json!(0.2);
    source["ops"][0]["end"] = json!(0.6);
    r["motion"]["clips"]["slow"] = json!({"copy":"walk","speed":0.5});
    r["motion"]["clips"]["back"] = json!({"copy":"slow","speed":-1,"mirror":true});
    r["motion"]["include"] = json!(["walk","slow","back"]);
    let b = build(r).unwrap();
    for name in ["slow", "back"] { source_floor_holds(&b, "walk", name); }
    let floors: Vec<_> = b.row("walk")["holds"].as_array().unwrap().iter()
        .filter(|h| h["holds"] == "scene").collect();
    let i = floors.iter().position(|h| h["id"] == "hind_L")
        .unwrap_or_else(|| panic!("missing partial hind_L row: {floors:?}"));
    let source_spans: Vec<[f64; 2]> = serde_json::from_value(floors[i]["firmKeys"].clone()).unwrap();
    assert_eq!(source_spans.len(), 1);
    let [a, z] = source_spans[0];
    assert!(a > 0. && z < length && z > a);
    for (name, want) in [("slow", [2.*a, 2.*z]), ("back", [2.*(length-z), 2.*(length-a)])] {
        let got: Vec<[f64;2]> = serde_json::from_value(
            b.row(name)["sourceSceneHolds"]["mappedSourceFirmSpans"][i].clone()).unwrap();
        assert_eq!(got.len(), 1, "{name}: {got:?}");
        assert!((got[0][0]-want[0]).abs() < 2e-6 && (got[0][1]-want[1]).abs() < 2e-6,
            "{name}: {got:?} vs {want:?}");
    }
}

#[test]
fn copying_a_named_scene_object_hold_still_requires_direct_authoring() {
    let mut r: Value = serde_json::from_str(include_str!("fixtures/hold_loop_four_planted.json")).unwrap();
    let c = &mut r["motion"]["clips"]["walk"];
    c["scene"] = json!({"objects":{"platform":{
        "shape":{"type":"box","size":[1.,0.2,1.]},
        "keys":[{"time":0.,"position":[0.,-0.1,0.]}]
    }}});
    c["ops"][0]["to"] = json!("scene:platform");
    c["ops"][0]["at"] = json!({"face":"+y","point":[0.,0.]});
    // Valid named-object source schema; the copy itself remains prohibited.
    gb_motion::environment::Environment::all(&Recipe::from_value(r.clone()).unwrap()).unwrap();
    r["motion"]["clips"]["objectCopy"] = json!({"copy":"walk","mirror":true});
    r["motion"]["include"] = json!(["objectCopy"]);
    let error = build(r).err().expect("named object copy was accepted");
    let diagnostic = error.downcast_ref::<gb_core::diagnostic::Diagnostic>().expect("typed scene-source refusal");
    assert_eq!(diagnostic.code, "motion.sceneSourceReuse");
    assert_eq!(diagnostic.path, "/motion/clips/objectCopy/copy");
    assert_eq!(diagnostic.id, "objectCopy");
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
    assert_exported_motion(&b.glb,&names);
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
    assert_exported_motion(&b.glb,&names[..1]);
    let uneven=gb_tools::support_measurements::measure(&b.glb,None,Some("uneven")).unwrap();
    let (lo,hi)=b.glb.scene(0,None,0.,false).unwrap().bounds();
    let bound=0.01*(hi[1]-lo[1]).max(0.5*(hi[0]-lo[0]).max(hi[2]-lo[2])).max(1e-6);
    assert!(uneven["clips"]["uneven"].as_object().unwrap().values().any(|r|r["slide"].as_f64().is_some_and(|v|v>0.005&&v>bound)),"{uneven}");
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
    assert_exported_motion(&b.glb,&names);
    for n in names {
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
        (json!({"copy": "strike", "loop": true}), "source timing endpoints do not close"),
        // Each of these is refused at once, before any work in proportion to it.
        (json!({"copy": "idle", "timing": [[0, 0], [1, 1e9]]}), "more than 8 million bone samples: estimated"),
        (json!({"copy": "strike", "length": 1e-7}), "too short"),
        (json!({"copy": "strike", "length": 1e8}), "8 million"),
        (json!({"copy": "strike", "timing": [[0, 0], [1e-6, 1]]}), "too close"),
        (json!({"copy": "strike", "ops": []}), "takes only"),
    ] {
        let e=build(recipe(json!({"bad":spec}))).err().unwrap();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(||panic!("{say}: {e:#}"));assert!(d.path.starts_with("/motion/clips/"));assert!(d.received.is_some());assert!(d.allowed.is_object());
        match say {
            "nothing"=>{assert_eq!(d.code,"motion.copySource");assert_eq!(d.received,Some(json!("nothing")));},
            "circle"=>assert_eq!(d.code,"motion.copyCycle"),
            "speed"=>{assert_eq!(d.code,"motion.copySpeed");assert_eq!(d.received.as_ref().and_then(Value::as_f64),Some(0.));},
            "one of speed, length and timing"=>{assert_eq!(d.code,"motion.copyTimingChoice");assert_eq!(d.allowed["maxItems"],1);},
            "must go up"=>{assert_eq!(d.code,"motion.copyTimingOrder");assert_eq!(d.path,"/motion/clips/bad/timing/1/0");},
            "does not loop"=>assert_eq!(d.code,"motion.copySourceTime"),
            "source timing endpoints do not close"=>assert_eq!(d.code,"motion.copyLoop"),
            "more than 8 million bone samples: estimated"|"8 million"=>assert!(matches!(d.code,"motion.copyBoneBudget"|"motion.keyBudget"|"motion.aggregateBudget")),
            "too short"=>assert_eq!(d.code,"motion.copyKeyGap"),
            "too close"=>assert_eq!(d.code,"motion.copyTimingGap"),
            "takes only"=>{assert_eq!(d.code,"motion.copyField");assert_eq!(d.received,Some(json!("ops")));},
            _=>unreachable!(),
        }
    }
}
