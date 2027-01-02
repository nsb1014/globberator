//! `pads` and the `settle` op: skin that flattens where a clip presses it into
//! the ground, and a body that comes down to rest. Read from the exported file.
mod common;
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

const DEPTH: f64 = 0.04;

/// A bare trunk with a pad under it.
fn recipe(pads: Value, clip: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("seal", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.02);
    r["pads"] = pads;
    r["motion"] = json!({"include": ["act"], "clips": {"act": clip}});
    r
}
fn belly() -> Value { json!({"belly": {"depth": DEPTH}}) }

/// A particular pad experiment declares only its intended body carrier
/// motion. Native pad morphs remain independent of joint authority.
fn moving(pads: Value, clip: Value, carrier: Value) -> Value {
    let mut r = recipe(pads,clip);
    common::intent(&mut r,"pelvis",carrier);
    r
}
fn pitch(min: f64,max: f64,y: [f64;2],z: [f64;2]) -> Value {
    json!({"type":"hinge","axis":[1,0,0],"min":min,"max":max,"translation":[[0,0],y,z]})
}

struct Built { glb: GlbAsset, report: Value, scale: f64 }

fn build(r: Value) -> anyhow::Result<Built> {
    let recipe = Recipe::from_value(r)?;
    let b = gb_tools::build_asset(&recipe, &gb_tools::BuildOptions { texture: 64, ao_rays: 4, ..Default::default() })?;
    assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
    let glb = GlbAsset::load(&b.glb)?;
    let scale = glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    let report = b.report["clips"].as_array().unwrap().iter().find(|c| c["name"] == "act").unwrap().clone();
    Ok(Built { glb, report, scale })
}

impl Built {
    fn skin(&self, lod: usize, clip: Option<&str>, t: f64) -> Vec<V3> {
        self.glb.scene(lod, clip, t, false).unwrap().meshes[0].positions.chunks_exact(3).map(|p| [p[0], p[1], p[2]].map(|x| x as f64 / self.scale)).collect()
    }
    fn lowest(&self, lod: usize, t: f64) -> f64 { self.skin(lod, Some("act"), t).iter().map(|p| p[1]).fold(f64::INFINITY, f64::min) }
    fn ground(&self) -> f64 {
        let floor=gb_tools::floor_measurements::measure(&self.glb,Some("act")).unwrap();
        floor["clips"].as_array().unwrap().iter().filter_map(|c|c["thirdDepthM"].as_f64()).fold(0.,f64::max)
    }
}

/// How far the trunk of `blank` rests above the ground.
fn clearance() -> f64 { build(recipe(json!({}), json!({"length": 1, "tracks": {}}))).unwrap().lowest(0, 0.0) }

/// Down by `by` below touching, from half a second on.
fn drop(pads: Value, by: f64, ground: bool) -> Value {
    let y = -clearance() - by;
    moving(pads,json!({"from":"rest","length": 1, "ground": ground, "tracks": {"bone:pelvis.translation": [[0, 0, 0, 0], [0.5, 0, y, 0], [1, 0, y, 0]]}}),
        json!({"translation":[[0,0],[y.min(0.),y.max(0.)],[0,0]]}))
}

#[test]
fn skin_pressed_into_the_ground_goes_flat_and_bulges_at_every_detail_level() {
    let b = build(drop(belly(), 0.5 * DEPTH, true)).unwrap();
    assert!(b.ground() <= 0.003, "{}", b.ground());
    let bare = build(drop(json!({}), 0.5 * DEPTH, true)).unwrap();
    assert!(bare.ground()>0.003, "without the pad it sinks in");
    let up = clearance();
    for lod in 0..3 {
        assert!(b.lowest(lod, 1.0).abs() < 0.002, "lod {lod}: {}", b.lowest(lod, 1.0));
        let (rest, now) = (b.skin(lod, None, 0.0), b.skin(lod, Some("act"), 1.0));
        let wide = |s: &[V3]| s.iter().zip(&rest).filter(|(_, r)| r[1] - up < DEPTH).map(|(p, _)| p[0].abs()).fold(0.0, f64::max);
        assert!(wide(&now) > wide(&rest) + 0.2 * DEPTH, "lod {lod}: {} {}", wide(&now), wide(&rest));
    }
    // Before it is pressed it keeps its own form.
    let most = bare.skin(0, Some("act"), 0.0).iter().zip(&b.skin(0, Some("act"), 0.0)).map(|(a, b)| len(sub(*a, *b))).fold(0.0, f64::max);
    assert!(most < 1e-5, "{most}");
    assert!((b.report["pads"]["belly"]["pressed"].as_f64().unwrap() - 0.5).abs() < 0.2, "{}", b.report["pads"]);
}

