//! `motion mend`: a shape for skin that a pose spoils. The changed recipe is exported, and the
//! skin is measured in that file against the same file with its shapes off. What the command
//! says of itself is only read where a test is about what it says.
mod common;
use common::{cli, clip, press, scratch, seal, sitter};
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
    fn joint(&self, bone: &str) -> V3 { scale(self.on.joint_positions(None, 0.0).unwrap().into_iter().find(|b| b.0 == bone).unwrap().1, 1.0 / self.scale) }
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
    println!("{name}: {} {} -> {} {}", v["fits"], v["before"], v["after"], v["shapes"]);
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

/// A flipper that bends its elbow far, and a walker that bends its knee. Both sides, in turn.
fn elbow() -> Value { let mut r = seal(); clip(&mut r, json!({"bone:fin_1_L.rotation": press(0.0, 0.0, 100.0), "bone:fin_1_R.rotation": press(0.0, 0.0, -100.0)})); r }
fn knee() -> Value { let mut r = sitter(); clip(&mut r, json!({"bone:hind_1_L.rotation": press(35.0, 0.0, 0.0), "bone:hind_1_R.rotation": press(35.0, 0.0, 0.0)})); r }

/// The same is asked of an elbow and a knee, on both sides, at every detail level, at the
/// furthest bend, half way to it and between two keys: less pinched, nearer to the volume it
/// has at rest, no face turned over, and the rest of the creature where it was.
#[test]
fn a_far_bend_keeps_more_of_its_skin_and_volume_on_both_sides() {
    for (name, r, bone, reach) in [("elbow", elbow(), "fin_1", 0.09), ("knee", knee(), "hind_1", 0.1)] {
        let (v, made) = mend(name, &r, &["--clip", "press", "--bone", &format!("{bone}_L")]);
        let mut made = made.unwrap();
        assert!(v["fits"] == true && v["shapes"].as_array().unwrap().len() <= 3, "{v}");
        // Another clip that bends it as far, faster and out of step, has the same good of it. One
        // that keeps it straight has none. The walker stands with its knee bent half as far.
        made["motion"]["include"] = json!(["press", "quick", "calm"]);
        let track = |k: f64| -> Value { made["motion"]["clips"]["press"]["tracks"][format!("bone:{bone}_L.rotation")].as_array().unwrap().iter().map(|k0| json!([k0[0].as_f64().unwrap() * k, k0[1], k0[2], k0[3]])).collect() };
        let quick = json!({"length": 0.8, "loop": true, "ground": false, "tracks": {format!("bone:{bone}_L.rotation"): track(0.4)}});
        made["motion"]["clips"]["quick"] = quick;
        let straight = json!([[0, if name == "knee" { -50 } else { 0 }, 0, 0]]);
        made["motion"]["clips"]["calm"] = json!({"length": 1, "loop": true, "ground": false, "tracks": {format!("bone:{bone}_L.rotation"): straight, format!("bone:{bone}_R.rotation"): straight}});
        let f = build(&made);
        for lod in 0..3 {
            let mut gained = vec![];
            for side in ["L", "R"] {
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
            }
            let mean = gained.iter().sum::<f64>() / gained.len() as f64;
            assert!(mean > 0.05, "{name} lod {lod}: {gained:?}");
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
    clip(&mut thigh, json!({"bone:hind_0_L.rotation": press(-37.0, 10.0, 0.0), "bone:hind_1_L.rotation": press(30.0, 0.0, 0.0)}));
    for (name, r, limb, bend, left) in [("flipper", seal(), "fin", [0.0, 46.0, 0.0], 0.45), ("thigh", thigh, "hind", [-37.0, 10.0, 0.0], 0.6)] {
        let (v, made) = mend(name, &r, &["--clip", "press", "--between", &format!("{limb}_L,body")]);
        let mut made = made.unwrap();
        assert!(v["shapes"].as_array().unwrap().iter().all(|s| s.get("follow").is_none() && s["keys"].as_u64().unwrap() < 40), "{v}");
        made["motion"]["include"] = json!(["press", "other"]);
        made["motion"]["clips"]["other"] = json!({"length": 2, "loop": true, "ground": false, "tracks": {format!("bone:{limb}_0_L.rotation"): press(bend[0], bend[1], bend[2])}});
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
    let j = build(&r).joint("fin_1_L");
    r["shapes"] = json!({"own": {"pair": true, "follow": {"bones": ["fin_1"], "by": [0, 0, 90]}, "ops": [{"op": "inflate", "mask": {"sphere": [j[0], j[1] + 0.02, j[2]]}, "radius": 0.08, "falloff": 0.06, "strength": 0.02}]}});
    let (v, both) = mend("both", &r, &["--clip", "press", "--bone", "fin_1_L"]);
    let both = both.unwrap();
    assert!(both["shapes"]["own"] == r["shapes"]["own"] && v["after"]["volume"].as_f64().unwrap() > v["before"]["volume"].as_f64().unwrap());
    assert!(build(&both).targets().iter().any(|n| n == "own_L"));
    // Protected skin stays, also under a new shape.
    let s = build(&plain).at("press", 0, 1.0);
    let far = (0..s.rest.len()).filter(|v| s.rest[*v][0] > 0.0).max_by(|a, b| len(sub(s.now[*a], s.was[*a])).total_cmp(&len(sub(s.now[*b], s.was[*b])))).unwrap();
    let shift = 0.45 - build(&elbow()).joint("belly")[1];
    let p = s.rest[far];
    r = elbow();
    r["pads"] = json!({"rest": {"mask": {"sphere": [0, 0.2, 0]}, "radius": 0.05, "depth": 0.003, "protect": [{"mask": {"sphere": [p[0], p[1] + shift, p[2]]}, "radius": 0.03, "band": 0.02}]}});
    let (v, held) = mend("held", &r, &["--clip", "press", "--bone", "fin_1_L"]);
    if let Some(held) = held {
        let h = build(&held).at("press", 0, 1.0);
        assert!(s.moved(|q| len(sub(q, p)) < 0.025) > 0.01 && h.moved(|q| len(sub(q, p)) < 0.025) < 1e-4);
    } else { assert!(v["next"].as_str().unwrap().len() > 40); }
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

/// A generated walk has no tracks of its own, and gets the shape over it.
#[test]
fn a_generated_walk_is_mended_too() {
    let mut r = sitter();
    r["motion"] = json!({"include": ["walk"]});
    let (v, made) = mend("walk", &r, &["--clip", "walk", "--between", "hind_L,body"]);
    let t = v["time"].as_f64().unwrap();
    let (f, hard) = (build(&made.unwrap()), build(&r));
    let (was, now) = (hard.overlap("walk", "hind_L", "body", 0, t), f.overlap("walk", "hind_L", "body", 0, t));
    println!("{was} {now}");
    assert!(was > 0.01 && now < 0.8 * was);
    // The gait itself is the same one.
    let bones = |f: &File| f.on.joint_positions(Some("walk"), t).unwrap();
    for (a, b) in bones(&f).iter().zip(&bones(&hard)) { assert!(len(sub(a.1, b.1)) < 1e-5, "{}", a.0); }
}

/// What can't or shouldn't be mended is said, and nothing is written.
#[test]
fn it_says_when_a_shape_is_not_the_answer() {
    // Bent only a little, the skin is sound.
    let mut r = elbow();
    clip(&mut r, json!({"bone:fin_1_L.rotation": press(0.0, 0.0, 25.0)}));
    let (v, made) = mend("sound", &r, &["--clip", "press", "--bone", "fin_1_L"]);
    assert!(made.is_none() && v["next"].as_str().unwrap().contains("sound"), "{v}");
    let (v, made) = mend("apart", &r, &["--clip", "press", "--between", "fin_L,body"]);
    assert!(made.is_none() && v["next"].as_str().unwrap().contains("don't go into each other"), "{v}");
    // Folded back right through the body: a shape would have to move the body out of the way.
    clip(&mut r, json!({"bone:fin_0_L.rotation": press(0.0, 110.0, 0.0)}));
    let (v, made) = mend("through", &r, &["--clip", "press", "--between", "fin_L,body"]);
    assert!(made.is_none() && v["fits"] == false && v["next"].as_str().unwrap().contains("motion clear"), "{v}");
    // Past the limit of the joint the clip is wrong, and it says that first.
    let mut r = elbow();
    r["limbs"][0]["bendLimits"] = json!([[-60, 60], [-20, 20]]);
    let limited = mend("limit", &r, &["--clip", "press", "--bone", "fin_1_L"]).0;
    assert!(limited["first"].as_str().is_some_and(|s| s.contains("past its limit")), "{limited}");
    let dir = scratch("mend-refused");
    let file = dir.join("r.json");
    std::fs::write(&file, elbow().to_string()).unwrap();
    let file = file.to_str().unwrap();
    for (args, says) in [
        (vec![file, "--clip", "press"], "Name the joint"),
        (vec![file, "--clip", "press", "--bone", "fin_1_L", "--between", "fin_L,body"], "Name the joint"),
        (vec![file, "--clip", "press", "--bone", "wing"], "no bone is called"),
        (vec![file, "--clip", "press", "--bone", "fin_2_L"], "turns"),
        (vec![file, "--clip", "press", "--bone", "fin_1_L", "--shapes", "9"], "1 to 6"),
        (vec![file, "--clip", "press", "--between", "fin,body"], "one at a time"),
        (vec!["a.glb", "--clip", "press", "--bone", "fin_1_L"], "exported file"),
    ] {
        let mut all = vec!["motion", "mend"];
        all.extend(&args);
        let e = format!("{:#}", cli(&all).unwrap_err());
        assert!(e.contains(says), "{args:?}: {e}");
    }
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
    let fails = |s: Value| gb_tools::build_asset(&Recipe::from_value(with(s)).unwrap(), &Default::default()).err().map(|e| format!("{e:#}")).unwrap_or_default();
    for (s, says) in [
        (json!({"moves": {"at": [[0, 0, 0, 0, 0, 0]]}}), "/shapes/x/moves/reach"),
        (json!({"moves": {"reach": 0.1, "at": []}}), "/shapes/x/moves/at"),
        (json!({"moves": {"reach": 0.1, "at": [[0, 0, 0, 1]]}}), "/shapes/x/moves/at/0"),
        (json!({"moves": {"reach": 0.1, "at": vec![[0; 6]; 401]}}), "401 places"),
        (json!({"moves": {"reach": 0.1, "at": [[3, 3, 3, 0.1, 0, 0]]}}), "moves nothing"),
        (json!({"moves": {"reach": 0.1, "at": [[0.27, 0.45, 0.05, 0.03, 0, 0]]}, "follow": {"bones": ["head"], "by": [20, 0, 0], "from": 1.0}}), "/follow"),
    ] { let e = fails(s.clone()); assert!(e.contains(says), "{s}: {e}"); }
}
