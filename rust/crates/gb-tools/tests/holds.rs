//! `hold` ops: grips that stay put in the exported file, at and between keys.
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

/// A trunk on nothing, with two arms, a boneless tail, a bar in front that
/// moves and turns, and a ball beside it. Nothing here is any one animal.
fn recipe(ops: Value, more: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("holder", "blank").unwrap();
    let ids: Vec<Value> = r["spine"].as_array().unwrap().iter().map(|s| s["id"].clone()).collect();
    let bind = |t: f64| json!([ids[0], ids[ids.len() - 1], t]);
    r["clay"]["voxel"] = json!(0.02);
    r["limbs"] = json!([
        {"uid": "arm", "generator": "chain", "role": "arm", "mirror": true, "mount": {"bind": bind(0.8), "theta": 0},
         "segments": [[0.12, -0.2, 0.05], [0.02, -0.05, 0.24], [0, 0, 0.06]], "radii": [0.045, 0.035, 0.025, 0.02], "articulation": {"first":{"type":"free","forward":[0,0,1],"up":[0,1,0]},
             "joints":[{"bend":[5,150],"axis":[-0.0455,-0.0278,-0.002]},{"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":110,"twist":[-150,150]}],
             "last":{"type":"free","forward":[0,0,1],"up":[0,1,0]}}},
        {"uid": "tail", "generator": "chain", "role": "tail", "mirror": false, "mount": {"bind": bind(0.05), "theta": 90},
         "segments": [[0, 0.05, -0.15], [0, 0, -0.15], [0, 0, -0.15], [0, 0, -0.15], [0, 0, -0.15]], "radii": [0.04, 0.035, 0.03, 0.025, 0.02, 0.015],
         "articulation":{"each":{"type":"swing","axis":[0,0,-1],"up":[0,1,0],"cone":150,"twist":[-180,180]}}}]);
    // The bar follows authored three-axis keys, the ball can be carried
    // rigidly, and the chest makes the small explicit torso movement.
    r["rig"]["constraints"] = json!({
        "bar":{"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":45,"twist":[-35,35],
            "translation":[[-0.07,0.07],[-0.01,0.12],[-0.06,0.06]]},
        "ball":{"type":"free","forward":[0,0,1],"up":[0,1,0],"translation":[[-0.2,0.2],[-0.2,0.2],[-0.2,0.2]]},
        "chest":{"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":20,"twist":[-10,10]}
    });
    let solid = |uid: &str, shape: Value| json!({"uid": uid, "part": "prims", "orient": "surface", "mount": {"bind": bind(0.9), "theta": 90}, "params": {"joint": true, "shapes": [shape]}});
    r["parts"] = json!([solid("bar", json!({"type": "cone", "a": [0.3, 0.1, 0], "b": [-0.3, 0.1, 0], "r": [0.02, 0.02]})), solid("ball", json!({"type": "ellipsoid", "center": [0, 0.05, 0], "radii": [0.04, 0.04, 0.04]}))]);
    let mut clip = json!({"length": 2, "loop": true, "ops": ops, "tracks": {
        "bone:bar.translation": [[0, 0, 0, 0], [0.7, 0.06, 0.05, 0.03], [1.4, -0.05, 0.08, -0.04], [2, 0, 0, 0]],
        "bone:bar.rotation": [[0, 0, 0, 0], [0.5, 10, 25, 15], [1.2, -10, -20, -15], [2, 0, 0, 0]],
        "bone:chest.rotation": [[0, 0, 0, 0], [1, 6, 8, 0], [2, 0, 0, 0]]}});
    for (k, v) in more.as_object().unwrap() { clip[k] = v.clone(); }
    r["motion"] = json!({"include": ["grip"], "clips": {"grip": clip}});
    r
}

struct Clip { name: String, glb: GlbAsset, row: Vec<Value>, rest: Vec<(String, V3)>, scale: f64 }

/// Build the clip and read it back from the exported bytes.
fn build(r: Value) -> anyhow::Result<Clip> { build_as(r, "grip") }

fn build_as(r: Value, name: &str) -> anyhow::Result<Clip> {
    Ok(build_named(r, &[name])?.remove(0))
}

/// Several clip controls share one real exported mesh, not separate builds.
fn build_named(r: Value, names: &[&str]) -> anyhow::Result<Vec<Clip>> {
    let opts = gb_tools::BuildOptions { texture: 64, ao_rays: 4, clips: Some(names.iter().map(|n| (*n).into()).collect()), ..Default::default() };
    let b = gb_tools::pipeline::build_asset(&Recipe::from_value(r)?, &opts)?;
    names.iter().map(|&name| {
        let glb = GlbAsset::load(&b.glb)?;
        let row = b.report["clips"].as_array().unwrap().iter().find(|c| c["name"] == name).unwrap()["holds"].as_array().cloned().unwrap_or_default();
        let scale = glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap_or(1.0);
        Ok(Clip { name: name.into(), rest: glb.joint_positions(None, 0.0)?, glb, row, scale })
    }).collect()
}

impl Clip {
    /// A bone's place and axes at time `t`.
    fn at(&self, bone: &str, t: f64) -> (V3, [V3; 3]) {
        let j = self.glb.joint_transforms(Some(&self.name), t).unwrap();
        let j = j.iter().find(|j| j.name == bone).unwrap_or_else(|| panic!("no {bone}"));
        (j.position, j.basis)
    }
    fn rest(&self, bone: &str) -> V3 { self.rest.iter().find(|r| r.0 == bone).unwrap().1 }
    /// Where `bone` sits in the axes of `on`, sampled at and between keys.
    fn on(&self, bone: &str, on: &str, from: f64, to: f64) -> Vec<V3> {
        (0..=97).map(|i| {
            let t = from + (to - from) * i as f64 / 97.0;
            let (p, (o, b)) = (self.at(bone, t).0, self.at(on, t));
            b.map(|a| dot(sub(p, o), a))
        }).collect()
    }
}

fn spread(p: &[V3]) -> f64 { p.iter().map(|q| len(sub(*q, p[0]))).fold(0.0, f64::max) }

const ARM: f64 = 0.55;

#[test]
fn two_hands_keep_their_place_on_a_bar_that_moves_and_turns() {
    let free = build(recipe(json!([{"op": "lock", "chain": "arm"}]), json!({}))).unwrap();
    assert!(spread(&free.on("arm_end_L", "bar", 0.0, 2.0)) > 0.1 * ARM * free.scale, "the hands already follow, so this proves nothing");
    let c = build(recipe(json!([
        {"id": "left", "op": "hold", "limb": "arm_L", "to": "bone:bar", "end": 2, "turn": true},
        {"id": "right", "op": "hold", "limb": "arm_R", "to": "bone:bar", "end": 2}]), json!({}))).unwrap();
    for (hand, row) in ["arm_end_L", "arm_end_R"].iter().zip(&c.row) {
        assert_eq!(row["reached"], true, "{row}");
        let off = spread(&c.on(hand, "bar", 0.0, 2.0));
        assert!(off < 0.01 * ARM * c.scale, "{hand} slid {off}");
    }
    // `turn` keeps the hand's direction on the bar as well.
    let facing = |hand: &str| (0..=40).map(|i| {
        let (h, b) = (c.at(hand, i as f64 / 20.0).1, c.at("bar", i as f64 / 20.0).1);
        dot(h[2], b[0]).clamp(-1.0, 1.0).acos().to_degrees()
    }).fold((f64::MAX, f64::MIN), |(a, z), x| (a.min(x), z.max(x)));
    let (l, r) = (facing("arm_end_L"), facing("arm_end_R"));
    assert!(l.1 - l.0 < 1.0 && r.1 - r.0 > 3.0, "{l:?} {r:?}");
    assert_eq!(c.row[0]["facingReached"], true, "{:?}", c.row);
    assert!(c.row[1].get("finalTurnErrorDegrees").is_none(), "no turning request");
    // The arm turns at its joints. No bone gets longer.
    for pair in [["arm_0_L", "arm_1_L"], ["arm_1_L", "arm_2_L"]] {
        let long = |t: Option<f64>| t.map_or(len(sub(c.rest(pair[1]), c.rest(pair[0]))), |t| len(sub(c.at(pair[1], t).0, c.at(pair[0], t).0)));
        for i in 0..=20 { assert!((long(Some(i as f64 / 10.0)) - long(None)).abs() < 1e-5); }
    }
}

#[test]
fn a_grip_can_be_on_the_scene_another_limb_or_for_part_of_a_clip() {
    let c = build(recipe(json!([
        {"id": "wall", "op": "hold", "limb": "arm_L", "to": "scene", "end": 2},
        {"id": "wrist", "op": "hold", "limb": "arm_R", "to": "arm_L", "start": 0.5, "end": 1.5, "ramp": 0.25}]), json!({}))).unwrap();
    let still: Vec<V3> = (0..=97).map(|i| c.at("arm_end_L", i as f64 / 48.5).0).collect();
    assert!(spread(&still) < 0.01 * ARM * c.scale, "{}", spread(&still));
    assert_eq!(c.row[1]["reached"], true, "{}", c.row[1]);
    assert!(spread(&c.on("arm_end_R", "arm_end_L", 0.75, 1.25)) < 0.01 * ARM * c.scale);
    // Taking hold and letting go are gradual.
    let hand: Vec<V3> = (0..=240).map(|i| c.at("arm_end_R", i as f64 / 120.0).0).collect();
    let step = hand.windows(2).map(|w| len(sub(w[1], w[0]))).fold(0.0, f64::max);
    assert!(step < 0.06 * ARM * c.scale, "jumps {step}");
}

#[test]
fn a_carried_object_and_a_boneless_limb_hold_too() {
    let c = build(recipe(json!([
        {"id": "carry", "op": "hold", "bone": "ball", "to": "arm_R", "end": 2},
        {"id": "coil", "op": "hold", "limb": "tail", "to": "scene", "at": [0.25, 0.5, -0.75], "end": 2}]), json!({}))).unwrap();
    assert!(c.row.iter().all(|r| r["reached"] == true), "{:?}", c.row);
    assert!(spread(&c.on("ball", "arm_end_R", 0.0, 2.0)) < 0.01 * ARM * c.scale);
    assert_eq!(c.row[0]["facingReached"], true, "{:?}", c.row);
    assert!(c.row[0]["finalTurnErrorDegrees"].as_f64().unwrap() < 0.01);
    let tip: Vec<V3> = (0..=97).map(|i| c.at("tail_end", i as f64 / 48.5).0).collect();
    assert!(spread(&tip) < 0.01 * 0.75 * c.scale, "{}", spread(&tip));
}

#[test]
fn a_grip_out_of_reach_is_reported_and_impossible_ones_are_refused() {
    let c = build(recipe(json!([{"id": "far", "op": "hold", "limb": "arm_L", "to": "scene", "at": [0.2, 2.5, 0.5], "end": 2}]), json!({}))).unwrap();
    assert_eq!((&c.row[0]["reached"], &c.row[0]["code"]), (&json!(false), &json!("motion.holdOutOfReach")));
    let arm = |t: f64| len(sub(c.at("arm_1_L", t).0, c.at("arm_0_L", t).0));
    assert!((arm(1.0) - len(sub(c.rest("arm_1_L"), c.rest("arm_0_L")))).abs() < 1e-5);
    for (code,path,ops) in [
        ("motion.holdCycle","/motion/clips/grip/ops",json!([{"op":"hold","id":"a","limb":"arm_L","to":"arm_R","end":2},{"op":"hold","id":"b","limb":"arm_R","to":"arm_L","end":2}])),
        ("motion.conflict","/motion/clips/grip/ops",json!([{"op":"hold","id":"a","limb":"arm_L","to":"scene","end":2},{"op":"hold","id":"b","limb":"arm_L","to":"bone:bar","end":1}])),
        ("motion.holdSelfTarget","/motion/clips/grip/ops/0/to",json!([{"op":"hold","limb":"arm_L","to":"arm_L","end":2}])),
        ("motion.holdAmbiguousLimb","/motion/clips/grip/ops/0/limb",json!([{"op":"hold","limb":"arm","to":"scene","end":2}])),
        ("motion.holdUnknownBone","/motion/clips/grip/ops/0/to",json!([{"op":"hold","limb":"arm_L","to":"bone:rope","end":2}])),
    ] {
        let e=build(recipe(ops,json!({}))).err().unwrap();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),(code,path));let got=d.received.as_ref().unwrap();
        match code {
            "motion.holdCycle"=>assert_eq!(got,&json!(["a","b"])),
            "motion.conflict"=>assert_eq!(got["ops"],json!(["a","b"])),
            "motion.holdSelfTarget"=>assert_eq!(got,"arm_L"),
            "motion.holdAmbiguousLimb"=>{assert_eq!(got,"arm");assert_eq!(d.allowed["enum"],json!(["arm_L","arm_R"]));},
            "motion.holdUnknownBone"=>{assert_eq!(got,"bone:rope");assert!(!d.allowed["enum"].as_array().unwrap().contains(got));},
            _=>unreachable!(),
        }
    }
}

