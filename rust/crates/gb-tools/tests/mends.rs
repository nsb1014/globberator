//! `motion mend`: a shape for skin that a pose spoils. The changed recipe is exported, and the
//! skin is measured in that file against the same file with its shapes off. What the command
//! says of itself is only read where a test is about what it says.
mod common;
use common::{cli, press, scratch, sitter};
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

struct File { on: GlbAsset, off: GlbAsset, bytes: Vec<u8>, scale: f64 }
fn build(r: &Value) -> File {
    let b = gb_tools::build_asset(&Recipe::from_value(r.clone()).unwrap(), &gb_tools::BuildOptions { texture: 64, ao_rays: 4, triangles: vec![14000, 6000, 2500], ..Default::default() }).unwrap();
    assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
    let (on, mut off) = (GlbAsset::load(&b.glb).unwrap(), GlbAsset::load(&b.glb).unwrap());
    for a in off.glb.json["animations"].as_array_mut().unwrap() { a["channels"].as_array_mut().unwrap().retain(|c| c["target"]["path"] != "weights"); }
    let scale = on.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    File { on, off, bytes: b.glb, scale }
}

/// The skin of one detail level at rest, without the shapes and with them.
struct Skin { rest: Vec<V3>, was: Vec<V3>, now: Vec<V3>, tri: Vec<[usize; 3]> }
impl File {
    fn at(&self, name: &str, lod: usize, t: f64) -> Skin {
        let read = |g: &GlbAsset, clip: Option<&str>| { let m = g.scene(lod, clip, t, false).unwrap().meshes.remove(0);
            (m.positions.chunks_exact(3).map(|c| scale([c[0] as f64, c[1] as f64, c[2] as f64], 1.0 / self.scale)).collect::<Vec<V3>>(), m.indices.chunks_exact(3).map(|c| [0, 1, 2].map(|k| c[k] as usize)).collect::<Vec<_>>()) };
        let (rest, tri) = read(&self.off, None);
        Skin { rest, was: read(&self.off, Some(name)).0, now: read(&self.on, Some(name)).0, tri }
    }
    fn joint(&self, bone: &str) -> V3 { self.joint_at(bone, None, 0.0) }
    fn joint_at(&self, bone: &str, clip: Option<&str>, t: f64) -> V3 { scale(self.on.joint_positions(clip, t).unwrap().into_iter().find(|b| b.0 == bone).unwrap().1, 1.0 / self.scale) }
    fn targets(&self) -> Vec<String> { self.on.glb.json["meshes"][0]["extras"]["targetNames"].as_array().into_iter().flatten().map(|n| n.as_str().unwrap().into()).collect() }
    fn plays(&self, clip: &str) -> bool { self.on.glb.json["animations"].as_array().unwrap().iter().find(|a| a["name"] == clip).unwrap()["channels"].as_array().unwrap().iter().any(|c| c["target"]["path"] == "weights") }
    /// How deep the two are in each other, as `motion touch` measures the file.
    fn overlap(&self, clip: &str, a: &str, b: &str, lod: usize, t: f64) -> f64 {
        let dir = scratch(&format!("mend-{a}-{b}-{lod}-{}-{:x}", (t * 1000.0) as i64, self.bytes.len()));
        std::fs::write(dir.join("a.glb"), &self.bytes).unwrap();
        let v = cli(&["motion", "touch", dir.join("a.glb").to_str().unwrap(), "--between", &format!("{a},{b}"), "--clips", clip, "--lod", &lod.to_string(), "--from", &format!("{}", t - 0.01), "--to", &format!("{}", t + 0.01)]).unwrap();
        v["pairs"][0]["worst"]["depthM"].as_f64().unwrap_or(0.0) / self.scale
    }
}
impl Skin {
    /// The share of its area that the most pressed hundredth of the skin round a place keeps,
    /// and the share of the skin there that has turned over: against the skin round it, as it had not before.
    fn worn(&self, p: &[V3], near: V3, r: f64) -> (f64, f64) {
        // Vertices are split at texture seams, so which way each faces goes by place.
        let key = |p: V3| p.map(|x| (x * 1e5).round() as i64);
        let mut n = std::collections::HashMap::new();
        for t in &self.tri { let c = cross(sub(p[t[1]], p[t[0]]), sub(p[t[2]], p[t[0]])); for v in t { let s = n.entry(key(self.rest[*v])).or_insert([0.0; 3]); *s = add(*s, c); } }
        let (mut all, mut over) = (vec![], 0.0);
        for t in self.tri.iter().filter(|t| t.iter().all(|v| len(sub(self.rest[*v], near)) < r)) {
            let of = |p: &[V3]| cross(sub(p[t[1]], p[t[0]]), sub(p[t[2]], p[t[0]]));
            let whole = len(of(&self.rest));
            let long = (0..3).map(|k| len(sub(self.rest[t[k]], self.rest[t[(k + 1) % 3]]))).fold(0.0, f64::max);
            if whole < 0.05 * long * long { continue; }
            if dot(of(p), of(&self.was)) < 0.0 && dot(of(p), t.iter().fold([0.0; 3], |s, v| add(s, n[&key(self.rest[*v])]))) < 0.0 { over += whole; }
            all.push((len(of(p)) / whole, whole));
        }
        assert!(all.len() > 20, "{} faces", all.len());
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let total: f64 = all.iter().map(|x| x.1).sum();
        let mut sum = 0.0;
        (all.iter().find(|x| { sum += x.1; sum > 0.02 * total }).unwrap().0, over / total)
    }
    fn volume(&self, p: &[V3]) -> f64 { self.tri.iter().map(|t| dot(p[t[0]], cross(p[t[1]], p[t[2]]))).sum::<f64>() / 6.0 }
    /// The furthest that the shapes move any skin which rests here.
    fn moved(&self, here: impl Fn(V3) -> bool) -> f64 { (0..self.rest.len()).filter(|v| here(self.rest[*v])).map(|v| len(sub(self.now[v], self.was[v]))).fold(0.0, f64::max) }
}

/// Run it, and give what it says and the recipe it wrote.
fn mend(name: &str, r: &Value, args: &[&str]) -> (Value, Option<Value>) {
    let dir = scratch(&format!("mend-{name}"));
    let (file, out) = (dir.join("r.json"), dir.join("out"));
    std::fs::write(&file, r.to_string()).unwrap();
    let mut all = vec!["motion", "mend", file.to_str().unwrap()];
    all.extend(args);
    all.extend(["--out", out.to_str().unwrap()]);
    let v = cli(&all).unwrap();
    println!("{name}: {} {} -> {} {} {} {}", v["fits"], v["before"], v["after"], v["shapes"], v["plays"], v["narrowed"]);
    let made = v["candidate"].as_str().map(|p| common::read_json(std::path::Path::new(p)));
    if made.is_some() {
        assert!(std::path::Path::new(v["sheet"].as_str().unwrap()).is_file());
        // The edits give the same recipe as the copy.
        let next = dir.join("next.json");
        cli(&["apply", file.to_str().unwrap(), v["ops"].as_str().unwrap(), "--out", next.to_str().unwrap()]).unwrap();
        assert_eq!(common::read_json(&next)["shapes"], made.as_ref().unwrap()["shapes"]);
        assert_eq!(common::read_json(&next)["motion"], made.as_ref().unwrap()["motion"]);
    }
    assert_eq!(serde_json::from_str::<Value>(&std::fs::read_to_string(&file).unwrap()).unwrap(), *r, "the recipe itself changed");
    (v, made)
}

/// Preserve the matched flipper-press idle underlay: its tail root has
/// a small lateral translation as well as the breathing displacement.
/// This is local to these skin-correction controls, not a new common default.
fn seal() -> Value {
    let mut r=common::seal();
    r["rig"]["constraints"]["tail"]["translation"]=json!([[-0.08,0.08],[-0.12,0.12],[-0.03,0.03]]);
    r
}
fn clip(r:&mut Value, tracks:Value) {
    let rest=r["motion"]["clips"]["press"]["from"]=="rest";
    common::clip(r,tracks);
    if rest {r["motion"]["clips"]["press"]["from"]=json!("rest");}
}

