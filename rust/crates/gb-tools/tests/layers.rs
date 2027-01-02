//! `layer`: pieces that lie over one another, read back from the exported file.
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

struct Built { glb: GlbAsset, report: Value }

fn build(r: Value) -> anyhow::Result<Built> {
    let opts = gb_tools::BuildOptions { texture: 256, ao_rays: 4, ..Default::default() };
    let b = gb_tools::build_asset(&Recipe::from_value(r)?, &opts)?;
    Ok(Built { glb: GlbAsset::load(&b.glb)?, report: b.report })
}

fn trunk() -> (Value, impl Fn(f64) -> Value) {
    let mut r = gb_tools::ops::new_recipe("layered", "blank").unwrap();
    let base = r["spine"][0].clone();
    r["spine"] = (0..6).map(|k| { let mut s = base.clone(); s["id"] = json!(format!("s{k}")); s["z"] = json!(-0.5 + 0.2 * k as f64); s }).collect();
    r["rig"]["spine"] = ["pelvis", "back1", "back2", "back3", "chest"].iter().enumerate().map(|(k, n)| json!({"name": n, "station": format!("s{k}")})).collect();
    r["clay"]["voxel"] = json!(0.02);
    (r, |t: f64| json!(["s0", "s5", t]))
}

/// A pair of arms, each with a fan of blades a driver closes, and a shorter
/// row lying on it.
fn fan(tracks: Value) -> Value {
    let (mut r, bind) = trunk();
    r["limbs"] = json!([{"uid": "arm", "generator": "chain", "role": "arm", "mirror": true, "mount": {"bind": bind(0.7), "theta": 20},
        "segments": [[0.3, 0, 0], [0.3, 0, 0]], "radii": [0.045, 0.035, 0.03]}]);
    let row = |uid: &str, long: f64, layer: Value| json!({"uid": uid, "part": "prims", "onLimb": "arm", "at": 0.3, "theta": 180, "orient": "native", "layer": layer,
        "params": {"joint": true, "pitch": 90, "shapes": [{"type": "plate", "length": long, "width": 0.09, "cup": -30, "thickness": 0.003}]}, "row": {"count": 7, "to": {"at": 0.95}}});
    r["parts"] = json!([row("blade", 0.35, json!({"next": "over"})), row("cover", 0.15, json!({"next": "over", "over": "blade"}))]);
    // Fan blades and covers close about their mirrored Y hinge. The
    // layer operation also deliberately lifts the overlapping plates along
    // their changing surface normals; allow a bounded local displacement.
    for uid in ["blade","cover"] { for i in 1..=7 { for side in ["L","R"] {
        let turn=50.0*(i-1) as f64/6.0;
        let (min,max)=if side=="L" {(0.0,turn)} else {(-turn,0.0)};
        r["rig"]["constraints"][format!("{uid}_{i}_{side}")]=json!({
            "type":"hinge","axis":[0,1,0],"min":min,"max":max,
            "translation":[[-0.15,0.15],[-0.15,0.15],[-0.15,0.15]]});
    }}}
    let close = json!({"first": [[0, 0, 0, 0], [1, 0, 0, 0]], "last": [[0, 0, 0, 0], [1, 0, 50, 0]]});
    r["motion"] = json!({"include": ["act"], "drivers": {"close": {"pair": true, "moves": {"row:blade.rotation": close, "row:cover.rotation": close}}},
        "clips": {"act": {"length": 2, "loop": true, "tracks": tracks}}});
    r
}

/// Overlapping scales down a back that arches both ways.
fn scales(params: Value, layer: Value) -> Value {
    let (mut r, bind) = trunk();
    let mut p = json!({"shapes": [{"type": "plate", "length": 0.17, "width": 0.12, "thickness": 0.006, "cup": -25}]});
    for (k, v) in params.as_object().unwrap() { p[k] = v.clone(); }
    r["parts"] = json!([{"uid": "scale", "part": "prims", "orient": "flush", "mount": {"bind": bind(0.2), "theta": 90}, "inset": 0.005, "params": p,
        "row": {"count": 8, "to": {"mount": {"bind": bind(0.85)}}}}]);
    if !layer.is_null() { r["parts"][0]["layer"] = layer; }
    // The three back stations arch by the explicitly requested ±14°.
    for k in 1..4 {
        r["rig"]["constraints"][format!("back{k}")]=json!({"type":"hinge","axis":[1,0,0],"min":-14,"max":14});
    }
    // Only independently jointed overlapping scales open about their
    // geometric transverse axes. The layer operation caps opening at 45°.
    if params["joint"]==true && !r["parts"][0]["layer"].is_null() {
        for k in 1..=8 {
            r["rig"]["constraints"][format!("scale_{k}")]=json!({
                "type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":45,"twist":[-45,45]});
        }
    }
    let bend: serde_json::Map<String, Value> = (1..4).map(|k| (format!("bone:back{k}.rotation"), json!([[0, 0, 0, 0], [0.5, -14, 0, 0], [1.5, 14, 0, 0], [2, 0, 0, 0]]))).collect();
    r["motion"] = json!({"include": ["act"], "clips": {"act": {"length": 2, "loop": true, "tracks": bend}}});
    r
}