#[test]
fn a_held_limb_moves_smoothly_and_stays_inside_its_limits() {
    let c = build(recipe(json!([
        {"id": "left", "op": "hold", "limb": "arm_L", "to": "bone:bar", "end": 2},
        {"id": "coil", "op": "hold", "limb": "tail", "to": "scene", "at": [0.25, 0.5, -0.75], "end": 2}]), json!({}))).unwrap();
    // A limb that could bend two ways must not swap between them.
    for joint in ["arm_1_L", "arm_2_L", "tail_1", "tail_2", "tail_3", "tail_4"] {
        let p: Vec<V3> = (0..=240).map(|i| c.at(joint, i as f64 / 120.0).0).collect();
        let step = p.windows(2).map(|w| len(sub(w[1], w[0]))).fold(0.0, f64::max);
        assert!(step < 0.01 * c.scale, "{joint} jumps {step}");
        assert!(len(sub(p[240], p[0])) < 1e-5, "{joint} does not loop");
    }
    for i in 0..=120 {
        let p = ["arm_0_L", "arm_1_L", "arm_2_L"].map(|b| c.at(b, i as f64 / 60.0).0);
        let bend = dot(norm(sub(p[1], p[0])), norm(sub(p[2], p[1]))).clamp(-1.0, 1.0).acos().to_degrees();
        assert!((4.9..150.1).contains(&bend), "elbow at {bend}");
    }
}

#[test]
fn one_hand_can_lead_a_prop_that_the_other_follows_at_different_authored_lengths() {
    // Listed last first: the order comes from what depends on what.
    let ops = |end: f64| json!([
        {"id": "follow", "op": "hold", "limb": "arm_L", "to": "bone:ball", "end": end},
        {"id": "lead", "op": "hold", "bone": "ball", "to": "arm_R", "end": end}]);
    let mut r = recipe(ops(2.0), json!({}));
    r["motion"]["clips"]["grip"]["tracks"]["bone:arm_0_R.rotation"] = json!([[0, 0, 0, 0], [1, -12, 0, 0], [2, 0, 0, 0]]);
    let mut over = recipe(ops(1.0), json!({}));
    over["motion"]["clips"]["grip"] = json!({"from":"rest","length":1,"loop":true,"ground":false,"ops": ops(1.0), "tracks": {"bone:arm_0_R.rotation": [[0, 0, 0, 0], [0.5, -12, 0, 0], [1, 0, 0, 0]]}});
    for r in [r, over] {
        let c = build(r).unwrap();
        assert!(c.row.iter().all(|r| r["reached"] == true), "{:?}", c.row);
        let long = c.glb.animation_duration("grip").unwrap();
        let hand: Vec<V3> = (0..=20).map(|i| c.at("arm_end_R", long * i as f64 / 20.0).0).collect();
        assert!(spread(&hand) > 0.05 * ARM * c.scale, "the leading hand never moved");
        for (a, b) in [("ball", "arm_end_R"), ("arm_end_L", "ball")] {
            let off = spread(&c.on(a, b, 0.0, long));
            assert!(off < 0.01 * ARM * c.scale, "{a} slid {off} on {b}");
        }
    }
}

/// Reaching the held spot says nothing about touching: the report gives the gap.
#[test]
fn the_report_says_how_far_the_hand_is_from_what_it_holds() {
    let on = |at: Value| {
        let mut op = json!({"id": "h", "op": "hold", "limb": "arm_L", "to": "bone:bar", "end": 2});
        if !at.is_null() { op["at"] = at; }
        build(recipe(json!([op]), json!({}))).unwrap()
    };
    let short = on(Value::Null);
    let gap = short.row[0]["surfaceGapM"].as_f64().unwrap_or_else(|| panic!("{:?}", short.row));
    assert!(short.row[0]["reached"] == true && gap > 0.02, "{:?}", short.row);
    let bar = short.rest("bar").map(|x| x / short.scale);
    let touching = on(json!([bar[0] + 0.15, bar[1] + 0.1, bar[2]]));
    assert_eq!((&touching.row[0]["reached"], &touching.row[0]["surfaceGapM"]), (&json!(true), &json!(0.0)), "{:?}", touching.row);
}