/// A flipper that bends its elbow far, and a walker that bends its knee. Both sides, in turn.
fn elbow() -> Value { let mut r = seal();
    r["rig"]["constraints"]["fin_1_L"]=json!({"type":"hinge","axis":[0,0,1],"min":0,"max":100});
    r["rig"]["constraints"]["fin_1_R"]=json!({"type":"hinge","axis":[0,0,1],"min":-100,"max":0});
    clip(&mut r, json!({"bone:fin_1_L.rotation": press(0.0, 0.0, 100.0), "bone:fin_1_R.rotation": press(0.0, 0.0, -100.0)})); r }
// The old underlay supplied an additional bent standing knee. Author a
// sufficiently deep, symmetric isolated flexion, not 35° on a straight bind.
fn knee() -> Value { let mut r = sitter(); clip(&mut r, json!({"bone:hind_1_L.rotation": press(85.0, 0.0, 0.0), "bone:hind_1_R.rotation": press(85.0, 0.0, 0.0)})); r }

/// The same is asked of an elbow and a knee, on both sides, at every detail level, at the
/// furthest bend, half way to it and between two keys: less pinched, nearer to the volume it
/// has at rest, no face turned over, and the rest of the creature where it was.
#[test]
fn a_far_bend_keeps_more_of_its_skin_and_volume_on_both_sides() {
    for (name, r, bone, reach) in [("elbow", elbow(), "fin_1", 0.09), ("knee", knee(), "hind_1", 0.1)] {
        let (v, made) = mend(name, &r, &["--clip", "press", "--bone", &format!("{bone}_L")]);
        let mut made = made.unwrap();
        assert!(v["fits"] == true && v["shapes"].as_array().unwrap().len() <= 3 && v["plays"] == "in every clip that bends it, on both sides", "{v}");
        // Another clip that bends it as far, faster and out of step, has the same good of it. One
        // that keeps it at bind has none. No standing underlay contributes to the bend.
        made["motion"]["include"] = json!(["press", "quick", "calm"]);
        let track = |k: f64| -> Value { made["motion"]["clips"]["press"]["tracks"][format!("bone:{bone}_L.rotation")].as_array().unwrap().iter().map(|k0| json!([k0[0].as_f64().unwrap() * k, k0[1], k0[2], k0[3]])).collect() };
        let quick = json!({"from": "rest", "length": 0.8, "loop": true, "ground": false, "tracks": {format!("bone:{bone}_L.rotation"): track(0.4)}});
        made["motion"]["clips"]["quick"] = quick;
        let straight = json!([[0, 0, 0, 0]]);
        made["motion"]["clips"]["calm"] = json!({"from": "rest", "length": 1, "loop": true, "ground": false, "tracks": {format!("bone:{bone}_L.rotation"): straight, format!("bone:{bone}_R.rotation"): straight}});
        let f = build(&made);
        for lod in 0..3 {
            for side in ["L", "R"] {
                let mut gained = vec![];
                let near = f.joint(&format!("{bone}_{side}"));
                for t in [1.0, 0.7, 1.0167] {
                    let s = f.at("press", lod, t);
                    let (was, now) = (s.worn(&s.was, near, reach), s.worn(&s.now, near, reach));
                    println!("{name} {side} lod {lod} at {t}: kept {:.3} to {:.3}, over {:.5} to {:.5}, volume {:.6} to {:.6} of {:.6}", was.0, now.0, was.1, now.1, s.volume(&s.was), s.volume(&s.now), s.volume(&s.rest));
                    assert!(now.0 > was.0 - 0.02 && now.1 < 1e-3, "{was:?} {now:?}");
                    if t != 0.7 { gained.push(now.0 - was.0); }
                    let (lost, left) = (s.volume(&s.rest) - s.volume(&s.was), s.volume(&s.rest) - s.volume(&s.now));
                    assert!(left < lost, "{lost} {left}");
                }
                let mean = gained.iter().sum::<f64>() / gained.len() as f64;
                assert!(mean > 0.05, "{name} {side} lod {lod}: {gained:?}");
            }
            let s = f.at("press", lod, 1.0);
            let (l, r) = (f.joint(&format!("{bone}_L")), f.joint(&format!("{bone}_R")));
            assert!(s.moved(|p| len(sub(p, l)) > 0.26 && len(sub(p, r)) > 0.26) < 2e-3);
            // At the same bend the quick clip has the same shape on, and the other side has none.
            let q = f.at("quick", lod, 0.4);
            let (a, b) = (s.moved(|p| p[0] > 0.02), q.moved(|p| p[0] > 0.02));
            assert!((a - b).abs() < 0.05 * a, "{a} {b}");
        }
        assert!(f.at("calm", 0, 0.5).moved(|_| true) < 0.05 * f.at("press", 0, 1.0).moved(|_| true));
    }
}

/// Where two parts press, they press less, at every detail level and between the keys. The
/// shape is that clip's own: the same limb elsewhere has its skin as it was.
#[test]
fn where_two_parts_press_they_go_in_less_in_that_clip_only() {
    // The thigh meets its flank as it folds. Further on it is pressed right in, which is a motion's to mend.
    let mut thigh = sitter();
    // The former stance bent the leg before the extra authored motion. The
    // actual contact needs an explicitly folded hip, knee and hock, with
    // roughly the same observed overlap (old stood at .051m, this .055m).
    clip(&mut thigh, json!({"bone:hind_0_L.rotation":press(-60.0,-14.0,17.0),
        "bone:hind_1_L.rotation":press(75.0,-30.0,-47.0),
        "bone:hind_2_L.rotation":press(-26.0,-2.0,8.0)}));
    for (name, r, limb, bend, left) in [("flipper", seal(), "fin", [0.0, 46.0, 0.0], 0.45), ("thigh", thigh, "hind", [-60.0, -14.0, 17.0], 0.6)] {
        let (v, made) = mend(name, &r, &["--clip", "press", "--between", &format!("{limb}_L,body")]);
        let mut made = made.unwrap();
        assert!(v["shapes"].as_array().unwrap().iter().all(|s| s.get("follow").is_none() && s["keys"].as_u64().unwrap() < 40), "{v}");
        made["motion"]["include"] = json!(["press", "other"]);
        made["motion"]["clips"]["other"] = json!({"from": "rest", "length": 2, "loop": true, "ground": false, "tracks": {format!("bone:{limb}_0_L.rotation"): press(bend[0], bend[1], bend[2])}});
        let (f, hard) = (build(&made), build(&r));
        assert!(f.plays("press") && !f.plays("other"));
        assert!(f.at("other", 0, 1.0).moved(|_| true) < 1e-9);
        for lod in 0..3 { for t in [1.0, 1.0167] {
            let part = format!("{limb}_L");
            let (was, now) = (hard.overlap("press", &part, "body", lod, t), f.overlap("press", &part, "body", lod, t));
            let s = f.at("press", lod, t);
            println!("{name} lod {lod} at {t}: {was:.4} to {now:.4}, moved {:.4}, far {:.5}", s.moved(|_| true), s.moved(|p| p[0] < -0.08));
            assert!(was > 0.015 && now < left * was, "{was} {now}");
            assert!(s.moved(|p| p[0] < -0.08) < 1e-3);
        } }
        // It comes on and goes off with the press, without a jump, and the loop closes.
        let on: Vec<f64> = (0..=60).map(|i| f.at("press", 0, i as f64 / 30.0).moved(|_| true)).collect();
        let most = on.iter().copied().fold(0.0, f64::max);
        assert!(on.windows(2).all(|w| (w[1] - w[0]).abs() < 0.45 * most) && (on[0] - on[60]).abs() < 1e-4, "{on:?}");
    }
}

