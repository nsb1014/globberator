//! A clip that slides a limb, presses skin, holds on, bends a joint with a correction, swings
//! and rests, all at once. Read from the exported file, on two unlike bodies.
mod common;
use common::{cli, point_triangle, scratch, seal, sitter};
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

struct File { glb: GlbAsset, bytes: Vec<u8>, report: Value, scale: f64 }
struct Skin { p: Vec<V3>, f: Vec<[usize; 3]> }

fn build(r: &Value) -> File {
    let b = gb_tools::build_asset(&Recipe::from_value(r.clone()).unwrap(), &gb_tools::BuildOptions { texture: 256, ao_rays: 4, triangles: vec![200000, 6000, 2500], ..Default::default() }).unwrap();
    assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
    let glb = GlbAsset::load(&b.glb).unwrap();
    let scale = glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    File { glb, bytes: b.glb, report: b.report["clips"].clone(), scale }
}
const TIMES: [f64; 9] = [0.0, 0.5, 0.65, 0.8, 0.9, 1.0, 1.2, 1.35, 1.6];

impl File {
    fn clip(&self, name: &str) -> &Value { self.report.as_array().unwrap().iter().find(|c| c["name"] == name).unwrap() }
    fn joint(&self, clip: &str, bone: &str, t: f64) -> (V3, [V3; 3]) {
        let j = self.glb.joint_transforms(Some(clip), t).unwrap().into_iter().find(|j| j.name == bone).unwrap_or_else(|| panic!("no {bone}"));
        (scale(j.position, 1.0 / self.scale), j.basis)
    }
    fn skin(&self, clip: &str, lod: usize, t: f64) -> Skin {
        let s = self.glb.scene(lod, Some(clip), t, false).unwrap();
        let m = &s.meshes[0];
        Skin { p: m.positions.chunks_exact(3).map(|c| scale([c[0] as f64, c[1] as f64, c[2] as f64], 1.0 / self.scale)).collect(), f: m.indices.chunks_exact(3).map(|c| [c[0], c[1], c[2]].map(|i| i as usize)).collect() }
    }
    fn overlap(&self, clip: &str, a: &str, b: &str, lod: usize) -> f64 {
        let dir = scratch(&format!("compose-{a}-{b}-{clip}-{lod}-{:x}", self.bytes.len()));
        std::fs::write(dir.join("a.glb"), &self.bytes).unwrap();
        let v = cli(&["motion", "touch", dir.join("a.glb").to_str().unwrap(), "--between", &format!("{a},{b}"), "--clips", clip, "--lod", &lod.to_string()]).unwrap();
        v["pairs"][0]["worst"]["depthM"].as_f64().unwrap_or(0.0) / self.scale
    }
}

/// A place on the skin, by its triangle, as it is at one moment.
struct Place { at: [usize; 3], w: V3 }
impl Skin {
    fn tri(&self, f: &[usize; 3]) -> [V3; 3] { f.map(|i| self.p[i]) }
    fn place(&self, p: V3) -> Place {
        let f = self.f.iter().min_by(|a, b| { let d = |f: &[usize; 3]| { let [x, y, z] = self.tri(f); point_triangle(p, x, y, z) }; d(a).total_cmp(&d(b)) }).unwrap();
        let [a, b, c] = self.tri(f);
        let n = cross(sub(b, a), sub(c, a));
        let part = |x: V3, y: V3| (dot(cross(sub(x, p), sub(y, p)), n) / dot(n, n)).clamp(0.0, 1.0);
        let w = [part(b, c), part(c, a), part(a, b)];
        Place { at: *f, w: scale(w, 1.0 / (w[0] + w[1] + w[2])) }
    }
    fn at(&self, p: &Place) -> V3 { (0..3).fold([0.0; 3], |s, k| add(s, scale(self.p[p.at[k]], p.w[k]))) }
    /// The way that the skin faces at a place, by the triangles round its corners.
    fn out(&self, p: &Place) -> V3 {
        let c = p.at.map(|i| self.p[i]);
        let mut n = [[0.0; 3]; 3];
        // A corner is there more than once where the texture has a seam.
        for t in self.f.iter().map(|f| self.tri(f)) { for k in 0..3 { if t.contains(&c[k]) { n[k] = add(n[k], cross(sub(t[1], t[0]), sub(t[2], t[0]))); } } }
        norm((0..3).fold([0.0; 3], |s, k| add(s, scale(norm(n[k]), p.w[k]))))
    }
}
/// A small prop on the skin.
fn tag(r: &mut Value) {
    let bind = r["limbs"][0]["mount"]["bind"].clone();
    r["parts"] = json!([{"uid": "tag", "part": "prims", "mount": {"bind": bind, "theta": 90}, "params": {"joint": true, "offset": [0, 0.1, 0], "shapes": [{"type": "ellipsoid", "center": [0, 0, 0], "radii": [0.03, 0.01, 0.02]}]}}]);
}