/// The implicit anchor is a real captured point, not the helper's origin.
#[test]
fn implicit_helper_hold_reports_the_starting_gap_it_keeps() {
    let mut r:Value=serde_json::from_str(include_str!("fixtures/bodies/walker.json")).unwrap();
    // The stock left paw's assembled rest, plus a deliberate reachable offset.
    let rest=[0.127251564246059,0.052739738138370776,0.12438184555869385];
    let target=add(rest,[0.025,0.025,0.015]);
    r["name"]=json!("helper gap control");
    r["expectations"]=json!({"clips":["implicit","explicit"]});
    r["skeleton"]=json!({"joints":[{"id":"guide","parent":"root","at":sub(target,[0.,0.028337446972727776,0.]),
        "constraint":{"type":"free","forward":[0,0,1],"up":[0,1,0],"translation":[[-1,1],[-1,1],[-1,1]]}}]});
    let clip=|at:Option<V3>| {
        let mut op=json!({"id":"h","op":"hold","limb":"fore_L","to":"bone:guide","start":0,"end":2,"turn":true});
        if let Some(p)=at {op["at"]=json!(p);}
        json!({"from":"rest","length":2,"loop":false,"ground":false,"tracks":{
            "bone:guide.translation":[[0,0,0,0],[1,0.015,0.04,0.025],[2,0,0,0]],
            "bone:guide.rotation":[[0,0,15,0],[1,0,25,0],[2,0,15,0]]},"ops":[op]})
    };
    r["motion"]=json!({"fps":30,"include":["implicit","explicit"],"clips":{"implicit":clip(None),"explicit":clip(Some(target))}});
    let dir=std::env::temp_dir().join(format!("gb-helper-captured-gap-{}",std::process::id()));
    let _=std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let input=dir.join("recipe.json");
    std::fs::write(&input,serde_json::to_vec(&r).unwrap()).unwrap();
    let out=dir.join("build");
    let args=["build",input.to_str().unwrap(),"--out",out.to_str().unwrap(),"--texture","64","--lods","8000,3000"];
    let result=gb_tools::cmd::dispatch(&args.iter().map(|v|v.to_string()).collect::<Vec<_>>()).unwrap();
    let report:Value=serde_json::from_slice(&std::fs::read(result["report"].as_str().unwrap()).unwrap()).unwrap();
    let glb=GlbAsset::load(&std::fs::read(result["glb"].as_str().unwrap()).unwrap()).unwrap();
    let scale=report["metersPerUnit"].as_f64().unwrap();
    for name in ["implicit","explicit"] {
        let row=&report["clips"].as_array().unwrap().iter().find(|c|c["name"]==name).unwrap()["holds"][0];
        assert_eq!(row["reached"],true,"{row}");
        assert_eq!(row["facingReached"],true,"{row}");
        let gap=if name=="implicit" {
            let gap=row["capturedTargetGap"].as_f64().unwrap();
            assert!((gap-len(sub(target,rest))).abs()<1e-5,"same actual captured starting point {row}");
            assert!((result["holdTargetGapsM"]["implicit/h"].as_f64().unwrap()-gap*scale).abs()<1e-6);
            gap*scale
        } else {
            assert!(row.get("capturedTargetGap").is_none());
            assert!(result["holdTargetGapsM"].get("explicit/h").is_none());
            0.
        };
        for k in 0..=120 {
            let t=k as f64/60.;let joints=glb.joint_transforms(Some(name),t).unwrap();
            let paw=joints.iter().find(|j|j.name=="fore_paw_L").unwrap();
            let guide=joints.iter().find(|j|j.name=="guide").unwrap();
            assert!((len(sub(paw.position,guide.position))-gap).abs()<1e-4,"{name} at {t} did not keep its intended anchor");
            let trace=(0..3).map(|i|dot(norm(paw.basis[i]),norm(guide.basis[i]))).sum::<f64>();
            let relative_angle=((trace-1.)*0.5).clamp(-1.,1.).acos().to_degrees();
            assert!((relative_angle-15.).abs()<0.02,"{name} at {t}: {relative_angle}");
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Only what was measured at full strength on the final clip may claim a grip.
#[test]
fn a_hold_claims_only_the_grip_it_has() {
    let hold = |id: &str, limb: &str, more: Value| { let mut op = json!({"id": id, "op": "hold", "limb": limb, "to": "bone:bar"}); for (k, v) in more.as_object().unwrap() { op[k] = v.clone(); } op };
    // Between two keys, both of them have to grip.
    let c = build(recipe(json!([hold("brief", "arm_L", json!({"start": 0.505, "end": 0.525})),
        hold("ramps", "arm_R", json!({"start": 0.2, "end": 0.6, "ramp": 0.3})), hold("light", "arm_R", json!({"start": 1, "end": 1.5, "weight": 0.5}))]), json!({}))).unwrap();
    let row = |id: &str| c.row.iter().find(|r| r["id"] == id).unwrap();
    assert_eq!((&row("brief")["reached"], &row("brief")["firmAt"]), (&json!(true), &json!(0.505)), "{:?}", c.row);
    assert!(spread(&c.on("arm_end_L", "bar", 0.505, 0.525)) < 0.01 * ARM * c.scale);
    for r in [row("ramps"), row("light")] { assert_eq!((&r["reached"], &r["partial"]), (&Value::Null, &json!(true)), "{r}"); }
    // The keys it took are told: here the window lies just after one, and between two.
    assert_eq!(row("brief")["firmKeys"], json!([[0.5, 0.533333]]), "{:?}", c.row);
    let c = build(recipe(json!([hold("after", "arm_L", json!({"start": 0.5005, "end": 0.501})), hold("exact", "arm_L", json!({"start": 1, "end": 1.5})),
        hold("equal", "arm_R", json!({"start": 0.2, "end": 0.6, "ramp": 0.2}))]), json!({}))).unwrap();
    let row = |id: &str| c.row.iter().find(|r| r["id"] == id).unwrap();
    assert_eq!((&row("after")["reached"], &row("after")["firmKeys"]), (&json!(true), &json!([[0.5, 0.533333]])), "{:?}", c.row);
    assert!(spread(&c.on("arm_end_L", "bar", 0.5005, 0.501)) < 0.01 * ARM * c.scale);
    assert_eq!(row("exact")["firmKeys"], json!([[1.0, 1.5]]), "a hold on keys takes no others");
    assert_eq!((&row("equal")["reached"], &row("equal")["partial"]), (&Value::Null, &json!(true)));
    // A loop ends on its first pose, which does not have this grip.
    let c = build(recipe(json!([hold("late", "arm_L", json!({"start": 1.2, "end": 2}))]), json!({}))).unwrap();
    assert_eq!((&c.row[0]["reached"], &c.row[0]["worstAt"]), (&json!(false), &json!(2.0)), "{:?}", c.row);
    assert!(c.row[0]["reason"].as_str().unwrap().contains("loops"));
}

/// Times in the report agree with an explicit non-unit clip clock.
#[test]
fn a_hold_gap_is_read_at_the_authored_second() {
    let mut r = recipe(json!([]), json!({}));
    r["motion"]["clips"]["grip"] = json!({"from":"rest","length":2,"loop":true,"ground":false,"ops": [{"id": "h", "op": "hold", "limb": "arm_L", "to": "bone:bar", "start": 0.8, "end": 1.4, "ramp": 0.2}],
        "tracks": {"bone:bar.translation": [[0, 0, 0, 0], [0.4, 0, 0, 0], [1, 0, 0.1, 0.05], [2, 0, 0, 0]]}});
    let c = build(r).unwrap();
    let long = c.glb.animation_duration("grip").unwrap();
    assert!(long > 1.5, "{long}");
    let row = &c.row[0];
    assert!((row["firmAt"].as_f64().unwrap() - 0.5 * long).abs() < 1e-4 && row["phase"] != true && row["reached"] == true, "{row}");
    assert!(spread(&c.on("arm_end_L", "bar", 0.5 * long, 0.6 * long)) < 0.01 * ARM * c.scale);
}

/// Exact user entry with a rotated explicit mount/hinge and two immobile
/// neighbours. The reachable target is derived independently from the bind
/// span and resolved signed axis; neither a role nor a rest-plane supplies it.
#[test]
fn hold_uses_declared_rotated_axis_and_does_not_unlock_fixed_neighbours() {
    use gb_rig::joint_limits::{JointTable,Limit};
    let mut r = recipe(json!([]), json!({"loop":false,"length":1,"tracks":{}}));
    r["limbs"].as_array_mut().unwrap().truncate(1);
    r["limbs"][0]["mirror"] = json!(false);
    r["limbs"][0]["mount"]["theta"] = json!(37);
    // Theta moves the seat around the trunk; the tilted trunk, not theta,
    // rotates the declaration's rest-world axes.
    r["spine"][1]["y"] = json!(0.83);
    r["rig"]["constraints"] = json!({});
    r["limbs"][0].as_object_mut().unwrap().remove("bendLimits");
    r["limbs"][0]["articulation"] = json!({
        "first":{"type":"hinge","axis":[0,1,1],"min":0,"max":55,"reference":0},
        "joints":[{"type":"fixed"},null],
        "last":{"type":"fixed"}
    });
    let p = Recipe::from_value(r.clone()).unwrap();
    let a = gb_rig::assemble(&p,&Default::default()).unwrap();
    let table = JointTable::new(&a,&p).unwrap();
    let names = &a.layout.limbs.iter().find(|(name,_)|name=="arm").unwrap().1.bones;
    let first = a.bone_index[&names[0]];
    let end = a.bone_index[names.last().unwrap()];
    let axis = match table.rows[first].intent.effective_rotation() {
        Limit::Hinge{axis,..} => axis,
        _ => panic!("fixture must resolve the actual mount hinge")
    };
    assert!(len(sub(axis,norm([0.,1.,1.])))>0.05);
    let pivot = a.bones[first].rest;
    let span = sub(a.bones[end].rest,pivot);
    assert!(len(cross(axis,span))>0.05);
    let target = |angle: f64| add(pivot,quat_rotate(quat_axis_angle(axis,angle.to_radians()),span));
    r["motion"]["clips"]["grip"]["ops"] = json!([{"op":"hold","limb":"arm","to":"scene","at":target(32.),"end":1}]);
    let c = build(r.clone()).unwrap();
    assert_eq!(c.row[0]["reached"],true,"{}",c.row[0]);
    for t in [0.,0.123,0.5,1.] {
        let q = quat_axis_angle(axis,32f64.to_radians());
        assert!(len(sub(c.at(names.last().unwrap(),t).0,scale(target(32.),c.scale)))<0.002*c.scale);
        let actual = c.at(&names[0],t).1;
        let x = quat_rotate(q,[1.,0.,0.]);
        assert!(len(sub(actual[0],x))<0.005,"expected signed hinge frame: {actual:?}");
        for n in &names[1..] {
            let local = quat_rotate(q,[0.,1.,0.]);
            assert!(len(sub(c.at(n,t).1[1],local))<0.005,"fixed/undeclared joint {n} moved locally");
        }
    }
    // A target beyond the declared maximum remains a measured miss; it
    // cannot be reached by silently widening the hinge or unlocking a joint.
    r["motion"]["clips"]["grip"]["ops"][0]["at"] = json!(target(82.));
    let c = build(r.clone()).unwrap();
    assert_eq!(c.row[0]["reached"],false,"{}",c.row[0]);
    assert_eq!(c.row[0]["code"],"motion.holdOutOfReach");
    let x = quat_rotate(quat_axis_angle(axis,55f64.to_radians()),[1.,0.,0.]);
    assert!(len(sub(c.at(&names[0],0.5).1[0],x))<0.005);
    // A wholly undeclared/fixed chain cannot be granted IK freedom, but
    // observing an already coincident grip needs no motion authority.
    r["limbs"][0]["articulation"]["first"] = json!({"type":"fixed"});
    let c = build(r.clone()).unwrap();
    assert_eq!(c.row[0]["reached"],false,"{}",c.row[0]);
    for t in [0.,0.123,0.5,1.] {
        for n in names {
            assert!(len(sub(c.at(n,t).0,c.rest(n)))<1e-5,"zero range moved {n}");
            assert!(len(sub(c.at(n,t).1[0],[1.,0.,0.]))<1e-6,"zero range rotated {n}");
        }
    }
    r["motion"]["clips"]["grip"]["ops"][0].as_object_mut().unwrap().remove("at");
    let c = build(r.clone()).unwrap();
    assert_eq!(c.row[0]["reached"],true,"{}",c.row[0]);
    assert!(len(sub(c.at(names.last().unwrap(),0.5).0,c.rest(names.last().unwrap())))<1e-5);

    // Rigid carry with no requested local motion is also legal, while an
    // actual displaced undeclared carry must fail its exact local range.
    r["motion"]["clips"]["grip"]["ops"] = json!([{"op":"hold","bone":"ball","to":"scene","end":1}]);
    let c = build(r.clone()).unwrap();
    assert_eq!(c.row[0]["reached"],true,"{}",c.row[0]);
    assert!(len(sub(c.at("ball",0.5).0,c.rest("ball")))<1e-5);
    r["motion"]["clips"]["grip"]["ops"][0]["at"] = json!(add(a.bones[a.bone_index["ball"]].rest,[0.12,0.,0.]));
    let e=build(r).err().unwrap();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.id.as_str()),("motion.jointIntent","ball"));
    let got=d.received.as_ref().unwrap();assert_eq!(got["clip"],"grip");let delta:V3=serde_json::from_value(got["translation"].clone()).unwrap();assert!(len(delta)>0.1);
    assert_eq!(d.allowed["range"],json!([[0.0,0.0],[0.0,0.0],[0.0,0.0]]));
}

// The same command paths exposed by the CLI and MCP return actual assembled
// rest points, not pre-floor layout stations or export-scaled metres.
#[path = "common/bodies.rs"]
mod bodies;
mod common;

#[test]
fn resolved_rest_joints_and_contacts_share_the_scene_hold_frame() {
    let mut r = bodies::walker("hold-coordinate-frame");
    r["scale"] = json!({"metersPerUnit":0.37});
    r["motion"] = json!({"include":["grip"],"clips":{"grip":{"from":"rest","length":1,"loop":false,"ground":false,"tracks":{}}}});
    let dir = common::scratch("hold-coordinate-frame");
    let path = dir.join("r.json");
    common::write_json(&path,&r);
    let path = path.to_str().unwrap();
    let resolve = common::cli(&["rig","resolve",path]).unwrap();
    let describe = common::cli(&["describe","--motion",path]).unwrap();
    for (tool,args,expected) in [
        ("rig",json!({"action":"resolve","recipe":path}),&resolve),
        ("describe",json!({"motion":path}),&describe)
    ]{
        let argv=gb_tools::actions::to_argv(tool,&args).unwrap();
        assert_eq!(&gb_tools::cmd::dispatch(&argv).unwrap(),expected);
    }
    for k in ["restFrame","limbs","joints","contacts"] {
        assert_eq!(resolve[k],describe[k],"{k}");
    }
    let recipe = Recipe::from_value(r.clone()).unwrap();
    let asset = gb_rig::assemble(&recipe,&Default::default()).unwrap();
    assert!(asset.ground.abs()>0.005,"fixture must have nonzero floor shift");
    // The non-animation construction fields are intentionally still unlifted.
    assert_eq!(resolve["anatomy"],json!(asset.layout.anatomy));
    assert_eq!(resolve["fits"],json!(asset.layout.fits));
    for socket in &asset.layout.sockets {
        let row=resolve["sockets"].as_array().unwrap().iter().find(|s|s["id"]==socket.name).unwrap();
        assert_eq!(row["point"],json!(socket.point));
    }
    let frame=&resolve["restFrame"];
    assert_eq!(frame["coordinates"],"assembledGround");
    assert_eq!(frame["units"],"recipe units");
    let offset:V3=serde_json::from_value(frame["recipeToGroundOffset"].clone()).unwrap();
    assert!(len(sub(offset,[0.,asset.ground,0.]))<1e-12);
    for limb in resolve["limbs"].as_array().unwrap(){
        let names=limb["bones"].as_array().unwrap();
        let points=limb["restJoints"].as_array().unwrap();
        assert_eq!(names.len(),points.len());
        for (n,p) in names.iter().zip(points){
            let name=n.as_str().unwrap();
            let p:V3=serde_json::from_value(p.clone()).unwrap();
            assert!(len(sub(p,asset.bones[asset.bone_index[name]].rest))<1e-12);
            let joint=resolve["joints"].as_array().unwrap().iter().find(|j|j["name"]==name).unwrap();
            assert_eq!(joint["rest"],json!(p));
        }
        for (marker,p) in limb["contacts"].as_object().unwrap(){
            let key=if limb["id"].as_str().unwrap().ends_with("/center"){
                limb["uid"].as_str().unwrap().to_owned()
            }else{limb["id"].as_str().unwrap().replace('/',"_")};
            let actual=asset.contacts.iter().find(|(n,_)|*n==format!("{key}.{marker}")).unwrap().1;
            assert_eq!(*p,json!(actual));
        }
    }
    let limb=resolve["limbs"].as_array().unwrap().iter().find(|l|l["id"]=="fore/L").unwrap();
    let names=limb["bones"].as_array().unwrap();
    let points=limb["restJoints"].as_array().unwrap();
    let name=names.last().unwrap().as_str().unwrap();
    let terminal:V3=serde_json::from_value(points.last().unwrap().clone()).unwrap();
    let sole:V3=serde_json::from_value(limb["contacts"]["sole"].clone()).unwrap();
    let actual=asset.contacts.iter().find(|(n,_)|n=="fore_L.sole").unwrap().1;
    assert!(len(sub(sole,actual))<1e-12);
    // Preserve the actual local offset between this joint and the physical
    // marker. Both at/point come verbatim from the reported assembled frame.
    r["motion"]["clips"]["grip"]["ops"]=json!([{"id":"sole","op":"hold","limb":"fore_L","to":"scene",
        "point":sole,"at":sole,"end":1.0}]);
    let c=build(r).unwrap();
    assert!((c.scale-0.37).abs()<1e-12);
    assert_eq!(c.row[0]["reached"],true,"{}",c.row[0]);
    assert!(len(sub(c.rest(name),scale(terminal,c.scale)))<1e-6);
    for t in [0.,1./60.,0.5,1.]{
        let (p,b)=c.at(name,t);
        let local=scale(sub(sole,terminal),c.scale);
        let grip=add(p,(0..3).fold([0.;3],|v,k|add(v,scale(b[k],local[k]))));
        assert!(len(sub(grip,scale(sole,c.scale)))<1e-6,"{t}: {grip:?}");
    }
}

/// A three-span limb with a restricted wrist and non-collinear signed bends.
/// The scene path is the same periodic action, merely cut inside its stationary
/// span at different phases (so interpolation of the swing is unchanged).
#[test]
fn firm_turn_holds_do_not_depend_on_which_part_of_the_cycle_starts_the_clip() {
    let stations = [
        [0.75,-0.8,0.11,0.14],[0.75,-0.7,0.17,0.19],[0.75,-0.45,0.17,0.20],[0.75,-0.2,0.18,0.22],
        [0.75,0.05,0.18,0.22],[0.77,0.22,0.15,0.19],[0.87,0.4,0.12,0.13],[1.05,0.53,0.10,0.1]];
    let spine:Vec<Value>=stations.iter().enumerate().map(|(i,s)|json!({"id":format!("r{i}"),"y":s[0],"z":s[1],"w":s[2],"h":s[3]})).collect();
    let mut r=json!({"format":"globberator.recipe","version":1,"name":"phase_control","clay":{"voxel":0.012,"smoothing":3,"weightFalloff":0.012},
        "scale":{"metersPerUnit":0.5},"spine":spine,
        "rig":{"spine":[{"name":"pelvis","station":"r1"},{"name":"spine1","station":"r2"},{"name":"spine2","station":"r3"},
             {"name":"chest","station":"r4"},{"name":"neck1","station":"r6"},{"name":"head","station":"r7"}],
             "constraints":{"pelvis":{"type":"free","forward":[0,0,1],"up":[0,1,0],"translation":[[-1,1],[-1,1],[-1,1]]}}},
        "body":{"part":"spine_body","params":{"caps":"round","samples":64,"blend":0.06}},
        "limbs":[{"uid":"limb","role":"hindleg","mount":{"bind":["r1","r2",0.15],"theta":-10,"depth":0.55,"frame":"world"},
            "joints":["upper","lower","pastern"],"terminal":"paw","segments":[[0.03,-0.26,0.02],[0,-0.2,-0.28],[0,-0.24,0]],
            "radii":[0.12,0.095,0.05,0.04],"rootBlend":0.07,"tip":bodies::walker("phase_terminal")["limbs"][1]["tip"].clone(),
            "articulation":{"first":{"type":"swing","axis":[0,-1,0],"up":[0,0,1],"cone":70,"twist":[-40,40]},
               "joints":[{"bend":[-5,140],"axis":[0.899037,0.356312,-0.254508]},{"bend":[-140,5],"axis":[1,0,0]}],
               "last":{"type":"hinge","axis":[1,0,0],"min":-60,"max":60}}}],"motion":{"clips":{}}});
    let src=[[0.,0.122,0.0611,-0.779],[0.78,0.122,0.0611,-0.779],[0.924,0.122,0.1211,-0.647],[1.08,0.122,0.1151,-0.427],[1.2,0.122,0.0611,-0.339]];
    let duration=1.2;
    let travel=0.44;
    let offsets=[0.,0.24,0.6,0.72];
    let phase=|offset:f64|format!("phase_{}",(offset*100.).round() as u32);
    let rows=|offset:f64,sign:f64|{
        let d=travel*offset/duration;
        let mut rows=vec![[0.,sign*src[0][1],src[0][2],src[0][3]-d]];
        for a in src.iter().skip(1).filter(|a|a[0]>offset){
            rows.push([a[0]-offset,sign*a[1],a[2],a[3]-d]);
        }
        if offset>0.{rows.push([duration,sign*src[0][1],src[0][2],src[0][3]+travel-d]);}
        rows
    };
    for offset in offsets {
        r["motion"]["clips"][phase(offset)]=json!({"length":duration,"loop":true,"ground":false,
          "rootMotion":[[0,0,0,0,0],[duration,0,0,travel,0]],
          "tracks":{"bone:pelvis.translation":[[0,0,-0.09,0],[duration,0,-0.09,0]]},
          "ops":[{"id":"left","op":"hold","limb":"limb_L","to":"scene","end":duration,"at":rows(offset,1.),"turn":true},
                 {"id":"right","op":"hold","limb":"limb_R","to":"scene","end":duration,"at":rows(offset,-1.),"turn":true}]});
    }
    let opts=gb_tools::BuildOptions{texture:64,ao_rays:4,..Default::default()};
    let b=gb_tools::pipeline::build_asset(&Recipe::from_value(r).unwrap(),&opts).unwrap();
    let glb=GlbAsset::load(&b.glb).unwrap();
    let rest=glb.joint_transforms(None,0.).unwrap();
    let get=|name:&str|rest.iter().find(|j|j.name==name).unwrap().basis;
    let angle=|p:[V3;3],q:[V3;3]| ((p.iter().zip(q).map(|(&a,b)|dot(norm(a),norm(b))).sum::<f64>()-1.)*0.5).clamp(-1.,1.).acos().to_degrees();
    // Independently evaluate the written cubic path rather than trust the
    // solver's reported goals; compare actual exported playback at keys and
    // midpoints, including the swing. Equal endpoint slopes preserve the
    // stationary intervals when the cycle is cut there.
    let target=|rows:&[[f64;4]],t:f64| -> V3 {
        if t<=rows[0][0]{return [rows[0][1],rows[0][2],rows[0][3]];}
        let n=rows.len()-1;
        if t>=rows[n][0]{return [rows[n][1],rows[n][2],rows[n][3]];}
        let k=rows.iter().position(|r|r[0]>t).unwrap()-1;
        let h=rows[k+1][0]-rows[k][0];let u=(t-rows[k][0])/h;
        std::array::from_fn(|c|{
            let c=c+1;
            let secant=|j:usize|(rows[j+1][c]-rows[j][c])/(rows[j+1][0]-rows[j][0]);
            let tangent=|j:usize|{if j==0||j==n{return 0.;}let (l,r)=(secant(j-1),secant(j));if l*r<=0.{0.}else{2./(1./l+1./r)}};
            let hermite=|p:f64,q:f64,m:f64,n:f64|p+u*(h*m+u*(3.*(q-p)-h*(2.*m+n)+u*(2.*(p-q)+h*(m+n))));
            hermite(rows[k][c],rows[k+1][c],tangent(k),tangent(k+1))
        })
    };
    // Check actual orientation, no stretching, and smooth interpolation at
    // 60 samples/s.
    for offset in offsets {
        let clip=phase(offset);
        for (side,sign) in [("L",1.),("R",-1.)]{
            let names=["upper","lower","pastern","paw"].map(|n|format!("limb_{n}_{side}"));
            let path=rows(offset,sign);
            let mut before:Option<(f64,Vec<[V3;3]>)>=None;
            let mut max_pos=0f64;let mut max_angle=0f64;let mut max_step=0f64;
            let chain_len: f64=names.windows(2).map(|p| {
                let pos=|n:&str|rest.iter().find(|j|j.name==n).unwrap().position;
                len(sub(pos(&p[1]),pos(&p[0])))
            }).sum();
            let samples=(0..=72).map(|k|duration*k as f64/72.).chain(path.iter().map(|r|r[0]));
            for t in samples {
                let joints=glb.joint_transforms(Some(&clip),t).unwrap();
                let chain=names.iter().map(|n|joints.iter().find(|j|j.name==*n).unwrap()).collect::<Vec<_>>();
                let foot=chain.last().unwrap();
                max_pos=max_pos.max(len(sub(foot.position,scale(target(&path,t),0.5))));
                max_angle=max_angle.max(angle(get(&names[3]),foot.basis));
                let long: f64=chain.windows(2).map(|w|len(sub(w[1].position,w[0].position))).sum();
                assert!((long-chain_len).abs()<1e-5);
                let now=chain.iter().map(|j|j.basis).collect::<Vec<_>>();
                if let Some((prior_t,prior))=&before {
                    if t>*prior_t && t-*prior_t<0.018 {
                        max_step=max_step.max(prior.iter().zip(&now).map(|(&a,&b)|angle(a,b)).fold(0.,f64::max));
                    }
                }
                before=Some((t,now));
            }
            assert!(max_pos<chain_len*0.01,"{clip} {side}: {max_pos} m");
            assert!(max_angle<1.0,"{clip} {side}: {max_angle} degrees");
            assert!(max_step<20.0,"{clip} {side}: {max_step} degrees in 1/60 s");
        }
    }
}

#[test]
fn final_facing_measures_copy_not_the_source_and_leaves_position_gate_alone() {
    let mut r = recipe(json!([{"id":"h","op":"hold","limb":"arm_L","to":"bone:bar","turn":true,"end":2}]), json!({
        "from":"rest","loop":false,"ground":false,"tracks":{
            "bone:bar.rotation":[[0,0,10,0],[0.3,0,10,0],[1,0,40,0],[2,0,10,0]]
        }
    }));
    r["limbs"][0]["articulation"] = json!({"each":{"type":"fixed"}});
    r["motion"]["clips"]["early"] = json!({"copy":"grip","timing":[[0,0],[0.3,0.3]],"loop":false});
    r["motion"]["clips"]["back"] = json!({"copy":"grip","speed":-2,"loop":false});
    r["motion"]["clips"]["mirror"] = json!({"copy":"grip","mirror":true,"loop":false});
    r["motion"]["include"] = json!(["grip","early","back","mirror"]);
    let relative = |c:&Clip,t:f64| {
        let h=c.at(if c.name=="mirror"{"arm_end_R"}else{"arm_end_L"},t).1;
        let b=c.at("bar",t).1;
        h.map(|a| b.map(|x| dot(a,x)))
    };
    let source=build_as(r.clone(),"grip").unwrap();
    let reference=relative(&source,0.);
    for (name,duration,worst) in [("grip",2.,30.),("early",0.3,0.),("back",1.,30.),("mirror",2.,30.)] {
        let c=build_as(r.clone(),name).unwrap();
        let reference=if name=="mirror" {
            std::array::from_fn(|i|std::array::from_fn(|j|reference[i][j]*if (i==0)!=(j==0){-1.0}else{1.0}))
        }else{reference};
        let h=&c.row[0];
        let report=h["finalTurnErrorDegrees"].as_f64().unwrap();
        let time=h["finalTurnWorstAt"].as_f64().unwrap();
        let exported = |t| {
            let now=relative(&c,t);
            let trace=(0..3).flat_map(|i|(0..3).map(move|j|(i,j))).map(|(i,j)|reference[i][j]*now[i][j]).sum::<f64>();
            ((trace-1.)/2.).clamp(-1.,1.).acos().to_degrees()
        };
        assert!((exported(time)-report).abs()<0.01 && (report-worst).abs()<0.01, "{name}: {h}, export {}",exported(time));
        assert!((0.0..=duration).contains(&time));
        assert_eq!(h["facingReached"],name=="early","{h}");
        // independently sample the whole finished clip at keys and midpoints,
        // including the deliberately cropped good span. No inherited source maximum.
        let halves = if name=="early" { 18 } else { 120 };
        let measured = (0..=halves).map(|i|exported(duration*i as f64/halves as f64)).fold(0.0,f64::max);
        assert!((measured-report).abs()<0.01 && (measured-worst).abs()<0.01,"{name}: {h}, export {measured}");
        if name!="early" { assert!((time-duration/2.).abs()<0.0001,"{name}: {h}"); }
        assert!(h.get("bakedTurnErrorDegrees").is_none(),"{h}");
        // Position alone still defines reached and has its own amount/time.
        assert_eq!(h["reached"],h["maxErrorOfLength"].as_f64().unwrap() <= 0.01,"{h}");
    }
}

fn tight_turn_recipe(turn:[f64;3])->Value {
    let mut r:Value=serde_json::from_str(include_str!("fixtures/bodies/walker.json")).unwrap();
    let rest=[0.127251564246059,0.052739738138370776,0.12438184555869385];
    r["expectations"]=json!({});
    r["skeleton"]=json!({"joints":[{"id":"guide","parent":"root","at":[rest[0],rest[1]-0.028337446972727776,rest[2]],
        "constraint":{"type":"free","forward":[0,0,1],"up":[0,1,0],"translation":[[-1,1],[-1,1],[-1,1]]}}]});
    let limb=r["limbs"].as_array_mut().unwrap().iter_mut().find(|l|l["uid"]=="fore").unwrap();
    for (name, limit) in limb["articulation"].as_object_mut().unwrap() {
        let cone=limit["cone"].as_f64().unwrap().min(70.);
        limit["cone"]=json!(if name=="last"{15.}else{cone});
        limit["twist"]=json!([-5,5]);
    }
    r["motion"]=json!({"include":["grip"],"clips":{"grip":{"from":"rest","length":2,"loop":false,"ground":false,
        "tracks":{"bone:guide.translation":[[0,0,0,0],[0.5,0.05,0.18,0.10],[1,-0.04,0.25,0.16],[1.5,0.03,0.14,0.2],[2,0,0,0]],
            "bone:guide.rotation":[[0.,0.,0.,0.],[1.,turn[0],turn[1],turn[2]],[2.,0.,0.,0.]],"bone:pelvis.rotation":[[0,0,0,0],[1,0,6,0],[2,0,0,0]]},
        "ops":[{"id":"h","op":"hold","limb":"fore_L","to":"bone:guide","at":rest,"start":0,"end":2,"turn":true}]}}});
    r
}

#[test]
fn tight_turn_hold_chooses_a_coherent_legal_span() {
    let c=build(tight_turn_recipe([0.,20.,0.])).unwrap();
    let names=["chest","fore_upper_L","fore_lower_L","fore_pastern_L","fore_paw_L"];
    let angle=|a:[V3;3],b:[V3;3]|((a.iter().zip(b).map(|(&a,b)|dot(norm(a),norm(b))).sum::<f64>()-1.)*0.5).clamp(-1.,1.).acos().to_degrees();
    let relative=|a:[V3;3],p:[V3;3]|a.map(|axis|p.map(|v|dot(norm(axis),norm(v))));
    let initial=relative(c.at("fore_paw_L",0.).1,c.at("guide",0.).1);
    let initial_point=sub(c.at("fore_paw_L",0.).0,c.at("guide",0.).0);
    let mut previous:Option<Vec<[V3;3]>>=None;
    let(mut max_point,mut max_angle,mut max_step)=(0f64,0f64,0f64);
    for k in 0..=120 {
        let t=k as f64/60.;
        let (guide,basis)=c.at("guide",t);
        let (paw,paw_basis)=c.at("fore_paw_L",t);
        max_point=max_point.max(len(sub(sub(paw,guide),initial_point)));
        max_angle=max_angle.max(angle(initial,relative(paw_basis,basis)));
        if k%2==0 {
            let now=names.windows(2).map(|n|relative(c.at(n[1],t).1,c.at(n[0],t).1)).collect::<Vec<_>>();
            if let Some(old)=&previous {max_step=max_step.max(old.iter().zip(&now).map(|(&a,&b)|angle(a,b)).fold(0.,f64::max));}
            previous=Some(now);
        }
    }
    assert!(max_point<0.0005,"position miss {max_point} m");
    assert!(max_angle<2.0,"facing miss {max_angle} degrees");
    assert!(max_step<10.0,"local jump {max_step} degrees");
    // The integrated final-playback report must agree with the actual
    // animation, not with the original missed branch.
    let h=&c.row[0];
    let report=h["finalTurnErrorDegrees"].as_f64().unwrap();
    let time=h["finalTurnWorstAt"].as_f64().unwrap();
    let at=angle(initial,relative(c.at("fore_paw_L",time).1,c.at("guide",time).1));
    assert!((report-max_angle).abs()<0.01 && (report-at).abs()<0.01,"reported {report} at {time}, actual {at}, sampled {max_angle}");
}

#[test]
fn tight_facing_retry_preserves_every_held_key_and_avoids_persistent_drift() {
    // These targets deliberately press against tight twist and swing limits.
    // The original point-first solve reaches their keys even when its facing
    // or interpolation is poor. A candidate must not buy facing by drifting.
    for (turn, improve) in [([0.,-40.,0.],true),([20.,0.,0.],false)] {
        let c=build(tight_turn_recipe(turn)).unwrap();
        let joints=["fore_upper_L","fore_lower_L","fore_pastern_L","fore_paw_L"];
        let length:f64 = joints.windows(2).map(|n|len(sub(c.rest(n[1]),c.rest(n[0])))).sum();
        let initial=sub(c.at("fore_paw_L",0.).0,c.at("guide",0.).0);
        let mut peak=0f64;let mut sum=0f64;let mut beyond=0;
        for k in 0..=120 {
            let t=k as f64/60.;
            let point=len(sub(sub(c.at("fore_paw_L",t).0,c.at("guide",t).0),initial));
            if k%2==0 {
                assert!(point<=length*1e-4+1e-6,"turn {turn:?}, key {t}: point miss {point} m");
            }
            peak=peak.max(point);sum+=point;
            beyond+=usize::from(point>0.001);
        }
        assert!(sum/121. < 0.00035 && beyond<=2,"turn {turn:?}: persistent drift avg={} m, count={beyond}",sum/121.);
        if improve {
            assert!(peak<0.001,"recoverable point path still jumps: {peak} m");
            assert!(c.row[0]["finalTurnErrorDegrees"].as_f64().unwrap()<50.,"recovered path should also improve facing: {:?}",c.row[0]);
        }
    }
}

// Measured exported firm intervals; the bracket keys deliberately include
// the keys immediately outside fractional full-strength times.
struct FirmMetrics {
    point: f64, key: f64, mean: f64, over_mm: usize, facing: f64,
    steps: [f64;4], local: Vec<[[V3;3];4]>,
}
fn axis_angle(a:[V3;3],b:[V3;3])->f64 {
    ((a.iter().zip(b).map(|(&a,b)|dot(norm(a),norm(b))).sum::<f64>()-1.)*0.5).clamp(-1.,1.).acos().to_degrees()
}
fn relative_axes(a:[V3;3],p:[V3;3])->[V3;3] {
    a.map(|axis|p.map(|v|dot(norm(axis),norm(v))))
}
fn firm_metrics(c:&Clip,names:[&str;5],guide:&str,firm:[f64;2],bracket:[usize;2])->FirmMetrics {
    let mut m=FirmMetrics{point:0.,key:0.,mean:0.,over_mm:0,facing:0.,steps:[0.;4],local:vec![]};
    let rest=c.glb.joint_transforms(None,0.).unwrap();
    let get=|name:&str|rest.iter().find(|j|j.name==name).unwrap();
    let initial=relative_axes(get(names[4]).basis,get(guide).basis);
    let delta=sub(get(names[4]).position,get(guide).position);
    let offset=get(guide).basis.map(|v|dot(delta,norm(v)));
    let mut samples=0;
    for k in 0..=120 {
        let t=k as f64/60.;
        let joints=c.glb.joint_transforms(Some(&c.name),t).unwrap();
        let get=|name:&str|joints.iter().find(|j|j.name==name).unwrap();
        let hand=get(names[4]);let target=get(guide);
        let wanted=add(target.position,(0..3).fold([0.;3],|p,j|add(p,scale(norm(target.basis[j]),offset[j]))));
        let off=len(sub(hand.position,wanted));
        if t>=firm[0]-1e-9 && t<=firm[1]+1e-9 {
            m.point=m.point.max(off);m.mean+=off;m.over_mm+=usize::from(off>0.001);
            m.facing=m.facing.max(axis_angle(initial,relative_axes(hand.basis,target.basis)));samples+=1;
        }
        if k%2==0 {
            let f=k/2;
            if (bracket[0]..=bracket[1]).contains(&f) {m.key=m.key.max(off);}
            m.local.push(std::array::from_fn(|j|relative_axes(get(names[j+1]).basis,get(names[j]).basis)));
        }
    }
    m.mean/=samples as f64;
    // Entering and leaving the unchanged partial neighbors count too.
    for f in bracket[0].saturating_sub(1)..(bracket[1]+1).min(60) {
        for j in 0..4 {m.steps[j]=m.steps[j].max(axis_angle(m.local[f][j],m.local[f+1][j]));}
    }
    m
}
fn check_firm(m:&FirmMetrics,point:f64,facing:f64,mean:f64,key:f64,caps:[f64;4]) {
    assert!(m.point<point && m.facing<facing && m.mean<mean && m.key<key && m.over_mm==0,
        "point {} facing {} mean {} key {} >1mm {}",m.point,m.facing,m.mean,m.key,m.over_mm);
    for (&step,cap) in m.steps.iter().zip(caps) {
        assert!(step<=cap+0.01,"local adjacent step {step} exceeds {cap}: {:?}",m.steps);
    }
}

// A differently proportioned articulated body. Its target is generated by
// exact FK of four legal Z rotations at the thirty-Hz bake keys, with rest
// poses outside the island. The hold solver receives only the guide tracks.
fn biped_firm_recipe()->Value {
    biped_hold_recipe(false,[-65.,65.,65.,-15.])
}
fn biped_hold_recipe(looped:bool,peak:[f64;4])->Value {
    let stations=[[0.76,0.,0.15,0.13],[0.98,0.,0.16,0.115],[1.22,0.01,0.22,0.145],
        [1.37,0.01,0.13,0.1],[1.48,0.01,0.125,0.12],[1.66,0.01,0.09,0.085]];
    let spine:Vec<Value>=stations.iter().enumerate().map(|(i,s)|json!({"id":format!("s{i}"),"y":s[0],"z":s[1],"w":s[2],"h":s[3]})).collect();
    let mut r=json!({"format":"globberator.recipe","version":1,"name":"firm_biped",
      "clay":{"voxel":0.012,"smoothing":3,"weightFalloff":0.035},"spine":spine,
      "rig":{"spine":[{"name":"pelvis","station":"s0"},{"name":"belly","station":"s1"},{"name":"chest","station":"s2"},{"name":"head","station":"s5"}],"constraints":{}},
      "body":{"part":"spine_body","params":{"caps":"taper","samples":48,"blend":0.055}},"parts":[],
      "limbs":[{"uid":"arm","role":"arm","generator":"chain","mirror":true,"mount":{"bind":["s2","s3",0.5],"theta":10,"depth":0.65,"frame":"world"},
        "segments":[[0.26488427785767804,-0.14084146883576726,0.0],[0.23482775902471875,-0.1524989298042076,0.04],[0.10392304845413262,-0.06000000000000001,0.01]],
        "radii":[0.095,0.07,0.047,0.038],"rootBlend":0.06},
      {"uid":"leg","role":"arm","generator":"chain","mirror":true,"mount":{"bind":["s0","s1",0.08],"theta":-28,"depth":0.7,"frame":"world"},
        "segments":[[0.025,-0.34,0.04],[0.,-0.31,-0.055],[0.,-0.055,0.09]],"radii":[0.125,0.083,0.052,0.043],"rootBlend":0.065}]});
    for side in ["L","R"] {
        for k in 0..3 {
            let arm=format!("arm_{k}_{side}");
            r["rig"]["constraints"][arm]=if side=="L" {json!({"type":"swing","axis":[1,0,0],"up":[0,1,0],"cone":70,"twist":[-5,5]})}
                else {json!({"type":"free","forward":[0,0,1],"up":[0,1,0]})};
            r["rig"]["constraints"][format!("leg_{k}_{side}")]=json!({"type":"free","forward":[0,0,1],"up":[0,1,0]});
        }
        r["rig"]["constraints"][format!("arm_end_{side}")]=json!({"type":"swing","axis":[if side=="L"{1}else{-1},0,0],"up":[0,1,0],"cone":15,"twist":[-5,5]});
    }
    // Assembled rest pivots and pre-floor helper construction position.
    let pivots=[[0.09290436655901665,1.2265416795990685,0.002833339967755303],
        [0.3778776397388187,1.1234821159278383,-0.0038267361467293273],
        [0.6127053987635375,0.9709831861236307,0.036173263853270674],
        [0.71662844721767,0.9109831861236306,0.046173263853270675]];
    let rest=pivots[3];
    let helper=|side:&str,sign:f64|json!({"id":format!("guide_{side}"),"parent":"root","at":[sign*rest[0],rest[1]+0.03066891059279442,rest[2]],
        "constraint":{"type":"free","forward":[0,0,1],"up":[0,1,0],"translation":[[-2,2],[-2,2],[-2,2]]}});
    r["skeleton"]=json!({"joints":[helper("L",1.),helper("R",-1.)]});
    let (mut path,mut turn)=(vec![],vec![]);
    for i in 0..=60 {
        let t=i as f64/30.;let u=if looped{t/2.}else{((t-0.3)/1.4).clamp(0.,1.)};
        let f=(std::f64::consts::PI*u).sin().powi(2);
        let local=peak.map(|a|a*f);
        let mut p=pivots[0];let mut q=0f64;
        for j in 0..4 {
            if j>0 {p=add(p,quat_rotate(quat_axis_angle([0.,0.,1.],q.to_radians()),sub(pivots[j],pivots[j-1])));}
            q+=local[j];
        }
        let d=sub(p,rest);path.push([t,d[0],d[1],d[2]]);turn.push([t,0.,0.,q]);
    }
    r["motion"]=json!({"include":["grip"],"clips":{"grip":{"from":"rest","length":2,"loop":looped,"ground":false,
        "tracks":{"bone:guide_L.translation":path,"bone:guide_L.rotation":turn},
        "ops":[{"id":"h","op":"hold","limb":"arm_L","to":"bone:guide_L","at":rest,"start":0,"end":2,"turn":true}]}}});
    if !looped {r["motion"]["clips"]["grip"]["ops"][0]["ramp"]=json!(0.3);}
    r
}

/// Convert exported local basis columns to a proper quaternion, then
/// compare incoming and outgoing *vectors* in the same parent axes.
fn local_quat(a:[V3;3])->Quat {
    quat_normalize(gb_motion::pose::quat_from_mat([0,1,2].map(|k|[a[0][k],a[1][k],a[2][k]])))
}
fn local_step(a:Quat,b:Quat)->V3 {
    let q=quat_normalize(quat_mul(b,quat_conj(a)));
    let q=if q[3]<0.{q.map(|x|-x)}else{q};
    let v=[q[0],q[1],q[2]];let n=len(v);
    if n<1e-12{[0.;3]}else{scale(v,2.*n.atan2(q[3])/n*30.*180./std::f64::consts::PI)}
}
fn check_loop_seam(m:&FirmMetrics,caps:[f64;4]) {
    for (j,cap) in caps.into_iter().enumerate(){
        let (a,b,c,d)=(local_quat(m.local[59][j]),local_quat(m.local[60][j]),local_quat(m.local[0][j]),local_quat(m.local[1][j]));
        assert!(axis_angle(m.local[60][j],m.local[0][j])<0.00001,"joint {j} does not close");
        let jump=len(sub(local_step(c,d),local_step(a,b)));
        assert!(jump<=cap+0.02,"joint {j} seam velocity change {jump} exceeds {cap} deg/s");
    }
}
fn check_tight_keys(m:&FirmMetrics,axes:[V3;4]) {
    use gb_rig::joint_limits::Limit;
    for pose in &m.local{
        for (j,&a) in pose.iter().enumerate(){
            let lim=Limit::Swing{axis:axes[j],cone:if j==3{15f64.to_radians()}else{70f64.to_radians()},
                twist:[-5f64.to_radians(),5f64.to_radians()]};
            assert!(lim.past(local_quat(a))<=1e-5,"joint {j} outside declared limit");
        }
    }
}
/// Read exact sampler payloads independent of accessor indices or clip names.
fn sampler_bits(c:&Clip)->Vec<(String,Vec<u64>,Vec<u64>)>{
    let g=&c.glb.glb;
    let a=g.json["animations"].as_array().unwrap().iter().find(|a|a["name"]==c.name).unwrap();
    let read=|v:&Value|g.read(v.as_u64().unwrap() as usize).unwrap().0.into_iter().map(f64::to_bits).collect();
    a["channels"].as_array().unwrap().iter().map(|c|{
        let node=&g.json["nodes"][c["target"]["node"].as_u64().unwrap()as usize]["name"];
        let s=&a["samplers"][c["sampler"].as_u64().unwrap()as usize];
        (format!("{}:{}",node,c["target"]["path"]),read(&s["input"]),read(&s["output"]))
    }).collect()
}

#[test]
fn whole_loop_turn_hold_repairs_legal_target_without_new_seam_jump() {
    let mut r=biped_hold_recipe(true,[-65.,65.,65.,-15.]);
    // A known-incompatible loop: its authored grip slides to a different
    // endpoint. Preserve main's measured failure, not an artificial repair.
    let mut open=r["motion"]["clips"]["grip"].clone();
    let p:V3=serde_json::from_value(open["ops"][0]["at"].clone()).unwrap();
    open["ops"][0]["at"]=json!([[0.,p[0],p[1],p[2]],[2.,p[0]+0.1,p[1],p[2]]]);
    r["motion"]["clips"]["open"]=open;
    // A perfectly good static grip is equivalent whether or not facing is
    // requested. The exported sampler payload must remain exactly equal.
    let good=biped_hold_recipe(true,[0.;4])["motion"]["clips"]["grip"].clone();
    let mut plain=good.clone();plain["ops"][0]["turn"]=json!(false);
    r["motion"]["clips"]["good"]=good;r["motion"]["clips"]["plain"]=plain;
    let names=["grip","open","good","plain"];
    r["motion"]["include"]=json!(names);
    let clips=build_named(r,&names).unwrap();
    let chain=["chest","arm_0_L","arm_1_L","arm_2_L","arm_end_L"];
    let m=firm_metrics(&clips[0],chain,"guide_L",[0.,2.],[0,60]);
    // Main: 28.784 mm, 91.292°, 2449°/s. The guide was made by legal FK.
    check_firm(&m,0.001,20.,0.0001,0.00005,[20.97,17.60,81.64,3.80]);
    assert!(m.steps.iter().copied().fold(0.,f64::max)<15.,"large swivel jump remains");
    check_loop_seam(&m,[8.30,10.17,0.96,7.42]);
    check_tight_keys(&m,[[1.,0.,0.];4]);
    assert!((clips[0].row[0]["finalTurnErrorDegrees"].as_f64().unwrap()-m.facing).abs()<0.02);
    assert_eq!(clips[0].row[0]["reached"],true);
    let open=&clips[1].row[0];
    assert_eq!(open["reached"],false);
    assert_eq!(open["code"],"motion.holdOutOfReach");
    assert!(open["reason"].as_str().unwrap().contains("does not end where it began"));
    assert!((open["maxError"].as_f64().unwrap()-0.1).abs()<1e-6);
    assert!((open["finalTurnErrorDegrees"].as_f64().unwrap()-85.26607).abs()<0.05,"{open}");
    assert_eq!(clips[2].row[0]["reached"],true);
    assert_eq!(clips[2].row[0]["facingReached"],true);
    assert_eq!(sampler_bits(&clips[2]),sampler_bits(&clips[3]),"already exact grip changed sampler bytes");
}

#[test]
fn whole_loop_turn_hold_preserves_travel_on_a_different_rig() {
    let mut r=tight_turn_recipe([0.,40.,0.]);
    // These are the assembled foreleg pivots. Generate the guide from a
    // periodic, explicitly legal four-X-axis FK path, not a preset pose.
    let pivots=[[0.11725156424605898,0.7127397381383708,0.16438184555869384],
        [0.127251564246059,0.4727397381383708,0.044381845558693844],
        [0.127251564246059,0.22273973813837078,0.09438184555869385],
        [0.127251564246059,0.05273973813837077,0.12438184555869385]];
    let (mut path,mut turn)=(vec![],vec![]);
    for i in 0..=60{
        let t=i as f64/30.;
        let f=(std::f64::consts::PI*(i%60)as f64/30.).sin();
        let local=[-65.*f,65.*f,65.*f,-15.*f];
        let (mut p,mut q)=(pivots[0],0f64);
        for j in 0..4 {
            if j>0{p=add(p,quat_rotate(quat_axis_angle([1.,0.,0.],q.to_radians()),sub(pivots[j],pivots[j-1])));}
            q+=local[j];
        }
        let d=sub(p,pivots[3]);path.push([t,d[0],d[1],d[2]]);turn.push([t,q,0.,0.]);
    }
    let clip=&mut r["motion"]["clips"]["grip"];
    clip["loop"]=json!(true);
    clip["rootMotion"]=json!([[0.,0.,0.,0.,0.],[2.,0.,0.,0.16,0.]]);
    clip["tracks"]=json!({"bone:guide.translation":path,"bone:guide.rotation":turn});
    let c=build(r).unwrap();
    let m=firm_metrics(&c,["chest","fore_upper_L","fore_lower_L","fore_pastern_L","fore_paw_L"],"guide",[0.,2.],[0,60]);
    // Main: 14.633 mm, 66.061°, 2346°/s. Authored travel is independent.
    check_firm(&m,0.0005,10.5,0.0001,0.00004,[22.04,8.79,78.21,7.16]);
    assert!(m.steps.iter().copied().fold(0.,f64::max)<12.,"large swivel jump remains");
    check_loop_seam(&m,[14.28,18.84,7.29,12.77]);
    check_tight_keys(&m,[[0.,-1.,0.],[0.,-1.,0.],[0.,-1.,0.],[0.,0.,1.]]);
    let root=c.at("root",0.).0;
    for k in 0..=120 {
        let t=k as f64/60.;
        assert!(len(sub(sub(c.at("root",t).0,root),[0.,0.,0.16*c.scale*t/2.]))<1e-6,"authored travel at {t}");
    }
    assert_eq!(c.row[0]["reached"],true);
    assert!((c.row[0]["finalTurnErrorDegrees"].as_f64().unwrap()-m.facing).abs()<0.02);
}


/// Compare the combined export to the same authored clips with one hold
/// at a time. Include the exact baked keys, their midpoints and the free
/// interval, not just the solver report.
fn separated_hold_control(mut r: Value, windows: &[[f64;2]], ramp: f64,
    phase: bool, tip: &str, guide: &str, first_caps: Option<[f64;2]>) {
    let original=r["motion"]["clips"]["grip"].clone();
    let mut holds=vec![];
    for (i,[a,b]) in windows.iter().copied().enumerate() {
        let mut op=original["ops"][0].clone();
        op["id"]=json!(format!("h{i}"));op["start"]=json!(a);
        op["end"]=json!(b);op["ramp"]=json!(ramp);holds.push(op);
    }
    let mut names=vec!["many".to_owned(),"free".to_owned()];
    for i in 0..holds.len(){names.push(format!("alone_{i}"));}
    let mut many=original.clone();many["ops"]=json!(holds);
    let mut free=original.clone();free["ops"]=json!([]);
    r["motion"]["clips"]=json!({"many":many,"free":free});
    for (i,op) in holds.iter().enumerate() {
        let mut c=original.clone();c["ops"]=json!([op]);
        r["motion"]["clips"][&names[i+2]]=c;
    }
    r["motion"]["include"]=json!(names);
    let refs=names.iter().map(String::as_str).collect::<Vec<_>>();
    let c=build_named(r,&refs).unwrap();
    let g=&c[0].glb.glb;
    let a=g.json["animations"].as_array().unwrap().iter().find(|a|a["name"]=="many").unwrap();
    let keys=a["samplers"].as_array().unwrap().iter().map(|s|g.read(s["input"].as_u64().unwrap()as usize).unwrap().0)
        .max_by_key(Vec::len).unwrap();
    let duration=*keys.last().unwrap();
    let clock=if phase{duration}else{1.};
    let all_times=keys.iter().copied().chain(keys.windows(2).map(|w|(w[0]+w[1])*0.5)).collect::<Vec<_>>();
    for t in all_times.iter().copied() {
        let active=windows.iter().position(|&[a,b]|a*clock<t+1e-7 && t<b*clock+1e-7);
        // At a shared endpoint, both zero-strength ramps give the same pose.
        let other=&c[active.map_or(1,|j|j+2)];
        let a=c[0].glb.joint_transforms(Some("many"),t).unwrap();
        let b=other.glb.joint_transforms(Some(&other.name),t).unwrap();
        for (a,b) in a.iter().zip(&b) {
            assert_eq!(a.name,b.name);
            assert!(len(sub(a.position,b.position))<1e-6 && axis_angle(a.basis,b.basis)<0.0001,
                "combined hold differs from {} at {t}: {}",other.name,a.name);
        }
    }
    assert_eq!(c[0].row.len(),holds.len());
    for (i,[a,b]) in windows.iter().copied().enumerate(){
        assert_eq!(c[0].row[i],c[i+2].row[0],"hold report mismatch");
        if phase {assert_eq!(c[0].row[i]["phase"],true);}
        let anchor=keys.iter().copied().min_by(|x,y|(x-a*clock).abs().total_cmp(&(y-a*clock).abs())).unwrap();
        let initial=relative_axes(c[1].at(tip,anchor).1,c[1].at(guide,anchor).1);
        let rest=c[0].glb.joint_transforms(None,0.).unwrap();
        let get=|n:&str|rest.iter().find(|j|j.name==n).unwrap();
        let delta=sub(get(tip).position,get(guide).position);
        let offset=get(guide).basis.map(|v|dot(delta,norm(v)));
        let mut max_point=0f64;let mut max_angle=0f64;
        for t in all_times.iter().copied().filter(|&t|t>=(a+ramp)*clock-1e-7&&t<=(b-ramp)*clock+1e-7) {
            let (p,q)=c[0].at(tip,t);let (g,axes)=c[0].at(guide,t);
            let wanted=add(g,(0..3).fold([0.;3],|p,j|add(p,scale(norm(axes[j]),offset[j]))));
            max_point=max_point.max(len(sub(p,wanted)));
            max_angle=max_angle.max(axis_angle(initial,relative_axes(q,axes)));
        }
        if i==0 {if let Some([point,face])=first_caps {
            assert!(max_point<point&&max_angle<face,"first hold error {max_point}m, {max_angle}deg");
        }}
    }
}

#[test]
fn independent_arm_holds_keep_each_firm_repair() {
    let r=biped_hold_recipe(true,[-65.,65.,65.,-15.]);
    separated_hold_control(r.clone(),&[[0.1,0.9],[1.1,1.9]],0.1,false,
        "arm_end_L","guide_L",Some([0.0005,8.]));
    separated_hold_control(r,&[[0.1,0.55],[0.75,1.25],[1.45,1.9]],0.1,false,
        "arm_end_L","guide_L",None);
}

#[test]
fn independent_foot_holds_keep_each_firm_repair() {
    let mut r=tight_turn_recipe([0.,40.,0.]);
    r["motion"]["clips"]["grip"]["loop"]=json!(true);
    separated_hold_control(r.clone(),&[[0.1,0.9],[1.1,1.9]],0.1,false,
        "fore_paw_L","guide",Some([0.00025,5.]));
    separated_hold_control(r.clone(),&[[0.1,1.],[1.,1.9]],0.1,false,
        "fore_paw_L","guide",None);
    // The former phase-based support underlay is now an explicitly displaced
    // two-second loop. Preserve the same helper track and firm windows in seconds.
    let clip=&mut r["motion"]["clips"]["grip"];
    clip["rootMotion"]=json!([[0,0,0,0,0],[2,0,0,0.14,0]]);
    separated_hold_control(r,&[[0.1,0.9],[1.1,1.9]],0.1,false,
        "fore_paw_L","guide",None);
}

#[test]
fn ramped_firm_biped_repairs_between_keys_and_respects_mirrored_copy() {
    let mut r=biped_firm_recipe();
    r["motion"]["clips"]["mirror"]=json!({"copy":"grip","mirror":true});
    let c=build(r.clone()).unwrap();
    let m=firm_metrics(&c,["chest","arm_0_L","arm_1_L","arm_2_L","arm_end_L"],"guide_L",[0.3,1.7],[9,51]);
    check_firm(&m,0.001,25.,0.0002,0.00005,[19.429,11.323,80.513,4.787]);
    // Current bounded repair leaves a real facing residual; the report
    // must describe playback, not silently claim full orientation success.
    assert!((c.row[0]["finalTurnErrorDegrees"].as_f64().unwrap()-m.facing).abs()<0.02);
    let identity=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]];
    for f in (0..9).chain(52..=60) {
        for basis in m.local[f] {assert!(axis_angle(basis,identity)<0.00001,"biped partial rest changed at {f}");}
    }
    let mirrored=build_as(r.clone(),"mirror").unwrap();
    let mm=firm_metrics(&mirrored,["chest","arm_0_R","arm_1_R","arm_2_R","arm_end_R"],"guide_R",[0.3,1.7],[9,51]);
    check_firm(&mm,0.001,25.,0.0002,0.00005,[19.429,11.323,80.513,4.787]);
    assert!((mm.point-m.point).abs()<1e-5 && (mm.facing-m.facing).abs()<0.02,"mirror must follow repaired source");
    r["motion"]["clips"]["grip"]["ops"][0]["ramp"]=json!(1.);
    let partial=build(r).unwrap();
    assert_eq!(partial.row[0]["partial"],true);
    assert_eq!(partial.row[0]["reached"],Value::Null);
    assert_eq!(partial.row[0]["facingReached"],Value::Null);
    assert!(partial.row[0].get("finalTurnErrorDegrees").is_none());
    // A partial grip is still intentional eased motion, not a failed full grip.
    assert!(len(sub(partial.at("arm_end_L",0.5).0,partial.at("guide_L",0.5).0))>0.01);
}