#[test]
fn pressing_deeper_than_the_pad_still_fails_and_a_clip_off_the_ground_is_left_alone() {
    let b = build(drop(belly(), 2.0 * DEPTH, true)).unwrap();
    assert!((b.report["pads"]["belly"]["stillUnder"]["by"].as_f64().unwrap() - DEPTH).abs() < 0.1 * DEPTH, "{}", b.report["pads"]);
    assert!(b.ground()>0.003);
    let b = build(drop(belly(),0.5 * DEPTH,false)).unwrap();
    assert_eq!(b.report["pads"]["belly"]["pressed"], 0.0);
    assert!((b.lowest(0, 1.0) + 0.5 * DEPTH).abs() < 0.002);
}

#[test]
fn a_body_settles_from_any_height_and_tilts_until_both_ends_rest() {
    // High up, with its nose raised.
    let clip = |tilt: bool| json!({"from": "rest", "length": 2, "ground": [[0.1, 2]], "tracks": {"bone:pelvis.translation": [[0, 0, 0.3, 0]], "bone:pelvis.rotation": [[0, -12, 0, 0]]},
        "ops": [{"op": "settle", "id": "down", "start": 0.1, "end": 2, "ramp": 0.5, "tilt": tilt}]});
    let low = |b: &Built, front: bool| b.skin(0, Some("act"), 1.2).iter().zip(b.skin(0, None, 0.0)).filter(|(_, r)| (r[2] > 0.0) == front).map(|(p, _)| p[1]).fold(f64::INFINITY, f64::min);
    // The explicit high pose descends and may pitch about the middle
    // of the pad (hence the bounded longitudinal carrier shift).
    let b = build(moving(belly(),clip(true),pitch(-30.,30.,[-0.25,0.3],[-0.15,0.15]))).unwrap();
    assert!(b.ground() <= 0.003, "{}", b.ground());
    assert!(low(&b, true) < 0.002 && low(&b, false) < 0.002, "{} {}", low(&b, true), low(&b, false));
    assert!(b.report["settled"][0]["tiltDeg"].as_f64().unwrap().abs() > 5.0, "{}", b.report["settled"]);
    // Only down: one end stays up, as posed.
    let b = build(moving(belly(),clip(false),pitch(-12.,0.,[-0.25,0.3],[0.,0.]))).unwrap();
    assert!(low(&b, true).min(low(&b, false)) < 0.002 && low(&b, true).max(low(&b, false)) > 0.02, "{} {}", low(&b, true), low(&b, false));
    // Before the op's ramp it is where the clip has it.
    assert!(b.lowest(0, 0.0) > 0.2);
    // It runs to the clip's end, so it stays down.
    assert!(b.lowest(0, 2.0).abs() < 0.03 && b.lowest(0, 1.99) - b.lowest(0, 1.2) < 1e-3);
}

#[test]
fn settle_pressure_is_preserved_in_the_held_pose_and_its_reverse_copy() {
    for press in [0.25,0.75] {
        let clip=json!({"from":"rest","length":2,"ground":[[0.1,2]],"tracks":{"bone:pelvis.translation":[[0,0,0.3,0]],"bone:pelvis.rotation":[[0,-12,0,0]]},
            "ops":[{"id":"down","op":"settle","start":0.1,"end":2,"ramp":0.5,"tilt":true,"press":press}]});
        let mut r=moving(belly(),clip,pitch(-30.,30.,[-0.25,0.3],[-0.15,0.15]));
        r["motion"]["include"]=json!(["act","back"]);
        r["motion"]["clips"]["back"]=json!({"copy":"act","speed":-1});
        let b=build(r).unwrap();
        for (name,t) in [("act",1.2),("back",0.8)] {
            let rest=b.skin(0,None,0.);
            let pose=b.skin(0,Some(name),t);
            for side in [false,true]{
                let low=pose.iter().zip(&rest).filter(|(_,p)|(p[2]>0.)==side).map(|(p,_)|p[1]).fold(f64::INFINITY,f64::min);
                assert!(low.abs()<0.002,"{name} press {press} side {side}: {low}");
            }
            for (shape,w,_) in b.glb.shapes_at(0,name,t,[0,0,0]).unwrap().iter().filter(|(s,_,_)|s.starts_with("pad_belly_")){
                assert!((w-press).abs()<0.02,"{name} {shape}: {w} not {press}");
            }
        }
        for (name,t) in [("act",0.),("back",2.)] {
            assert!(b.skin(0,Some(name),t).iter().map(|p|p[1]).fold(f64::INFINITY,f64::min)>0.2);
            assert!(b.glb.shapes_at(0,name,t,[0,0,0]).unwrap().iter().all(|(_,w,_)| w.abs()<1e-6));
        }
    }
}