/// It rests on its belly, slides a shoulder back as the flipper presses its side, and holds the
/// skin there with a hand. Its rump swings and its neck bulges as it turns.
fn swimmer() -> Value {
    let mut r = seal();
    let mut arm = common::limb("hand", "arm", json!(["r3", "r4", 0.3]), 30.0, 0.8, json!([[0.12, 0.05, -0.2], [0.02, -0.05, -0.25], [0, 0, -0.04]]), json!([0.03, 0.025, 0.02, 0.015]));
    arm["mirror"] = json!(false);
    r["limbs"].as_array_mut().unwrap().push(arm);
    tag(&mut r);
    r["rig"]["glides"] = json!({"girdle": {"bone": "fin_0", "pair": true, "along": {"way": [0, 0, 1], "range": [-0.05, 0.05]}}});
    r["soft"] = json!({"side": {"by": ["fin"], "depth": 0.06}});
    r["pads"] = json!({"belly": {"depth": 0.04}});
    r["loose"] = json!({"rump": {"host": "tail", "mask": {"sphere": [0, 0.62, -0.35]}, "radius": 0.02, "falloff": 0.12}});
    r["shapes"] = json!({"nape": {"follow": {"bones": ["neck"], "by": [0, 25, 0]}, "ops": [{"op": "inflate", "mask": {"sphere": [0.19, 0.45, 0.42]}, "radius": 0.01, "falloff": 0.08, "strength": 0.02}]}});
    let clips = &mut r["motion"]["clips"];
    clips["press"]["ground"] = json!(true);
    clips["press"]["tracks"]["bone:fin_0_L.glide"] = json!([[0, 0], [0.4, 0], [0.8, -0.04], [1.2, -0.04], [1.6, 0], [2, 0]]);
    clips["press"]["tracks"]["bone:neck.rotation"] = common::press(0.0, 25.0, 0.0);
    clips["press"]["tracks"]["bone:tail.rotation"] = common::press(0.0, -20.0, 0.0);
    clips["press"]["ops"] = json!([{"op": "settle", "id": "down", "end": 2},
        {"id": "h", "op": "hold", "limb": "hand", "to": "skin:body", "at": [0.25, 0.21, 0.06], "end": 2},
        {"id": "t", "op": "hold", "bone": "tag", "to": "skin:body", "at": [0.255, 0.17, 0.02], "turn": true, "end": 2}]);
    r
}

/// It sits on three legs and folds the fourth against its flank. A shoulder slides as it leans.
fn walker() -> Value {
    let mut r = sitter();
    tag(&mut r);
    r["rig"]["glides"] = json!({"scapula": {"bone": "fore_0", "pair": true, "along": {"way": [0, 0, 1], "range": [-0.05, 0.05]}}});
    r["soft"] = json!({"side": {"by": ["hind"], "depth": 0.09}});
    r["loose"] = json!({"jowl": {"host": "head", "mask": {"sphere": [0, 0.55, 0.6]}, "radius": 0.05, "falloff": 0.08}});
    r["shapes"] = json!({"haunch": {"pair": true, "follow": {"bones": ["hind_0"], "by": [-75, 20, 0]}, "ops": [{"op": "inflate", "mask": {"sphere": [0.17, 0.62, -0.5]}, "radius": 0.01, "falloff": 0.08, "strength": 0.015}]}});
    let clip = &mut r["motion"]["clips"]["press"];
    clip["ground"] = json!(true);
    clip["tracks"]["bone:fore_0_L.glide"] = json!([[0, 0], [0.4, 0], [0.8, 0.04], [1.2, 0.04], [1.6, 0], [2, 0]]);
    clip["tracks"]["bone:head.rotation"] = common::press(25.0, 25.0, 0.0);
    clip["ops"] = json!([{"id": "t", "op": "hold", "bone": "tag", "to": "skin:body", "at": [0.21, 0.6, -0.22], "turn": true, "end": 2}]);
    r
}