/// It counts what is there already, takes its place again when it is run again, and keeps off
/// skin that is protected. Its places can be edited like any shape's.
#[test]
fn it_adds_to_what_is_there_and_leaves_what_is_protected() {
    let mut r = elbow();
    let (_, plain) = mend("plain", &r, &["--clip", "press", "--bone", "fin_1_L"]);
    let plain = plain.unwrap();
    let (_, again) = mend("again", &plain, &["--clip", "press", "--bone", "fin_1_L"]);
    assert_eq!(again.unwrap(), plain);
    // The right side gives the same shape, written for the left.
    let (_, right) = mend("right", &r, &["--clip", "press", "--bone", "fin_1_R"]);
    let (a, b) = (build(&plain).at("press", 0, 1.0), build(&right.unwrap()).at("press", 0, 1.0));
    // The two files don't keep the same vertices, so each is held against the nearest at rest.
    for v in (0..a.rest.len()).step_by(7) {
        let w = (0..b.rest.len()).min_by(|x, y| len(sub(b.rest[*x], a.rest[v])).total_cmp(&len(sub(b.rest[*y], a.rest[v])))).unwrap();
        if len(sub(b.rest[w], a.rest[v])) < 0.003 { let far = len(sub(sub(a.now[v], a.was[v]), sub(b.now[w], b.was[w]))); assert!(far < 0.012, "{far} at {:?}", a.rest[v]); }
    }
    // One of your own that swells on the same bend is counted and not undone.
    let baseline = build(&r);
    let j = baseline.joint("fin_1_L");
    r["shapes"] = json!({"own": {"pair": true, "follow": {"bones": ["fin_1"], "by": [0, 0, 90]}, "ops": [{"op": "inflate", "mask": {"sphere": [j[0], j[1] + 0.02, j[2]]}, "radius": 0.08, "falloff": 0.06, "strength": 0.02}]}});
    let (v, both) = mend("both", &r, &["--clip", "press", "--bone", "fin_1_L"]);
    let both = both.unwrap();
    assert!(both["shapes"]["own"] == r["shapes"]["own"] && v["after"]["volume"].as_f64().unwrap() > v["before"]["volume"].as_f64().unwrap());
    assert!(build(&both).targets().iter().any(|n| n == "own_L"));
    // Protected skin stays, also under a new shape.
    let s = a;
    let far = (0..s.rest.len()).filter(|v| s.rest[*v][0] > 0.0).max_by(|a, b| len(sub(s.now[*a], s.was[*a])).total_cmp(&len(sub(s.now[*b], s.was[*b])))).unwrap();
    let shift = 0.45 - baseline.joint("belly")[1];
    let p = s.rest[far];
    r = elbow();
    r["pads"] = json!({"rest": {"mask": {"sphere": [0, 0.2, 0]}, "radius": 0.05, "depth": 0.003, "protect": [{"mask": {"sphere": [p[0], p[1] + shift, p[2]]}, "radius": 0.03, "band": 0.02}]}});
    let (v, held) = mend("held", &r, &["--clip", "press", "--bone", "fin_1_L"]);
    if let Some(held) = held {
        let h = build(&held).at("press", 0, 1.0);
        assert!(s.moved(|q| len(sub(q, p)) < 0.025) > 0.01 && h.moved(|q| len(sub(q, p)) < 0.025) < 1e-4);
    } else { assert!(v["reason"].is_string() || v["because"].is_string() || v["worseAt"].is_object(),"{v}"); }
    // Half as much of every move is half the shape.
    let mut half = plain.clone();
    for (_, s) in half["shapes"].as_object_mut().unwrap() { for row in s["moves"]["at"].as_array_mut().unwrap() { for k in 3..6 { row[k] = json!(row[k].as_f64().unwrap() * 0.5); } } }
    let h = build(&half).at("press", 0, 1.0);
    let (x, y) = (s.moved(|_| true), h.moved(|_| true));
    assert!((y / x - 0.5).abs() < 0.02, "{x} {y}");
}

/// Skin that gives, but not far enough, is counted as it lies after it gave. The shape takes on
/// what is left, and the dent isn't made twice.
#[test]
fn it_takes_on_what_soft_skin_leaves() {
    let mut r = seal();
    r["soft"] = json!({"side": {"by": ["fin"], "depth": 0.018}});
    let (v, made) = mend("soft", &r, &["--clip", "press", "--between", "fin_L,body"]);
    assert!(v["fits"] == true, "{v}");
    let (bare, soft, both) = (build(&seal()), build(&r), build(&made.unwrap()));
    assert!(both.targets().iter().any(|t| t.starts_with("soft_")) && both.targets().iter().any(|t| t.starts_with("mend_")));
    for lod in 0..3 {
        let [a, b, c] = [&bare, &soft, &both].map(|f| f.overlap("press", "fin_L", "body", lod, 1.0));
        println!("lod {lod}: {a:.4}, soft {b:.4}, both {c:.4}, moved {:.4}", both.at("press", lod, 1.0).moved(|_| true));
        assert!(b < 0.8 * a && c < 0.5 * b, "{a} {b} {c}");
        assert!(both.at("press", lod, 1.0).moved(|_| true) < 1.3 * a);
    }
}

/// A dent fills again after the limb has left, and other than it did without the shape. That is
/// looked at too, though the shape is off by then. A clip that isn't included is said to be left.
#[test]
fn it_looks_on_while_a_dent_fills_again() {
    let mut r = seal();
    // Unlike the short matched press, a four-second one-shot includes
    // a full continuing idle head swing; the inner fin joints remain
    // at bind, as in the matched press control.
    r["rig"]["constraints"]["head"]["cone"]=json!(35);
    r["limbs"][0]["articulation"]["joints"]=json!([{"type":"fixed"},{"type":"fixed"}]);
    r["motion"]["clips"]["press"]["length"] = json!(4);
    r["motion"]["clips"]["press"]["loop"] = json!(false);
    r["motion"]["clips"]["spare"] = r["motion"]["clips"]["press"].clone();
    let times = |release: f64| {
        let mut r = r.clone();
        r["soft"] = json!({"side": {"by": ["fin"], "depth": 0.018, "release": release}});
        let (v, made) = mend(&format!("release{}", (release * 10.0) as i32), &r, &["--clip", "press", "--between", "fin_L,body"]);
        assert!(v["fits"] == true && v["checked"]["not"] == json!(["spare"]), "{v}");
        let made = made.unwrap();
        let off = made["motion"]["clips"]["press"]["tracks"].as_object().unwrap().iter().filter(|t| t.0.starts_with("shape:"))
            .flat_map(|t| t.1.as_array().unwrap()).filter(|k| k[1] != 0.0).map(|k| k[0].as_f64().unwrap()).fold(0.0, f64::max);
        let (was, now) = (build(&r), build(&made));
        // The file itself: when is the skin last other than it was?
        let last = (0..80).map(|k| k as f64 * 0.05).filter(|t| {
            let (a, b) = (was.at("press", 0, *t), now.at("press", 0, *t));
            // The two have their triangles taken out a little otherwise, so a place is found by where it rests.
            let key = |p: V3| p.map(|x| (x * 1e5).round() as i64);
            let there: std::collections::HashMap<_, V3> = a.rest.iter().map(|p| key(*p)).zip(a.now).collect();
            let both: Vec<f64> = b.rest.iter().zip(&b.now).filter_map(|(p, n)| there.get(&key(*p)).map(|m| len(sub(*m, *n)))).collect();
            assert!(both.len() > b.rest.len() / 2, "{} of {}", both.len(), b.rest.len());
            both.into_iter().any(|d| d > 2e-3)
        }).fold(0.0, f64::max);
        (off, last, v["checked"]["clips"][0]["to"].as_f64().unwrap())
    };
    let (quick, slow) = (times(0.0), times(0.8));
    println!("{quick:?} {slow:?}");
    // The shapes are off at the same time in both, and only the slow one is still filling.
    assert!(slow.1 > slow.0 + 0.1 && slow.1 > quick.1 + 0.1, "{quick:?} {slow:?}");
    for (_, last, checked) in [quick, slow] { assert!(checked >= last - 1e-6, "{quick:?} {slow:?}"); }
}

