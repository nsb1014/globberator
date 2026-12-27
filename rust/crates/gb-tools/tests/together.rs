//! Tools that answer to each other in one clip: what holds, presses, slides and rests, read
//! from the exported file.
mod common;
use common::{point_triangle, sitter};
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

struct File { glb: GlbAsset, report: Value, scale: f64 }

fn build(r: &Value) -> File {
    let b = gb_tools::build_asset(&Recipe::from_value(r.clone()).unwrap(), &gb_tools::BuildOptions { texture: 64, ao_rays: 4, triangles: vec![14000, 6000, 2500], ..Default::default() }).unwrap();
    assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
    let glb = GlbAsset::load(&b.glb).unwrap();
    let scale = glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    File { glb, report: b.report["clips"].as_array().unwrap().iter().find(|c| c["name"] == "press").unwrap().clone(), scale }
}

impl File {
    fn faces(&self, lod: usize, t: f64) -> Vec<[V3; 3]> {
        let s = self.glb.scene(lod, Some("press"), t, false).unwrap();
        let m = &s.meshes[0];
        let at = |i: u32| { let k = 3 * i as usize; [0, 1, 2].map(|c| m.positions[k + c] as f64 / self.scale) };
        m.indices.chunks_exact(3).map(|f| [at(f[0]), at(f[1]), at(f[2])]).collect()
    }
    fn joint(&self, bone: &str, t: f64) -> V3 { scale(self.glb.joint_positions(Some("press"), t).unwrap().into_iter().find(|j| j.0 == bone).unwrap().1, 1.0 / self.scale) }
    /// How far a bone's own place is from the skin that rests near `there`, at each moment.
    /// Near is told by the faces and not by their corners, which are far apart where triangles are few.
    fn off(&self, lod: usize, bone: &str, there: V3, within: f64) -> Vec<f64> {
        let on: Vec<usize> = self.faces(lod, 0.0).iter().enumerate().filter(|(_, f)| point_triangle(there, f[0], f[1], f[2]) < within).map(|f| f.0).collect();
        assert!(!on.is_empty());
        (0..=40).map(|i| { let t = i as f64 / 20.0; let (p, f) = (self.joint(bone, t), self.faces(lod, t)); on.iter().map(|&i| point_triangle(p, f[i][0], f[i][1], f[i][2])).fold(f64::INFINITY, f64::min) }).collect()
    }
}

fn most(v: &[f64]) -> f64 { v.iter().copied().fold(0.0, f64::max) }

// Tail names the first spine body root; allow its bounded recentering
// during the authored grip.
fn seal()->Value{
    let mut r=common::seal();
    r["rig"]["constraints"]["tail"]["translation"]=json!([[-0.08,0.08],[-0.12,0.12],[-0.03,0.03]]);
    r
}

/// An explicitly folded thigh, as in the matched compose and mend
/// controls: the old standing underlay no longer contributes flexion.
fn folded_sitter()->Value {
    let mut r=sitter();
    common::clip(&mut r,json!({
        "bone:hind_0_L.rotation":common::press(-60.,-14.,17.),
        "bone:hind_1_L.rotation":common::press(75.,-30.,-47.),
        "bone:hind_2_L.rotation":common::press(-26.,-2.,8.)
    }));
    r
}

/// A small thing on the skin, held to it at `at`.
fn tagged(mut r: Value, at: V3) -> Value {
    let bind = r["limbs"][0]["mount"]["bind"].clone();
    r["parts"] = json!([{"uid": "tag", "part": "prims", "mount": {"bind": bind, "theta": 90}, "params": {"joint": true, "offset": [0, 0.1, 0], "shapes": [{"type": "ellipsoid", "center": [0, 0, 0], "radii": [0.02, 0.02, 0.02]}]}}]);
    // Rigid tag can move and orient along the selected surface, over a
    // bounded displacement within the actual trunk's dimensions.
    r["rig"]["constraints"]["tag"]=json!({"type":"free","forward":[0,0,1],"up":[0,1,0],
        "translation":[[-0.6,0.6],[-0.6,0.6],[-0.6,0.6]]});
    r["motion"]["clips"]["press"]["ops"] = json!([{"id": "h", "op": "hold", "bone": "tag", "to": "skin:body", "at": at, "end": 2}]);
    r
}

/// A limb dents the very skin that something is held to. What is held goes in with it.
#[test]
fn what_is_held_to_skin_goes_with_its_dent() {
    for (name, r, limb, at) in [("seal", seal(), "fin", [0.255, 0.17, 0.06]), ("sitter", folded_sitter(), "hind", [0.22, 0.42, -0.15])] {
        let mut r = tagged(r, at);
        let hard = build(&r);
        r["soft"] = json!({"side": {"by": [limb], "depth": 0.06}});
        let f = build(&r);
        let place = f.joint("tag", 0.0);
        let went = most(&(0..=40).map(|i| i as f64 / 20.0).map(|t| len(sub(f.joint("tag", t), hard.joint("tag", t)))).collect::<Vec<_>>());
        assert!(went > 0.015, "{name}: the dent takes it along by {went}");
        for lod in 0..3 {
            let off = most(&f.off(lod, "tag", place, 0.04));
            println!("{name} lod {lod}: goes in by {went:.4}, off the skin by {off:.5}");
            // Fewer triangles cut the surface a little differently, dent or none.
            assert!(off < 1e-3 + most(&hard.off(lod, "tag", place, 0.04)) + [0.0, 0.002, 0.004][lod], "{name} lod {lod}: {off}");
        }
        assert_eq!(f.report["holds"][0]["reached"], true, "{}", f.report["holds"]);
    }
}