type Tris = Vec<[V3; 3]>;

/// Where a segment goes through a triangle, how deep into it from its nearer end.
fn through(a: V3, b: V3, t: &[V3; 3]) -> f64 {
    let n = norm(cross(sub(t[1], t[0]), sub(t[2], t[0])));
    let (p, q) = (dot(sub(a, t[0]), n), dot(sub(b, t[0]), n));
    if p * q >= 0.0 { return 0.0; }
    let x = lerp3(a, b, p / (p - q));
    let inside = (0..3).all(|k| dot(cross(sub(t[(k + 1) % 3], t[k]), sub(x, t[k])), n) > 0.0);
    if inside { p.abs().min(q.abs()) } else { 0.0 }
}

impl Built {
    /// The triangles that follow `bone` alone, as posed.
    fn piece(&self, bone: &str, lod: usize, t: f64) -> Tris {
        let j = &self.glb.glb.json;
        let node = &j["nodes"][self.glb.mesh_nodes()[lod].0];
        let joints = j["skins"][node["skin"].as_u64().unwrap() as usize]["joints"].as_array().unwrap();
        let slot = joints.iter().position(|n| j["nodes"][n.as_u64().unwrap() as usize]["name"] == bone).unwrap() as f64;
        let attr = &j["meshes"][node["mesh"].as_u64().unwrap() as usize]["primitives"][0]["attributes"];
        let read = |n: &str| self.glb.glb.read(attr[n].as_u64().unwrap() as usize).unwrap().0;
        let (js, ws) = (read("JOINTS_0"), read("WEIGHTS_0"));
        let m = self.glb.scene(lod, Some("act"), t, false).unwrap().meshes.remove(0);
        let own = |i: u32| (0..4).any(|k| js[4 * i as usize + k] == slot && ws[4 * i as usize + k] > 0.99);
        let p = |i: u32| [0, 1, 2].map(|k| m.positions[3 * i as usize + k] as f64);
        m.indices.chunks_exact(3).filter(|t| t.iter().all(|&i| own(i))).map(|t| [p(t[0]), p(t[1]), p(t[2])]).collect()
    }
    /// The deepest any of these pieces cuts another, over a clip.
    fn cut(&self, names: &[String], lod: usize) -> f64 {
        let mut most = 0f64;
        for i in 0..=8 {
            let at: Vec<Tris> = names.iter().map(|n| self.piece(n, lod, 0.25 * i as f64)).collect();
            assert!(at.iter().all(|t| !t.is_empty()));
            for a in 0..at.len() { for b in 0..at.len() { if a != b {
                for t in &at[a] { for (p, q) in [(0, 1), (1, 2), (2, 0)] { for u in &at[b] { most = most.max(through(t[p], t[q], u)); } } }
            } } }
        }
        most
    }
    fn root(&self, bone: &str, t: f64) -> V3 { self.glb.joint_transforms(Some("act"), t).unwrap().into_iter().find(|j| j.name == bone).unwrap().position }
    fn clip(&self) -> &Value { self.report["clips"].as_array().unwrap().iter().find(|c| c["name"] == "act").unwrap() }
}

fn names(uid: &str, n: usize, side: &str) -> Vec<String> { (1..=n).map(|k| format!("{uid}_{k}{side}")).collect() }

const SWEEP: &str = "driver:close";