#[test]
fn ramped_firm_walker_keeps_position_facing_and_adjacent_step_caps() {
    let mut r=tight_turn_recipe([0.,40.,0.]);
    r["motion"]["clips"]["grip"]["ops"][0]["ramp"]=json!(0.3);
    let c=build(r).unwrap();
    let m=firm_metrics(&c,["chest","fore_upper_L","fore_lower_L","fore_pastern_L","fore_paw_L"],"guide",[0.3,1.7],[9,51]);
    check_firm(&m,0.0008,1.,0.0001,0.00004,[16.141,9.550,39.400,9.130]);
    assert!((c.row[0]["finalTurnErrorDegrees"].as_f64().unwrap()-m.facing).abs()<0.02);
    // Fixed numerical checkpoints from the previous exported partial keys,
    // not full-strength target errors on those intentionally eased poses.
    let identity=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]];
    for (f,expected) in [(2,[0.339,0.536,0.200,0.402]),(5,[6.957,11.343,4.058,8.589]),
        (8,[17.960,40.318,11.755,11.222]),(52,[7.585,33.034,13.092,12.973]),
        (55,[4.089,9.297,3.371,8.715]),(59,[0.015,0.032,0.012,0.028])] {
        for j in 0..4 {assert!((axis_angle(m.local[f][j],identity)-expected[j]).abs()<0.02,"partial key {f} joint {j}");}
    }
}