/// A limb that presses the skin that it holds makes that dent itself. Led by it, it would go in for ever.
#[test]
fn a_limb_does_not_follow_the_dent_it_makes() {
    let mut r = seal();
    // The contact-producing fin now follows its grip by its actual joints.
    r["limbs"][0]["articulation"]["joints"]=json!([
        {"type":"swing","axis":[1,0,-0.5],"up":[0,1,0],"cone":120,"twist":[-60,60]},
        {"type":"swing","axis":[1,0,-1],"up":[0,1,0],"cone":100,"twist":[-60,60]}]);
    r["motion"]["clips"]["press"]["tracks"] = json!({"bone:chest.rotation": [[0, 0, 0, 0], [1, 0, 12, 0], [2, 0, 0, 0]]});
    r["motion"]["clips"]["press"]["ops"] = json!([{"id": "h", "op": "hold", "limb": "fin_L", "to": "skin:body", "at": [0.26, 0.17, -0.1], "start": 0.6, "end": 1.4, "ramp": 0.2}]);
    let hard = build(&r);
    r["soft"] = json!({"side": {"by": ["fin"], "depth": 0.06}});
    let soft = build(&r);
    assert!(soft.report["soft"]["side"]["pressed"].as_f64().unwrap() > 0.01, "{}", soft.report["soft"]);
    for i in 0..=40 {
        let t = i as f64 / 20.0;
        assert!(len(sub(soft.joint("fin_end_L", t), hard.joint("fin_end_L", t))) < 1e-5, "{t}");
    }
    assert_eq!(soft.report["holds"][0]["reached"], hard.report["holds"][0]["reached"], "{}", soft.report["holds"]);
}

/// A limb keeps its grip by its joints when another limb presses the skin that it holds.
#[test]
fn a_hand_keeps_its_grip_on_skin_that_another_limb_presses() {
    let mut r = seal();
    let mut arm = common::limb("hand", "arm", json!(["r3", "r4", 0.3]), 30.0, 0.8, json!([[0.12, 0.05, -0.2], [0.02, -0.05, -0.25], [0, 0, -0.04]]), json!([0.03, 0.025, 0.02, 0.015]));
    arm["mirror"] = json!(false);
    arm["articulation"]=json!({"each":{"type":"swing","axis":[0,0,-1],"up":[0,1,0],"cone":140,"twist":[-100,100]}});
    r["limbs"].as_array_mut().unwrap().push(arm);
    r["motion"]["clips"]["press"]["ops"] = json!([{"id": "h", "op": "hold", "limb": "hand", "to": "skin:body", "at": [0.25, 0.21, 0.06], "end": 2}]);
    let hard = build(&r);
    r["soft"] = json!({"side": {"by": ["fin"], "depth": 0.06}});
    let f = build(&r);
    println!("{} {}", hard.report["holds"], f.report["holds"]);
    let place = f.joint("hand_end", 0.0);
    let went = most(&(0..=40).map(|i| i as f64 / 20.0).map(|t| len(sub(f.joint("hand_end", t), hard.joint("hand_end", t)))).collect::<Vec<_>>());
    let off = most(&f.off(0, "hand_end", place, 0.04));
    assert!(went > 0.005 && off < 0.003, "went {went}, off {off}");
    assert_eq!(f.report["holds"][0]["reached"], true);
}

/// The ground flattens the skin that something is held to, and it goes up into the body with it.
#[test]
fn what_is_held_to_skin_goes_with_a_pad_that_the_ground_flattens() {
    let mut r = tagged(seal(), [0.0, 0.0, 0.05]);
    r["pads"] = json!({"belly": {"depth": 0.05}});
    // This one-shot deliberately settles the body onto its belly pad.
    r["rig"]["constraints"]["tail"]["translation"][1]=json!([-0.35,0.12]);
    r["rig"]["constraints"]["head"]["cone"]=json!(35);
    r["rig"]["constraints"]["head"]["twist"]=json!([-30,30]);
    let clip = &mut r["motion"]["clips"]["press"];
    clip["from"] = json!("rest");
    clip["tracks"] = json!({});
    clip["loop"] = json!(false);
    // Clear of the ground, and then down on it. The authored settle
    // and grip are the only motion; the fin links remain at bind.
    let hard = build(&r);
    let clip = &mut r["motion"]["clips"]["press"];
    clip["ground"] = json!(true);
    clip["ops"].as_array_mut().unwrap().insert(0, json!({"op": "settle", "id": "down", "end": 2, "ramp": 0.8}));
    let f = build(&r);
    let place = f.joint("tag", 0.0);
    let from = |f: &File| f.joint("tag", 1.0)[1] - f.joint("chest", 1.0)[1];
    let up = from(&f) - from(&hard);
    for lod in 0..3 {
        let off = most(&f.off(lod, "tag", place, 0.04));
        println!("lod {lod}: up into the body by {up:.4}, off the skin by {off:.5}");
        assert!(up > 0.01 && off < [0.001, 0.003, 0.005][lod], "lod {lod}: {up} {off}");
    }
    let hold = f.report["holds"].as_array().unwrap().iter().find(|h| h["id"] == "h").unwrap();
    assert_eq!(hold["reached"], true, "{hold}");
}