#[test]
fn a_fan_and_the_row_on_it_stay_in_order_open_half_closed_and_closed() {
    let tracks = json!({SWEEP: [[0, 0], [1, 1], [2, 0]]});
    let b = build(fan(tracks.clone())).unwrap();
    let mut loose = fan(tracks);
    for p in loose["parts"].as_array_mut().unwrap() { p.as_object_mut().unwrap().remove("layer"); }
    let loose = build(loose).unwrap();
    for side in ["_L", "_R"] {
        let all: Vec<String> = [names("blade", 7, side), names("cover", 7, side)].concat();
        for lod in 0..3 {
            let (kept, before) = (b.cut(&all, lod), loose.cut(&all, lod));
            assert!(kept < 0.003 && before > 0.005, "{side} LOD{lod}: {kept} deep, {before} without layers");
        }
        let l = &b.report["layers"][format!("blade{side}")];
        assert!(l["tilt"].as_f64().unwrap() > 3.0 && l["restLift"].as_f64().unwrap() < 0.01, "a leaning row does not pile up: {l}");
        assert_eq!(b.report["layers"][format!("cover{side}")]["cutting"], 0);
    }
    assert!(b.report["layers"].as_object().unwrap().values().all(|l| l["cutting"].as_u64().unwrap_or(0)==0), "{}", b.report["layers"]);
}

#[test]
fn room_is_made_smoothly_and_the_loop_closes() {
    let b = build(fan(json!({SWEEP: [[0, 0], [1, 1], [2, 0]]}))).unwrap();
    // The bone's place on the arm, which only lifting changes.
    let off = |n: &str, t: f64| { let (a, b) = (b.root(n, t), b.root("arm_0_L", t)); sub(a, b) };
    for n in names("cover", 7, "_L") {
        let steps: Vec<f64> = (0..60).map(|i| len(sub(off(&n, (i + 1) as f64 / 30.0), off(&n, i as f64 / 30.0)))).collect();
        let (most, total) = (steps.iter().copied().fold(0.0, f64::max), steps.iter().sum::<f64>());
        assert!(most < 0.02 && (total < 1e-6 || most < 0.35 * total), "{n} jumps {most} of {total}");
        assert!(len(sub(off(&n, 0.0), off(&n, 2.0))) < 1e-5);
    }
    assert!(b.clip()["layers"]["cover_L"]["lifts"]["by"].as_f64().unwrap() > 0.0);
}

#[test]
fn scales_open_about_their_roots_when_the_back_arches() {
    let b = build(scales(json!({"joint": true, "pitch": 90}), json!({"next": "over"}))).unwrap();
    let loose = build(scales(json!({"joint": true, "pitch": 90}), Value::Null)).unwrap();
    let all = names("scale", 8, "");
    // Its first third is tucked into the body and may touch.
    assert!(loose.cut(&all, 0) > 2.0 * b.cut(&all, 0), "{} {}", loose.cut(&all, 0), b.cut(&all, 0));
    for n in &all { for t in [0.0, 0.5, 1.5] { assert!(len(sub(b.root(n, t), loose.root(n, t))) < 1e-5, "{n} leaves the body"); } }
    let opens = b.clip()["layers"]["scale"]["opens"]["by"].as_f64().unwrap();
    assert!((1.0..25.0).contains(&opens), "{opens}");
    assert_eq!(b.report["layers"]["scale"]["cutting"], json!(0));
    assert!(b.report["layers"].as_object().unwrap().values().all(|l|l["cutting"].as_u64().unwrap_or(0)==0));
}

#[test]
fn over_means_further_out_whichever_way_the_plate_was_laid() {
    // Pitched the other way a plate lies on its face and points forward.
    let b = build(scales(json!({"joint": true, "pitch": -90}), json!({"next": "under"}))).unwrap();
    let flat = build(scales(json!({"joint": true, "pitch": -90}), Value::Null)).unwrap();
    let high = |b: &Built, n: &str| { let t = b.piece(n, 0, 0.0); t.iter().flatten().map(|p| p[1]).sum::<f64>() / (3 * t.len()) as f64 };
    for n in names("scale", 8, "") { assert!(high(&b, &n) > high(&flat, &n) - 1e-4, "{n} sinks into the body"); }
}