/// An authored repeating press must be mended without changing its
/// joint trajectory. Keep the original source depth and improvement
/// criteria on a known strong contact rather than a generated gait.
#[test]
fn an_authored_cyclic_press_is_mended_without_moving_the_joints() {
    let mut r = seal();
    r["motion"]["clips"]["press"]["from"]=json!("rest");
    let (v, made) = mend("press", &r, &["--clip", "press", "--between", "fin_L,body"]);
    let t = v["time"].as_f64().unwrap();
    let (f, hard) = (build(&made.unwrap()), build(&r));
    let (was, now) = (hard.overlap("press", "fin_L", "body", 0, t), f.overlap("press", "fin_L", "body", 0, t));
    println!("{was} {now}");
    assert!(was > 0.01 && now < 0.8 * was);
    // The authored bone trajectory remains exactly the same.
    let bones = |f: &File| f.on.joint_positions(Some("press"), t).unwrap();
    for (a, b) in bones(&f).iter().zip(&bones(&hard)) { assert!(len(sub(a.1, b.1)) < 1e-5, "{}", a.0); }
}

/// What can't or shouldn't be mended is said, and nothing is written.
#[test]
fn it_says_when_a_shape_is_not_the_answer() {
    // Bent only a little, the skin is sound.
    let mut r = elbow();
    clip(&mut r, json!({"bone:fin_1_L.rotation": press(0.0, 0.0, 25.0)}));
    let (v, made) = mend("sound", &r, &["--clip", "press", "--bone", "fin_1_L"]);
    assert!(made.is_none() && v["reason"]=="withinSolverTolerance", "{v}");
    let (v, made) = mend("apart", &r, &["--clip", "press", "--between", "fin_L,body"]);
    assert!(made.is_none() && v["reason"]=="noOverlapAtSamples", "{v}");
    // Folded back right through the body: a shape would have to move the body out of the way.
    // The deliberately extreme Y turn is part of this negative geometry test.
    r["limbs"][0]["articulation"]["first"]=common::swing([1.,0.,0.],[0.,1.,0.],110.,[-60.,60.]);
    clip(&mut r, json!({"bone:fin_0_L.rotation": press(0.0, 110.0, 0.0)}));
    let (v, made) = mend("through", &r, &["--clip", "press", "--between", "fin_L,body"]);
    assert!(made.is_none() && v["fits"] == false && v["reason"]=="noCandidateWithinConstraints", "{v}");
    // Past the limit of the joint the clip is wrong, and it says that first.
    let mut r = elbow();
    // One explicit signed authority source per joint: the narrow local hinge below.
    // The actual local authority now refuses this illegal signed fold
    // before a corrective shape can be fitted to hide it.
    r["rig"]["constraints"]["fin_1_L"]["max"]=json!(20);
    r["rig"]["constraints"]["fin_1_R"]["min"]=json!(-20);
    let d=scratch("mend-limit");
    let file=d.join("r.json");
    let out=d.join("out");
    std::fs::write(&file,r.to_string()).unwrap();
    let e=cli(&["motion","mend",file.to_str().unwrap(),"--clip","press","--bone","fin_1_L","--out",out.to_str().unwrap()]).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"motion.jointIntent");assert!(matches!(d.id.as_str(),"fin_1_L"|"fin_1_R"));assert!(d.received.is_some());assert!(!out.exists());
    let dir = scratch("mend-refused");
    let file = dir.join("r.json");
    std::fs::write(&file, elbow().to_string()).unwrap();
    let file = file.to_str().unwrap();
    for (args,code,path) in [
        (vec![file,"--clip","press"],"argument.missing","arguments"),
        (vec![file,"--clip","press","--bone","fin_1_L","--between","fin_L,body"],"mend.selection","--bone/--between"),
        (vec![file,"--clip","press","--bone","wing"],"mend.unknownBone","--bone"),
        (vec![file,"--clip","press","--bone","fin_2_L"],"mend.insufficientBend","--bone"),
        (vec![file,"--clip","press","--bone","fin_1_L","--shapes","9"],"mend.shapeCount","--shapes"),
        (vec![file,"--clip","press","--between","fin,body"],"mend.pairCount","--between"),
        (vec!["a.glb","--clip","press","--bone","fin_1_L"],"mend.inputKind","input"),
    ] {
        let mut all=vec!["motion","mend"];all.extend(&args);
        let e=cli(&all).unwrap_err();
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),(code,path));
        if code=="argument.missing" { assert!(d.received.is_none()); assert_eq!(d.allowed["anyOf"],json!([{"required":["--bone"]},{"required":["--between"]}])); continue; }
        let got=d.received.as_ref().unwrap();
        match code {
            "mend.selection"=>{assert_eq!(got["--bone"].is_null(),args.len()==3);assert_eq!(got["--between"].is_null(),args.len()==3);},
            "mend.unknownBone"=>assert_eq!(got,"wing"),
            "mend.insufficientBend"=>{assert_eq!(got["bone"],"fin_2_L");assert!(got["degrees"].as_f64().unwrap()<5.0);},
            "mend.shapeCount"=>{assert_eq!(got,"9");assert_eq!(d.allowed["maximum"],6);},
            "mend.pairCount"=>{assert_eq!(got["selection"],"fin,body");assert_eq!(got["pairs"].as_array().unwrap().len(),2);},
            "mend.inputKind"=>assert_eq!(got,"a.glb"),
            _=>unreachable!(),
        }
    }
}

/// The other side gets the shape only if it is alike. If not, that is said, and it can have its own.
#[test]
fn a_side_that_is_not_alike_gets_a_shape_of_its_own() {
    // Bone just under the skin of the right elbow, and none on the left.
    let mut r = elbow();
    let baseline = build(&r);
    let shift = 0.45 - baseline.joint("belly")[1];
    let j = baseline.joint("fin_1_R");
    r["pads"] = json!({"rest": {"mask": {"sphere": [0, 0.2, 0]}, "radius": 0.05, "depth": 0.003, "protect": [{"mask": {"sphere": [j[0], j[1] + shift - 0.05, j[2]]}, "radius": 0.05, "band": 0.03}]}});
    let (v, one) = mend("alone", &r, &["--clip", "press", "--bone", "fin_1_L"]);
    let one = one.unwrap();
    assert!(v["otherSide"]["bone"] == "fin_1_R" && v["plays"] == "in every clip that bends it", "{v}");
    assert!(one["shapes"].as_object().unwrap().iter().all(|(k, s)| k.starts_with("mend_fin_1_L") && s.get("pair").is_none()));
    let f = build(&one);
    for lod in 0..3 { let s = f.at("press", lod, 1.0); assert!(s.moved(|p| p[0] > 0.02) > 0.01 && s.moved(|p| p[0] < -0.02) < 1e-6); }
    // Then the other one. Neither takes the place of the other, whatever comes of it.
    let (v, two) = mend("alone-too", &one, &["--clip", "press", "--bone", "fin_1_R"]);
    if let Some(two) = two {
        assert!(one["shapes"].as_object().unwrap().iter().all(|(k, s)| two["shapes"][k] == *s) && two["shapes"].as_object().unwrap().keys().any(|k| k.starts_with("mend_fin_1_R")));
        assert!(build(&two).at("press", 0, 1.0).moved(|p| len(sub(p, [j[0], j[1] - 0.05, j[2]])) < 0.04) < 1e-4);
    } else { assert!(v["because"].is_string() || v["worseAt"].is_object() || v["reason"]=="noCandidateWithinConstraints", "{v}"); }
}

