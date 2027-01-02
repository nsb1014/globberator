//! `along` ops: a chain that lies on a drawn path, read back from the exported file.
use gb_core::{math::*, Recipe};
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

const BONES: usize = 9;
const STEP: f64 = 0.12;

/// A body with a boneless tail and a pair of feelers. Nothing here is any one animal.
fn recipe(ops: Value, more: Value) -> Value {
    let mut r = gb_tools::ops::new_recipe("curler", "blank").unwrap();
    let ids: Vec<Value> = r["spine"].as_array().unwrap().iter().map(|s| s["id"].clone()).collect();
    let bind = |t: f64| json!([ids[0], ids[ids.len() - 1], t]);
    r["clay"]["voxel"] = json!(0.025);
    let feeler: Vec<Value> = (0..4).map(|_| json!([0.05, 0.05, 0.08])).collect();
    let tail: Vec<Value> = (0..BONES).map(|_| json!([0, 0, -STEP])).collect();
    // These two pliable chains intentionally conform to arbitrary 3D
    // curves, including a tight curl, rather than an anatomical hinge.
    // Declare the actual authored span frames; the separate reed control
    // below retains its explicit narrow signed hinge limits.
    r["limbs"] = json!([
        {"uid": "tail", "generator": "chain", "role": "tail", "mirror": false, "mount": {"bind": bind(0.05), "theta": 90},
         "segments": tail, "radii": (0..=BONES).map(|i| 0.05 - 0.003 * i as f64).collect::<Vec<_>>(),
         "articulation":{"each":{"type":"free","forward":[0,0,-1],"up":[0,1,0]}}},
        {"uid": "feeler", "generator": "chain", "role": "tail", "mirror": true, "mount": {"bind": bind(0.95), "theta": 60},
         "segments": feeler, "radii": [0.03, 0.03, 0.025, 0.025, 0.02],
         "articulation":{"each":{"type":"free","forward":[0.05,0.05,0.08],"up":[0,1,0]}}}]);
    let mut clip = json!({"length": 2, "loop": true, "ops": ops});
    for (k, v) in more.as_object().unwrap() { clip[k] = v.clone(); }
    r["motion"] = json!({"include": ["go"], "clips": {"go": clip}});
    r
}

struct Clip { glb: GlbAsset, ops: Value, unit: f64 }

fn build(r: Value) -> anyhow::Result<Clip> {
    let opts = gb_tools::BuildOptions { texture: 64, ao_rays: 4, clips: Some(vec!["go".into()]), ..Default::default() };
    let b = gb_tools::pipeline::build_asset(&Recipe::from_value(r)?, &opts)?;
    let ops = b.report["clips"].as_array().unwrap().iter().find(|c| c["name"] == "go").unwrap()["ops"].clone();
    let glb = GlbAsset::load(&b.glb)?;
    let unit = glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap_or(1.0);
    Ok(Clip { glb, ops, unit })
}

impl Clip {
    /// A chain's joints from its first one, in recipe units, as seen from the
    /// body it is on. The body moves about, and a path moves with it.
    fn chain(&self, of: &str, side: &str, t: f64) -> Vec<V3> {
        let j = self.glb.joint_transforms(Some("go"), t).unwrap();
        let p: Vec<V3> = j.iter().filter(|j| j.name.starts_with(of) && j.name.ends_with(side)).map(|j| j.position).collect();
        let first = j.iter().find(|j| j.name.starts_with(of) && j.name.ends_with(side)).unwrap();
        let nodes = self.glb.glb.json["nodes"].as_array().unwrap();
        let id = nodes.iter().position(|n| n["name"] == first.name.as_str()).unwrap();
        let near = nodes.iter().find(|n| n["children"].as_array().is_some_and(|c| c.contains(&json!(id)))).unwrap()["name"].clone();
        let on = j.iter().find(|j| near == j.name.as_str()).unwrap().basis;
        p.iter().map(|q| { let d = sub(*q, p[0]); on.map(|a| dot(d, a) / dot(a, a) / self.unit) }).collect()
    }
}

/// The distance from `p` to a fine line.
fn off(line: &[V3], p: V3) -> f64 {
    line.windows(2).map(|w| { let d = sub(w[1], w[0]); let s = (dot(sub(p, w[0]), d) / dot(d, d)).clamp(0.0, 1.0); len(sub(p, add(w[0], scale(d, s)))) }).fold(f64::MAX, f64::min)
}
fn stretch(p: &[V3]) -> f64 { p.windows(2).map(|w| (len(sub(w[1], w[0])) / STEP - 1.0).abs()).fold(0.0, f64::max) }