/// A short loop stands still in the middle of the idle, and not at a look aside, so what is keyed
/// the same on both sides is the same on both sides.
#[test]
fn a_short_loop_starts_out_straight() {
    let mut r = sitter();
    let mut tail = common::limb("tail", "tail", json!(["r0", "r1", 0.0]), 90.0, 0.6, json!([[0, 0.02, -0.12], [0, 0, -0.12], [0, 0, -0.1]]), json!([0.04, 0.03, 0.02, 0.01]));
    tail["mirror"] = json!(false);
    r["limbs"].as_array_mut().unwrap().push(tail);
    let bend = common::press(-12.0, 0.0, 0.0);
    r["motion"]["clips"]["press"]["tracks"] = json!({"bone:head.rotation": bend});
    let f = build(&r);
    let mut seen = 0;
    for t in TIMES {
        let all = f.glb.joint_transforms(Some("press"), t).unwrap();
        for j in &all {
            let other = if let Some(n) = j.name.strip_suffix("_L") { format!("{n}_R") } else if j.name.ends_with("_R") { continue } else { j.name.clone() };
            let Some(o) = all.iter().find(|k| k.name == other) else { continue };
            seen += 1;
            assert!(len(sub(j.position, [-o.position[0], o.position[1], o.position[2]])) < 1e-3, "{} at {t}: {:?} {:?}", j.name, j.position, o.position);
        }
    }
    assert!(seen > 100, "{seen}");
}