/// A shape that comes on with a bend would come on in every clip. Where that pushes skin into
/// other skin it is kept to the clip it was made for, and the other clip is as it was.
#[test]
fn it_is_kept_from_a_clip_in_which_it_does_harm() {
    let mut r = elbow();
    // The same bend while the whole flipper lies against the side.
    r["motion"]["include"] = json!(["press", "tuck"]);
    r["motion"]["clips"]["tuck"] = json!({"length": 2, "loop": true, "ground": false, "tracks": {"bone:fin_0_L.rotation": press(0.0, 46.0, 0.0), "bone:fin_1_L.rotation": press(0.0, 0.0, 80.0)}});
    let (v, made) = mend("tuck", &r, &["--clip", "press", "--bone", "fin_1_L"]);
    let made = made.unwrap();
    assert!(v["plays"] == "in this clip only" && v["narrowed"]["because"]["clip"] == "tuck", "{v}");
    let f = build(&made);
    assert!(f.plays("press") && !f.plays("tuck"));
    let near = f.joint("fin_1_L");
    for lod in 0..3 {
        let s = f.at("press", lod, 1.0);
        assert!(s.worn(&s.now, near, 0.09).0 > s.worn(&s.was, near, 0.09).0 + 0.05 && f.at("tuck", lod, 0.65).moved(|_| true) < 1e-9);
    }
    // What it was kept from is there: the same places on the bend push the flipper further in.
    let mut free = made.clone();
    free["motion"] = r["motion"].clone();
    let (_, whole) = mend("no-tuck", &elbow(), &["--clip", "press", "--bone", "fin_1_L"]);
    free["shapes"] = whole.unwrap()["shapes"].clone();
    let (was, now) = (build(&r).overlap("tuck", "fin_L", "body", 0, 0.65), build(&free).overlap("tuck", "fin_L", "body", 0, 0.65));
    println!("{was} {now}");
    assert!(now > was + 1.5e-3);
}

/// What only meets between two keys is found, and so is a span that has no key in it. A touch
/// at the ends of a loop is mended at both ends, and the middle of the clip stays as it was.
#[test]
fn it_sees_between_the_keys_and_over_the_ends_of_a_loop() {
    let mut r = seal();
    // The flipper goes past the side from one key to the next. This
    // crossing deliberately combines large Y and Z turns, beyond ordinary press.
    r["limbs"][0]["articulation"]["first"]=common::swing([1.,0.,0.],[0.,1.,0.],100.,[-60.,60.]);
    clip(&mut r, json!({"bone:fin_0_L.rotation": [[0, 0, 0, 0], [0.9, 0, 0, -70], [1.0, 0, 46, -70], [1.0 + 1.0 / 30.0, 0, 46, 70], [1.2, 0, 0, 70], [2, 0, 0, 0]]}));
    let hard = build(&r);
    let mid = 1.0 + 0.5 / 30.0;
    let was = hard.overlap("press", "fin_L", "body", 0, mid);
    assert!(was > 0.015, "{was}");
    let whole = mend("past", &r, &["--clip", "press", "--between", "fin_L,body"]).0;
    assert!(whole["reason"]!="noOverlapAtSamples", "{whole}");
    let (v, made) = mend("past-span", &r, &["--clip", "press", "--between", "fin_L,body", "--from", "1.01", "--to", "1.02"]);
    let now = build(&made.unwrap()).overlap("press", "fin_L", "body", 0, mid);
    println!("{was} {now}");
    assert!(now < 0.75 * was, "{was} {now} {v}");

    clip(&mut r, json!({"bone:fin_0_L.rotation": [[0, 0, 46, 0], [0.4, 0, 0, 0], [1.6, 0, 0, 0], [2, 0, 46, 0]]}));
    let (hard, f) = (build(&r), build(&mend("seam", &r, &["--clip", "press", "--between", "fin_L,body"]).1.unwrap()));
    for lod in 0..3 {
        for t in [0.02, 1.98] { let (a, b) = (hard.overlap("press", "fin_L", "body", lod, t), f.overlap("press", "fin_L", "body", lod, t)); assert!(a > 0.015 && b < 0.5 * a, "{a} {b}"); }
        let (a, b) = (f.at("press", lod, 0.0), f.at("press", lod, 2.0));
        assert!((a.moved(|_| true) - b.moved(|_| true)).abs() < 1e-5 && f.at("press", lod, 1.0).moved(|_| true) < 1e-9);
    }
}

/// What is set into the skin as it is built is left as it is. Pushed further in, that much more
/// is put right, and not all of it.
#[test]
fn what_is_built_in_is_a_start_and_no_excuse() {
    let stone = |by: f64| {
        let mut r = seal();
        r["parts"] = json!([{"uid": "stone", "part": "prims", "surface": "separate", "orient": "surface", "mount": {"bind": ["r1", "r2", 0.9], "theta": 0}, "params": {"joint": true, "shapes": [{"type": "ellipsoid", "center": [0, 0.04, 0], "radii": [0.07, 0.07, 0.07]}]}}]);
        r["rig"]["constraints"]["stone"]=json!({"translation":[[-by,0],[0,0],[0,0]]});
        clip(&mut r, json!({"bone:stone.translation": [[0, 0, 0, 0], [0.4, 0, 0, 0], [0.8, -by, 0, 0], [1.2, -by, 0, 0], [1.6, 0, 0, 0], [2, 0, 0, 0]]}));
        r
    };
    let set = |f: &File, t: f64| {
        let dir = scratch("mend-stone");
        std::fs::write(dir.join("a.glb"), &f.bytes).unwrap();
        cli(&["motion", "touch", dir.join("a.glb").to_str().unwrap(), "--between", "body,stone", "--from", &format!("{}", t - 0.01), "--to", &format!("{}", t + 0.01)]).unwrap()["pairs"][0]["worst"]["setInM"].as_f64().unwrap() / f.scale
    };
    let hard = build(&stone(0.025));
    let (_, made) = mend("stone", &stone(0.025), &["--clip", "press", "--between", "stone,body"]);
    let f = build(&made.unwrap());
    let (start, was, now) = (set(&hard, 0.01), set(&hard, 1.0), set(&f, 1.0));
    println!("built {start}, was {was}, now {now}");
    assert!(was > start + 0.015 && now < was - 0.6 * (was - start) && now > start - 0.012, "{start} {was} {now}");
    // Where it only sits, the body still bends a little from how it was built, which presses the
    // rim. No more than that is moved, and what is set in stays so.
    let (_, made) = mend("sits", &stone(0.0), &["--clip", "press", "--between", "stone,body"]);
    if let Some(made) = made {
        let f = build(&made);
        assert!(f.at("press", 0, 1.0).moved(|_| true) < 0.007 && (set(&f, 1.0) - start).abs() < 5e-3);
    }
}