#[test]
fn the_joints_land_on_the_path_and_keep_their_lengths() {
    // A quarter turn down and to the side, drawn somewhere else: it is moved to the chain.
    let arc = |t: f64| [5.0 + 0.8 * (1.0 - t.cos()), 1.0 - 0.3 * t, 0.8 * -t.sin()];
    let path: Vec<V3> = (0..9).map(|i| arc(i as f64 * 0.2)).collect();
    let c = build(recipe(json!([{"op": "along", "chain": "tail", "path": path, "blend": "override"}]), json!({}))).unwrap();
    let line: Vec<V3> = (0..=800).map(|i| sub(arc(i as f64 * 0.002), arc(0.0))).collect();
    for t in [0.0, 0.7, 2.0] {
        let p = c.chain("tail", "", t);
        assert!(p.len() >= BONES);
        assert!(stretch(&p) < 1e-3, "{}", stretch(&p));
        for q in &p { assert!(off(&line, *q) < 0.003, "{q:?} is {} off", off(&line, *q)); }
    }
    let row = &c.ops["paths"][0];
    assert!(row["pastPathEnd"] == 0.0 && row["farthestFromPath"].as_f64().unwrap() < 0.01, "{row}");
    assert!(row["sharpestBendDeg"].as_f64().unwrap() < 12.0, "{row}");
}

#[test]
fn a_repeating_path_runs_down_the_chain_and_closes_its_loop() {
    let wave = json!([[0, 0, 0], [0.1, 0, -0.2], [0, 0, -0.4], [-0.1, 0, -0.6], [0, 0, -0.8]]);
    let c = build(recipe(json!([{"op": "along", "chain": "tail", "path": wave, "repeat": true, "cycles": 1, "blend": "override"}]), json!({}))).unwrap();
    let (a, b) = (c.chain("tail", "", 0.0), c.chain("tail", "", 2.0));
    for (p, q) in a.iter().zip(&b) { assert!(len(sub(*p, *q)) < 1e-4, "{p:?} {q:?}"); }
    assert!(c.ops["diagnostics"].as_array().unwrap().is_empty(), "{}", c.ops);
    // The crest at a quarter of a wave is further from the body a little later.
    let crest = |t: f64| { let p = c.chain("tail", "", t); let k = (1..p.len() - 1).filter(|&k| p[k][0] > p[k - 1][0] && p[k][0] >= p[k + 1][0]).min().unwrap(); -p[k][2] };
    assert!(crest(0.5) > crest(0.1) + 0.03, "{} {}", crest(0.1), crest(0.5));
    // The poses between move evenly: no frame jumps.
    let mut last = c.chain("tail", "", 0.0);
    for k in 1..=60 {
        let now = c.chain("tail", "", k as f64 / 30.0);
        for (p, q) in last.iter().zip(&now) { assert!(len(sub(*p, *q)) < 0.05, "frame {k}: {p:?} {q:?}"); }
        last = now;
    }
    let half = build(recipe(json!([{"op": "along", "chain": "tail", "path": wave, "repeat": true, "cycles": 0.5}]), json!({}))).unwrap();
    // Exported looping clips close at the last sample even if the authored
    // traversal isn't a whole number of wave periods. Compare an interior
    // sample, then the actual exported last pose, rather than expecting an
    // unclosed endpoint from a loop.
    let (a,mid,b)=(half.chain("tail","",0.),half.chain("tail","",1.),half.chain("tail","",2.));
    assert_eq!(a.len(),mid.len());
    assert_eq!(a.len(),b.len());
    assert!(a.iter().zip(&mid).any(|(p,q)|len(sub(*p,*q))>1e-3), "half-cycle traversal should move: {a:?} {mid:?}");
    for (p,q) in a.iter().zip(&b) { assert!(len(sub(*p,*q))<1e-4,"loop endpoint: {p:?} {q:?}"); }
}