#[test]
fn a_scale_without_a_bone_settles_at_rest_and_is_reported_when_it_cuts() {
    let b = build(scales(json!({"pitch": 90}), json!({"next": "over"}))).unwrap();
    let l = &b.report["layers"]["scale"];
    assert!(l["cutting"].as_u64().unwrap() > 0 && l["worst"]["clip"] == "act" && l["worst"]["depth"].as_f64().unwrap() > 0.005, "{l}");
    assert_eq!(b.report["layers"].as_object().unwrap().values().filter(|l|l["cutting"].as_u64().unwrap_or(0)>0).count(),1);
    let mut still = scales(json!({"pitch": 90}), json!({"next": "over"}));
    still["motion"]["clips"]["act"]["tracks"] = json!({});
    assert_eq!(build(still).unwrap().report["layers"]["scale"]["cutting"], 0);
}

/// A tail held on a scale that would open as the back arches: the grip stays,
/// and so does that scale. The others still open.
#[test]
fn a_piece_that_something_holds_stays_put() {
    let mut r = scales(json!({"joint": true, "pitch": 90}), json!({"next": "over"}));
    let free = build(r.clone()).unwrap();
    r["limbs"] = json!([{"uid": "feeler", "generator": "chain", "role": "tentacle", "mirror": false, "mount": {"bind": ["s0", "s5", 0.5], "theta": -90},
        "segments": [[0, -0.1, 0.05], [0, -0.1, -0.05], [0, -0.1, 0]], "radii": [0.02, 0.018, 0.016, 0.012],
        "articulation":{"each":{"type":"swing","axis":[0,-1,0],"up":[0,0,1],"cone":150,"twist":[-180,180]}}}]);
    r["motion"]["clips"]["act"]["ops"] = json!([{"id": "grip", "op": "hold", "limb": "feeler", "to": "bone:scale_5", "end": 2}]);
    let b = build(r).unwrap();
    let hold = &b.clip()["holds"][0];
    assert!(hold["reached"] == true, "{hold}");
    let row = &b.clip()["layers"]["scale"];
    assert_eq!(row["held"], json!(["scale_5"]), "{row}");
    assert!(row["opens"]["by"].as_f64().is_some_and(|x| x > 0.5), "{row} {}", free.clip()["layers"]);
    // On the exported file the grip keeps its place on the scale.
    let grip = |t: f64| {
        let j = b.glb.joint_transforms(Some("act"), t).unwrap();
        let at = |n: &str| j.iter().find(|j| j.name == n).unwrap();
        let (s, g) = (at("scale_5"), at(hold["by"].as_str().unwrap()).position);
        s.basis.map(|x| dot(x, sub(g, s.position)))
    };
    for i in 0..=8 { assert!(len(sub(grip(0.25 * i as f64), grip(0.0))) < 1e-3, "slips at {}", 0.25 * i as f64); }
    assert!(free.clip()["layers"]["scale"].get("held").is_none());
}

/// A cap that rides on a scale and lies over it: when the scale opens, the cap
/// goes along, and needs no more room than it had.
#[test]
fn what_is_mounted_on_a_piece_goes_with_it() {
    let mut r = scales(json!({"joint": true, "pitch": 90}), json!({"next": "over"}));
    r["parts"].as_array_mut().unwrap().push(json!({"uid": "cap", "part": "prims", "mirror": false, "on": "scale_5", "orient": "native", "offset": [0, 0.02, -0.05], "layer": {"over": "scale_5"},
        "params": {"joint": true, "pitch": 90, "shapes": [{"type": "plate", "length": 0.05, "width": 0.05, "thickness": 0.004}]}}));
    let b = build(r).unwrap();
    assert_eq!(b.report["layers"]["cap"]["cutting"], 0, "{}", b.report["layers"]);
    let row = &b.clip()["layers"];
    assert!(row["scale"]["opens"]["by"].as_f64().unwrap() > 0.5, "{row}");
    assert!(row["cap"]["lifts"]["by"].as_f64().unwrap_or(0.0) < 1e-4, "{row}");
}

#[test]
fn plates_that_cross_at_a_right_angle_are_reported() {
    let (mut r, bind) = trunk();
    let plate = |uid: &str, pitch: f64| json!({"uid": uid, "part": "prims", "mirror": false, "orient": "native", "mount": {"bind": bind(0.5), "theta": 90}, "params": {"joint": true, "pitch": pitch, "shapes": [{"type": "plate", "length": 0.3, "width": 0.1, "thickness": 0.004}]}});
    let (low, mut high) = (plate("low", 0.0), plate("high", 0.0));
    high["params"]["shapes"][0]["yaw"] = json!(90);
    high["layer"] = json!({"over": "low"});
    r["parts"] = json!([low, high]);
    let b = build(r).unwrap();
    let l = &b.report["layers"]["high"];
    assert_eq!((&l["cutting"], &l["steep"], &l["worst"]["depth"]), (&json!(1), &json!(1), &Value::Null), "{l}");
    assert_eq!(b.report["layers"].as_object().unwrap().values().filter(|l|l["cutting"].as_u64().unwrap_or(0)>0).count(),1);
}