/// Only a shape that says it was made here, for the same question, is replaced. A track of one
/// that is gone is taken out of every clip.
#[test]
fn it_replaces_only_its_own() {
    let r = seal();
    let args = ["--clip", "press", "--between", "fin_L,body"];
    let one = mend("mine", &r, &args).1.unwrap();
    assert!(one["shapes"].as_object().unwrap().values().all(|s| s["mend"] == json!({"clip": "press", "between": "fin_L,body"})));
    assert_eq!(mend("mine-again", &one, &args).1.unwrap(), one);
    // With fewer shapes, no track of the last one is left behind in this or any other clip.
    let last = one["shapes"].as_object().unwrap().keys().last().unwrap().clone();
    let mut two = one.clone();
    two["motion"]["include"] = json!(["press", "other"]);
    two["motion"]["clips"]["other"] = json!({"from": "rest", "length": 2, "loop": true, "ground": false, "tracks": {"bone:head.rotation": press(0.0, 5.0, 0.0), format!("shape:{last}"): [[0, 0], [1, 0.5], [2, 0]]}});
    let mut fewer = args.to_vec();
    fewer.extend(["--shapes", "1"]);
    let made = mend("fewer", &two, &fewer).1.unwrap();
    assert!(made["shapes"].as_object().unwrap().len() == 1 && !made["motion"].to_string().contains(&format!("shape:{last}")), "{}", made["motion"]);
    assert!(made["motion"]["clips"]["other"]["tracks"].get("bone:head.rotation").is_some());
    build(&made);
    // Yours, or one for another question.
    let file = scratch("mend-yours").join("r.json");
    let refused=|r:&Value,args:&[&str]| {
        std::fs::write(&file,r.to_string()).unwrap();let mut all=vec!["motion","mend",file.to_str().unwrap()];all.extend(args);let e=cli(&all).unwrap_err();
        e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap().clone()
    };
    let mut yours = one.clone();
    for (_, s) in yours["shapes"].as_object_mut().unwrap() { s.as_object_mut().unwrap().remove("mend"); }
    let e = refused(&yours, &args);
    assert_eq!((e.code,e.path.as_str()),("mend.shapeOccupied","/shapes/mend_fin_L_body_1"));assert!(e.received.as_ref().unwrap()["mend"].is_null());assert_eq!(e.allowed["availableIdRequired"],true);
    let mut other = one.clone();
    other["motion"]["clips"]["again"] = other["motion"]["clips"]["press"].clone();
    let e = refused(&other, &["--clip", "again", "--between", "fin_L,body"]);
    assert_eq!(e.code,"mend.shapeOccupied");assert_eq!(e.received.as_ref().unwrap()["mend"],json!({"between":"fin_L,body","clip":"press"}));assert_eq!(e.allowed["requestedMend"]["clip"],"again");
}

#[test]
fn mend_between_refuses_blended_destination() {
    let mut r=seal();
    r["motion"]["clips"]["second"]=r["motion"]["clips"]["press"].clone();
    r["motion"]["clips"]["mixed"]=json!({"blend":["press","second"],"weight":0.5});
    let tmp=scratch("mend-blend"); let file=tmp.join("r.json"); common::write_json(&file,&r);
    let out=tmp.join("out");
    let e=cli(&["motion","mend",file.to_str().unwrap(),"--clip","mixed","--between","fin_L,body","--out",out.to_str().unwrap()]).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("mend.blendedClip","/motion/clips/mixed/blend"));assert_eq!(d.received,Some(json!(["press","second"])));
    assert!(!out.exists());
}

/// `moves` can be written by hand, and a mistake in one is named with where it is.
#[test]
fn places_are_a_shape_that_anyone_can_write() {
    let with = |s: Value| { let mut r = elbow(); r["shapes"] = json!({"x": s}); r["motion"]["clips"]["press"]["tracks"] = json!({"shape:x": [[0, 0], [1, 1], [2, 0]]}); r };
    let f = build(&with(json!({"moves": {"reach": 0.1, "at": [[0.27, 0.45, 0.05, 0.03, 0, 0]]}, "pair": true})));
    for lod in 0..3 {
        let s = f.at("press", lod, 1.0);
        let (l, r) = (s.moved(|p| p[0] > 0.02), s.moved(|p| p[0] < -0.02));
        assert!((l - 0.03).abs() < 0.002 && (l - r).abs() < 0.002 && s.moved(|p| p[2] > 0.17) < 1e-6, "lod {lod}: {l} {r}");
    }
    let fails=|s:Value| {
        let e=gb_tools::build_asset(&Recipe::from_value(with(s)).unwrap(),&Default::default()).err().unwrap();
        e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap().clone()
    };
    for (s,code,path,received,key,bound) in [
        (json!({"moves":{"at":[[0,0,0,0,0,0]]}}),"recipe.invalidField","/shapes/x/moves/reach",None,"minimum",json!(1e-6)),
        (json!({"moves":{"reach":0.1,"at":[]}}),"recipe.invalidField","/shapes/x/moves/at",Some(json!([])),"minItems",json!(1)),
        (json!({"moves":{"reach":0.1,"at":[[0,0,0,1]]}}),"recipe.invalidField","/shapes/x/moves/at/0",Some(json!([0,0,0,1])),"minItems",json!(6)),
        (json!({"moves":{"reach":0.1,"at":vec![[0;6];401]}}),"recipe.invalidField","/shapes/x/moves/at",Some(json!(vec![[0;6];401])),"maxItems",json!(400)),
        (json!({"moves":{"reach":0.1,"at":[[3,3,3,0.1,0,0]]}}),"shape.missesSkin","/shapes/x",Some(json!(0)),"minimum",json!(1)),
        (json!({"moves":{"reach":0.1,"at":[[0.27,0.45,0.05,0.03,0,0]]},"follow":{"bones":["head"],"by":[20,0,0],"from":1.0}}),"recipe.invalidField","/shapes/x/follow/from",Some(json!(1.0)),"maximum",json!(0.95)),
    ] {let d=fails(s);assert_eq!((d.code,d.path.as_str(),d.received.clone()),(code,path,received));assert_eq!(d.allowed[key],bound);}
}

/// An upright body whose arms are built this far out from hanging, and a four-legged one whose hind
/// legs are built this far back. The clip then brings the first to its sides and the second back.
// These paired pose/skin comparisons were fitted to the explicit rounded-end shape.
fn upright(deg: f64, by: f64) -> Value {
    let (s, c) = deg.to_radians().sin_cos();
    let seg = |l: f64, z: f64| json!([l * s, -l * c, z]);
    let mut r = json!({"format": "globberator.recipe", "version": 1, "name": "upright", "clay": {"voxel": 0.014, "smoothing": 3, "weightFalloff": 0.02},
        "spine": [{"id": "s0", "y": 0.9, "z": 0, "w": 0.15, "h": 0.12}, {"id": "s1", "y": 1.1, "z": 0, "w": 0.14, "h": 0.11}, {"id": "s2", "y": 1.32, "z": 0, "w": 0.17, "h": 0.12}, {"id": "s3", "y": 1.45, "z": 0, "w": 0.13, "h": 0.1}, {"id": "s4", "y": 1.6, "z": 0, "w": 0.07, "h": 0.07}],
        "rig": {"spine": [{"name": "pelvis", "station": "s0"}, {"name": "belly", "station": "s1"}, {"name": "chest", "station": "s2"}, {"name": "head", "station": "s4"}]},
        "body": {"part": "spine_body", "params": {"caps": "round", "samples": 48, "blend": 0.05}}, "parts": [],
        "limbs": [{"uid": "arm", "role": "arm", "generator": "chain", "mirror": true, "mount": {"bind": ["s2", "s3", 0.7], "theta": 10, "depth": 0.75, "frame": "world"},
            "segments": [seg(0.28, 0.0), seg(0.25, 0.0)], "radii": [0.08, 0.06, 0.045], "rootBlend": 0.05}]});
    r["rig"]["constraints"]["arm_0_L"]=json!({"type":"hinge","axis":[0,0,1],"min":-by,"max":0});
    r["rig"]["constraints"]["arm_0_R"]=json!({"type":"hinge","axis":[0,0,1],"min":0,"max":by});
    clip(&mut r, json!({"bone:arm_0_L.rotation": press(0.0, 0.0, -by), "bone:arm_0_R.rotation": press(0.0, 0.0, by)}));
    r["motion"]["clips"]["press"]["from"]=json!("rest");
    r
}
fn striding(deg: f64, by: f64) -> Value {
    let (s, c) = deg.to_radians().sin_cos();
    // Turned about the axis across the body, as the joint turns it.
    let seg = |x: f64, y: f64, z: f64| json!([x, y * c - z * s, y * s + z * c]);
    let mut r = json!({"format": "globberator.recipe", "version": 1, "name": "striding", "clay": {"voxel": 0.014, "smoothing": 3, "weightFalloff": 0.02},
        "spine": [{"id": "s1", "y": 0.74, "z": -0.42, "w": 0.15, "h": 0.17}, {"id": "s2", "y": 0.74, "z": -0.1, "w": 0.16, "h": 0.17}, {"id": "s3", "y": 0.76, "z": 0.25, "w": 0.15, "h": 0.19}, {"id": "s5", "y": 1.0, "z": 0.6, "w": 0.07, "h": 0.08}],
        "rig": {"spine": [{"name": "pelvis", "station": "s1"}, {"name": "belly", "station": "s2"}, {"name": "chest", "station": "s3"}, {"name": "head", "station": "s5"}]},
        "body": {"part": "spine_body", "params": {"caps": "round", "samples": 48, "blend": 0.05}}, "parts": [],
        "limbs": [{"uid": "hind", "role": "arm", "generator": "chain", "mirror": true, "mount": {"bind": ["s1", "s2", 0.1], "theta": -20, "depth": 0.55, "frame": "world"},
            "segments": [seg(0.03, -0.3, 0.08), seg(0.0, -0.28, -0.12)], "radii": [0.1, 0.07, 0.045], "rootBlend": 0.06}]});
    for side in ["L","R"] {
        r["rig"]["constraints"][format!("hind_0_{side}")]=json!({"type":"hinge","axis":[1,0,0],"min":0,"max":by});
    }
    clip(&mut r, json!({"bone:hind_0_L.rotation": press(by, 0.0, 0.0), "bone:hind_0_R.rotation": press(by, 0.0, 0.0)}));
    r["motion"]["clips"]["press"]["from"]=json!("rest");
    r
}

