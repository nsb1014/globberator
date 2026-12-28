//! What a build says of a grip is what the exported file does, whatever came on after the
//! grip was solved. A place on the skin is followed here by its triangle in the file.
mod common;
use common::seal;
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

struct File { glb: GlbAsset, report: Value, scale: f64 }
/// A place on the skin at rest: the corners of its triangle and how much of each.
struct Place { at: [usize; 3], w: V3 }

fn build(r: &Value, only: Option<&[&str]>) -> File {
    let b = gb_tools::build_asset(&Recipe::from_value(r.clone()).unwrap(), &gb_tools::BuildOptions { texture: 128, ao_rays: 4, triangles: vec![200000, 6000, 2500], clips: only.map(|o| o.iter().map(|s| s.to_string()).collect()), ..Default::default() }).unwrap();
    assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
    let glb = GlbAsset::load(&b.glb).unwrap();
    let scale = glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    File { glb, report: b.report["clips"].clone(), scale }
}

fn v(a: &[f32], i: usize) -> V3 { [0, 1, 2].map(|c| a[3 * i + c] as f64) }

impl File {
    fn hold(&self, clip: &str) -> &Value { &self.report.as_array().unwrap().iter().find(|c| c["name"] == clip).unwrap()["holds"][0] }
    fn place(&self, p: V3) -> Place { self.place_in(None, p) }
    /// The skin nearest `p` at rest, or as a clip starts.
    fn place_in(&self, clip: Option<&str>, p: V3) -> Place {
        let s = self.glb.scene(0, clip, 0.0, false).unwrap();
        let (m, p) = (&s.meshes[0], scale(p, self.scale));
        let (mut best, mut out) = (f64::INFINITY, Place { at: [0; 3], w: [0.0; 3] });
        for f in m.indices.chunks_exact(3) {
            let at = [0, 1, 2].map(|k| f[k] as usize);
            let [a, b, c] = at.map(|i| v(&m.positions, i));
            let far = common::point_triangle(p, a, b, c);
            if far >= best { continue; }
            // The nearest place, by halving: it is only wanted to well under a millimetre.
            let (mut w, mut step) = ([1.0 / 3.0; 3], 0.5);
            let off = |w: V3| len(sub(p, add(add(scale(a, w[0]), scale(b, w[1])), scale(c, w[2]))));
            while step > 1e-5 {
                let mut moved = false;
                for (i, j) in [(0, 1), (1, 0), (0, 2), (2, 0), (1, 2), (2, 1)] {
                    let d = f64::min(step, w[i]);
                    let mut x = w; x[i] -= d; x[j] += d;
                    if off(x) < off(w) - 1e-12 { w = x; moved = true; }
                }
                if !moved { step *= 0.5; }
            }
            (best, out) = (far, Place { at, w });
        }
        out
    }
    fn joint(&self, clip: &str, bone: &str, t: f64) -> V3 { scale(self.glb.joint_positions(Some(clip), t).unwrap().into_iter().find(|j| j.0 == bone).unwrap().1, 1.0 / self.scale) }
    /// How far a bone's own place is from `gap` out from a place on the skin. Out is told by the
    /// triangles round there: the file's normals are for shading, and lean from it by degrees.
    fn off(&self, clip: &str, bone: &str, p: &Place, gap: f64, t: f64) -> f64 {
        let s = self.glb.scene(0, Some(clip), t, false).unwrap();
        let m = &s.meshes[0];
        let at = p.at.map(|i| v(&m.positions, i));
        let mix = |x: [V3; 3]| (0..3).fold([0.0; 3], |s, k| add(s, scale(x[k], p.w[k])));
        let mut out = [[0.0; 3]; 3];
        if gap != 0.0 {
            // A place where the texture has a seam is there more than once.
            for f in m.indices.chunks_exact(3) {
                let c = [f[0], f[1], f[2]].map(|i| v(&m.positions, i as usize));
                let n = cross(sub(c[1], c[0]), sub(c[2], c[0]));
                for k in 0..3 { if c.contains(&at[k]) { out[k] = add(out[k], n); } }
            }
            out = out.map(norm);
        }
        len(sub(self.joint(clip, bone, t), add(scale(mix(at), 1.0 / self.scale), scale(norm(mix(out)), gap))))
    }
    /// The worst of that while the report says it is firm, at every key, half way between and at even steps.
    fn worst(&self, clip: &str, bone: &str, p: &Place, gap: f64) -> f64 {
        let mut worst: f64 = 0.0;
        let c = self.report.as_array().unwrap().iter().find(|c| c["name"] == clip).unwrap();
        let halves = 2 * (c["frames"].as_u64().unwrap() as usize - 1);
        let keys: Vec<f64> = (0..=halves).map(|i| c["duration"].as_f64().unwrap() * i as f64 / halves as f64).collect();
        for s in self.hold(clip)["firmKeys"].as_array().expect("firm") {
            let (a, b) = (s[0].as_f64().unwrap(), s[1].as_f64().unwrap());
            for t in (0..=120).map(|i| a + (b - a) * i as f64 / 120.0).chain(keys.iter().copied().filter(|t| *t > a && *t < b)) { worst = worst.max(self.off(clip, bone, p, gap, t)); }
        }
        worst
    }
    /// The report and the file agree on how far a grip is off.
    fn agrees(&self, clip: &str, bone: &str, p: &Place, gap: f64) -> f64 {
        let (h, is) = (self.hold(clip), self.worst(clip, bone, p, gap));
        let said = h["maxError"].as_f64().unwrap_or_else(|| panic!("{clip} isn't measured: {h}"));
        println!("{clip} {bone}: off by {is:.5}, said {said:.5}, reached {}", h["reached"]);
        assert!((is - said).abs() < 0.0007, "{clip} {bone}: off by {is}, said {said}: {h}");
        is
    }
}