/// Each tool still does its own work beside the others, at every detail level, and a clip that
/// needs none of them is as it would be without.
#[test]
fn they_all_work_in_one_clip() {
    for (name, mut r, limb, bulges, holds, feet) in [
        ("swimmer", swimmer(), "fin", [0.19, 0.45, 0.42], &[("tag", "t"), ("hand_end", "h")][..], &[][..]),
        ("walker", walker(), "hind", [0.17, 0.62, -0.5], &[("tag", "t")], &["fore_end_L", "fore_end_R", "hind_end_R"])] {
        r["motion"]["clips"]["free"] = json!({"length": 2, "loop": true, "ground": false, "tracks": {"bone:head.rotation": common::press(0.0, 20.0, 0.0)}});
        r["motion"]["include"] = json!(["press", "free"]);
        let f = build(&r);
        let mut plain = r.clone();
        for k in ["soft", "shapes"] { plain.as_object_mut().unwrap().remove(k); }
        let hard = build(&plain);
        let told = f.clip("press");
        let row = |id: &str| told["holds"].as_array().unwrap().iter().find(|h| h["id"] == id).unwrap();
        let side = format!("{limb}_L");
        for lod in 0..3 {
            let all = TIMES.map(|t| f.skin("press", lod, t));
            for (bone, id) in holds {
                let at = all[0].place(f.joint("press", bone, 0.0).0);
                let lean = |s: &Skin, t: f64| -> V3 { let (o, b) = (s.out(&at), f.joint("press", bone, t).1); norm([0, 1, 2].map(|k| dot(o, b[k]))) };
                let off = all.iter().zip(TIMES).map(|(s, t)| len(sub(f.joint("press", bone, t).0, s.at(&at)))).fold(0.0, f64::max);
                let turned = all.iter().zip(TIMES).map(|(s, t)| dot(lean(s, t), lean(&all[0], 0.0)).clamp(-1.0, 1.0).acos().to_degrees()).fold(0.0, f64::max);
                let said = row(id)["maxError"].as_f64().unwrap();
                println!("{name} lod {lod} {bone}: off {off:.5}, said {said:.5}, turned from the skin by {turned:.1}");
                assert!(row(id)["reached"] == true, "{}", row(id));
                // The report is of the full skin, which this level has too. The others cut across a
                // dent, so there it is how far from the skin it is: under half of the tag's thickness.
                let gap = all.iter().zip(TIMES).map(|(s, t)| { let o = f.joint("press", bone, t).0; s.f.iter().map(|f| { let [x, y, z] = s.tri(f); point_triangle(o, x, y, z) }).fold(f64::INFINITY, f64::min) }).fold(0.0, f64::max);
                println!("  at most {gap:.5} from the skin");
                assert!(if lod == 0 { off < said + 0.0007 } else { gap < 0.005 }, "{name} lod {lod} {bone}: {off} {gap}");
                // By itself it follows to a tenth of a degree. A second one that holds the same dent
                // takes up some of the room that the skin has to swell, after both were solved.
                if lod == 0 && *bone == "tag" { assert!(turned < 4.0, "{name}: {turned}"); }
            }
            let low = all.iter().flat_map(|s| s.p.iter().map(|p| p[1])).fold(f64::INFINITY, f64::min);
            assert!(low > -1e-3, "{name} lod {lod}: {low} is under the ground");
            let (was, is) = (hard.overlap("press", "body", &side, lod), f.overlap("press", "body", &side, lod));
            println!("{name} lod {lod}: overlap {was:.4} to {is:.4}, lowest {low:.5}");
            assert!(is < [0.5, 0.6, 0.6][lod] * was || is < 0.005, "{name} lod {lod}: {was} {is}");
        }
        // The feet that carry it stay, though a shoulder slides.
        for foot in feet { for t in TIMES { let d = len(sub(f.joint("press", foot, t).0, f.joint("press", foot, 0.0).0)); assert!(d < 1e-3, "{foot} at {t}: {d}"); } }
        let glide = told["glides"].as_object().unwrap().values().next().unwrap()["along"].clone();
        let swing = told["loose"].as_object().unwrap().values().next().unwrap()["moves"].as_f64().unwrap();
        // The shape that follows the bend, by the skin and not by its weight.
        let out = {
            let (at, a, b) = (f.skin("press", 0, 0.0), f.skin("press", 0, 1.0), hard.skin("press", 0, 1.0));
            assert_eq!(a.p.len(), b.p.len());
            // The clip takes the body down from where it is built.
            (0..a.p.len()).filter(|v| { let d = sub(at.p[*v], bulges); d[0].hypot(d[2]) < 0.05 }).map(|v| len(sub(a.p[v], b.p[v]))).fold(0.0, f64::max)
        };
        println!("{name}: glides {glide}, swings {swing}, bulges {out:.4}, volume {}", told["soft"]["side"]["volume"]);
        assert!(out > 0.008 && swing > 0.002 && (glide[1].as_f64().unwrap() - glide[0].as_f64().unwrap() - 0.04).abs() < 1e-3);
        let v = &told["soft"]["side"]["volume"];
        assert!((v["out"].as_f64().unwrap() / v["in"].as_f64().unwrap() - 1.0).abs() < 0.1, "{v}");
        // Nothing of all that is left in a clip that only turns its head.
        let worst = TIMES.iter().map(|t| { let (a, b) = (f.skin("free", 0, *t), hard.skin("free", 0, *t)); assert_eq!(a.p.len(), b.p.len()); a.p.iter().zip(&b.p).map(|(a, b)| len(sub(*a, *b))).fold(0.0, f64::max) }).fold(0.0, f64::max);
        println!("{name} free: {worst:.5} from what it is without");
        // It rests with its legs a little bent, or its neck if it has no legs. What follows them shows that much.
        let share = f.clip("free")["shapes"].as_object().unwrap().values().map(|w| w[1].as_f64().unwrap()).fold(0.0, f64::max);
        assert!(share < 0.3 && worst < 1e-3 + 0.02 * share, "{name}: {worst} with {share}");
        println!("{name}: {} KB, {} without soft skin and shapes", f.bytes.len() / 1024, hard.bytes.len() / 1024);
    }
}