/// The same with the first joint of its limbs where the limb starts. A build looks for the middle of
/// the flesh, which is elsewhere for a limb that was built another way round.
fn pinned(mut r: Value, bone: &str) -> Value {
    let lay = gb_rig::layout::layout(&Recipe::from_value(r.clone()).unwrap()).unwrap();
    for (j, side) in lay.joins.iter().zip(["L", "R"]) { r["rig"]["pivots"][format!("{bone}_{side}")] = json!(j.root); }
    r
}

/// How far the skin round a joint is from the skin of a body that was built in the pose, by the
/// nineteenth twentieth of that body's skin. The crease, below a hanging shoulder and behind a hip that
/// swings back, is left out.
fn from_built(s: &Skin, p: &[V3], joint: V3, built: &Skin, there: V3, reach: f64, crease: V3) -> f64 {
    let flat: Vec<f32> = p.iter().flat_map(|p| sub(*p, joint).map(|x| x as f32)).collect();
    let tri: Vec<u32> = s.tri.iter().flatten().map(|v| *v as u32).collect();
    let skin = gb_core::bvh::Bvh::new(&flat, &tri);
    let mut d: Vec<f64> = built.rest.iter().map(|q| sub(*q, there)).filter(|q| len(*q) < reach && dot(*q, crease) < 0.0).map(|q| skin.closest(q, 1.0, |_, _| true).unwrap().t).collect();
    assert!(d.len() > 60, "{}", d.len());
    d.sort_by(f64::total_cmp);
    d[d.len() * 19 / 20]
}

/// A shoulder that is built out and hangs, and a hip that swings back. The skin has to come nearer to that of
/// the same body built in the pose, which the tool never sees, on both sides and at every
/// detail level. The coarsest has few corners to round a small shoulder with. At rest, and away from the joint, nothing moves.
#[test]
fn a_shoulder_and_a_hip_keep_the_form_they_were_built_with() {
    for (name, bone, r, posed, reach, crease, most) in [("upright", "arm_0", upright(70.0, 50.0), upright(20.0, 0.0), 0.16, [0.0, -1.0, 0.0], [0.8, 0.8, 1.0]), ("striding", "hind_0", striding(0.0, 40.0), striding(40.0, 0.0), 0.17, [0.0, 0.0, -1.0], [0.6; 3])] {
        let (r, posed) = (pinned(r, bone), pinned(posed, bone));
        let (v, made) = mend(name, &r, &["--clip", "press", "--bone", &format!("{bone}_L"), "--form"]);
        let made = made.unwrap_or_else(|| panic!("{v}"));
        assert!(v["plays"] == "in every clip that bends it, on both sides" && v["offClay"]["afterM"].as_f64() < v["offClay"]["beforeM"].as_f64(), "{v}");
        let (f, b) = (build(&made), build(&posed));
        for lod in 0..3 {
            let (s, built) = (f.at("press", lod, 1.0), b.at("press", lod, 0.0));
            for side in ["L", "R"] {
                let (j, k) = (f.joint_at(&format!("{bone}_{side}"), Some("press"), 1.0), b.joint(&format!("{bone}_{side}")));
                let (was, now) = (from_built(&s, &s.was, j, &built, k, reach, crease), from_built(&s, &s.now, j, &built, k, reach, crease));
                println!("{name} {side} lod {lod}: {was:.4} to {now:.4}");
                assert!(now < most[lod] * was, "{name} {side} lod {lod}: {was} {now}");
            }
            let joints = ["L", "R"].map(|x| f.joint(&format!("{bone}_{x}")));
            assert!(s.moved(|p| joints.iter().all(|j| len(sub(p, *j)) > 0.3)) < 3e-3);
            println!("{name} at rest {}", f.at("press", lod, 0.0).moved(|_| true));
            assert!(f.at("press", lod, 0.0).moved(|_| true) < 1e-4);
        }
    }
}

/// A shape that rounds a shoulder moves the skin that the shoulder glides over. The joint
/// stays where it was all the same, or the arm would be carried off by its own skin.
#[test]
fn a_root_that_glides_is_not_carried_by_the_shape_for_its_own_joint() {
    let mut r = pinned(upright(70.0, 40.0), "arm_0");
    r["rig"]["glides"] = json!({"girdle": {"bone": "arm_0", "pair": true, "along": {"way": [0, 1, 0], "range": [-0.03, 0.03]}}});
    // A pad has shapes of its own, that no recipe lists.
    r["pads"] = json!({"sole": {"mask": {"sphere": [0.0, 0.85, 0.12]}, "radius": 0.03, "falloff": 0.03, "depth": 0.01}});
    let (v, made) = mend("gliding", &r, &["--clip", "press", "--bone", "arm_0_L", "--form"]);
    let made = made.unwrap_or_else(|| panic!("{v}"));
    assert!(v["holdsTo"].is_null() && v["offClay"]["afterM"].as_f64().unwrap() < 0.5 * v["offClay"]["beforeM"].as_f64().unwrap(), "{v}");
    let (was, now) = (build(&r), build(&made));
    // The skin under the root does go.
    assert!(now.at("press", 0, 1.0).moved(|p| len(sub(p, now.joint("arm_0_L"))) < 0.12) > 4e-3);
    for t in [0.0, 0.5, 1.0, 1.5] { for bone in ["arm_0_L", "arm_1_L", "arm_0_R", "arm_1_R"] {
        let off = len(sub(was.joint_at(bone, Some("press"), t), now.joint_at(bone, Some("press"), t)));
        assert!(off < 5e-4, "{bone} at {t}: {off}");
    } }
}