/// A pair of thin arms that reach the flank which the flippers press.
/// At rest they are clear of it, so the place held is the nearest skin in the file.
fn handed(at: V3) -> Value {
    let mut r = seal();
    // The grip/dent controls are explicitly posed from rest. Their
    // tracked fin presses the still trunk; no idle slither is intended.
    r["motion"]["clips"]["press"]["from"] = json!("rest");
    let mut hand = common::limb("hand", "arm", json!(["r3", "r4", 0.3]), 30.0, 0.8, json!([[0.17, 0.05, -0.16], [0.13, -0.05, -0.22], [0.02, 0, -0.035]]), json!([0.03, 0.025, 0.02, 0.015]));
    // Either hand can deliberately reach for the side patch, including
    // in mirrored copies. Only the hand's articulated spans move.
    hand["articulation"] = json!({
        "first":common::swing([0.,0.,-1.],[0.,1.,0.],115.,[-80.,80.]),
        "each":common::swing([0.,0.,-1.],[0.,1.,0.],130.,[-90.,90.]),
        "last":{"type":"fixed"}
    });
    r["limbs"].as_array_mut().unwrap().push(hand);
    r["soft"] = json!({"side": {"by": ["fin"], "depth": 0.06}});
    r["motion"]["clips"]["press"]["ops"] = json!([{"id": "h", "op": "hold", "limb": "hand_L", "to": "skin:body", "at": at, "end": 2}]);
    r
}
const FLANK: V3 = [0.25, 0.21, 0.06];

/// A copy plays the grip that was solved in its source, at other times or on the other side.
/// It is measured as itself, with the dent that its own flipper makes.
#[test]
fn a_copy_is_told_as_it_is() {
    let mut r = handed(FLANK);
    let clips = &mut r["motion"]["clips"];
    clips["back"] = json!({"copy": "press", "speed": -1});
    clips["uneven"] = json!({"copy": "press", "timing": [[0, 0], [0.3, 0.9], [0.5, 0.7], [0.61, 1.3], [1.4, 2]]});
    clips["other"] = json!({"copy": "press", "mirror": true, "speed": 1.7});
    clips["twice"] = json!({"copy": "uneven", "mirror": true, "speed": -0.8});
    let all = ["press", "back", "uneven", "other", "twice"];
    r["motion"]["include"] = json!(all);
    let f = build(&r, None);
    let (l, r_) = (f.place(FLANK), f.place([-FLANK[0], FLANK[1], FLANK[2]]));
    for c in all {
        let mirrored = c == "other" || c == "twice";
        let is = f.agrees(c, if mirrored { "hand_end_R" } else { "hand_end_L" }, if mirrored { &r_ } else { &l }, 0.0);
        // Skin gives way in seconds, so where a copy runs much faster the grip can be off its dent. It must say so.
        let h = f.hold(c);
        if c == "uneven" || c == "twice" { assert!(h["reached"] == true || h["reason"].as_str().unwrap().contains("copy"), "{h}"); continue; }
        assert!(is < 0.004 && h["reached"] == true, "{c}: {is}");
    }
    // Built without its source, it is the same.
    for c in ["back", "other"] {
        let alone = build(&r, Some(&[c]));
        let mirrored = c == "other";
        let place = alone.place([if mirrored { -FLANK[0] } else { FLANK[0] }, FLANK[1], FLANK[2]]);
        let is = alone.agrees(c, if mirrored { "hand_end_R" } else { "hand_end_L" }, &place, 0.0);
        assert!(is < 0.004 && alone.hold(c)["reached"] == true, "{c} alone: {is}");
    }
}

