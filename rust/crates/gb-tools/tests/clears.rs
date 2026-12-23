//! `motion clear`: a clip is changed just enough that its parts stay out of each
//! other. What came of it is read from the exported file, before and after. The
//! ball under each creature bulges everywhere, so how deep something is in it
//! follows from the planes of its own faces.
mod common;
use common::{cli, scratch, write_json};
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn blank(voxel: f64) -> Value {
    let mut r = gb_tools::ops::new_recipe("clears", "blank").unwrap();
    r["version"] = json!(2);
    r["clay"] = json!({"voxel": voxel, "smoothing": 3, "weightFalloff": 0.012});
    r["spine"] = json!([{"id": "r0", "y": 0.5, "z": -0.5, "w": 0.08, "h": 0.08}, {"id": "r1", "y": 0.5, "z": 0.5, "w": 0.08, "h": 0.08}]);
    r["rig"] = json!({"spine": [{"name": "pelvis", "station": "r0"}, {"name": "chest", "station": "r1"}]});
    r
}
fn limb(uid: &str, role: &str, along: f64, segments: Value, bends: Value) -> Value {
    json!({"uid": uid, "generator": "chain", "role": role, "mirror": true, "mount": {"bind": ["r0", "r1", along], "theta": 0}, "segments": segments, "radii": [0.045, 0.04, 0.03, 0.025], "bendLimits": bends})
}
fn ball(along: f64, center: V3, radii: V3) -> Value {
    json!([{"uid": "ball", "part": "prims", "surface": "separate", "orient": "surface", "mount": {"bind": ["r0", "r1", along], "theta": -90}, "params": {"shapes": [{"type": "ellipsoid", "center": center, "radii": radii}]}}])
}
/// Both hands hold on to the scene while the trunk turns and a ball swings into one elbow and then the other.
fn holder() -> Value {
    let mut r = blank(0.016);
    r["limbs"] = json!([limb("arm", "arm", 0.5, json!([[0.1, -0.17, 0.08], [0.02, 0.12, 0.18], [0.0, 0.0, 0.05]]), json!([[5, 170], null]))]);
    r["parts"] = ball(0.58, [0.0, 0.14, 0.0], [0.05, 0.045, 0.05]);
    let hold = |s: &str| json!({"id": format!("grip_{s}"), "op": "hold", "limb": format!("arm_{s}"), "to": "scene", "start": 0, "end": 2});
    r["motion"] = json!({"include": ["grip"], "clips": {"grip": {"length": 2, "loop": true, "ops": [hold("L"), hold("R")], "tracks": {
        "bone:ball.translation": [[0, 0, 0, 0], [0.5, 0.1, 0, 0], [1.5, -0.1, 0, 0], [2, 0, 0, 0]],
        "bone:chest.rotation": [[0, 0, 0, 0], [0.5, 0, 5, 0], [1.5, 0, -5, 0], [2, 0, 0, 0]]}}}});
    r
}
/// Six legs in a tripod gait. The shins of the middle two go into a ball under the trunk.
fn walker() -> Value {
    let mut r = blank(0.016);
    let leg = |uid: &str, along: f64| limb(uid, "leg", along, json!([[0.22, 0.12, 0.0], [0.16, -0.42, 0.0], [0.03, -0.2, 0.0]]), json!([[5, 160], [-60, 60]]));
    r["limbs"] = json!([leg("hind", 0.3), leg("mid", 0.5), leg("fore", 0.7)]);
    r["parts"] = ball(0.5, [0.0, 0.07, 0.0], [0.27, 0.08, 0.14]);
    r["motion"] = json!({"include": ["walk"], "clips": {"walk": {"gait": {"groups": "tripod", "duty": 0.6, "frequencyHz": 1.0, "stride": 0.24}}}});
    r
}
/// Off the ground, two arms fold down onto a ball and come up again.
fn flier() -> Value {
    let mut r = blank(0.016);
    r["limbs"] = json!([limb("arm", "arm", 0.6, json!([[0.16, 0.02, 0.0], [0.14, -0.02, 0.0], [0.1, 0.0, 0.0]]), json!([[0, 120], null]))]);
    r["parts"] = ball(0.6, [0.0, 0.08, 0.0], [0.09, 0.09, 0.09]);
    let key = |d: f64| json!([[0, 0, 0, 0], [0.5, 0, 0, d], [1, 0, 0, 0]]);
    r["motion"] = json!({"include": ["fold"], "clips": {"fold": {"length": 1.0, "loop": false, "ground": false, "tracks": {"bone:arm_0_L.rotation": key(-62.0), "bone:arm_0_R.rotation": key(62.0)}}}});
    r
}