#[test]
fn keys_change_the_path_and_a_short_path_carries_straight_on() {
    let straight = json!([[0, 0, 0], [0, 0, -0.2], [0, 0, -0.4]]);
    let up = json!([[0, 0, 0], [0, 0.05, -0.2], [0, 0.25, -0.3]]);
    let c = build(recipe(json!([{"op": "along", "chain": "tail", "keys": [[0, straight], [1, up], [2, straight]], "blend": "override"}]), json!({}))).unwrap();
    let (rest, bent) = (c.chain("tail", "", 0.0), c.chain("tail", "", 1.0));
    let tip = *rest.last().unwrap();
    assert!(tip[1].abs() < 1e-3 && (tip[2] + STEP * (rest.len() - 1) as f64).abs() < 1e-3, "{tip:?}");
    assert!(bent.last().unwrap()[1] > 0.4 && stretch(&bent) < 1e-3, "{bent:?}");
    // Halfway there it is half as bent, with no kink from the path itself bunching up.
    let turned = |p: &[V3]| p.windows(3).map(|w| dot(norm(sub(w[1], w[0])), norm(sub(w[2], w[1]))).clamp(-1.0, 1.0).acos()).collect::<Vec<_>>();
    for (half, full) in turned(&c.chain("tail", "", 0.5)).iter().zip(turned(&bent)) { assert!((half - full / 2.0).abs() < 0.02, "{half} {full}"); }
    // Past the end of the path the bones are in one line.
    let n = bent.len();
    let (a, b) = (norm(sub(bent[n - 1], bent[n - 2])), norm(sub(bent[n - 2], bent[n - 3])));
    assert!(dot(a, b) > 0.99999, "{a:?} {b:?}");
    assert!(c.ops["paths"][0]["pastPathEnd"].as_f64().unwrap() > 0.4, "{}", c.ops["paths"]);
}

#[test]
fn a_pair_lies_on_mirrored_paths() {
    let path = json!([[0, 0, 0], [0.15, 0.1, 0.1], [0.2, 0.3, 0.1]]);
    let c = build(recipe(json!([{"op": "along", "chain": "feeler", "path": path, "blend": "override"}]), json!({}))).unwrap();
    assert_eq!(c.ops["paths"].as_array().unwrap().len(), 2);
    let (l, r) = (c.chain("feeler", "_L", 1.0), c.chain("feeler", "_R", 1.0));
    assert!(l.len() > 2 && l.last().unwrap()[0].abs() > 0.05);
    for (p, q) in l.iter().zip(&r) { assert!(len(sub(*p, [-q[0], q[1], q[2]])) < 1e-3, "{p:?} {q:?}"); }
}

#[test]
fn the_distance_from_the_path_covers_what_no_bone_can_follow() {
    // A whole loop inside the first bone, and then nothing.
    let curl: Vec<V3> = (0..=12).map(|i| { let a = i as f64 * std::f64::consts::PI / 6.0; [0.03 * a.sin(), 0.0, -0.05 + 0.05 * a.cos() - 0.004 * a] }).collect();
    let c = build(recipe(json!([{"op": "along", "chain": "tail", "path": curl, "blend": "override"}]), json!({}))).unwrap();
    let row = &c.ops["paths"][0];
    // The bone carries on the way the path ended, across the loop, which hangs 0.1 to one side.
    assert!((0.09..0.12).contains(&row["farthestFromPath"].as_f64().unwrap()), "{row}");
    assert!(row["pastPathEnd"].as_f64().unwrap() > 0.9, "{row}");
}

#[test]
fn a_fast_running_shape_is_measured_all_the_way_through() {
    // Straight, but for one sharp bump. At 48 cycles, 48 even steps all see the same place.
    let bump = |cycles: f64| json!([{"op": "along", "chain": "tail", "repeat": true, "cycles": cycles, "blend": "override",
        "path": [[0, 0, 0], [0, 0, -1.0], [0, 0, -2.0], [0.15, 0, -2.05], [0, 0, -2.1], [0, 0, -3.0]]}]);
    let of = |cycles: f64| { let c = build(recipe(bump(cycles), json!({}))).unwrap(); c.ops["paths"][0].clone() };
    let (slow, fast) = (of(1.0), of(48.0));
    for k in ["sharpestBendDeg", "farthestFromPath"] {
        let (a, b) = (slow[k].as_f64().unwrap(), fast[k].as_f64().unwrap());
        assert!(a > 0.02 && (a - b).abs() < 0.02 * a, "{k}: {slow} {fast}");
    }
}