/// A copy lists the grips that it plays, and says nothing of one that it leaves out.
#[test]
fn a_copy_that_leaves_a_grip_out_does_not_claim_it() {
    let mut r = handed(FLANK);
    // It comes on from 0.6 s, is firm from 0.8 to 1.2 s and lets go by 1.4 s.
    // The other one is firm for less than the time between two keys.
    r["motion"]["clips"]["press"]["ops"] = json!([
        {"id": "h", "op": "hold", "limb": "hand_L", "to": "skin:body", "at": FLANK, "start": 0.6, "end": 1.4, "ramp": 0.2},
        {"id": "brief", "op": "hold", "limb": "hand_R", "to": "skin:body", "at": [-FLANK[0], FLANK[1], FLANK[2]], "start": 0.6, "end": 1.02, "ramp": 0.205}]);
    let clips = &mut r["motion"]["clips"];
    let part = |a: f64, b: f64| json!({"copy": "press", "timing": [[0, a], [b - a, b]]});
    clips["before"] = part(0.0, 0.5);
    clips["coming"] = part(0.0, 0.75);
    clips["between"] = part(0.0, 0.803);
    clips["during"] = part(0.9, 1.1);
    clips["leaving"] = part(1.25, 2.0);
    clips["after"] = part(1.5, 2.0);
    clips["again"] = json!({"copy": "during", "speed": -1});
    let all = ["press", "before", "coming", "between", "during", "leaving", "after", "again"];
    r["motion"]["include"] = json!(all);
    let f = build(&r, None);
    let ids = |c: &str| f.report.as_array().unwrap().iter().find(|x| x["name"] == c).unwrap()["holds"].as_array().map_or(vec![], |h| h.iter().map(|h| h["id"].as_str().unwrap().to_string()).collect());
    for (c, want) in all.into_iter().zip([&["h", "brief"][..], &[], &[], &["h"], &["h"], &[], &[], &["h"]]) {
        println!("{c}: {:?}", f.report.as_array().unwrap().iter().find(|x| x["name"] == c).unwrap()["holds"]);
        assert_eq!(ids(c), want, "{c}");
        if c != "press" && !want.is_empty() { f.agrees(c, "hand_end_L", &f.place(FLANK), 0.0); }
    }
}

/// A grip that is held out from skin turns with it, and what it is off by is told in full
/// when it can't quite be reached, whatever part of that the dent makes.
#[test]
fn what_is_told_is_the_whole_of_what_is_off() {
    let mut seen = [false; 2];
    for (at, gap) in [(FLANK, 0.03), ([0.25, 0.21, -0.06], 0.0), ([0.24, 0.21, -0.09], 0.0), ([0.24, 0.21, -0.12], 0.0), ([0.2, 0.25, -0.2], 0.02)] {
        let mut r = handed(at);
        if gap > 0.0 { r["motion"]["clips"]["press"]["ops"][0]["gap"] = json!(gap); }
        let f = build(&r, None);
        let p = f.place(at);
        let is = f.agrees("press", "hand_end_L", &p, gap);
        seen[(f.hold("press")["reached"] == true) as usize] = true;
        assert!(is < 0.007 || f.hold("press")["reached"] == false, "{at:?}: {is}");
    }
    assert_eq!(seen, [true; 2], "one that is reached and one that isn't");
}