#[test]
fn a_flank_pad_carries_a_body_lying_on_its_side() {
    let pads = json!({"flank": {"depth": DEPTH, "down": [1, 0, 0]}});
    let b = build(moving(pads,json!({"from":"rest","length": 1, "ground": true, "tracks": {"bone:pelvis.rotation": [[0, 0, 0, -90]]}, "ops": [{"op": "settle", "id": "lie", "on": "flank", "press": 1}]}),
        json!({"type":"hinge","axis":[0,0,1],"min":-90,"max":0,"translation":[[0,0],[-0.3,0.3],[0,0]]}))).unwrap();
    assert!(b.ground() <= 0.003, "{}", b.ground());
    assert!(b.lowest(0, 0.5).abs() < 0.002, "{}", b.lowest(0, 0.5));
    let flat = b.skin(0, Some("act"), 0.5).iter().filter(|p| p[1] < 0.003).count();
    assert!(flat > 20, "{flat} vertices on the ground");
}

#[test]
fn mistakes_are_named() {
    let fails=|pads:Value,op:Value|{let mut c=json!({"length":1,"tracks":{}});if !op.is_null(){c["ops"]=json!([op]);}build(recipe(pads,c)).err().expect("it built")};
    for (pads,op,code,path,id) in [
        (json!({"belly":{}}),Value::Null,"recipe.invalidField","/pads/belly/depth","seal"),
        (json!({"belly":{"depth":0.04,"dept":1}}),Value::Null,"recipe.unknownField","/pads/belly/dept","seal"),
        (json!({"belly":{"depth":0.04,"mask":{"sphere":[0,9,0]}}}),Value::Null,"pads.missesSkin","/pads/belly","belly"),
        (json!({"belly":{"depth":0.3}}),Value::Null,"pads.tooDeep","/pads/belly/depth","belly"),
        (belly(),json!({"op":"settle","id":"a","on":"chin"}),"motion.settleUnknownPad","/motion/clips/act/ops/0/on","chin"),
        (json!({}),json!({"op":"settle","id":"a"}),"motion.settleNoPads","/motion/clips/act/ops/0","act"),
    ]{
        let err=fails(pads,op);
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(||panic!("{code}: {err:#}"));
        assert_eq!((d.code,d.path.as_str(),d.id.as_str()),(code,path,id),"{err:#}");
        if code=="pads.tooDeep"{
            assert_eq!(d.received.as_ref().and_then(Value::as_f64),Some(0.3));
            assert!(d.allowed["maximum"].as_f64().unwrap()<0.3);
        }else if code=="pads.missesSkin"{
            assert_eq!(d.allowed["minimum"],3); assert!(d.received.as_ref().and_then(Value::as_u64).unwrap()<3);
        }else if code=="motion.settleUnknownPad"{
            assert!(d.allowed["enum"].as_array().unwrap().contains(&json!("belly")));
        }
    }
}

#[test]
fn the_root_of_a_limb_does_not_hold_the_body_up() {
    let mut r = moving(belly(),json!({"from":"rest","length": 1, "ground": true, "tracks": {}, "ops": [{"op": "settle", "id": "rest", "press": 0.5}]}),
        json!({"translation":[[0,0],[-0.3,0.05],[0,0]]}));
    let bare = build(r.clone()).unwrap().report["settled"][0]["moves"].as_f64().unwrap();
    r["limbs"] = json!([{"uid": "fin", "role": "arm", "mount": {"bind": ["r0", "r1", 0.5], "theta": -45, "depth": 0.8}, "terminal": "tip", "segments": [[0.1, -0.09, 0], [0.13, -0.07, 0]], "radii": [0.05, 0.045, 0.025]}]);
    let b = build(r).unwrap();
    // The fins lift the resting body off the ground, so it has further to go down.
    let raised = b.skin(0, None, 0.0).iter().filter(|p| p[0].abs() < 0.02).map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let moves = b.report["settled"][0]["moves"].as_f64().unwrap();
    assert!(raised > 0.02 && (moves - (bare - raised)).abs() < 0.3 * raised, "{moves} {bare} {raised}");
}