// Four independent authored foot-guide paths with 60% stance, 40% swing
// and explicit root travel. Only selected guides turn/reach during their
// firm island; no support schedule, stock gait or geometry changes.
fn walking_firm_recipe(hard:usize)->Value {
    let mut r=tight_turn_recipe([0.,40.,0.]);
    let mut helpers=vec![];let mut ops=vec![];let mut tracks=serde_json::Map::new();
    if hard==4 {
        let limbs=r["limbs"].as_array_mut().unwrap();
        let limit=limbs.iter().find(|l|l["uid"]=="fore").unwrap()["articulation"].clone();
        limbs.iter_mut().find(|l|l["uid"]=="hind").unwrap()["articulation"]=limit;
    }
    for (i,(key,phase,rest)) in [
        ("hind_L",0.,[0.12207952490664147,0.05993931258045454,-0.9225]),
        ("fore_L",0.25,[0.127251564246059,0.05273973813837077,0.12438184555869385]),
        ("hind_R",0.5,[-0.12207952490664147,0.05993931258045454,-0.9225]),
        ("fore_R",0.75,[-0.127251564246059,0.05273973813837077,0.12438184555869385])].into_iter().enumerate() {
        let guide=format!("footguide_{key}");
        helpers.push(json!({"id":guide,"parent":"root","at":[rest[0],rest[1]-0.028337446972727776,rest[2]],
            "constraint":{"type":"free","forward":[0,0,1],"up":[0,1,0],"translation":[[-1,1],[-1,1],[-1,1]]}}));
        let selected=hard==4 || (hard==1 && i==1);
        let sign=if key.ends_with("_L"){1.}else{-1.};
        let (mut path,mut rotation)=(vec![],vec![]);
        for f in 0..=60 {
            let p=(f as f64/60.+phase).rem_euclid(1.);
            let (mut y,mut z)=if p<=0.6 {(0.,0.048-0.16*p)}else{
                let s=(p-0.6)/0.4;(0.055*(std::f64::consts::PI*s).sin().powi(2),-0.048+0.096*s)
            };
            let t=f as f64/30.;
            let u=((t-0.3)/1.4).clamp(0.,1.);
            let a=if selected{(std::f64::consts::PI*u).sin().powi(2)}else{0.};
            y+=0.15*a;z+=0.08*a;path.push([t,sign*0.06*a,y,z]);rotation.push([t,0.,sign*40.*a,0.]);
        }
        tracks.insert(format!("bone:{guide}.translation"),json!(path));
        if selected {tracks.insert(format!("bone:{guide}.rotation"),json!(rotation));}
        let mut op=json!({"id":format!("h_{key}"),"op":"hold","limb":key,"to":format!("bone:{guide}"),"at":rest,"start":0,"end":2,"turn":true});
        if selected{op["ramp"]=json!(0.25);}
        ops.push(op);
    }
    r["skeleton"]=json!({"joints":helpers});
    r["motion"]=json!({"include":["grip"],"clips":{"grip":{"from":"rest","length":2,"loop":true,"ground":false,
        "rootMotion":[[0,0,0,0,0],[2,0,0,0.16,0]],"tracks":tracks,"ops":ops}}});
    r
}
fn walking_names(key:&str)->[String;5] {
    let (limb,side)=key.split_once('_').unwrap();
    [if limb=="fore"{"chest".into()}else{"pelvis".into()},format!("{limb}_upper_{side}"),
        format!("{limb}_lower_{side}"),format!("{limb}_pastern_{side}"),format!("{limb}_paw_{side}")]
}

