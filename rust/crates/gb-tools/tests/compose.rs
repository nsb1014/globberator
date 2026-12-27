//! A clip that slides a limb, presses skin, holds on, bends a joint with a correction, swings
//! and rests, all at once. Read from the exported file, on two unlike bodies.
mod common;
use common::{cli, point_triangle, scratch, seal, sitter};
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

struct File { glb: GlbAsset, bytes: Vec<u8>, report: Value, scale: f64 }
/// `f` is every triangle, and `body` those of the trunk alone, which is what the grips are on.
struct Skin { p: Vec<V3>, f: Vec<[usize; 3]>, body: Vec<[usize; 3]> }
/// The most of something, and when.
fn most(times: &[f64], of: impl Iterator<Item = f64>) -> (f64, f64) { of.zip(times).map(|(x, t)| (x, *t)).fold((0.0, 0.0), |a, b| if b.0 > a.0 { b } else { a }) }

fn build(r: &Value) -> File {
    let b = gb_tools::build_asset(&Recipe::from_value(r.clone()).unwrap(), &gb_tools::BuildOptions { texture: 256, ao_rays: 4, triangles: vec![200000, 6000, 2500], ..Default::default() }).unwrap();
    assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
    let glb = GlbAsset::load(&b.glb).unwrap();
    let scale = glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    File { glb, bytes: b.glb, report: b.report["clips"].clone(), scale }
}

impl File {
    fn clip(&self, name: &str) -> &Value { self.report.as_array().unwrap().iter().find(|c| c["name"] == name).unwrap() }
    /// Every key in the file, half way between, and where a grip starts and stops being firm.
    fn times(&self, clip: &str) -> Vec<f64> {
        let j = &self.glb.glb.json;
        let a = j["animations"].as_array().unwrap().iter().find(|a| a["name"] == clip).unwrap();
        let sort = |t: &mut Vec<f64>| { t.sort_by(f64::total_cmp); t.dedup_by(|a, b| (*a - *b).abs() < 1e-6); };
        let mut keys: Vec<f64> = a["samplers"].as_array().unwrap().iter().flat_map(|s| self.glb.glb.read(s["input"].as_u64().unwrap() as usize).unwrap().0).collect();
        sort(&mut keys);
        let end = self.clip(clip)["duration"].as_f64().unwrap();
        assert!(keys[0] == 0.0 && (keys[keys.len() - 1] - end).abs() < 1e-5, "{keys:?}");
        let mut all: Vec<f64> = keys.windows(2).map(|w| 0.5 * (w[0] + w[1])).chain(keys.iter().copied()).collect();
        for h in self.clip(clip)["holds"].as_array().into_iter().flatten() { all.extend(h["firmKeys"].as_array().unwrap().iter().flat_map(|s| s.as_array().unwrap()).map(|t| t.as_f64().unwrap())); }
        sort(&mut all);
        all
    }
    fn joint(&self, clip: &str, bone: &str, t: f64) -> (V3, [V3; 3]) {
        let j = self.glb.joint_transforms(Some(clip), t).unwrap().into_iter().find(|j| j.name == bone).unwrap_or_else(|| panic!("no {bone}"));
        (scale(j.position, 1.0 / self.scale), j.basis)
    }
    fn skin(&self, clip: &str, lod: usize, t: f64) -> Skin {
        let s = self.glb.scene(lod, Some(clip), t, false).unwrap();
        let m = &s.meshes[0];
        let j = &self.glb.glb.json;
        let id = j["scenes"][0]["extras"]["globberator"]["regions"].as_array().unwrap().iter().position(|r| r == "body").unwrap() as f64;
        let mesh = j["nodes"][self.glb.mesh_nodes()[lod].0]["mesh"].as_u64().unwrap() as usize;
        let own = self.glb.glb.read(j["meshes"][mesh]["primitives"][0]["attributes"]["_REGION"].as_u64().unwrap() as usize).unwrap().0;
        let f: Vec<[usize; 3]> = m.indices.chunks_exact(3).map(|c| [c[0], c[1], c[2]].map(|i| i as usize)).collect();
        Skin { p: m.positions.chunks_exact(3).map(|c| scale([c[0] as f64, c[1] as f64, c[2] as f64], 1.0 / self.scale)).collect(), body: f.iter().filter(|f| f.iter().all(|v| own[*v] == id)).copied().collect(), f }
    }
    fn overlap(&self, clip: &str, a: &str, b: &str, lod: usize) -> f64 {
        let dir = scratch(&format!("compose-{a}-{b}-{clip}-{lod}-{:x}", self.bytes.len()));
        std::fs::write(dir.join("a.glb"), &self.bytes).unwrap();
        let v = cli(&["motion", "touch", dir.join("a.glb").to_str().unwrap(), "--between", &format!("{a},{b}"), "--clips", clip, "--lod", &lod.to_string()]).unwrap();
        let found = &v["lods"][0]["coverage"][0];
        assert!(v["pairs"].as_array().unwrap().len() == 1 && found["ranOut"] == false && found["keysAndMiddles"].as_u64().unwrap() > 100, "{v}");
        v["pairs"][0]["worst"]["depthM"].as_f64().unwrap_or_else(|| panic!("it isn't measured: {v}")) / self.scale
    }
}