/// Bent, rolled and tilted at once, with a shape playing and the weight moving
/// from one end to the other. The exported file is what is judged.
#[test]
fn a_rolled_bent_body_with_another_shape_on_stays_out_of_the_ground() {
    let act = |ground: bool| json!({"length": 2, "ground": ground, "loop": false, "tracks": {
        "bone:pelvis.rotation": [[0, 0, 0, -20], [1, 12, 0, 25], [2, -10, 0, 10]], "bone:chest.rotation": [[0, 15, 0, 0], [1, -20, 10, 0], [2, 18, 0, 15]],
        "shape:breath": [[0, 0], [1, 1], [2, 0]]},
        "ops": [{"op": "settle", "id": "rest", "press": 0.4}]});
    let made = |pads: Value, ground: bool| {
        let mut clip = act(ground);
        if !ground || pads.as_object().unwrap().is_empty() { clip["ops"] = json!([]); }
        let mut r = moving(pads,clip,common::swing([0.,0.,1.],[0.,1.,0.],40.,[-35.,35.]));
        // This control deliberately combines noncommuting root and chest
        // turns; only the root lowers until the pad bears the weight.
        common::intent(&mut r,"chest",common::swing([0.,0.,1.],[0.,1.,0.],40.,[-25.,25.]));
        common::intent(&mut r,"pelvis",json!({"translation":[[0,0],[-0.35,0.35],[0,0]]}));
        r["shapes"] = json!({"breath": {"ops": [{"op": "inflate", "strength": 0.03, "mask": {"region": "body"}, "falloff": 0.1}]}});
        build(r).unwrap()
    };
    let b = made(belly(), true);
    assert!(b.ground() <= 0.003, "{}\n{}", b.ground(), b.report["pads"]);
    for i in 0..=20 { let t = i as f64 / 10.0; assert!(b.lowest(0, t).abs() < 0.004, "{t}: {}", b.lowest(0, t)); }
    assert!(made(json!({}), true).ground()>0.003);
    assert_eq!(made(belly(), false).report["pads"]["belly"]["pressed"], 0.0);
}

/// A body is only brought down while its clip says it is on the ground.
#[test]
fn a_body_settles_only_in_its_times_on_the_ground() {
    let clip = |ground: Value, ops: Value, looped: bool| json!({"length": 2, "loop": looped, "ground": ground, "ops": ops, "tracks": {"bone:pelvis.translation": [[0, 0, 0.1, 0]], "bone:pelvis.rotation": [[0, -6, 0, 0]]}});
    let settle = |ramp: f64| json!([{"op": "settle", "id": "down", "ramp": ramp, "tilt": true}]);
    let make = |c: Value| moving(belly(),c,pitch(-25.,25.,[-0.25,0.1],[-0.12,0.12]));
    let apart = |a: &Built, b: &Built, t: f64| a.skin(0, Some("act"), t).iter().zip(b.skin(0, Some("act"), t)).map(|(p, q)| len(sub(*p, q))).fold(0.0, f64::max);
    for looped in [false, true] {
        let spans = json!([[0.5, 1.5]]);
        let bare = build(make(clip(spans.clone(), json!([]), looped))).unwrap();
        let b = build(make(clip(spans, settle(0.25), looped))).unwrap();
        for i in 0..=40 {
            let t = i as f64 / 20.0;
            let d = apart(&b, &bare, t);
            if !(0.5..=1.5).contains(&t) { assert!(d < 1e-5, "{t}: moved by {d} in the air"); }
            if (0.8..=1.2).contains(&t) { assert!(b.lowest(0, t).abs() < 0.003 && d > 0.05, "{t}: {}", b.lowest(0, t)); }
        }
        // It comes down over the op's own ramp, and without a jump.
        assert!((0..80).all(|i| (b.lowest(0, i as f64 / 40.0) - b.lowest(0, (i + 1) as f64 / 40.0)).abs() < 0.05));
        // A clip that begins or ends on the ground does so at rest.
        let ends = build(make(clip(json!([[0, 0.5], [1.5, 2]]), settle(0.25), looped))).unwrap();
        assert!(ends.lowest(0, 0.0).abs() < 0.003 && ends.lowest(0, 2.0).abs() < 0.003 && ends.lowest(0, 1.0) > 0.05);
    }
    let e=build(make(clip(json!(false),settle(0.25),false))).err().expect("it built");let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"motion.settleGroundConflict");assert!(d.path.ends_with("/ground"));assert_eq!(d.received.as_ref(),Some(&json!(false)));assert_eq!(d.allowed["not"]["const"],false);
}