#[test]
fn four_hard_held_feet_keep_root_and_partial_pose_and_repair_legal_islands() {
    let c=build(walking_firm_recipe(4)).unwrap();
    let one=build(walking_firm_recipe(1)).unwrap();
    for (key,caps,point,facing,mean) in [
      ("fore_R",[35.272,50.544,63.157,14.484],0.0008,3.5,0.0001),
      ("hind_L",[18.546,6.652,21.996,7.166],0.0005,10.5,0.0001),
      ("hind_R",[23.116,13.627,28.294,5.164],0.0005,12.,0.0001)] {
        let names=walking_names(key);
        let m=firm_metrics(&c,names.each_ref().map(String::as_str),&format!("footguide_{key}"),[0.25,1.75],[7,53]);
        check_firm(&m,point,facing,mean,0.00005,caps);
    }
    let names=walking_names("fore_L");
    let m=firm_metrics(&one,names.each_ref().map(String::as_str),"footguide_fore_L",[0.25,1.75],[7,53]);
    let other=firm_metrics(&c,names.each_ref().map(String::as_str),"footguide_fore_L",[0.25,1.75],[7,53]);
    // This harder hold retains the original measured miss rather than
    // buying a closer facing with a displaced point or a new swivel jump.
    assert!((m.point-0.009440).abs()<0.00003 && (m.facing-42.812).abs()<0.05 && (m.mean-0.0001794).abs()<0.000002,
        "fallback point {} facing {} mean {}",m.point,m.facing,m.mean);
    assert_eq!(m.over_mm,2);
    assert!(m.key<0.00004);
    assert!((m.steps[2]-65.3265).abs()<0.05);
    // Other independent difficult holds do not change that fallback track.
    for (a,b) in m.local.iter().zip(&other.local) {
        for j in 0..4 {assert!(axis_angle(a[j],b[j])<0.00001);}
    }
    // Physical local closure without erasing independently authored travel.
    for clip in [&c,&one] {
        let root0=clip.at("root",0.).0;
        for f in 0..=120 {
            let t=f as f64/60.;let root=clip.at("root",t).0;
            assert!(len(sub(sub(root,root0),[0.,0.,0.16*clip.scale*t/2.]))<1e-6,"authored travel at {t}");
        }
        for key in ["fore_L","fore_R","hind_L","hind_R"] {
            let names=walking_names(key);
            for j in 0..4 {
                let a=relative_axes(clip.at(&names[j+1],0.).1,clip.at(&names[j],0.).1);
                let b=relative_axes(clip.at(&names[j+1],2.).1,clip.at(&names[j],2.).1);
                assert!(axis_angle(a,b)<0.00001,"{key} local seam");
            }
        }
    }
}