/// Skin that folds over no longer faces the way the clay does. It still counts by how far off it
/// lies, or a shape could look better by hiding what it spoils.
#[test]
fn skin_that_turns_away_still_counts() {
    use gb_motion::mend::{Clay, Patch};
    let recipe = Recipe::from_value(pinned(upright(70.0, 40.0), "arm_0")).unwrap();
    let asset = gb_rig::asset::assemble(&recipe, &Default::default()).unwrap();
    let b = asset.bone_index["arm_0_L"];
    let j = asset.bones[b].rest;
    let at = |v: usize| [0, 1, 2].map(|k| asset.positions[3 * v + k] as f64);
    let free: Vec<f64> = (0..asset.vertex_count()).map(|v| if len(sub(at(v), j)) < 0.15 { 1.0 } else { 0.0 }).collect();
    let patch = Patch::new(&asset, &free, |_, _| true);
    let clay = Clay::new(&asset, &patch, b).unwrap();
    let was = patch.take(&asset.positions);
    let same = clay.off(&patch, &was, &was, asset.ground).unwrap();
    assert!(same.was < 1e-3 && same.now == same.was && same.away == 0.0, "{same:?}");
    // A round piece of the front, mirrored in place so that it is inside out, and set in by 8 mm.
    let front = add(j, [0.0, 0.0, 0.15]);
    let c = (0..was.len()).min_by(|a, b| len(sub(was[*a], front)).total_cmp(&len(sub(was[*b], front)))).unwrap();
    let now: Vec<V3> = was.iter().map(|p| if len(sub(*p, was[c])) < 0.09 { [2.0 * was[c][0] - p[0], p[1], p[2] - 0.008] } else { *p }).collect();
    let over = clay.off(&patch, &was, &now, asset.ground).unwrap();
    println!("{over:?}");
    assert!(over.was == same.was && over.now > 7e-3 && over.away > 0.05, "{over:?}");
    // With no skin to go by there is no answer, and not a good one.
    let mut none = Patch::new(&asset, &free, |_, _| true);
    none.free.fill(0.0);
    assert!(clay.off(&none, &was, &was, asset.ground).is_none());
}

/// A shape that plays in one clip only is measured with what that clip gives it, and a thing on a
/// surface of its own far from the joint changes nothing.
#[test]
fn the_form_is_measured_as_the_shape_plays_and_on_its_own_surface() {
    let bare = pinned(upright(70.0, 40.0), "arm_0");
    let args = ["--clip", "press", "--bone", "arm_0_L", "--form"];
    let (free, made) = mend("form-free", &bare, &args);
    assert!(made.is_some(), "{free}");
    let mut worn = bare.clone();
    worn["parts"] = json!([{"uid": "hat", "part": "prims", "surface": "independent", "mirror": false, "mount": {"bind": ["s3", "s4", 1.0], "theta": 90, "depth": 0.9}, "params": {"shapes": [{"type": "ellipsoid", "center": [0, 0, 0], "radii": [0.06, 0.06, 0.06]}]}}]);
    let (hat, _) = mend("form-hat", &worn, &args);
    println!("{} {} {}", free["offClay"], hat["offClay"], hat["because"]);
    let mm = |v: &Value, k: &str| v["offClay"][k].as_f64().unwrap_or_else(|| panic!("{v}"));
    for k in ["beforeM", "afterM"] { assert!((mm(&free, k) - mm(&hat, k)).abs() < 5e-4, "{k}: {} {}", free["offClay"], hat["offClay"]); }
    assert!(hat["fits"] == true && mm(&hat, "turnedAway") <= 0.1);

    // A bend that does harm in another clip, so that the shape gets a track in this one.
    let args = ["--clip", "press", "--bone", "fin_1_L", "--form"];
    let mut two = elbow();
    two["motion"]["include"] = json!(["press", "tuck"]);
    two["motion"]["clips"]["tuck"] = json!({"length": 2, "loop": true, "ground": false, "tracks": {"bone:fin_0_L.rotation": press(0.0, 46.0, 0.0), "bone:fin_1_L.rotation": press(0.0, 0.0, 80.0)}});
    let ((all, _), (only, one)) = (mend("form-all", &elbow(), &args), mend("form-only", &two, &args));
    println!("{} {} {}", all["offClay"], only["plays"], only["offClay"]);
    assert!(all["plays"] != "in this clip only" && only["plays"] == "in this clip only", "{all} {only}");
    // It is the same shape, so it is found to do the same.
    assert!(mm(&only, "afterM") < 0.6 * mm(&only, "beforeM") && (mm(&only, "afterM") - mm(&all, "afterM")).abs() < 1.5e-3, "{} {}", only["offClay"], all["offClay"]);
    let g = build(&one.unwrap());
    assert!(g.plays("press") && !g.plays("tuck"));
}

/// An arm that hangs through the whole clip is never bent less than it hangs. The shape still has to
/// give its shoulder the form of the same body built with its arms down, also where it can't be worked
/// out for all of that bend, and skin of the arm that has gone into the side is no reason to give up.
#[test]
fn a_limb_that_is_held_gets_its_shape_too() {
    // Held all through, and swung without ever coming back to how it was built.
    for (by, least) in [(40.0, 40.0), (62.0, 62.0), (50.0, 25.0)] {
        let mut r = pinned(upright(70.0, by), "arm_0");
        r["rig"]["glides"] = json!({"girdle": {"bone": "arm_0", "pair": true, "along": {"way": [0, 1, 0], "range": [-0.03, 0.03]}}});
        clip(&mut r, json!({"bone:arm_0_L.rotation": [[0, 0, 0, -least], [1, 0, 0, -by], [2, 0, 0, -least]], "bone:arm_0_R.rotation": [[0, 0, 0, least], [1, 0, 0, by], [2, 0, 0, least]]}));
        let (v, made) = mend(&format!("held-{by}"), &r, &["--clip", "press", "--bone", "arm_0_L", "--form"]);
        println!("{by}: {} {} {}", v["holdsTo"], v["offClay"], v["leaves"]["share"]);
        let made = made.unwrap_or_else(|| panic!("{v}"));
        let deg = v["offClay"]["deg"].as_f64().unwrap();
        assert!((deg - by).abs() < 1.0 && v["holdsTo"].is_null() && v["offClay"]["afterM"].as_f64().unwrap() < 0.65 * v["offClay"]["beforeM"].as_f64().unwrap(), "{v}");
        let (f, b) = (build(&made), build(&pinned(upright(70.0 - by, 0.0), "arm_0")));
        let (s, built) = (f.at("press", 0, 1.0), b.at("press", 0, 0.0));
        let (j, k) = (f.joint_at("arm_0_L", Some("press"), 1.0), b.joint("arm_0_L"));
        let [was, now] = [&s.was, &s.now].map(|p| from_built(&s, p, j, &built, k, 0.16, [0.0, -1.0, 0.0]));
        println!("{by}: {was:.4} to {now:.4}");
        assert!(now < 0.85 * was, "{by}: {was} {now}");
    }
}

#[test]
fn a_bend_that_it_finds_no_shape_for_says_what_was_wrong() {
    let mut r = pinned(upright(70.0, 90.0), "arm_0");
    r["rig"]["glides"] = json!({"girdle": {"bone": "arm_0", "pair": true, "along": {"way": [0, 1, 0], "range": [-0.03, 0.03]}}});
    clip(&mut r, json!({"bone:arm_0_L.rotation": [[0, 0, 0, -90], [2, 0, 0, -90]], "bone:arm_0_R.rotation": [[0, 0, 0, 90], [2, 0, 0, 90]]}));
    let (v, made) = mend("stopped", &r, &["--clip", "press", "--bone", "arm_0_L", "--form"]);
    assert!(v["fits"] == false && made.is_none(), "{v}");
    let s = &v["stopped"];
    let because = s["because"].as_array().unwrap();
    assert!(!because.is_empty() && s["deg"].as_f64().unwrap() > v["holdsTo"]["deg"].as_f64().unwrap(), "{v}");
    // What it blames is in the numbers beside it.
    assert!(["pressedTo", "pulledTo", "intoM", "volume"].iter().all(|k| s["before"][k].is_number() && s["after"][k].is_number()), "{v}");
    assert!(["before", "after"].iter().all(|k| s[k]["deepestM"].as_f64().unwrap() >= s[k]["intoM"].as_f64().unwrap()), "{v}");
    assert!(s["offClay"]["beforeM"].is_number() && s["offClay"]["unevenDeg"].is_array(), "{v}");
    println!("{s}");
}