/// Skin that two pads share is lifted once, and the weight can pass between them.
#[test]
fn pads_that_overlap_lift_shared_skin_only_as_far_as_the_ground() {
    let one = build(drop(belly(), 0.5 * DEPTH, true)).unwrap();
    let two = build(drop(json!({"belly": {"depth": DEPTH}, "again": {"depth": DEPTH}}),0.5 * DEPTH,true)).unwrap();
    for lod in 0..3 {
        let (a, b) = (one.skin(lod, Some("act"), 1.0), two.skin(lod, Some("act"), 1.0));
        let off = a.iter().zip(&b).map(|(p, q)| len(sub(*p, *q))).fold(0.0, f64::max);
        assert!(off < 0.003, "lod {lod}: two pads leave the skin {off} from where one does");
    }
    // Side by side with a shared stretch, and the body rocking from one to the other.
    let half = |z: f64| json!({"depth": DEPTH, "mask": {"plane": [0, 0, -z], "normal": [0, 0, -z]}, "falloff": 0.1});
    let y = -clearance() - 0.3 * DEPTH;
    let rock = json!({"length": 2, "ground": true, "loop": false, "tracks": {"bone:pelvis.rotation": [[0, 4, 0, 0], [1, -4, 0, 0], [2, 4, 0, 0]], "bone:pelvis.translation": [[0, 0, y, 0]]}, "ops": [{"op": "settle", "id": "rest", "press": 0.5}]});
    let b = build(moving(json!({"fore": half(0.05), "aft": half(-0.05)}),rock,
        pitch(-4.,4.,[(y-0.15).min(0.),(y+0.15).max(0.)],[0.,0.]))).unwrap();
    assert!(b.ground() <= 0.003, "{}\n{}", b.ground(), b.report["pads"]);
    let mut last = b.lowest(0, 0.0);
    for i in 0..=40 {
        let y = b.lowest(0, i as f64 / 20.0);
        assert!(y.abs() < 0.004 && (y - last).abs() < 0.003, "{i}: {y} after {last}");
        last = y;
    }
    for pad in ["fore", "aft"] { assert!(b.report["pads"][pad]["pressed"].as_f64().unwrap() > 0.2, "{}", b.report["pads"]); }
}

/// A clip with explicit airborne intent cannot settle against the floor.
#[test]
fn settle_requires_ground_and_never_infers_it_from_the_clip_name() {
    let settle = json!([{"op": "settle", "id": "rest", "press": 0.5}]);
    let swim = |ground: Value, ops: Value| {
        // Same explicit authored movement for a grounded and airborne clip.
        let c = json!({"from":"rest","length":1,"loop":true,"ground":ground,"ops":ops,
            "tracks":{"bone:chest.rotation":[[0,0,0,0],[0.5,8,0,0],[1,0,0,0]]}});
        let mut r = moving(belly(),c,pitch(-50.,50.,[-0.5,0.5],[-0.35,0.35]));
        common::intent(&mut r,"chest",json!({"type":"hinge","axis":[1,0,0],"min":-50,"max":50}));
        build(r)
    };
    let e=swim(json!(false),settle.clone()).err().expect("it built");let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"motion.settleGroundConflict");assert!(d.path.ends_with("/ground"));assert_eq!(d.received.as_ref(),Some(&json!(false)));assert_eq!(d.allowed["not"]["const"],false);
    assert_eq!(swim(json!(false), json!([])).unwrap().report["grounded"], false);
    // Said to be on the ground, it rests there and the pad goes flat.
    let b = swim(json!(true), settle.clone()).unwrap();
    assert_eq!(b.report["grounded"], true);
    assert!(b.report["pads"]["belly"]["pressed"].as_f64().unwrap() > 0.1, "{}", b.report["pads"]);
    assert!(b.lowest(0, 0.3).abs() < 0.004, "{}", b.lowest(0, 0.3));
    // A hand-made action says it by settling, as one that plants a foot does.
    let act = |ops: Value| build(moving(belly(),json!({"from":"rest","length": 1, "tracks": {}, "ops": ops}),
        json!({"translation":[[0,0],[-0.2,0.1],[0,0]]}))).unwrap().report;
    let (with, without) = (act(settle), act(json!([])));
    assert!(with["grounded"] == true && with["groundAssumed"].is_null(), "{with}");
    assert_eq!(without["grounded"], false);
    assert_eq!(without["groundIntent"], "unspecified");
}