#[test]
fn authored_joint_limits_are_checked_too() {
    let mut r = recipe(json!([{"op": "along", "chain": ["reed_a", "reed_b", "reed_c", "reed_d"], "blend": "override",
        "path": [[0, 0, 0], [0, 0.1, 0], [0, 0.17, 0.07], [0, 0.17, 0.17], [0, 0.17, 0.4]]}]), json!({}));
    let at = |id: &str, on: &str| json!({"id": id, "parent": on, "at": [0, 0.1, 0], "radius": 0.02});
    let mut b = at("reed_b", "reed_a");
    b["constraint"] = json!({"type": "hinge", "axis": [1, 0, 0], "min": -5, "max": 5});
    let mut c = at("reed_c", "reed_b");
    c["constraint"] = json!({"type": "hinge", "axis": [0, 0, 1], "min": -90, "max": 90});
    let mut a = at("reed_a", "chest");
    let mut d = at("reed_d", "reed_c");
    // Preserve the formerly unconstrained end orientations in this
    // deliberate two-hinge fault. Neither constrained inner joint is widened.
    a["constraint"] = json!({"type":"free","forward":[0,1,0],"up":[0,0,1]});
    d["constraint"] = a["constraint"].clone();
    r["skeleton"] = json!({"joints": [a, b, c, d]});
    // The shared pre-bake path diagnostic still measures both errors,
    // including the off-axis hinge. An invalid declared turn can no longer
    // be rendered/exported as an ordinary accepted clip.
    let recipe = Recipe::from_value(r.clone()).unwrap();
    let asset = gb_rig::assemble(&recipe, &Default::default()).unwrap();
    let rig = gb_motion::anim::AnimRig::from_asset(&asset, &recipe).unwrap();
    let parents:Vec<_> = asset.bones.iter().map(|b| b.parent).collect();
    let spec = &r["motion"]["clips"]["go"];
    let compiled = gb_motion::anim::ops::compile_checked(&rig, &parents, "go", spec, false, 2., true).unwrap().unwrap();
    let report = &compiled.report;
    let clamps = report["clamps"].as_array().unwrap();
    let past = |b: &str| clamps.iter().find(|x| x["bone"] == b).and_then(|x| x["pastLimitDeg"].as_f64());
    assert!(past("reed_b").unwrap() > 20.0 && past("reed_c").unwrap() > 10.0, "{report}");
    assert!(report["paths"][0]["chainLength"].is_number(), "{report}");
    assert_eq!(report["paths"][0]["limitsChecked"], json!(["reed_b", "reed_c"]));
    let look = gb_tools::try_edit::TryArgs { views: vec!["side".into()], clip: Some("go".into()), frames: 1, width: 160, height: 120, ..Default::default() };
    for e in [
        gb_tools::try_edit::Bench::default().draw(None, &r, &look, false).err().expect("invalid path cannot preview an accepted clip"),
        build(r).err().expect("invalid path cannot export an accepted GLB"),
    ] {
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"motion.jointIntent");assert!(d.received.is_some());
    }
}

#[test]
fn mistakes_are_named() {
    let two = json!([[0, 0, 0], [0, 0, -1]]);
    for (op, say) in [
        (json!({"chain": "tail"}), "give a path"),
        (json!({"chain": "tail", "path": [[0, 0, 0]]}), "two or more"),
        (json!({"chain": "tail", "path": [[0, 0, 0], [0, 0, 0]]}), "the same"),
        (json!({"chain": "tail", "path": two, "cycles": 1}), "\"repeat\": true"),
        (json!({"chain": "tail", "path": [[0, 0, 0], [1, 0, 0], [0, 0, 0]], "repeat": true}), "nowhere to go"),
        (json!({"chain": "tail", "path": [[0, 0, 0], [1, 0, 0], [0, 0, -0.0001]], "repeat": true}), "Draw a longer repeat"),
        (json!({"chain": "tail", "keys": [[1, two], [1, two]]}), "go up"),
        (json!({"chain": "bone:chest", "path": two}), "two or more bones"),
    ] {
        let mut op = op;
        op["op"] = json!("along");
        let e=build(recipe(json!([op]),json!({}))).err().unwrap();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();let code=match say{"give a path"=>"motion.alongPathChoice","two or more"=>"motion.alongPathPoints","the same"=>"motion.alongDuplicatePoint","\"repeat\": true"=>"motion.alongCycles","nowhere to go"=>"motion.alongRepeatDisplacement","Draw a longer repeat"=>"motion.alongRepeatBudget","go up"=>"motion.alongKeyOrder",_=>"motion.alongChainLength"};assert_eq!(d.code,code);assert!(d.path.contains("/motion/clips/"));assert!(d.allowed.is_object());
    }
}