fn save(dir: &Path, name: &str, r: &Value) -> PathBuf { let p = dir.join(name); write_json(&p, r); p }
fn clear(file: &Path, clip: &str, more: &[&str]) -> anyhow::Result<Value> {
    let mut args = vec!["motion", "clear", file.to_str().unwrap(), "--clip", clip];
    args.extend(more);
    cli(&args)
}
fn num(v: &Value) -> f64 { v.as_f64().unwrap_or_else(|| panic!("not a number: {v}")) }

/// An exported file, and what is read from it.
struct File { glb: GlbAsset, clip: String, unit: f64 }
impl File {
    fn export(r: &Value, clip: &str) -> File {
        let b = gb_tools::build_asset(&Recipe::from_value(r.clone()).unwrap(), &gb_tools::BuildOptions { texture: 64, ao_rays: 4, triangles: vec![8000, 4000, 2000], ..Default::default() }).unwrap();
        let glb = GlbAsset::load(&b.glb).unwrap();
        let unit = glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
        File { glb, clip: clip.into(), unit }
    }
    /// The triangles of one part, in recipe units.
    fn part(&self, lod: usize, name: &str, t: f64) -> Vec<[V3; 3]> {
        let j = &self.glb.glb.json;
        let id = j["scenes"][0]["extras"]["globberator"]["regions"].as_array().unwrap().iter().position(|r| r == name).unwrap() as f32;
        let mesh = j["nodes"][self.glb.mesh_nodes()[lod].0]["mesh"].as_u64().unwrap() as usize;
        // A piece of its own is drawn by itself.
        let meshes = self.glb.scene(lod, Some(&self.clip), t, false).unwrap().meshes;
        let drawn = j["meshes"][mesh]["primitives"].as_array().unwrap();
        assert_eq!(meshes.len(), drawn.len());
        meshes.iter().zip(drawn).flat_map(|(m, d)| {
            let own = self.glb.glb.read(d["attributes"]["_REGION"].as_u64().unwrap() as usize).unwrap().0;
            m.indices.chunks_exact(3).filter(|c| c.iter().filter(|v| own[**v as usize] as f32 == id).count() >= 2)
                .map(|c| [0, 1, 2].map(|k| [0, 1, 2].map(|a| m.positions[3 * c[k] as usize + a] as f64 / self.unit))).collect::<Vec<_>>()
        }).collect()
    }
    /// How deep a part goes into the ball: past every one of its faces, by the least of them.
    fn depth(&self, lod: usize, name: &str, t: f64) -> f64 {
        let skin = self.part(lod, "ball", t);
        // A sliver may face anywhere, so only planes that the whole ball is behind count.
        let faces: Vec<(V3, V3)> = skin.iter().filter_map(|c| { let n = cross(sub(c[1], c[0]), sub(c[2], c[0])); (len(n) > 1e-9).then(|| (c[0], norm(n))) })
            .filter(|(at, n)| skin.iter().flatten().all(|p| dot(sub(*p, *at), *n) < 0.002)).collect();
        assert!(faces.len() > 30, "{} of {}", faces.len(), skin.len());
        self.part(lod, name, t).iter().flat_map(|c| [c[0], c[1], c[2], scale(add(c[0], c[1]), 0.5), scale(add(c[1], c[2]), 0.5), scale(add(c[2], c[0]), 0.5), scale(add(add(c[0], c[1]), c[2]), 1.0 / 3.0)])
            .map(|p| faces.iter().map(|(at, n)| dot(sub(*at, p), *n)).fold(f64::INFINITY, f64::min)).fold(0.0, f64::max)
    }
    /// The deepest over the whole clip, at times that are no key of it.
    fn deepest(&self, lod: usize, name: &str, long: f64) -> f64 { (0..48).map(|i| self.depth(lod, name, (i as f64 + 0.37) / 48.0 * long)).fold(0.0, f64::max) }
    fn joint(&self, name: &str, t: f64) -> V3 { scale(self.glb.joint_positions(Some(&self.clip), t).unwrap().into_iter().find(|b| b.0 == name).unwrap_or_else(|| panic!("no {name}")).1, 1.0 / self.unit) }
    /// How far a limb is bent at its second joint, in degrees.
    fn bend(&self, limb: [&str; 3], t: f64) -> f64 { let p = limb.map(|n| self.joint(n, t)); dot(norm(sub(p[1], p[0])), norm(sub(p[2], p[1]))).clamp(-1.0, 1.0).acos().to_degrees() }
}
/// What both files agree on, or not: the furthest any of these joints is from where it was.
fn moved(a: &File, b: &File, joints: &[&str], times: &[f64]) -> f64 { times.iter().flat_map(|&t| joints.iter().map(move |j| len(sub(a.joint(j, t), b.joint(j, t))))).fold(0.0, f64::max) }
/// Bones never stretch.
fn same_lengths(a: &File, b: &File, chain: &[&str], long: f64) { for i in 0..13 { let t = i as f64 / 12.0 * long; for w in chain.windows(2) { let l = |f: &File| len(sub(f.joint(w[1], t), f.joint(w[0], t))); assert!((l(a) - l(b)).abs() < 1e-5, "{w:?} at {t}"); } } }