#[test]
fn direct_scene_holds_follow_finite_perch_in_export() {
    let mut r=recipe(json!([]),json!({"loop":false,"ground":false}));
    r["scale"]=json!({"metersPerUnit":0.5});
    let rest=build(r.clone()).unwrap();
    let left=rest.rest("arm_end_L");
    let right=rest.rest("arm_end_R");
    let middle=scale(add(left,right),0.5);
    let radius=0.01;
    let origin=add(middle,[0.,-radius,0.]);
    let c=&mut r["motion"]["clips"]["grip"];
    c["tracks"]=json!({});
    c["rootMotion"]=json!([[0,0,0,0,0],[1,0.12,0.025,0.4,30],[2,0.22,0.04,0.8,60]]);
    // Follow the authored world journey, with independent small relative
    // motion so a hold still has work to do. Root displacement is tens of
    // centimetres, far beyond the measured tolerance.
    let journey_recipe=Recipe::from_value(r.clone()).unwrap();
    let journey_asset=gb_rig::assemble(&journey_recipe,&Default::default()).unwrap();
    let journey=gb_motion::bake::build_clips(&journey_asset,&journey_recipe,None).unwrap();
    let keys:Vec<Value>=(0..=60).map(|i|{
        let t=i as f64/30.;
        let (q,p)=gb_motion::loose::authored_root_at(&journey[0],t).unwrap();
        let front=quat_rotate(q,[0.,0.,1.]);
        let yaw=front[0].atan2(front[2]).to_degrees();
        let bump=(std::f64::consts::PI*t/2.).sin();
        let position=add(scale(p,0.5),quat_rotate(q,add(origin,[0.005*bump,0.005*bump,0.005*bump])));
        json!({"time":t,"position":position,"rotation":[0,yaw+2.*bump,-90.+2.*bump]})
    }).collect();
    let pose=json!({"shape":{"type":"cylinder","radius":radius,"height":1.},"keys":keys});
    let c=&mut r["motion"]["clips"]["grip"];
    c["scene"]=json!({"objects":{"perch":pose},"probes":[
        {"joint":"arm_end_L","object":"perch","face":"side","point":[std::f64::consts::PI,left[0]-middle[0]],"start":0.4,"end":1.6},
        {"joint":"arm_end_R","object":"perch","face":"side","point":[std::f64::consts::PI,right[0]-middle[0]],"start":0.4,"end":1.6}
    ]});
    c["ops"]=json!([
        {"id":"left","op":"hold","limb":"arm_L","to":"scene:perch","at":{"face":"side","point":[std::f64::consts::PI,left[0]-middle[0]]},"start":0.2,"end":1.8,"ramp":0.2,"turn":true},
        {"id":"right","op":"hold","limb":"arm_R","to":"scene:perch","at":{"face":"side","point":[std::f64::consts::PI,right[0]-middle[0]]},"start":0.2,"end":1.8,"ramp":0.2,"turn":true}]);
    let scene=gb_motion::environment::Environment::all(&Recipe::from_value(r.clone()).unwrap()).unwrap();
    let perch=&scene["grip"].objects["perch"];
    let parsed=Recipe::from_value(r.clone()).unwrap();
    let asset=gb_rig::assemble(&parsed,&Default::default()).unwrap();
    let raw=gb_motion::bake::build_clips(&asset,&parsed,None).unwrap();
    let local_clip=&raw[0];
    let result=build(r.clone()).unwrap();
    assert_eq!(result.glb.glb.json["meshes"].as_array().unwrap().len(),3);
    assert!(!result.glb.glb.json.to_string().contains("perch"),"scene leaked into GLB");
    assert_eq!(result.glb.glb.json["nodes"].as_array().unwrap().len(),rest.glb.glb.json["nodes"].as_array().unwrap().len());
    for (hand, initial,row) in [("arm_end_L",left,&result.row[0]),("arm_end_R",right,&result.row[1])] {
        let (p,_,_)=perch.shape.surface("side",[std::f64::consts::PI,initial[0]-middle[0]]).unwrap();
        let mut max_gap=0f64;
        let mut omitted_travel_gap=0f64;
        for f in 24..=96 {
            let t=f as f64/60.;
            let (q,v)=perch.pose(t);
            let target=add(v,quat_rotate(q,p));
            let (mat,positions)=gb_motion::skinning::pose_at(&asset,Some(local_clip),t);
            let index=asset.bone_index[hand];
            let (rq,rt)=gb_motion::loose::authored_root_at(local_clip,t).unwrap();
            let baked=scale(add(quat_rotate(rq,positions[index]),rt),0.5);
            let (actual,basis)=result.at(hand,t);
            assert!(len(sub(baked,actual))<1e-6,"root applied twice or omitted");
            for axis in 0..3 {
                let local=mat[index][axis*3..axis*3+3].try_into().unwrap();
                assert!(len(sub(quat_rotate(rq,local),basis[axis]))<1e-5);
            }
            assert!(len(sub(positions[index],scale(quat_rotate(quat_conj(rq),sub(target,scale(rt,0.5))),2.)))<0.006);
            let gap=len(sub(actual,target));
            omitted_travel_gap=omitted_travel_gap.max(len(sub(scale(positions[index],0.5),target)));
            max_gap=max_gap.max(gap);
        }
        eprintln!("{hand}: max gap {max_gap}m, omit-travel red gap {omitted_travel_gap}m, report {row}");
        assert!(omitted_travel_gap>0.1,"travel omitted could pass");
        assert!(max_gap<0.003,"{hand}: {max_gap} {row}");
        assert_eq!(row["reached"],true,"{row}");
        assert!(row["finalTurnErrorDegrees"].as_f64().unwrap()<1.,"{row}");
        assert!((row["maxError"].as_f64().unwrap()*0.5-max_gap).abs()<0.0003,"{row}");
    }
    let audit=gb_tools::environment::audit(&result.glb,&parsed,"grip").unwrap();
    assert_eq!(audit["ground"],false);
    let summary=gb_tools::environment::summary(&audit);
    assert_eq!(summary["rows"].as_array().unwrap().len(),3);
    for probe in summary["probes"].as_array().unwrap(){
        eprintln!("actual exported probe {probe}");
        assert!(probe["worstNormalGapMetres"].as_f64().unwrap().abs()<0.003);
        assert!(probe["maxStepSlipMetres"].as_f64().unwrap()<0.003);
    }
    // Actual GLB red control: remove travel but keep the moving finite
    // object and the same authored holds. It must miss, not silently pass.
    let mut no_travel=r.clone();
    no_travel["motion"]["clips"]["grip"].as_object_mut().unwrap().shift_remove("rootMotion");
    let red=build(no_travel).unwrap();
    let (p,_,_)=perch.shape.surface("side",[std::f64::consts::PI,left[0]-middle[0]]).unwrap();
    let t=1.6;
    let (q,v)=perch.pose(t);
    let red_gap=len(sub(red.at("arm_end_L",t).0,add(v,quat_rotate(q,p))));
    eprintln!("no-travel actual GLB red gap {red_gap}m, report {}",red.row[0]);
    assert!(red_gap>0.05 && red.row[0]["reached"]==false,"removed travel did not cause a substantial miss");
    let mut invalid=r.clone();
    invalid["motion"]["clips"]["grip"]["ops"][0]["to"]=json!("scene:wrong");
    let err=build(invalid).err().unwrap();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str(),d.received.clone()),("motion.sceneUnknownTarget","/motion/clips/grip/ops/0/to",Some(json!("scene:wrong"))));
    assert!(d.allowed["enum"].as_array().unwrap().contains(&json!("scene:perch")));
    r["motion"]["clips"]["grip"]["ops"][0]["at"]["point"]=json!([0,100]);
    assert!(build(r).is_err());
}