#[test]
fn a_rename_keeps_the_order() {
    let r = gb_tools::ops::apply_ops(&fan(json!({})), &[json!({"op": "rename", "uid": "blade", "to": "quill"})]).unwrap().0;
    assert_eq!(r["parts"][1]["layer"]["over"], "quill");
}

#[test]
fn the_tilt_can_be_set() {
    let mut r = fan(json!({}));
    r["parts"][0]["layer"] = json!({"next": "over", "tilt": 12});
    assert_eq!(build(r.clone()).unwrap().report["layers"]["blade_L"]["tilt"], json!(12.0));
    r["parts"][0]["layer"]["tilt"] = json!(0);
    let l = build(r).unwrap().report["layers"]["blade_L"].clone();
    assert!(l["tilt"] == 0.0 && l["restLift"].as_f64().unwrap() > 0.01, "flat, it piles up: {l}");
}

#[test]
fn mistakes_are_named() {
    let fails = |layer: Value| { let mut r = fan(json!({})); r["parts"][1]["layer"] = layer; build(r).err().expect("built").downcast::<gb_core::diagnostic::Diagnostic>().unwrap() };
    let d=fails(json!({"next":"above"}));assert_eq!(d.code,"layer.invalid");assert!(d.path.ends_with("/layer/next"));assert_eq!(d.received.as_ref(),Some(&json!("above")));assert_eq!(d.allowed["enum"],json!(["over","under"]));
    let d=fails(json!({"over":"blaed"}));assert!(d.path.ends_with("/layer/over"));assert_eq!(d.received.as_ref(),Some(&json!("blaed")));
    let d=fails(json!({"over":"blade","tilt":10}));assert!(d.path.ends_with("/layer/tilt"));assert_eq!(d.received.as_ref(),Some(&json!(10)));
    let d=fails(json!({"next":"over","gpa":1}));assert!(d.path.ends_with("/layer/gpa"));assert_eq!(d.received.as_ref(),Some(&json!("gpa")));
    let d=fails(json!({}));assert!(d.path.ends_with("/layer"));assert!(d.allowed["anyOf"].is_array());
    // A piece with a part that swings on a hinge has no one place to lie on.
    let mut r = fan(json!({}));
    let plate = json!({"type": "plate", "length": 0.1, "width": 0.05});
    let mut swings = plate.clone();
    swings["hinge"] = json!("flap");
    r["parts"].as_array_mut().unwrap().push(json!({"uid": "lid", "part": "prims", "onLimb": "arm", "at": 0.5, "theta": 0, "orient": "native",
        "params": {"joint": true, "hinges": {"flap": {"pivot": [0, 0.05, 0], "axis": [1, 0, 0], "angle": 30, "role": "fin"}}, "shapes": [plate, swings]}}));
    build(r.clone()).unwrap();
    r["parts"][1]["layer"] = json!({"over": "lid"});
    let e=build(r).err().expect("built");let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"layer.invalid");assert!(d.path.contains("/layer"));assert!(d.received.is_some());
    let mut r = fan(json!({}));
    r["parts"][0]["layer"] = json!({"next": "over", "over": "cover"});
    let e=build(r).err().unwrap();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("layer.cycle","/parts"));assert!(d.received.as_ref().unwrap().as_array().unwrap().len()>=2);
}

// Actual local transform relative to the exported parent, not the moving
// body or a layer report's requested correction.
fn local_piece(b:&Built,name:&str,clip:Option<&str>,t:f64)->(V3,[V3;3]){
    let nodes=b.glb.glb.json["nodes"].as_array().unwrap();
    let i=nodes.iter().position(|n|n["name"]==name).unwrap();
    let p=nodes.iter().position(|n|n["children"].as_array().is_some_and(|c|c.iter().any(|x|x.as_u64()==Some(i as u64)))).unwrap();
    let parent=nodes[p]["name"].as_str().unwrap();
    let j=b.glb.joint_transforms(clip,t).unwrap();
    let at=|name:&str|j.iter().find(|j|j.name==name).unwrap();
    let (x,h)=(at(name),at(parent));
    (h.basis.map(|a|dot(a,sub(x.position,h.position))),x.basis.map(|a|h.basis.map(|v|dot(a,v))))
}
fn turned_from(a:[V3;3],b:[V3;3])->f64{
    ((0..3).map(|k|dot(a[k],b[k])).sum::<f64>()*0.5-0.5).clamp(-1.,1.).acos().to_degrees()
}