#[test]
fn hands_that_hold_stay_while_the_elbows_go_round_a_ball_at_every_detail_level() {
    let dir = scratch("clear-hold");
    let source = holder();
    let file = save(&dir, "r.json", &source);
    let out = dir.join("out");
    let text = std::fs::read(&file).unwrap();
    let report = clear(&file, "grip", &["--between", "arm,ball", "--gap", "0.004", "--out", out.to_str().unwrap()]).unwrap();
    assert!(report["cleared"] == true && report["changed"] == true, "{report}");
    assert!(std::fs::read(&file).unwrap() == text, "the recipe it was given is as it was");
    let (a, b) = (File::export(&source, "grip"), File::export(&common::read_json(&out.join("recipe.json")), "grip"));
    for side in ["L", "R"] {
        let arm = format!("arm_{side}");
        for lod in 0..3 {
            let (was, is) = (a.deepest(lod, &arm, 2.0), b.deepest(lod, &arm, 2.0));
            assert!(was > 0.02, "the fixture does go in: {was}");
            assert!(is < 0.001, "{arm} at level {lod}: {was} to {is}");
        }
        let names = ["arm_0", "arm_1", "arm_2", "arm_end"].map(|n| format!("{n}_{side}"));
        let chain = [&names[0][..], &names[1], &names[2], &names[3]];
        let times: Vec<f64> = (0..60).map(|i| (i as f64 + 0.5) / 30.0).collect();
        let grip = b.joint(chain[3], 0.0);
        assert!(times.iter().all(|&t| len(sub(b.joint(chain[3], t), grip)) < 0.001), "the hand stays put though the trunk turns");
        assert!(moved(&a, &b, &chain[1..2], &times) > 0.02, "it is the elbow that gives way");
        same_lengths(&a, &b, &chain, 2.0);
        assert!(times.iter().all(|&t| (4.5..170.5).contains(&b.bend([chain[0], chain[1], chain[2]], t))));
        // It goes on round without a jump or a kink, and each turn is within what it may be.
        let step = |t: f64| len(sub(b.joint(chain[1], t.rem_euclid(2.0)), b.joint(chain[1], (t + 1.0 / 60.0).rem_euclid(2.0))));
        assert!((step(0.0) - step(2.0 - 1.0 / 60.0)).abs() < 0.0015 && len(sub(b.joint(chain[1], 0.0), b.joint(chain[1], 2.0))) < 1e-5);
        for j in report["joints"].as_array().unwrap() { assert!(num(&j["turns"]) <= num(&j["mayTurn"]) + 0.1, "{j}"); }
    }
    // The rest of the creature does what it did.
    assert!(moved(&a, &b, &["pelvis", "chest", "ball"], &[0.0, 0.4, 0.9, 1.6]) < 1e-5);
}