#[test]
fn direct_scene_hold_static_tilt_and_ground_range() {
    let mut r=recipe(json!([]),json!({"loop":false,"ground":[[0.,1.]]}));
    r["scale"]=json!({"metersPerUnit":0.5});
    let rest=build(r.clone()).unwrap();
    let hand=rest.rest("arm_end_L");
    let q=quat_axis_angle([1.,0.,0.],10f64.to_radians());
    let origin=sub(hand,quat_rotate(q,[0.,0.02,0.]));
    let c=&mut r["motion"]["clips"]["grip"];
    c["tracks"]=json!({});
    c["rootMotion"]=json!([[0,0,0,0,0],[1,0,0,0.005,0],[2,0,-0.01,0.012,0]]);
    c["scene"]=json!({"objects":{
        "slope":{"shape":{"type":"box","size":[0.1,0.04,0.1]},"keys":[{"time":0,"position":origin,"rotation":[10,0,0]}]},
        "step":{"shape":{"type":"box","size":[0.1,0.04,0.1]},"keys":[{"time":0,"position":[0.,-0.08,0.2]}]}
    }});
    c["ops"]=json!([{"op":"hold","limb":"arm_L","to":"scene:slope",
        "at":{"face":"+y","point":[0,0]},"end":2,"turn":true}]);
    let result=build(r.clone()).unwrap();
    assert_eq!(result.row[0]["reached"],true,"{}",result.row[0]);
    let mut gap=0f64;
    for i in 0..=120 {gap=gap.max(len(sub(result.at("arm_end_L",i as f64/60.).0,hand)));}
    assert!(gap<0.003,"static slope max gap {gap}");
    eprintln!("static slope max gap {gap}m");
    let audit=gb_tools::environment::audit(&result.glb,&Recipe::from_value(r.clone()).unwrap(),"grip").unwrap();
    assert_eq!(audit["ground"],json!([[0.,1.]]));
    assert_eq!(gb_tools::environment::summary(&audit)["rows"].as_array().unwrap().len(),6);
    assert!(result.at("root",2.).0[1]<0.);

    // A common rigid world translation/yaw of the subject and scene
    // leaves the solved local grip invariant once the new journey arrives.
    let mut invariant=r.clone();
    invariant["motion"]["clips"]["grip"]["ground"]=json!(false);
    invariant["motion"]["clips"]["grip"].as_object_mut().unwrap().shift_remove("rootMotion");
    invariant["motion"]["clips"]["grip"]["ops"][0]["start"]=json!(0.5);
    invariant["motion"]["clips"]["grip"]["ops"][0]["end"]=json!(1.5);
    invariant["motion"]["clips"]["grip"]["ops"][0]["ramp"]=json!(0.1);
    let local=build(invariant.clone()).unwrap();
    let yaw=35.;
    let q=quat_axis_angle([0.,1.,0.],35f64.to_radians());
    let delta=[0.08,-0.04,0.1];
    let d=scale(delta,2.);
    invariant["motion"]["clips"]["grip"]["rootMotion"]=json!([[0,0,0,0,0],[0.25,d[0],d[1],d[2],yaw],[2,d[0],d[1],d[2],yaw]]);
    invariant["motion"]["clips"]["grip"]["scene"]["objects"]["slope"]["keys"][0]=json!({
        "time":0,"position":add(quat_rotate(q,origin),delta),"rotation":[10,yaw,0]});
    let global=build(invariant).unwrap();
    let mut invariance=0f64;
    for i in 36..=84 {
        let t=i as f64/60.;
        let (p,b)=local.at("arm_end_L",t);
        let (w,bb)=global.at("arm_end_L",t);
        invariance=invariance.max(len(sub(w,add(quat_rotate(q,p),delta))));
        assert!((0..3).all(|axis|len(sub(bb[axis],quat_rotate(q,b[axis])))<1e-4));
    }
    assert!(invariance<1e-5,"common world-frame gap {invariance}");
    eprintln!("common translate+yaw actual GLB max gap {invariance}m");
    // A later authored correction must not inherit the earlier solver's
    // successful result: measure the final exported pose independently.
    let mut corrected=r.clone();
    corrected["motion"]["corrections"]=json!([{"id":"move-after-solve","clip":"grip",
        "bones":{"arm_0_L":[[0,0,0,0],[1,0,8,0],[2,0,0,0]]}}]);
    let final_pose=build(corrected).unwrap();
    let final_gap=(0..=120).map(|i|len(sub(final_pose.at("arm_end_L",i as f64/60.).0,hand))).fold(0.,f64::max);
    eprintln!("corrected scene hold final gap {final_gap}m, {}",final_pose.row[0]);
    assert!(final_gap>0.003);
    assert_eq!(final_pose.row[0]["reached"],false);
    assert!((final_pose.row[0]["maxError"].as_f64().unwrap()*0.5-final_gap).abs()<1e-5);
    for spec in [
        json!({"copy":"grip"}),
        json!({"copy":"grip","mirror":true}),
        json!({"copy":"grip","speed":2}),
        json!({"blend":["grip","other"],"weight":0.5}),
    ] {
        let mut bad=r.clone();
        let path=if spec.get("copy").is_some() {"/motion/clips/later/copy"} else {"/motion/clips/later/blend/0"};
        bad["motion"]["clips"]["later"]=spec;
        let err=gb_motion::environment::Environment::all(&Recipe::from_value(bad).unwrap()).unwrap_err();
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().expect("typed scene source reuse refusal");
        assert_eq!((d.code,d.path.as_str(),d.id.as_str()),("motion.sceneSourceReuse",path,"later"));
        assert_eq!(d.received,Some(json!("grip")));assert!(!d.allowed["enum"].as_array().unwrap().contains(&json!("grip")));
    }
}

#[test]
fn direct_scene_hold_leg_defaults_to_actual_sole_on_step() {
    let mut r=bodies::walker("step_sole");
    r["scale"]=json!({"metersPerUnit":0.5});
    r["limbs"].as_array_mut().unwrap().truncate(1);
    r["motion"]=json!({"include":["grip"],"clips":{"grip":{"from":"rest","length":1.,"loop":false,"ground":false,"tracks":{}}}});
    let rest=build(r.clone()).unwrap();
    let sole=rest.rest("socket_fore_L");
    let end=rest.rest("fore_paw_L");
    let height=0.08;
    assert!(end[1]-sole[1]>0.02,"fixture needs physical sole below end joint");
    let c=&mut r["motion"]["clips"]["grip"];
    // Raise the body only halfway; an actual foot still needs to bend up
    // onto the step, rather than merely being carried to the top.
    let raise=height*0.5/rest.scale;
    c["rootMotion"]=json!([[0,0,0,0,0],[0.25,0,raise,0,0],[1,0,raise,0,0]]);
    c["scene"]=json!({"objects":{"step":{"shape":{"type":"box","size":[0.10,height,0.16]},
        "keys":[{"time":0,"position":[sole[0],height/2.,sole[2]]}]}}});
    c["ops"]=json!([{"op":"hold","limb":"fore_L","to":"scene:step","at":{"face":"+y","point":[0,0]},
        "start":0.4,"end":1,"turn":true}]);
    let lowest=|c:&Clip| (24..=60).flat_map(|f|{
        let posed=c.glb.scene(0,Some("grip"),f as f64/60.,false).unwrap();
        posed.meshes.into_iter().flat_map(|m|m.positions.chunks_exact(3).filter(|p|
            (p[0] as f64-sole[0]).abs()<0.05 && (p[2] as f64-sole[2]).abs()<0.08)
            .map(|p|p[1] as f64).collect::<Vec<_>>()).collect::<Vec<_>>()
    }).fold(f64::INFINITY,f64::min);
    let held=build(r.clone()).unwrap();
    let low=lowest(&held);
    eprintln!("no-point step sole: lowest skin {low}m, top {height}m, report {}",held.row[0]);
    assert!((low-height).abs()<0.003,"physical skin missed scene top: {low} vs {height}");
    assert_eq!(held.row[0]["reached"],true);
    // The explicit end-pivot point reproduces the old default, which
    // falsely reports reaching while the actual exported foot sinks.
    r["motion"]["clips"]["grip"]["ops"][0]["point"]=json!(scale(end,2.));
    let old=build(r).unwrap();
    let sunk=lowest(&old);
    eprintln!("explicit end-joint red control: lowest skin {sunk}m, sunk {}m, report {}",height-sunk,old.row[0]);
    assert!(height-sunk>0.02,"red control did not sink");
    assert_eq!(old.row[0]["reached"],true);
}


#[test]
fn scene_sole_aligns_both_feet_to_finite_slope() {
    let mut r=bodies::walker("slope_sole");
    r["scale"]=json!({"metersPerUnit":0.5});
    r["limbs"].as_array_mut().unwrap().truncate(1);
    r["motion"]=json!({"include":["grip"],"clips":{"grip":{"from":"rest","length":1.,"loop":false,"ground":false,"tracks":{}}}});
    let rest=build(r.clone()).unwrap();
    let q=quat_axis_angle([1.,0.,0.],15f64.to_radians());
    let normal=quat_rotate(q,[0.,1.,0.]);
    let mut objects=serde_json::Map::new(); let mut ops=vec![];
    for side in ["L","R"] {
        let sole=rest.rest(&format!("socket_fore_{side}"));
        let pos=sub(sole,quat_rotate(q,[0.,0.04,0.]));
        let id=format!("slope{side}");
        objects.insert(id.clone(),json!({"shape":{"type":"box","size":[0.1,0.08,0.16]},"keys":[{"time":0,"position":pos,"rotation":[15,0,0]}]}));
        ops.push(json!({"op":"hold","limb":format!("fore_{side}"),"to":format!("scene:{id}"),"at":{"face":"+y","point":[0,0]},"end":1}));
    }
    r["motion"]["clips"]["grip"]["scene"]=json!({"objects":objects});
    r["motion"]["clips"]["grip"]["ops"]=json!(ops);
    let actual=build(r.clone()).unwrap();
    for (i,side) in ["L","R"].into_iter().enumerate() {
        let sole=rest.rest(&format!("socket_fore_{side}"));
        let (_,basis)=actual.at(&format!("fore_paw_{side}"),0.5);
        eprintln!("{side}: basis {basis:?}, normal {normal:?}, report {}",actual.row[i]);
        assert!(dot(basis[1],normal)>0.999, "sole angle");
        assert_eq!(actual.row[i]["reached"],true);
        assert_eq!(actual.row[i]["facingReached"],true);
        for lod in 0..3 {
            let pose=actual.glb.scene(lod,Some("grip"),0.5,false).unwrap();
            let low=pose.meshes.iter().flat_map(|m|m.positions.chunks_exact(3)).filter_map(|p|{
                let p=sub([p[0] as f64,p[1] as f64,p[2] as f64],sole);
                let local=quat_rotate(quat_conj(q),p);
                (local[0].abs()<0.05&&local[2].abs()<0.08).then_some(local[1])
            }).fold(f64::INFINITY,f64::min);
            eprintln!("{side} LOD{lod}: lowest signed sole gap {low}m");
            assert!(low.abs()<0.0015);
        }
    }
    // Explicit sole is identical to the default; explicit true/false
    // or a custom grip point retains the authored orientation instead.
    for mode in ["sole","true","false","point"] {
        let mut explicit=r.clone();
        for (i,op) in explicit["motion"]["clips"]["grip"]["ops"].as_array_mut().unwrap().iter_mut().enumerate(){
            match mode {
                "sole"=>op["turn"]=json!("sole"),
                "true"=>op["turn"]=json!(true),
                "false"=>op["turn"]=json!(false),
                _=>op["point"]=json!(scale(rest.rest(&format!("socket_fore_{}",["L","R"][i])),1./rest.scale)),
            }
        }
        let result=build(explicit).unwrap();
        for side in ["L","R"] {
            let aligned=dot(result.at(&format!("fore_paw_{side}"),0.5).1[1],normal);
            eprintln!("mode {mode}, side {side}, normal dot {aligned}");
            if mode=="sole" {assert!(aligned>0.999);}
            else {assert!(aligned<0.99,"explicit {mode} must not flatten");}
        }
    }
}