#[test]
fn layer_opening_and_lift_respect_actual_local_authority() {
    // A bending back needs its independently mounted scales to open. With
    // no local declaration they are passively carried; clearance remains.
    let mut closed=scales(json!({"joint":true,"pitch":90}),json!({"next":"over"}));
    for k in 1..=8 {
        closed["rig"]["constraints"].as_object_mut().unwrap().remove(&format!("scale_{k}"));
    }
    let b=build(closed.clone()).unwrap();
    let row=&b.clip()["layers"]["scale"];
    assert!(row["openingLimitedDegrees"]["by"].as_f64().unwrap()>1. && row["openingClearanceResidual"]["by"].as_f64().unwrap()>0., "{row}");
    for n in names("scale",8,"") {
        let (p,q)=local_piece(&b,&n,None,0.);
        for t in [0.,0.5,1.,1.5,2.] {
            let (x,y)=local_piece(&b,&n,Some("act"),t);
            assert!(len(sub(x,p))<1e-5 && turned_from(q,y)<0.1,"{n} at {t}");
        }
    }
    // Explicit bounded opening may improve clearance, but cannot quietly
    // turn further than authorized. The cap is intentionally too small.
    for k in 1..=8 {
        closed["rig"]["constraints"][format!("scale_{k}")]=json!({"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":1,"twist":[-1,1]});
    }
    let limited=build(closed).unwrap();
    let row=&limited.clip()["layers"]["scale"];
    assert!(row["opens"]["by"].as_f64().unwrap()>0.1 && row["openingLimitedDegrees"]["by"].as_f64().unwrap()>0., "{row}");
    for n in names("scale",8,"") {
        let (_,q)=local_piece(&limited,&n,None,0.);
        for t in [0.,0.5,1.,1.5,2.] {
            let (_,y)=local_piece(&limited,&n,Some("act"),t);
            assert!(turned_from(q,y)<1.5,"{n} at {t}"); // 1° swing + 1° twist
        }
    }

    // Fan close rotation remains deliberately authorized, but its
    // geometrical clearance lift must not appear out of a zero range.
    let mut r=fan(json!({SWEEP:[[0,0],[1,1],[2,0]]}));
    for n in ["blade","cover"].into_iter().flat_map(|uid|["L","R"].into_iter().flat_map(move |side|names(uid,7,&format!("_{side}")))) {
        r["rig"]["constraints"][n].as_object_mut().unwrap().remove("translation");
    }
    let no=build(r.clone()).unwrap();
    let row=&no.clip()["layers"]["cover_L"];
    assert!(row["liftLimited"]["by"].as_f64().unwrap()>0. && row["liftClearanceResidual"]["by"].as_f64().unwrap()>0., "{row}");
    let names=names("cover",7,"_L");
    for n in &names {
        let (p,_)=local_piece(&no,n,None,0.);
        for t in [0.,0.5,1.,1.5,2.] {
            let (x,_)=local_piece(&no,n,Some("act"),t);
            assert!(len(sub(x,p))<1e-5,"{n} at {t}");
        }
    }
    for n in &names {
        r["rig"]["constraints"][n]["translation"]=json!([[-0.001,0.001],[-0.001,0.001],[-0.001,0.001]]);
    }
    let yes=build(r).unwrap();
    let row=&yes.clip()["layers"]["cover_L"];
    assert!(row["lifts"]["by"].as_f64().unwrap()>0. && row["liftLimited"]["by"].as_f64().unwrap()>0., "{row}");
    let scale=yes.glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    for n in &names {
        let (p,_)=local_piece(&yes,n,None,0.);
        for t in [0.,0.5,1.,1.5,2.] {
            let (x,_)=local_piece(&yes,n,Some("act"),t);
            assert!(sub(x,p).iter().all(|d|d.abs()<=0.001*scale+1e-5),"{n} at {t}: {x:?} {p:?}");
        }
    }
}