#[test]
fn a_walk_keeps_its_feet_and_its_other_legs() {
    let dir = scratch("clear-walk");
    let source = walker();
    let file = save(&dir, "r.json", &source);
    let out = dir.join("out");
    let report = clear(&file, "walk", &["--between", "mid,ball", "--gap", "0.004", "--out", out.to_str().unwrap()]).unwrap();
    assert!(report["cleared"] == true, "{report}");
    let (a, b) = (File::export(&source, "walk"), File::export(&common::read_json(&out.join("recipe.json")), "walk"));
    for side in ["L", "R"] {
        let leg = format!("mid_{side}");
        for lod in 0..3 { let (was, is) = (a.deepest(lod, &leg, 1.0), b.deepest(lod, &leg, 1.0)); assert!(was > 0.006 && is < 0.001, "{leg} at level {lod}: {was} to {is}"); }
        // The lowest skin of the foot, wherever it stood before.
        let low = |f: &File, t: f64| { let p = f.part(0, &leg, t); p.into_iter().flatten().min_by(|x, y| x[1].total_cmp(&y[1])).unwrap() };
        // The floor is where the foot is lowest.
        let floor = (0..40).map(|i| low(&a, (i as f64 + 0.5) / 40.0)[1]).fold(f64::INFINITY, f64::min);
        assert!(floor.abs() < 0.03, "{floor}");
        let mut stood = 0;
        for i in 0..40 {
            let t = (i as f64 + 0.5) / 40.0;
            let (p, q) = (low(&a, t), low(&b, t));
            assert!(q[1] > p[1].min(floor) - 0.0015, "{leg} at {t} is not pushed into the ground: {} {}", p[1], q[1]);
            if p[1] < floor + 0.004 { stood += 1; assert!(len(sub(p, q)) < 0.006 && (p[1] - q[1]).abs() < 0.0015, "{leg} stands where it stood at {t}: {p:?} {q:?}"); }
        }
        assert!(stood > 15, "{stood} {floor}");
        same_lengths(&a, &b, &[&format!("mid_0_{side}"), &format!("mid_1_{side}"), &format!("mid_2_{side}")], 1.0);
    }
    let times = [0.1, 0.3, 0.55, 0.8];
    assert!(moved(&a, &b, &["pelvis", "chest", "fore_0_L", "fore_1_L", "fore_2_L", "hind_1_R", "hind_2_R"], &times) < 1e-5, "nothing else changed");
    assert!(moved(&a, &b, &["mid_1_L", "mid_1_R", "mid_2_L", "mid_2_R"], &times) > 1e-3);
}

#[test]
fn a_clip_off_the_ground_ends_as_it_did_and_one_side_can_be_left_alone() {
    let dir = scratch("clear-fly");
    let source = flier();
    let file = save(&dir, "r.json", &source);
    let out = dir.join("out");
    let report = clear(&file, "fold", &["--between", "arm_L,ball", "--gap", "0.004", "--out", out.to_str().unwrap()]).unwrap();
    assert!(report["cleared"] == true && report["window"]["wholeLoop"] == false, "{report}");
    let again = clear(&file, "fold", &["--between", "arm_L,ball", "--gap", "0.004"]).unwrap();
    assert_eq!(report["correction"], again["correction"], "the same question has the same answer");
    let (a, b) = (File::export(&source, "fold"), File::export(&common::read_json(&out.join("recipe.json")), "fold"));
    for lod in 0..3 {
        assert!(a.deepest(lod, "arm_L", 1.0) > 0.01 && b.deepest(lod, "arm_L", 1.0) < 0.001, "{} {}", a.deepest(lod, "arm_L", 1.0), b.deepest(lod, "arm_L", 1.0));
        assert!((a.deepest(lod, "arm_R", 1.0) - b.deepest(lod, "arm_R", 1.0)).abs() < 1e-5, "nobody asked for the right one");
    }
    let left = ["arm_0_L", "arm_1_L", "arm_2_L", "arm_end_L"];
    assert!(moved(&a, &b, &left, &[0.0, 1.0]) < 1e-6, "the first and last pose are the same");
    assert!(moved(&a, &b, &left, &[0.5]) > 0.005);
    assert!(moved(&a, &b, &["arm_1_R", "arm_end_R"], &[0.25, 0.5, 0.75]) < 1e-6);
    // The change rests at its two ends, so it can't be seen to start.
    for k in b.glb.joint_positions(Some("fold"), 0.02).unwrap().iter().zip(a.glb.joint_positions(Some("fold"), 0.02).unwrap()) { assert!(len(sub(k.0.1, k.1.1)) < 0.001); }
}