/// Every limb that may press an area can hold on in a dent that another of them makes.
/// Which one makes it is told by what touches the skin, and not by what might.
#[test]
fn a_limb_that_may_press_still_follows_the_dent_of_another() {
    let mut r = handed(FLANK);
    let one = build(&r, None);
    r["soft"]["side"]["by"] = json!(["fin", "hand"]);
    let f = build(&r, None);
    let is = f.agrees("press", "hand_end_L", &f.place(FLANK), 0.0);
    assert!(is < 0.0054 && f.hold("press")["reached"] == true, "{is}, and 1% of the arm is 0.0054: {}", f.hold("press"));
    let d = len(sub(f.joint("press", "hand_end_L", 1.0), one.joint("press", "hand_end_L", 1.0)));
    assert!(d < 0.01, "{d}");
}

/// The right one of a pair reaches over the back and holds the skin that the left one presses.
#[test]
fn one_of_a_pair_follows_the_dent_of_the_other() {
    let mut r = seal();
    let arm = json!([[0.14, 0.16, -0.05], [-0.02, 0.14, -0.1], [-0.24, 0.0, -0.05], [-0.2, 0.0, 0.0]]);
    r["limbs"] = json!([common::limb("fin", "arm", json!(["r2", "r3", 0.6]), 20.0, 0.8, arm, json!([0.05, 0.04, 0.035, 0.03, 0.025]))]);
    r["motion"]["clips"]["press"]["from"] = json!("rest");
    // The left side explicitly presses with its two opposite Z hinges.
    // The right side is the separate held chain, reaching over the back
    // to a deforming skin patch. No other movement is inherited.
    common::intent(&mut r,"fin_2_L",json!({"type":"hinge","axis":[0,0,1],"min":0,"max":30}));
    common::intent(&mut r,"fin_3_L",json!({"type":"hinge","axis":[0,0,1],"min":-30,"max":0}));
    for name in ["fin_0_R","fin_1_R","fin_2_R","fin_3_R"] {
        common::intent(&mut r,name,common::swing([-1.,0.,0.],[0.,1.,0.],120.,[-90.,90.]));
    }
    r["motion"]["clips"]["press"]["tracks"] = json!({"bone:fin_2_L.rotation": common::press(0.0, 0.0, 30.0), "bone:fin_3_L.rotation": common::press(0.0, 0.0, -30.0)});
    // On the slope of the dent, beside the left one, so that they don't meet. A hold leaves out skin
    // that moves with its own limb, so the place is the one under its tip before anything presses.
    let at = [0.016, 0.491, 0.132];
    r["motion"]["clips"]["press"]["ops"] = json!([{"id": "h", "op": "hold", "limb": "fin_R", "to": "skin:body", "at": at, "end": 2}]);
    let hard = build(&r, None);
    r["soft"] = json!({"side": {"by": ["fin"], "depth": 0.06}});
    let f = build(&r, None);
    let is = f.agrees("press", "fin_end_R", &f.place_in(Some("press"), f.joint("press", "fin_end_R", 0.0)), 0.0);
    let went = len(sub(f.joint("press", "fin_end_R", 1.0), hard.joint("press", "fin_end_R", 1.0)));
    println!("went {went}, off {is}");
    assert!(went > 0.02 && is < 0.006, "went {went}, off {is}");
}

/// Dents are created after holds. Reuse the actual refined patch of each copy
/// rather than inheriting an angular error from the source.
#[test]
fn facing_is_told_after_dents_and_copy_timing() {
    let mut r = handed(FLANK);
    r["motion"]["clips"]["press"]["ops"][0]["turn"] = json!(true);
    r["motion"]["clips"]["quick"] = json!({"copy":"press","speed":2});
    r["motion"]["include"] = json!(["press","quick"]);
    let f=build(&r,None);
    for c in ["press","quick"] {
        let h=f.hold(c);
        assert!(h["finalTurnErrorDegrees"].as_f64().is_some(),"{c}: {h}");
        let limit=if c=="press"{2.0}else{1.0};
        assert!((0.0..=limit).contains(&h["finalTurnWorstAt"].as_f64().unwrap()),"{c}: {h}");
        f.agrees(c,"hand_end_L",&f.place(FLANK),0.0);
    }
}