/// A place on the skin, by its triangle, as it is at one moment.
struct Place { at: [usize; 3], w: V3 }
impl Skin {
    fn tri(&self, f: &[usize; 3]) -> [V3; 3] { f.map(|i| self.p[i]) }
    fn place(&self, p: V3) -> Place {
        let f = self.body.iter().min_by(|a, b| { let d = |f: &[usize; 3]| { let [x, y, z] = self.tri(f); point_triangle(p, x, y, z) }; d(a).total_cmp(&d(b)) }).unwrap();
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
    // The tag is explicitly picked up from its dorsal mount, placed on the
    // side/belly and oriented against moving skin. Only this carried part
    // has free framed rotation and a finite translation box spanning the
    // two fixtures' local torso cross-section and adjacent station.
    common::intent(r,"tag",common::free());
    common::intent(r,"tag",json!({"translation":[[-0.4,0.4],[-0.65,0.35],[-0.5,0.5]]}));
}

/// It rests on its belly, slides a shoulder back as the flipper presses its side, and holds the
/// skin there with a hand. Its rump swings and its neck bulges as it turns.
fn swimmer() -> Value {
    let mut r = seal();
    // Its first skeletal root is named tail; this X translation allowance
    // is global body positioning, not a moving anatomical tail attachment.
    // The explicitly authored head-only free clip must not use it.
    r["rig"]["constraints"]["tail"]["translation"][0]=json!([-0.08,0.08]);
    let mut arm = common::limb("hand", "arm", json!(["r3", "r4", 0.3]), 30.0, 0.8, json!([[0.12, 0.05, -0.2], [0.02, -0.05, -0.25], [0, 0, -0.04]]), json!([0.03, 0.025, 0.02, 0.015]));
    arm["mirror"] = json!(false);
    // A second articulated hand deliberately reaches across to the
    // named skin patch and keeps its grip as the trunk moves.
    arm["articulation"] = json!({
        "first":common::swing([0.,0.,-1.],[0.,1.,0.],110.,[-80.,80.]),
        "each":common::swing([0.,0.,-1.],[0.,1.,0.],120.,[-90.,90.]),
        "last":common::swing([0.,0.,-1.],[0.,1.,0.],90.,[-70.,70.])
    });
    r["limbs"].as_array_mut().unwrap().push(arm);
    tag(&mut r);
    r["rig"]["glides"] = json!({"girdle": {"bone": "fin_0", "pair": true, "along": {"way": [0, 0, 1], "range": [-0.05, 0.05]}}});
    r["soft"] = json!({"side": {"by": ["fin"], "depth": 0.06}});
    r["pads"] = json!({"belly": {"depth": 0.04}});
    r["loose"] = json!({"rump": {"host": "tail", "mask": {"sphere": [0, 0.62, -0.35]}, "radius": 0.02, "falloff": 0.12}});
    r["shapes"] = json!({"nape": {"follow": {"bones": ["neck"], "by": [0, 25, 0]}, "ops": [{"op": "inflate", "mask": {"sphere": [0.19, 0.45, 0.42]}, "radius": 0.01, "falloff": 0.08, "strength": 0.02}]}});
    let clips = &mut r["motion"]["clips"];
    // The composed shoulder glide, authored trunk yaw, pad settle and
    // contact are the prescribed motion. A stock slither would add a
    // second unrelated root yaw on top of the deliberate press.
    clips["press"]["from"] = json!("rest");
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
    r["shapes"] = json!({"haunch": {"pair": true, "follow": {"bones": ["hind_0"], "by": [-60, -14, 17]}, "ops": [{"op": "inflate", "mask": {"sphere": [0.17, 0.62, -0.5]}, "radius": 0.01, "falloff": 0.08, "strength": 0.015}]}});
    let clip = &mut r["motion"]["clips"]["press"];
    clip["ground"] = json!(true);
    // This is the explicit deep thigh fold also used for the corrective
    // contact control: the old stock standing pose no longer adds flexion.
    // Make the proximal and distal bends deliberate so the skin has a
    // substantial overlap to resolve even with the following shape.
    clip["tracks"]["bone:hind_0_L.rotation"] = common::press(-60.0, -14.0, 17.0);
    clip["tracks"]["bone:hind_1_L.rotation"] = common::press(75.0, -30.0, -47.0);
    clip["tracks"]["bone:hind_2_L.rotation"] = common::press(-26.0, -2.0, 8.0);
    clip["tracks"]["bone:fore_0_L.glide"] = json!([[0, 0], [0.4, 0], [0.8, 0.04], [1.2, 0.04], [1.6, 0], [2, 0]]);
    clip["tracks"]["bone:head.rotation"] = common::press(25.0, 25.0, 0.0);
    clip["ops"] = json!([{"id": "t", "op": "hold", "bone": "tag", "to": "skin:body", "at": [0.21, 0.6, -0.22], "turn": true, "end": 2}]);
    r
}

/// A short authored loop begins symmetrically and does not inherit a look aside,
/// so what is keyed the same on both sides is the same on both sides.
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
    for t in f.times("press") {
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
/// needs no soft skin or shapes is as it would be without.
#[test]
fn they_all_work_in_one_clip() {
    for (name, mut r, limb, bulges, holds, feet) in [
        ("swimmer", swimmer(), "fin", [0.19, 0.45, 0.42], &[("tag", "t"), ("hand_end", "h")][..], &[][..]),
        ("walker", walker(), "hind", [0.17, 0.62, -0.5], &[("tag", "t")], &["fore_end_L", "fore_end_R", "hind_end_R"])] {
        r["motion"]["clips"]["free"] = json!({"from": "rest", "length": 2, "loop": true, "ground": false, "tracks": {"bone:head.rotation": common::press(0.0, 20.0, 0.0)}});
        r["motion"]["include"] = json!(["press", "free"]);
        let f = build(&r);
        let mut plain = r.clone();
        for k in ["soft", "shapes"] { plain.as_object_mut().unwrap().remove(k); }
        let hard = build(&plain);
        let told = f.clip("press");
        let row = |id: &str| told["holds"].as_array().unwrap().iter().find(|h| h["id"] == id).unwrap();
        let side = format!("{limb}_L");
        let times = f.times("press");
        assert!(times.len() >= 121, "{}", times.len());
        for lod in 0..3 {
            let all: Vec<Skin> = times.iter().map(|t| f.skin("press", lod, *t)).collect();
            for (bone, id) in holds {
                let at = all[0].place(f.joint("press", bone, 0.0).0);
                let lean = |s: &Skin, t: f64| -> V3 { let (o, b) = (s.out(&at), f.joint("press", bone, t).1); norm([0, 1, 2].map(|k| dot(o, b[k]))) };
                let (off, off_at) = most(&times, all.iter().zip(&times).map(|(s, t)| len(sub(f.joint("press", bone, *t).0, s.at(&at)))));
                let first = lean(&all[0], 0.0);
                let (turned, turned_at) = most(&times, all.iter().zip(&times).map(|(s, t)| dot(lean(s, *t), first).clamp(-1.0, 1.0).acos().to_degrees()));
                let said = row(id)["maxError"].as_f64().unwrap();
                println!("{name} lod {lod} {bone}: off {off:.5} at {off_at:.3}, said {said:.5}, turned from the skin by {turned:.1} at {turned_at:.3}");
                assert!(row(id)["reached"] == true, "{}", row(id));
                // The report is of the full skin, which this level has too. The others cut across a
                // dent, so there it is how far from the skin it is. The tag is 0.02 thick.
                let (gap, gap_at) = most(&times, all.iter().zip(&times).map(|(s, t)| { let o = f.joint("press", bone, *t).0; s.body.iter().map(|f| { let [x, y, z] = s.tri(f); point_triangle(o, x, y, z) }).fold(f64::INFINITY, f64::min) }));
                println!("  at most {gap:.5} from the skin, at {gap_at:.3}");
                assert!(if lod == 0 { off < said + 0.0007 } else { gap < [0.0, 0.005, 0.006][lod] }, "{name} lod {lod} {bone}: {off} {gap}");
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
        for foot in feet { for t in &times { let d = len(sub(f.joint("press", foot, *t).0, f.joint("press", foot, 0.0).0)); assert!(d < 1e-3, "{foot} at {t}: {d}"); } }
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
        // Soft skin and shapes add nothing to a clip that only turns its head. Glides, pads and loose
        // skin are in both files.
        let worst = f.times("free").iter().map(|t| { let (a, b) = (f.skin("free", 0, *t), hard.skin("free", 0, *t)); assert_eq!(a.p.len(), b.p.len()); a.p.iter().zip(&b.p).map(|(a, b)| len(sub(*a, *b))).fold(0.0, f64::max) }).fold(0.0, f64::max);
        println!("{name} free: {worst:.5} from what it is without");
        // The authored head-only clip has neither hind-leg nor neck
        // motion, so the following shape is exactly inactive. The report
        // intentionally omits inactive shapes; a missing row on the
        // active press, in contrast, would hide a failed correction.
        assert!(f.clip("free").get("shapes").is_none() && worst < 1e-3, "{name}: {worst}, {}", f.clip("free"));
        let shape = if name == "swimmer" { "nape" } else { "haunch" };
        assert!(told["shapes"].as_object().unwrap().iter().any(|(k, w)| k.starts_with(shape) && w[1].as_f64().unwrap() > 0.001), "{name}: missing active {shape}: {}", told["shapes"]);
        println!("{name}: {} KB, {} without soft skin and shapes", f.bytes.len() / 1024, hard.bytes.len() / 1024);
    }
}