#[test]
fn where_there_is_no_room_it_says_what_is_in_the_way_and_keeps_what_must_be_kept() {
    let dir = scratch("clear-stuck");
    let file = save(&dir, "r.json", &holder());
    // Not enough of a turn is allowed.
    let out = dir.join("out");
    let few = clear(&file, "grip", &["--between", "arm_L,ball", "--most", "4", "--out", out.to_str().unwrap()]).unwrap();
    assert!(few["cleared"] == false && num(&few["residual"]["byM"]) > 0.005, "{few}");
    let why = few["residual"]["heldBackBy"].to_string();
    assert!(why.contains("may turn, 4 degrees") && why.contains("grip_L"), "{why}");
    for j in few["joints"].as_array().unwrap() { assert!(num(&j["turns"]) <= 4.05, "{j}"); }
    for h in few["held"].as_array().unwrap() { assert!(num(&h["offM"]) < 0.001, "{h}"); }
    // With no joint to turn there is nothing to change.
    let none = clear(&file, "grip", &["--between", "arm_L,ball", "--keep", "arm_0_L,arm_1_L,arm_2_L,arm_end_L"]).unwrap();
    assert!(none["cleared"] == false && none["changed"] == false && none["residual"]["heldBackBy"].to_string().contains("no joint"), "{none}");
    assert_eq!(none["leftOut"]["arm_1_L"], "--keep");
    assert!(none.get("correction").is_none());
}

#[test]
fn what_is_clear_or_meant_is_left_as_it_is() {
    let dir = scratch("clear-meant");
    let mut r = flier();
    r["motion"]["clips"]["fold"]["tracks"] = json!({"bone:arm_0_L.rotation": [[0, 0, 0, 0], [1, 0, 0, -10]]});
    let fine = clear(&save(&dir, "fine.json", &r), "fold", &[]).unwrap();
    assert!(fine["cleared"] == true && fine["changed"] == false && fine.get("correction").is_none(), "{fine}");
    let mut r = flier();
    r["motion"]["touches"] = json!([{"between": ["arm", "ball"], "as": "press", "depth": 0.2}]);
    let meant = clear(&save(&dir, "meant.json", &r), "fold", &["--between", "arm,ball"]).unwrap();
    assert!(meant["cleared"] == true && meant["changed"] == false, "{meant}");
    // Pressed too deep it comes out only so far, and goes on touching.
    r["motion"]["touches"] = json!([{"between": ["arm", "ball"], "as": "press", "depth": 0.01, "start": 0.45, "end": 0.55}, {"between": ["arm", "ball"], "as": "press", "depth": 0.01}]);
    let some = clear(&save(&dir, "some.json", &r), "fold", &["--between", "arm_L,ball"]).unwrap();
    assert!(some["cleared"] == true && some["changed"] == true, "{some}");
    let left = num(&some["pairs"][0]["after"]["depthM"]);
    assert!((0.005..0.012).contains(&left), "{some}");
    // Two that were put into each other are for the recipe to fix. The clip's own fault is still cleared.
    let mut r = flier();
    let mut stray = r["parts"][0].clone();
    stray["uid"] = json!("stray");
    r["parts"].as_array_mut().unwrap().push(stray);
    let both = clear(&save(&dir, "stray.json", &r), "fold", &[]).unwrap();
    assert!(both["overlapAtRest"]["pairs"] == json!([["ball", "stray"]]) && both["cleared"] == false, "{both}");
    assert!(both["pairs"].as_array().unwrap().iter().any(|p| p["between"].as_array().unwrap().iter().any(|n| n == "arm_L")), "{both}");
}

#[test]
fn a_correction_is_a_row_that_can_be_dialled_renamed_and_taken_out() {
    let dir = scratch("clear-row");
    let file = save(&dir, "r.json", &flier());
    let out = dir.join("out");
    let report = clear(&file, "fold", &["--between", "arm_L,ball", "--joints", "arm_0_L.z=30", "--id", "up", "--out", out.to_str().unwrap()]).unwrap();
    assert!(report["cleared"] == true, "{report}");
    let mut next = common::read_json(&out.join("recipe.json"));
    let row = next["motion"]["corrections"][0].clone();
    assert!(row["id"] == "up" && row["bones"].as_object().unwrap().keys().eq(["arm_0_L"]), "{row}");
    assert!(row["bones"]["arm_0_L"].as_array().unwrap().iter().all(|k| num(&k[1]) == 0.0 && num(&k[2]) == 0.0), "only about z: {row}");
    // Asked again of its own answer, it starts from the clip and not from the last change.
    let twice = clear(&out.join("recipe.json"), "fold", &["--between", "arm_L,ball", "--joints", "arm_0_L.z=30", "--id", "up"]).unwrap();
    assert_eq!(twice["correction"], report["correction"]);
    let at = |r: &Value| File::export(r, "fold").joint("arm_end_L", 0.5);
    let (none, all) = (at(&flier()), at(&next));
    next["motion"]["corrections"][0]["amount"] = json!(0);
    assert!(len(sub(at(&next), none)) < 1e-6);
    next["motion"]["corrections"][0]["amount"] = json!(0.5);
    let half = at(&next);
    assert!(len(sub(half, none)) > 0.4 * len(sub(all, none)) && len(sub(half, none)) < 0.6 * len(sub(all, none)));
    // A limb that is renamed takes its correction along.
    next["motion"]["corrections"][0]["amount"] = json!(1);
    let (named, _) = gb_tools::ops::apply_ops(&next, &[json!({"op": "rename", "uid": "arm", "to": "wing"})]).unwrap();
    assert!(named["motion"]["corrections"][0]["bones"].as_object().unwrap().keys().eq(["wing_0_L"]), "{}", named["motion"]["corrections"]);
    assert!(len(sub(File::export(&named, "fold").joint("wing_end_L", 0.5), all)) < 1e-6);
    // What is wrong with a row is said where it is.
    for (path, bad, want) in [("amount", json!(2), "/motion/corrections/0/amount"), ("clip", json!("fly"), "/motion/corrections/0"), ("bones", json!({"arm_9_L": [[0, 0, 0, 0]]}), "arm_9_L")] {
        let mut r = next.clone();
        r["motion"]["corrections"][0][path] = bad;
        let p = save(&dir, "bad.json", &r);
        let said = cli(&["check", p.to_str().unwrap(), "--out", dir.join("check").to_str().unwrap()]).map_or_else(|e| format!("{e:#}"), |v| v.to_string());
        assert!(said.contains(want), "{path}: {said}");
    }
    let wrong = |more: &[&str]| clear(&file, "fold", more).unwrap_err().to_string();
    assert!(wrong(&["--joints", "arm_7_L"]).contains("no bone is called \"arm_7_L\""));
    assert!(wrong(&["--between", "arm_L"]).contains("two parts"));
    assert!(clear(&file, "nap", &[]).unwrap_err().to_string().contains("nap"));
}

/// A part bent past what is meant for it in its own seat isn't clear, with or without a change.
#[test]
fn a_mounted_part_too_deep_in_its_seat_is_not_called_clear() {
    let dir = scratch("clear-seat");
    let body = |depth: f64| {
        let mut r = flier();
        r["parts"].as_array_mut().unwrap().push(json!({"uid": "post", "part": "prims", "surface": "independent", "mount": {"bind": ["r0", "r1", 0.3], "theta": 90},
            "params": {"joint": true, "shapes": [{"type": "ellipsoid", "center": [0, 0.09, 0], "radii": [0.05, 0.13, 0.05]}]}}));
        r["motion"]["clips"]["fold"]["tracks"]["bone:post.rotation"] = json!([[0, 0, 0, 0], [0.5, 20, 0, 0], [1, 0, 0, 0]]);
        r["motion"]["touches"] = json!([{"between": ["post", "body"], "as": "press", "depth": depth}]);
        r
    };
    for (depth, deep) in [(0.4, false), (0.02, true)] {
        let file = save(&dir, "r.json", &body(depth));
        for more in [vec!["--between", "post,body"], vec!["--between", "arm_L,ball", "--between", "post,body"]] {
            let v = clear(&file, "fold", &more).unwrap();
            assert!(v["cleared"] == !deep && v["seatTooDeep"].is_object() == deep && v["changed"] == (more.len() > 2), "{depth} {v}");
            if deep { assert!(num(&v["seatTooDeep"]["pairs"][0]["depthM"]) > num(&v["seatTooDeep"]["pairs"][0]["limitM"]) && v["seatTooDeep"]["pairs"][0]["path"] == "/motion/touches/0", "{v}"); }
        }
    }
}
