//! `motion clear`: a clip is changed just enough that its parts stay out of each
//! other. What came of it is read from the exported file, before and after. The
//! ball under each creature bulges everywhere, so how deep something is in it
//! follows from the planes of its own faces.
mod common;
#[path = "common/bodies.rs"]
mod bodies;
#[path = "common/authored_bodies.rs"]
mod authored_bodies;
use common::{cli, scratch, write_json};
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn blank(voxel: f64) -> Value {
    let mut r = gb_tools::ops::new_recipe("clears", "blank").unwrap();
    r["clay"] = json!({"voxel": voxel, "smoothing": 3, "weightFalloff": 0.012});
    r["spine"] = json!([{"id": "r0", "y": 0.5, "z": -0.5, "w": 0.08, "h": 0.08}, {"id": "r1", "y": 0.5, "z": 0.5, "w": 0.08, "h": 0.08}]);
    r["rig"] = json!({"spine": [{"name": "pelvis", "station": "r0"}, {"name": "chest", "station": "r1"}]});
    r
}
fn limb(uid: &str, role: &str, along: f64, segments: Value, bends: Value) -> Value {
    json!({"uid": uid, "generator": "chain", "role": role, "mirror": true, "mount": {"bind": ["r0", "r1", along], "theta": 0}, "segments": segments, "radii": [0.045, 0.04, 0.03, 0.025], "bendLimits": bends})
}
/// Shoulders can escape obstacles in three axes; inner bend ranges remain
/// signed in the actual authored plane. Distal joints can orient the grip
/// but cannot translate or scale.
fn arm_intent(l:&mut Value, bend_axis: V3, forward: V3) {
    let upper = l["segments"][0].clone();
    l["articulation"]=json!({
        "first":{"type":"free","forward":upper,"up":[0,1,0]},
        "joints":[{"axis":bend_axis},{"type":"swing","axis":forward,"up":[0,1,0],"cone":110,"twist":[-150,150]}],
        "last":{"type":"swing","axis":forward,"up":[0,1,0],"cone":110,"twist":[-150,150]}
    });
}

fn ball(along: f64, center: V3, radii: V3) -> Value {
    json!([{"uid": "ball", "part": "prims", "surface": "separate", "orient": "surface", "mount": {"bind": ["r0", "r1", along], "theta": -90}, "params": {"shapes": [{"type": "ellipsoid", "center": center, "radii": radii}]}}])
}
/// Both hands hold on to the scene while the trunk turns and a ball swings into one elbow and then the other.
fn holder() -> Value {
    let mut r = blank(0.016);
    r["limbs"] = json!([limb("arm", "arm", 0.5, json!([[0.1, -0.17, 0.08], [0.02, 0.12, 0.18], [0.0, 0.0, 0.05]]), json!([[5, 170], null]))]);
    arm_intent(&mut r["limbs"][0],[-0.0402,-0.0164,0.0154],[0.,0.,1.]);
    r["rig"]["constraints"]=json!({
        "ball":{"translation":[[-0.1,0.1],[0,0],[0,0]]},
        "chest":{"type":"hinge","axis":[0,1,0],"min":-5,"max":5}
    });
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
    // This tripod has two signed bends in its authored lateral plane,
    // a multi-axis hip, and an articulated end for stance.
    for l in r["limbs"].as_array_mut().unwrap() {
        l["articulation"]=json!({
            "first":{"type":"free","forward":[0.22,0.12,0],"up":[0,0,1]},
            "joints":[{"axis":[0,0,-1]},{"axis":[0,0,-1]}],
            "last":{"type":"swing","axis":[0,-1,0],"up":[0,0,1],"cone":100,"twist":[-90,90]}
        });
    }
    r["rig"]["constraints"]=json!({
        "pelvis":{"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":35,"twist":[-25,25],
            "translation":[[-0.15,0.15],[-0.35,0.3],[-0.15,0.15]]},
        "chest":{"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":40,"twist":[-35,35]}
    });
    r["parts"] = ball(0.5, [0.0, 0.07, 0.0], [0.27, 0.08, 0.14]);
    let mut clip=authored_bodies::authored_cycle_on_lowest_limb_skin(&r,&[("hind_L",0.),("mid_R",0.),("fore_L",0.),("hind_R",0.5),("mid_L",0.5),("fore_R",0.5)],1.,0.6,[0.,0.,0.24],0.075,-0.065,true);
    // Author the middle feet closer to the trunk. The stance anchors are
    // fixed laterally; both passing poses come closer still. That route
    // puts the mid shins into the ball while the other four paths stay as
    // written. Keep the helper's fitted sole point, height and travel.
    for op in clip["ops"].as_array_mut().unwrap() {
        let sign=match op["id"].as_str() { Some("path_mid_L")=>1., Some("path_mid_R")=>-1., _=>continue };
        for key in op["at"].as_array_mut().unwrap() {
            let t=key[0].as_f64().unwrap();
            let passing=if sign>0. {0.3} else {0.8};
            let x=if (t-passing).abs()<1e-9 {0.25} else {0.30};
            key[1]=json!(sign*x);
        }
    }
    r["motion"] = json!({"include":["walk"],"clips":{"walk":clip}});
    r
}
/// Off the ground, two arms fold down onto a ball and come up again.
fn flier() -> Value {
    let mut r = blank(0.016);
    r["limbs"] = json!([limb("arm", "arm", 0.6, json!([[0.16, 0.02, 0.0], [0.14, -0.02, 0.0], [0.1, 0.0, 0.0]]), json!([[0, 120], null]))]);
    arm_intent(&mut r["limbs"][0],[0.,0.,-1.],[1.,0.,0.]);
    // This fold uses explicit arm keys; unrelated joints rest unless authored.
    r["rig"]["constraints"]=json!({
        "pelvis":{"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":20,"twist":[-10,10],
            "translation":[[-0.15,0.15],[-0.05,0.05],[-0.04,0.04]]},
        "chest":{"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":50,"twist":[-10,10],
            "translation":[[-0.20,0.20],[-0.02,0.02],[-0.04,0.04]]}
    });
    r["parts"] = ball(0.6, [0.0, 0.08, 0.0], [0.09, 0.09, 0.09]);
    let key = |d: f64| json!([[0, 0, 0, 0], [0.5, 0, 0, d], [1, 0, 0, 0]]);
    r["motion"] = json!({"include": ["fold"], "clips": {"fold": {"from": "rest", "length": 1.0, "loop": false, "ground": false, "tracks": {"bone:arm_0_L.rotation": key(-62.0), "bone:arm_0_R.rotation": key(62.0)}}}});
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
    fn export(r: &Value, clip: &str) -> File { Self::export_kind(r,clip,false) }
    fn export_kind(r: &Value, clip: &str, dense:bool) -> File {
        let b = gb_tools::build_asset(&Recipe::from_value(r.clone()).unwrap(), &gb_tools::BuildOptions { texture: 64, ao_rays: 4, triangles: vec![8000, 4000, 2000], dense, ..Default::default() }).unwrap();
        let glb = GlbAsset::load(&b.glb).unwrap();
        let unit = glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
        File { glb, clip: clip.into(), unit }
    }
    /// The triangles of one part, in recipe units.
    fn part(&self, lod: usize, name: &str, t: f64) -> Vec<[V3; 3]> {
        self.part_pose(lod,name,Some(&self.clip),t)
    }
    fn part_pose(&self, lod:usize, name:&str, clip:Option<&str>, t:f64)->Vec<[V3;3]> {
        let j = &self.glb.glb.json;
        let id = j["scenes"][0]["extras"]["globberator"]["regions"].as_array().unwrap().iter().position(|r| r == name).unwrap() as f32;
        let mesh = j["nodes"][self.glb.mesh_nodes()[lod].0]["mesh"].as_u64().unwrap() as usize;
        // A piece of its own is drawn by itself.
        let meshes = self.glb.scene(lod, clip, t, false).unwrap().meshes;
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
    assert!(report["cleared"] == true && report["changed"] == true, "{report}");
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
            let old:Vec<_>=a.part(0,&leg,t).into_iter().flatten().collect();
            let now:Vec<_>=b.part(0,&leg,t).into_iter().flatten().collect();
            assert_eq!(old.len(),now.len(),"same retained geometry");
            let (i,p)=old.iter().enumerate().min_by(|(_,a),(_,b)|a[1].total_cmp(&b[1])).unwrap();
            let q=low(&b,t);
            assert!(q[1]>p[1].min(floor)-0.0015,"{leg} at {t} is not pushed into the ground: {} {}",p[1],q[1]);
            // Compare the same actual skin point, not a different minimum-Y
            // vertex that becomes lowest as the sole subtly rolls.
            if p[1]<floor+0.004{stood+=1;let same=now[i];
                assert!(len(sub(*p,same))<0.006&&(p[1]-same[1]).abs()<0.0015,
                    "{leg} same planted point at {t}: {p:?} {same:?}; other lowest {q:?}");}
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
    // Meant for the whole clip, it is missing at both ends. Nothing is to be cleared, but that isn't fine.
    r["motion"]["touches"] = json!([{"between": ["arm", "ball"], "as": "press", "depth": 0.2}]);
    let missing = clear(&save(&dir, "missing.json", &r), "fold", &["--between", "arm,ball"]).unwrap();
    assert!(missing["cleared"] == false && missing["changed"] == false && missing["apart"]["pairs"].as_array().unwrap().len() == 2, "{missing}");
    // Derive the deliberate press windows from the uncorrected actual
    // source, not from an approximate symmetric hardcoded phase. The
    // contact command measures the same assembled clay at its keys and
    // checks the transitions; do not change its or clear's tolerance.
    r["motion"].as_object_mut().unwrap().remove("touches");
    let src=save(&dir,"source-contact.json",&r);
    let seen=cli(&["motion","touch",src.to_str().unwrap(),"--between","arm,ball","--clips","fold"]).unwrap();
    let windows:Vec<Value>=["arm_L","arm_R"].into_iter().map(|side|{
        let row=seen["pairs"].as_array().unwrap().iter().find(|p|p["between"].as_array().is_some_and(|a|a.iter().any(|n|n==side)&&a.iter().any(|n|n=="ball"))).unwrap_or_else(||panic!("{side}: {seen}"));
        let spans=row["spans"].as_array().unwrap();
        assert_eq!(spans.len(),1,"a single press window: {row}");
        let (start,end)=(num(&spans[0]["from"]),num(&spans[0]["to"]));
        assert!(start>0.0&&start<0.5&&end>0.5&&end<1.0&&num(&spans[0]["depthM"])>0.01,"{row}");
        json!({"between":[side,"ball"],"as":"press","depth":0.2,"start":start,"end":end})
    }).collect();
    r["motion"]["touches"]=json!(windows);
    let meant = clear(&save(&dir, "meant.json", &r), "fold", &["--between", "arm,ball"]).unwrap();
    assert!(meant["cleared"] == true && meant["changed"] == false, "{meant}");
    // Pressed too deep it comes out only so far, and goes on touching.
    r["motion"]["touches"] = json!([{"between": ["arm", "ball"], "as": "press", "depth": 0.01, "start": 0.45, "end": 0.55}, {"between": ["arm", "ball"], "as": "press", "depth": 0.01, "start": 0.4, "end": 0.6}]);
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
    for (path,bad,code,pointer,received) in [
        ("amount",json!(2),"motion.correctionAmount","/motion/corrections/0/amount",json!(2)),
        ("clip",json!("fly"),"motion.unknownClip","/motion/corrections/0/clip",json!("fly")),
        ("bones",json!({"arm_9_L":[[0,0,0,0]]}),"rig.orphanBinding","/motion/corrections/0/bones/arm_9_L",json!("arm_9_L")),
    ] {
        let mut r=next.clone();r["motion"]["corrections"][0][path]=bad;
        let p=save(&dir,"bad.json",&r);
        let e=cli(&["build",p.to_str().unwrap(),"--out",dir.join("invalid-build").to_str().unwrap()]).unwrap_err();
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(||panic!("{e:#}"));
        assert_eq!((d.code,d.path.as_str(),d.received.clone()),(code,pointer,Some(received)));
    }
    let wrong=|more:&[&str]| {
        let e=clear(&file,"fold",more).unwrap_err();e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap().clone()
    };
    let d=wrong(&["--joints","arm_7_L"]);
    assert_eq!((d.code,d.path.as_str(),d.received),("clear.unknownJoint","--joints",Some(json!("arm_7_L"))));
    let d=wrong(&["--between","arm_L"]);
    assert_eq!((d.code,d.path.as_str(),d.received),("clear.pair","--between",Some(json!("arm_L"))));
    let e=clear(&file,"nap",&[]).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str(),d.received.clone()),("motion.unavailable","/motion/clips/nap",Some(json!("nap"))));
}

/// A part bent past what is meant for it in its own seat isn't clear, with or without a change.
#[test]
fn a_mounted_part_too_deep_in_its_seat_is_not_called_clear() {
    let dir = scratch("clear-seat");
    let body = |depth: f64| {
        let mut r = flier();
        r["parts"].as_array_mut().unwrap().push(json!({"uid": "post", "part": "prims", "surface": "independent", "mount": {"bind": ["r0", "r1", 0.3], "theta": 90},
            "params": {"joint": true, "shapes": [{"type": "ellipsoid", "center": [0, 0.09, 0], "radii": [0.05, 0.13, 0.05]}]}}));
        r["rig"]["constraints"]["post"]=json!({"type":"hinge","axis":[1,0,0],"min":0,"max":20});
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

/// How far a point is from a triangle.
fn off(p: V3, [a, b, c]: [V3; 3]) -> f64 {
    let n = cross(sub(b, a), sub(c, a));
    let inside = len(n) > 1e-12 && [(a, b), (b, c), (c, a)].iter().all(|(x, y)| dot(cross(sub(*y, *x), sub(p, *x)), n) >= 0.0);
    if inside { return (dot(sub(p, a), n) / len(n)).abs(); }
    [(a, b), (b, c), (c, a)].iter().map(|&(x, y)| { let d = sub(y, x); len(sub(p, add(x, scale(d, (dot(sub(p, x), d) / dot(d, d).max(1e-18)).clamp(0.0, 1.0))))) }).fold(f64::INFINITY, f64::min)
}
impl File {
    /// How near two parts come, from their own faces. Nothing if one goes into the other.
    fn gap(&self, a: &str, b: &str, t: f64) -> f64 {
        let two = [self.part(0, a, t), self.part(0, b, t)];
        (0..2).flat_map(|k| two[k].iter().flatten().map(|p| two[1 - k].iter().map(|c| off(*p, *c)).fold(f64::INFINITY, f64::min)).collect::<Vec<_>>()).fold(f64::INFINITY, f64::min)
    }
}
/// The arms fold onto the ball, and one of them past a small thing of its own.
fn beside(uid: &str, center: V3, size: f64) -> Value {
    let mut r = flier();
    let mut more = r["parts"][0].clone();
    more["uid"] = json!(uid);
    more["params"]["shapes"][0]["center"] = json!(center);
    more["params"]["shapes"][0]["radii"] = json!([size, size, size]);
    r["parts"].as_array_mut().unwrap().push(more);
    r
}

#[test]
fn what_is_meant_of_a_third_part_is_kept_or_said_to_be_lost() {
    let dir = scratch("clear-third");
    let ask = ["--between", "arm_L,ball", "--joints", "arm_0_L"];
    // The end of the arm rests on a pad just as its middle is in the ball.
    let pad = |meant: bool| { let mut r = beside("pad", [-0.19, 0.158, 0.0], 0.035); if meant { r["motion"]["touches"] = json!([{"between": ["arm_L", "pad"], "as": "press", "depth": 0.004, "start": 0.48, "end": 0.52}]); } r };
    let free = clear(&save(&dir, "pad.json", &pad(false)), "fold", &[&ask[..], &["--out", dir.join("free").to_str().unwrap()]].concat()).unwrap();
    assert!(free["cleared"] == true, "{free}");
    let lifted = File::export(&common::read_json(&dir.join("free/recipe.json")), "fold").gap("arm_L", "pad", 0.5);
    assert!(lifted > 0.02, "the way out is off the pad: {lifted}");
    let held = clear(&save(&dir, "pad.json", &pad(true)), "fold", &ask).unwrap();
    assert!(held["cleared"] == false && (held["residual"]["heldBackBy"].to_string().contains("arm_L against pad") || held["madeWorse"].to_string().contains("pad")), "{held}");
    // Something meant of the other arm is no hindrance, and stays.
    let mut other = beside("pad", [0.19, 0.158, 0.0], 0.035);
    other["motion"]["touches"] = json!([{"between": ["arm_R", "pad"], "as": "press", "depth": 0.004, "start": 0.48, "end": 0.52}]);
    let fine = clear(&save(&dir, "other.json", &other), "fold", &[&ask[..], &["--out", dir.join("other").to_str().unwrap()]].concat()).unwrap();
    assert!(fine["cleared"] == true, "{fine}");
    assert!(File::export(&common::read_json(&dir.join("other/recipe.json")), "fold").gap("arm_R", "pad", 0.5) < 0.004);

    // Lifted off the ball, the arm comes nearer to a bar, though it doesn't reach it.
    let bar = |meant: bool| { let mut r = beside("bar", [-0.281, 0.045, 0.1], 0.03); if meant { r["motion"]["touches"] = json!([{"between": ["arm_L", "bar"], "as": "clear", "gap": 0.07, "start": 0.45, "end": 0.55}]); } r };
    let near = |name: &str, r: &Value| {
        let v = clear(&save(&dir, "bar.json", r), "fold", &[&ask[..], &["--out", dir.join(name).to_str().unwrap()]].concat()).unwrap();
        let f = File::export(&common::read_json(&dir.join(name).join("recipe.json")), "fold");
        assert!(f.depth(0, "arm_L", 0.5) < 0.002, "{v}");
        (v, [0.46, 0.5, 0.54].map(|t| f.gap("arm_L", "bar", t)).into_iter().fold(f64::INFINITY, f64::min))
    };
    let (v, gap) = near("near", &bar(false));
    assert!(v["cleared"] == true && gap < 0.06, "nobody asked for room: {gap} {v}");
    let (v, gap) = near("far", &bar(true));
    assert!(if v["cleared"] == true { gap > 0.068 } else { v["madeWorse"].to_string().contains("too close") }, "{gap} {v}");
}

#[test]
fn what_must_stay_is_kept_outside_the_time_asked_about_too() {
    let dir = scratch("clear-outside");
    // The elbow is in the ball from before to after this time. Only this much is to be cleared.
    let source = holder();
    let out = dir.join("hold");
    let v = clear(&save(&dir, "r.json", &source), "grip", &["--between", "arm_L,ball", "--from", "0.45", "--to", "0.55", "--out", out.to_str().unwrap()]).unwrap();
    assert!(num(&v["checked"]["from"]) < 0.3 && num(&v["checked"]["to"]) > 0.7, "the change goes on for longer than that: {v}");
    let (a, b) = (File::export(&source, "grip"), File::export(&common::read_json(&out.join("recipe.json")), "grip"));
    let times: Vec<f64> = (0..60).map(|i| (i as f64 + 0.5) / 30.0).collect();
    let far = moved(&a, &b, &["arm_end_L", "arm_end_R"], &times);
    let told = v["held"].as_array().unwrap().iter().filter(|h| h["kept"].as_str().unwrap().starts_with("the hold")).map(|h| num(&h["offM"])).fold(0.0, f64::max) / a.unit;
    assert!(far < told + 0.0005 && v["held"].as_array().unwrap().len() >= 2, "{far} {told} {v}");
    if v["cleared"] == true { assert!(far < 0.0015, "{far}"); } else { assert!(v["broken"].is_array() || v["residual"].is_object(), "{v}"); }

    let source = walker();
    let out = dir.join("walk");
    let v = clear(&save(&dir, "w.json", &source), "walk", &["--between", "mid_L,ball", "--from", "0.18", "--to", "0.28", "--out", out.to_str().unwrap()]).unwrap();
    if v["changed"] == true {
        let (a, b) = (File::export(&source, "walk"), File::export(&common::read_json(&out.join("recipe.json")), "walk"));
        // While the foot stands its lowest place is where it was, whenever that is.
        for i in 0..40 {
            let t = (i as f64 + 0.5) / 40.0;
            let (x, y) = (a.part(0, "mid_L", t), b.part(0, "mid_L", t));
            let low = x.iter().flatten().map(|p| p[1]).fold(f64::INFINITY, f64::min);
            if low > 0.008 { continue; }
            let slip = x.iter().flatten().zip(y.iter().flatten()).filter(|(p, _)| p[1] < low + 0.001).map(|(p, q)| len(sub(*p, *q))).fold(0.0, f64::max);
            assert!(slip < 0.003 || v["broken"].to_string().contains("mid_L"), "{t}: {slip} {v}");
        }
    } else { panic!("the walk needs a change: {v}"); }
}

#[test]
fn what_is_saved_is_what_was_measured_whatever_else_corrects_the_joint() {
    let dir = scratch("clear-order");
    let mut r = flier();
    let out = dir.join("one");
    let args = |o: &Path| vec!["--between".to_string(), "arm_L,ball".into(), "--id".into(), "first".into(), "--out".into(), o.to_str().unwrap().into()];
    let run = |r: &Value, o: &Path| { let a = args(o); clear(&save(&dir, "r.json", r), "fold", &a.iter().map(String::as_str).collect::<Vec<_>>()).unwrap() };
    assert!(run(&r, &out)["cleared"] == true);
    r = common::read_json(&out.join("recipe.json"));
    // A second row on the same joint, about other axes, and by a lot.
    r["motion"]["corrections"].as_array_mut().unwrap().push(json!({"id": "second", "clip": "fold", "bones": {"arm_0_L": [[0, 0, 0, 0], [0.5, 20, 30, 0], [1, 0, 0, 0]]}}));
    let out = dir.join("two");
    let v = run(&r, &out);
    let next = common::read_json(&out.join("recipe.json"));
    let ids: Vec<&str> = next["motion"]["corrections"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect();
    assert!(ids == ["second", "first"] && v["order"].is_string(), "{ids:?} {v}");
    let exported = File::export(&next, "fold");
    let deep = exported.depth(0, "arm_L", num(&v["pairs"][0]["after"]["time"]));
    let told = num(&v["pairs"][0]["after"]["depthM"]) / exported.unit;
    assert!(v["cleared"] == true && (deep - told).abs() < 0.002, "{deep} {told} {v}");

    // The clip has changed and needs nothing now. The old row would only spoil it.
    for named in [true, false] {
        let mut fine = common::read_json(&dir.join("one/recipe.json"));
        fine["motion"]["clips"]["fold"]["tracks"] = json!({"bone:arm_0_L.rotation": [[0, 0, 0, 0], [1, 0, 0, -10]]});
        let out = dir.join(format!("three{named}"));
        let file = save(&dir, "fine.json", &fine);
        let mut a = vec!["--id", "first", "--out", out.to_str().unwrap()];
        if named { a.extend(["--between", "arm_L,ball"]); }
        let v = clear(&file, "fold", &a).unwrap();
        assert!(v["cleared"] == true && v["changed"] == true && v["removed"] == "first" && v["correction"].is_null(), "{v}");
        let next = common::read_json(&out.join("recipe.json"));
        assert!(next["motion"]["corrections"].as_array().unwrap().is_empty(), "{}", next["motion"]);
        assert!(common::read_json(&file)["motion"]["corrections"].as_array().unwrap().len() == 1, "the recipe that was given stays");
    }
}

/// A copy that is a mirror image holds with its other hands, at another pace.
#[test]
fn holds_of_a_mirrored_copy_are_measured_or_said_not_to_be() {
    let dir = scratch("clear-mirror");
    let mut r = holder();
    // Each hand by itself, so left and right don't stand in for each other.
    r["motion"]["clips"]["grip"]["ops"].as_array_mut().unwrap().truncate(1);
    r["motion"]["clips"]["other"] = json!({"copy": "grip", "mirror": true, "speed": 0.5});
    r["motion"]["include"] = json!(["grip", "other"]);
    let out = dir.join("out");
    let v = clear(&save(&dir, "r.json", &r), "other", &["--between", "arm_R,ball", "--out", out.to_str().unwrap()]).unwrap();
    let held: Vec<&Value> = v["held"].as_array().unwrap().iter().filter(|h| h["kept"].as_str().unwrap().starts_with("the hold")).collect();
    let (a, b) = (File::export(&r, "other"), File::export(&common::read_json(&out.join("recipe.json")), "other"));
    let times: Vec<f64> = (0..20).map(|i| (i as f64 + 0.5) / 5.0).collect();
    assert!(v["cleared"] == true && !held.is_empty() && v["unmeasuredHolds"].is_null(), "{v}");
    assert!(moved(&a, &b, &["arm_1_R"], &times) > 0.02 && moved(&a, &b, &["arm_end_R"], &times) < 0.0015, "{v}");

    let mut bar = r["parts"][0].clone();
    bar["uid"] = json!("bar");
    bar["params"]["shapes"][0] = json!({"type": "ellipsoid", "center": [0.0, 0.33, 0.2], "radii": [0.3, 0.03, 0.03]});
    r["parts"].as_array_mut().unwrap().push(bar);
    r["motion"]["clips"]["grip"]["ops"][0]["to"] = json!("skin:bar");
    let v = clear(&save(&dir, "skin.json", &r), "other", &["--between", "arm_R,ball"]).unwrap();
    assert!(v["cleared"] != true && v["unmeasuredHolds"][0]["why"].as_str().unwrap().contains("mirror"), "{v}");
}

/// A sole that swells as the ankle bends: what clears the shin moves the sole that stands.
#[test]
fn a_sole_that_a_shape_moves_with_the_joint_is_measured_as_it_is_drawn() {
    let dir = scratch("clear-sole");
    let low = |f: &File, t: f64| f.part(0, "mid_L", t).iter().flatten().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let run = |swells: bool| {
        let mut r = walker();
        // The clip as it is never turns it on.
        if swells { r["shapes"] = json!({"sole": {"follow": {"bones": ["mid_2_L"], "by": [0, 0, -12]}, "ops": [{"op": "inflate", "target": "mid_L", "mask": {"sphere": [0.45, 0.0, 0.0]}, "radius": 0.08, "falloff": 0.1, "strength": 0.03}]}}); }
        let out = dir.join(format!("out{swells}"));
        let path=save(&dir,"r.json",&r);
        let source=std::fs::read(&path).unwrap();
        let v=clear(&path,"walk",&["--between","mid_L,ball","--out",out.to_str().unwrap()]).unwrap();
        let a=File::export(&r,"walk");
        if !out.join("recipe.json").is_file(){
            // Refusing an infeasible correction is safer than writing a
            // candidate that breaks the plant. Verify actual source
            // contact, unchanged input, and explicit remaining conflict.
            let measured=v["discardedTrialPlantViolations"].as_array().is_some_and(|rows|rows.iter().any(|r|
                r["kept"]=="the plant of mid_L" && num(&r["offM"])>num(&r["mostM"]) && r["sourceVertex"].is_number()
                    && r["sourcePositionM"].as_array().is_some_and(|p|p.len()==3) && r["trialPositionM"].as_array().is_some_and(|p|p.len()==3)));
            assert!(swells&&v["changed"]==false&&v["cleared"]==false&&(v["residual"]["heldBackBy"].to_string().contains("the plant of mid_L")||v["residual"]["heldBackBy"].to_string().contains("the hold path_mid_L")||measured)&&num(&v["residual"]["byM"])>0.002,"{v:#}");
            assert!((0..40).map(|i|0.12*i as f64/40.).any(|t|low(&a,t)<0.008),"actual baseline plants its sole");
            assert_eq!(std::fs::read(&path).unwrap(),source);
            return (v,None);
        }
        let b=File::export(&common::read_json(&out.join("recipe.json")),"walk");
        let sinks=(0..40).map(|i|0.12*i as f64/40.).filter(|t|low(&a,*t)<0.008).map(|t|low(&a,t)-low(&b,t)).fold(0.,f64::max);
        (v,Some(sinks))
    };
    let (v,sinks)=run(false);
    assert!(v["cleared"]==true&&v["broken"].is_null()&&sinks.is_some_and(|s|s<0.0015),"{sinks:?} {v}");
    let (v,sinks)=run(true);
    assert_eq!(v["cleared"],false);
    if let Some(sinks)=sinks{assert!(v["broken"].to_string().contains("the plant of mid_L")&&sinks>0.002,"{sinks} {v}");}
}

/// A bar that swells as the shoulder turns: the hand is where it was, and its skin isn't.
#[test]
fn a_hold_on_skin_that_a_shape_moves_with_the_joint_is_measured_as_it_is_drawn() {
    let dir = scratch("clear-swell");
    let run = |swells: bool| {
        let mut r = holder();
        let mut bar = r["parts"][0].clone();
        bar["uid"] = json!("bar");
        bar["params"]["shapes"][0] = json!({"type": "ellipsoid", "center": [0.0, 0.33, 0.2], "radii": [0.3, 0.03, 0.03]});
        r["parts"].as_array_mut().unwrap().push(bar);
        for o in r["motion"]["clips"]["grip"]["ops"].as_array_mut().unwrap() {
            o["to"]=json!("skin:bar");
            // The terminal has .025u radius. A pivot on the skin (the
            // old nearest-point default) embeds that thick grip; the
            // outward .030u center gap leaves its actual surface clear.
            o["gap"]=json!(0.030);
        }
        // Chest-driven swelling is independent of the arm's correction.
        if swells { r["shapes"] = json!({"swell": {"follow": {"bones": ["chest"], "by": [0, 5, 0]}, "ops": [{"op": "inflate", "target": "bar", "mask": {"sphere": [0, 0.9, 0.2]}, "radius": 1.0, "falloff": 0.1, "strength": 0.015}]}}); }
        let out = dir.join(format!("out{swells}"));
        let src=save(&dir,"r.json",&r);
        let source_bytes=std::fs::read(&src).unwrap();
        // Check the source first: the grip on the thick bar is physically
        // outside the skin before asking clearance to move its other joint.
        let touched=cli(&["motion","touch",src.to_str().unwrap(),"--between","arm_L,bar","--clips","grip"]).unwrap();
        let tolerance=num(&touched["toleranceM"]);
        let row=&touched["pairs"][0];
        assert!(row["spans"].as_array().is_none_or(|spans|spans.iter().all(|s|s["depthM"].as_f64().unwrap_or(0.)<=tolerance+1e-5)),
            "invalid starting grip: {touched}");
        let v = clear(&src, "grip", &["--between", "arm_L,ball", "--out", out.to_str().unwrap()]).unwrap();
        let a=File::export_kind(&r,"grip",swells);
        assert!(v["changed"]==true&&out.join("recipe.json").is_file(),"the deliberately swelling negative must measure an actual candidate: {v:#}");
        assert_eq!(std::fs::read(&src).unwrap(),source_bytes);
        let b=File::export_kind(&common::read_json(&out.join("recipe.json")),"grip",swells);
        // The negative is evaluated on the same dense material anchor used
        // by the original hold. A simplified LOD's different nearest triangle
        // and face-normal basis do not identify that same patch. The positive
        // retains its game-LOD check below.
        if swells {
            let recipe=Recipe::from_value(r.clone()).unwrap();
            let recipe=recipe.expanded().unwrap().into_owned();
            let asset=gb_rig::assemble(&recipe,&Default::default()).unwrap();
            let raw=gb_motion::posed_clips(&asset,&recipe,Some(&["grip".to_owned()])).unwrap();
            let (grips,unknown)=gb_motion::grips(&raw[0]);
            assert!(unknown.is_empty(),"{unknown:?}");
            let grip=grips.iter().find(|g|g.id=="grip_L").unwrap();
            assert_eq!(grip.grip,[0.;3]);
            for f in [&a,&b] {
                let rest=f.glb.scene(0,None,0.,false).unwrap().meshes.remove(0);
                assert_eq!(rest.indices,asset.indices,"dense assembly identity");
                assert_eq!(rest.positions.len(),asset.positions.len());
                assert!(rest.positions.iter().zip(&asset.positions).all(|(v,w)|(*v as f64/f.unit-*w as f64).abs()<2e-6));
                let j=&f.glb.glb.json;
                let mesh=j["nodes"][f.glb.mesh_nodes()[0].0]["mesh"].as_u64().unwrap() as usize;
                let own=f.glb.glb.read(j["meshes"][mesh]["primitives"][0]["attributes"]["_REGION"].as_u64().unwrap() as usize).unwrap().0;
                assert_eq!(own.len(),asset.region.len());
                assert!(own.iter().zip(&asset.region).all(|(x,y)|*x as u32==*y));
            }
            let offset=|f:&File,t:f64| {
                let s=grip.spot(t).unwrap();
                assert!(s.iter().all(|(v,w)|*v<asset.vertex_count()&&asset.regions[asset.region[*v] as usize]=="bar"&&*w>=0.));
                assert!((s.iter().map(|(_,w)|w).sum::<f64>()-1.).abs()<1e-8);
                let m=f.glb.scene(0,Some("grip"),t,false).unwrap().meshes.remove(0);
                let get=|p:&[f32],v:usize|[0,1,2].map(|k|p[3*v+k] as f64);
                let mix=|p:&[f32]|s.iter().fold([0.;3],|a,(v,w)|add(a,scale(get(p,*v),*w)));
                let p=scale(mix(&m.positions),1./f.unit);
                let n=norm(mix(&m.normals));
                let side=sub(get(&m.positions,s[1].0),get(&m.positions,s[0].0));
                let x=norm(sub(side,scale(n,dot(side,n))));
                assert!(len(n)>0.99&&len(x)>0.99);
                let d=sub(f.joint(&grip.by,t),p);
                [dot(d,x),dot(d,n),dot(d,cross(x,n))]
            };
            let slips=(0..=120).map(|i|i as f64/60.).filter(|t|grip.firm.iter().any(|f|*t>=f[0]-1e-6&&*t<=f[1]+1e-6))
                .map(|t|len(sub(offset(&a,t),offset(&b,t)))).fold(0.,f64::max);
            let told=v["held"].as_array().unwrap().iter().find(|row|row["kept"]=="the hold grip_L"&&row.get("offM").is_some()).unwrap();
            let at=num(&told["time"]);
            let actual_at=len(sub(offset(&a,at),offset(&b,at)))*a.unit;
            println!("actual dense grip slip {slips:.8}u, at reported {at:.5}s {actual_at:.8}m; reported {:?}",told["offM"]);
            assert!((actual_at-num(&told["offM"])).abs()<1e-4,"source/candidate report must agree with actual exported material grip: {actual_at} {told}");
            return (v,slips);
        }
        // Identify one material patch on the actual shared exported bind
        // surface, not a new nearest point for each changing pose. Sliding
        // along the bar can be a broken grip even at an unchanged normal gap.
        let bind=a.part_pose(0,"bar",None,0.);
        assert_eq!(bind,b.part_pose(0,"bar",None,0.),"same actual bind triangles in order");
        let hand_bind=scale(a.glb.joint_positions(None,0.).unwrap().into_iter().find(|p|p.0=="arm_end_L").unwrap().1,1./a.unit);
        let vertices:Vec<f32>=bind.iter().flatten().flatten().map(|v|*v as f32).collect();
        let indices:Vec<u32>=(0..(3*bind.len()) as u32).collect();
        let hit=gb_core::bvh::Bvh::new(&vertices,&indices).closest(hand_bind,1.,|_,_|true).unwrap();
        let [p,q,r]=bind[hit.face];
        let (u,edge_v,d)=(sub(q,p),sub(r,p),sub(hit.point,p));
        let det=dot(u,u)*dot(edge_v,edge_v)-dot(u,edge_v).powi(2);
        assert!(det>1e-18,"nondegenerate anchor triangle");
        let y=(dot(d,u)*dot(edge_v,edge_v)-dot(d,edge_v)*dot(u,edge_v))/det;
        let z=(dot(d,edge_v)*dot(u,u)-dot(d,u)*dot(u,edge_v))/det;
        let bary=[1.-y-z,y,z];
        assert!(bary.iter().all(|w|*w>=-1e-5&&*w<=1.+1e-5),"{bary:?}");
        let offset=|f:&File,t:f64| {
            let triangle=f.part(0,"bar",t)[hit.face];
            let point=(0..3).fold([0.;3],|p,i|add(p,scale(triangle[i],bary[i])));
            let tangent=norm(sub(triangle[1],triangle[0]));
            let normal=norm(cross(tangent,sub(triangle[2],triangle[0])));
            assert!(len(normal)>0.99);
            let bitangent=cross(normal,tangent);
            let d=sub(f.joint("arm_end_L",t),point);
            [dot(d,tangent),dot(d,bitangent),dot(d,normal)]
        };
        let slips=(0..=60).map(|i| i as f64/30.).map(|t|len(sub(offset(&a,t),offset(&b,t)))).fold(0.,f64::max);
        (v, slips)
    };
    let (v, slips) = run(false);
    assert!(v["changed"] == true && v["broken"].is_null() && slips < 0.0015, "{slips} {v}");
    let (v, slips) = run(true);
    assert!(v["cleared"] == false && v["broken"].to_string().contains("the hold grip_L") && slips > 0.004, "{slips} {v}");
}

/// What is asked for between two keys, for less than a hundredth of a second.
#[test]
fn what_is_meant_for_a_moment_between_two_keys_is_looked_at() {
    let dir = scratch("clear-moment");
    let ask = ["--between", "arm_L,ball", "--joints", "arm_0_L"];
    let gap = |gap: f64, start: f64, end: f64| { let mut r = beside("bar", [-0.281, 0.045, 0.1], 0.03); r["motion"]["touches"] = json!([{"between": ["arm_L", "bar"], "as": "clear", "gap": gap, "start": start, "end": end}]); r };
    // Where the way out of the ball comes too near, and only then.
    let out = dir.join("near");
    let v = clear(&save(&dir, "r.json", &gap(0.07, 0.5021, 0.5029)), "fold", &[&ask[..], &["--out", out.to_str().unwrap()]].concat()).unwrap();
    let left = File::export(&common::read_json(&out.join("recipe.json")), "fold").gap("arm_L", "bar", 0.5025);
    assert!(if v["cleared"] == true { left > 0.068 } else { v["madeWorse"].to_string().contains("too close") }, "{left} {v}");
    // While it eases in, and never met: it was looked at if it is told of.
    let v = clear(&save(&dir, "ease.json", &gap(5.0, 0.1821, 0.1829)), "fold", &ask).unwrap();
    let told = &v["alreadyWrong"]["pairs"][0];
    assert!((0.182..0.183).contains(&num(&told["time"])) && told["between"] == json!(["arm_L", "bar"]), "{v}");
    // The two themselves: they may press, but not for this moment.
    let mut r = flier();
    r["motion"]["touches"] = json!([{"between": ["arm", "ball"], "as": "press", "depth": 0.2, "start": 0.33, "end": 0.67}, {"between": ["arm", "ball"], "as": "clear", "start": 0.5021, "end": 0.5029}]);
    let out = dir.join("own");
    let v = clear(&save(&dir, "own.json", &r), "fold", &["--between", "arm_L,ball", "--out", out.to_str().unwrap()]).unwrap();
    assert!(v["changed"] == true, "{v}");
    let deep = File::export(&common::read_json(&out.join("recipe.json")), "fold").depth(0, "arm_L", 0.5025);
    assert!(deep < 0.002, "{deep} {v}");
}

#[test]
fn what_nobody_can_measure_is_never_called_clear() {
    let dir = scratch("clear-unknown");
    let run = |between: Value, still: bool, more: &[&str]| {
        let mut r = flier();
        if still { r["motion"]["clips"]["fold"]["tracks"] = json!({"bone:arm_0_L.rotation": [[0, 0, 0, 0], [1, 0, 0, -10]]}); }
        r["motion"]["touches"] = json!([{"between": between, "as": "clear"}]);
        clear(&save(&dir, "r.json", &r), "fold", more).unwrap()
    };
    // Two selections that share the ball can't be told apart.
    let shared = json!(["arm_L+ball", "ball"]);
    for still in [true, false] {
        for more in [&[][..], &["--between", "arm_L,ball"]] {
            let v = run(shared.clone(), still, more);
            assert!(v["cleared"].is_null() && v["changed"] != still && v["unmeasured"]["pairs"][0]["path"] == "/motion/touches/0", "{still} {more:?} {v}");
            let v = run(json!(["arm_L", "ball"]), still, more);
            assert!(v["cleared"] == true && v["unmeasured"].is_null(), "{still} {more:?} {v}");
        }
    }
    // It says nothing of two others that were asked for, while nothing changes.
    let v = run(shared, true, &["--between", "arm_R,body"]);
    assert!(v["cleared"] == true && v["unmeasured"].is_object(), "{v}");
}

/// Swimming below y = 0 there is no floor to go through.
#[test]
fn off_the_ground_a_part_may_go_lower() {
    let dir = scratch("clear-low");
    let mut r = flier();
    // Something above and outside the arm, as it comes up from hanging.
    r["parts"] = ball(0.6, [-0.25, 0.08, 0.0], [0.05, 0.05, 0.15]);
    r["rig"]["constraints"]["pelvis"]["translation"][1]=json!([-1.05,0.05]);
    r["motion"]["clips"]["fold"]["tracks"] = json!({"bone:arm_0_L.rotation": [[0, 0, 0, -65], [0.5, 0, 0, -40], [1, 0, 0, -65]], "bone:pelvis.translation": [[0, 0, -1, 0], [1, 0, -1, 0]]});
    let out = dir.join("out");
    let v = clear(&save(&dir, "r.json", &r), "fold", &["--between", "arm_L,ball", "--joints", "arm_0_L", "--out", out.to_str().unwrap()]).unwrap();
    let (a, b) = (File::export(&r, "fold"), File::export(&common::read_json(&out.join("recipe.json")), "fold"));
    let low = |f: &File| f.part(0, "arm_L", 0.5).iter().flatten().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    assert!(low(&a) < 0.0 && low(&b) < low(&a) - 0.005, "the way out is down: {} {} {v}", low(&a), low(&b));
    assert!(v["cleared"] == true && v["broken"].is_null(), "{v}");
}

/// Two arms reach down past a ball.
fn gliding() -> Value {
    let mut r = flier();
    r["spine"] = json!([{"id": "r0", "y": 0.5, "z": -0.5, "w": 0.16, "h": 0.16}, {"id": "r1", "y": 0.5, "z": 0.5, "w": 0.16, "h": 0.16}]);
    r["limbs"][0]["mount"]["depth"] = json!(0.7);
    // This control deliberately slides fore-aft and yaws the upper arm.
    // The joint that compensates is a signed yaw hinge, not the unrelated
    // planar X/Y elbow used by the original flier fold control.
    r["limbs"][0]["bendLimits"]=json!([null,null]);
    r["limbs"][0]["articulation"]["joints"][0]=json!({"type":"hinge","axis":[0,1,0],"min":-90,"max":90});
    r["parts"] = json!([{"uid": "ball", "part": "prims", "surface": "separate", "mount": {"bind": ["r0", "r1", 0.66], "theta": 0, "depth": 1}, "params": {"shapes": [{"type": "ellipsoid", "center": [0.12, 0.0, 0.06], "radii": [0.06, 0.06, 0.06]}]}}]);
    r["rig"]["glides"] = json!({"shoulder": {"bone": "arm_0", "pair": true, "along": {"way": [0, 0, 1], "range": [-0.12, 0.06]}}});
    let key = |s: f64| json!([[0, 0, 0, 0], [0.5, 0, s * 14.0, 0], [1, 0, 0, 0]]);
    r["motion"]["clips"]["fold"]["tracks"] = json!({"bone:arm_0_L.rotation": key(-1.0), "bone:arm_0_R.rotation": key(1.0)});
    r
}

/// Their upper parts can't turn, so only the glide of their roots can bring them out of it.
#[test]
fn a_shoulder_that_glides_can_bring_an_arm_clear() {
    let r = gliding();
    let dir = scratch("gliding");
    let file = save(&dir, "arm.json", &r);
    let out = dir.join("out");
    let report = clear(&file, "fold", &["--joints", "arm_0_L.glide,arm_0_R.glide", "--out", out.to_str().unwrap()]).unwrap();
    assert_eq!(report["cleared"], true, "{report:#}");
    // The change is a glide and nothing else, back where it was at both ends.
    let next: Value = serde_json::from_str(&std::fs::read_to_string(out.join("recipe.json")).unwrap()).unwrap();
    let row = &next["motion"]["corrections"][0];
    assert!(row.get("bones").is_none(), "{row}");
    let keys = row["glides"]["arm_0_L"].as_array().unwrap();
    assert!(keys[0][1] == 0.0 && keys[keys.len() - 1][1] == 0.0 && keys.iter().all(|k| k[1].as_f64().unwrap().abs() <= 0.12), "{row}");
    // And it is in the clip that is made from it.
    let went = |r: &Value| {
        let r = Recipe::from_value(r.clone()).unwrap();
        let a = gb_rig::asset::assemble(&r, &Default::default()).unwrap();
        let c = gb_motion::build_clips(&a, &r, None).unwrap();
        let p = gb_motion::pose_at(&a, Some(&c[0]), 0.5).1;
        p[a.bone_index["arm_0_L"]]
    };
    let (a, b) = (went(&r), went(&next));
    assert!((a[2] - b[2]).abs() > 0.015, "{a:?} {b:?}");
}

/// A stayed wrist with actual two-span slack, independent of the placement
/// of the obstacle or whether the authored path enters it at a fixed end.
fn stayed_slack() -> Value {
    let mut r = gliding();
    // Unlike the paired negative near-straight fixture below, this arm
    // has deliberately bent, coplanar Y-hinge spans. The old first two
    // spans total .30267u, yet staying through the actual glide demanded
    // a .31694u chord. Keep the nominal wrist in place and give the two
    // links actual slack: .16/.14u along X, opposite .075u offsets in Z.
    r["limbs"][0]["segments"]=json!([[0.16,0,0.075],[0.14,0,-0.075],[0.1,0,0]]);
    r["limbs"][0]["articulation"]["first"]["forward"]=json!([0.16,0,0.075]);
    r["rig"]["glides"]["shoulder"]["end"] = json!("stay");
    let asset=gb_rig::assemble(&Recipe::from_value(r.clone()).unwrap(),&Default::default()).unwrap();
    let [a,b,c]=["arm_0_L","arm_1_L","arm_2_L"].map(|n|asset.bone(n).unwrap().rest);
    let (span,chord)=(len(sub(b,a))+len(sub(c,b)),len(sub(c,a)));
    assert!(span>0.33&&span-chord>0.02,"actual assembled wrist span {span}, chord {chord}");
    r
}

/// With their hands kept in place, the arms turn to bring them back. That is as good, unless
/// one of those joints was locked, or was told how far or which way it may turn.
#[test]
fn a_hand_that_stays_keeps_to_the_joints_that_may_turn() {
    let mut r=stayed_slack();
    r["motion"]["clips"]["fold"]["from"]=json!("rest");
    // The unchanged obstacle actually penetrated the fixed first pose by
    // .04248m, making the former positive logically impossible. Deliberately
    // move only the obstacle down and away at both ends, and back into the
    // arm during its middle sweep (the measured separation was mainly +Y).
    // Its own authored motion is not a correction DOF. Preserve the arm,
    // glide/stay authority, and every lock/budget/clearance expectation.
    r["rig"]["constraints"]["ball"]=json!({"translation":[[0,0],[-0.18,0.], [0,0]]});
    r["motion"]["clips"]["fold"]["tracks"]["bone:ball.translation"]=json!([[0,0,-0.18,0],[0.5,0,-0.025,0],[1,0,-0.18,0]]);
    let baseline=File::export(&r,"fold");
    let ends=[baseline.depth(0,"arm_L",0.),baseline.depth(0,"arm_L",1.)];
    let middle=baseline.deepest(0,"arm_L",1.);
    assert!(ends.iter().all(|d|*d<0.001)&&middle>0.02,"source must have clear ends and real interior overlap: {ends:?}, peak {middle}");
    let dir = scratch("gliding-stay");
    let file = save(&dir, "arm.json", &r);
    let glides = "arm_0_L.glide,arm_0_R.glide";
    let run = |name: &str, more: &[&str]| {
        let out = dir.join(name);
        let mut args = more.to_vec();
        args.extend(["--out", out.to_str().unwrap()]);
        let report = clear(&file, "fold", &args).unwrap();
        // How far one of its joints turned at most, in the clip made from the candidate.
        let turns = |r: &Value| {
            let r = Recipe::from_value(r.clone()).unwrap();
            let a = gb_rig::asset::assemble(&r, &Default::default()).unwrap();
            let c = gb_motion::build_clips(&a, &r, None).unwrap().remove(0);
            (0..=40).map(|i| { let mut p = gb_motion::Poser::new(&a); let mut s = vec![[1.0; 3]; a.bones.len()]; c.sample(i as f64 / 40.0, &mut p.q, &mut p.t, &mut s);
                (p.q[a.bone_index["arm_1_L"]],gb_motion::pose_at(&a,Some(&c),i as f64/40.).1[a.bone_index["arm_2_L"]]) }).collect::<Vec<_>>()
        };
        let next: Value = serde_json::from_str(&std::fs::read_to_string(out.join("recipe.json")).unwrap()).unwrap();
        let original=turns(&r);let candidate=turns(&next);
        let most=original.iter().zip(&candidate).map(|(a,b)|2.0*(0..4).map(|k|a.0[k]*b.0[k]).sum::<f64>().abs().min(1.).acos().to_degrees()).fold(0.,f64::max);
        let gap=original.iter().zip(&candidate).map(|(a,b)|len(sub(a.1,b.1))).fold(0.,f64::max);
        println!("glide {name}: max intended wrist gap {gap:.8} recipe units, inner correction {most:.5} degrees");
        if report["cleared"]==true {
            let candidate_file=File::export(&next,"fold");
            assert!(candidate_file.deepest(0,"arm_L",1.)<0.001,"actual exported skin must be clear");
            assert!(gap*baseline.unit<=2.*num(&report["toleranceM"]),"actual stayed wrist exceeded its existing contact tolerance: {gap}");
        }
        (report, most)
    };
    let broken = |r: &Value, what: &str| r["broken"].as_array().is_some_and(|b| b.iter().any(|b| b["kept"] == what));
    let (free, most) = run("free", &["--joints", glides]);
    assert!(free["cleared"] == true && most > 3.0, "{most} {free:#}");
    let (locked, _) = run("locked", &["--joints", glides, "--keep", "arm_1_L"]);
    assert!(locked["cleared"] == false && broken(&locked, "the lock on arm_1_L"), "{locked:#}");
    let (little, _) = run("little", &["--joints", &format!("{glides},arm_1_L=1")]);
    assert!(little["cleared"] == false && broken(&little, "the most that arm_1_L may turn"), "{little:#}");
    // The most for every joint is also for the ones that nobody named, and the default is not.
    let (all, _) = run("all", &["--joints", glides, "--most", "1"]);
    assert!(all["cleared"] == false && broken(&all, "the most that arm_1_L may turn"), "{all:#}");
    let (room, _) = run("room", &["--joints", glides, "--most", "60"]);
    assert_eq!(room["cleared"], true, "{room:#}");
    // So is a limit that the recipe declares for it: hardly any room from where it is at rest.
    // One degree of travel relative to the actual bind (the distal
    // spans need not be straight at bind), not an impossible absolute
    // geometric interval around a straight pose.
    r["limbs"][0]["articulation"]["joints"][0]=json!({"type":"hinge","axis":[0,1,0],"min":-60,"max":60});
    r["limbs"][0]["articulation"]["joints"][1]=json!({"type":"hinge","axis":[0,0,1],"min":-1,"max":1});
    let file = save(&dir, "stiff.json", &r);
    let out = dir.join("stiff");
    let stiff = clear(&file, "fold", &["--joints", glides, "--out", out.to_str().unwrap()]).unwrap();
    // A physically enforced limit must cause an unmet stay, not a limit
    // violation. Prove that in the actual saved animation, rather than
    // requiring the report to claim the solver exceeded its declaration.
    assert!(stiff["cleared"] == false && broken(&stiff,"the stayed glide end arm_2_L"), "{stiff:#}");
    let next:Value=serde_json::from_slice(&std::fs::read(out.join("recipe.json")).unwrap()).unwrap();
    let source=File::export(&r,"fold");
    let candidate=File::export(&next,"fold");
    let recipe=Recipe::from_value(next).unwrap();
    let asset=gb_rig::assemble(&recipe,&Default::default()).unwrap();
    let table=gb_rig::joint_limits::JointTable::new(&asset,&recipe).unwrap();
    use gb_motion::anim::m3::M3;
    let times:Vec<_>=(0..=60).map(|i|i as f64/60.).collect();
    assert!(moved(&source,&candidate,&["arm_2_L"],&times)*source.unit>2.*num(&stiff["toleranceM"]));
    for t in times {
        let bones=candidate.glb.joint_transforms(Some("fold"),t).unwrap();
        let world=|name:&str|{let b=bones.iter().find(|b|b.name==name).unwrap().basis.map(norm);M3::from_cols(b[0],b[1],b[2])};
        for name in ["arm_1_L","arm_2_L"] {
            let i=asset.bone_index[name];
            let parent=&asset.bones[asset.bones[i].parent.unwrap()].name;
            let q=world(parent).t().mul(&world(name)).to_quat();
            let past=table.rows[i].intent.effective_rotation().past(q);
            assert!(past<0.005,"{name} at {t}: {past} degrees past its actual declared limit");
        }
    }
}

#[test]
fn a_stayed_glide_cannot_clear_an_obstacle_already_at_a_fixed_clip_end(){
    let r=stayed_slack(); // original, fully measured blocked-end fixture
    let baseline=File::export(&r,"fold");
    assert!(baseline.depth(0,"arm_L",0.)>0.02,"the fixed initial skin actually overlaps");
    let dir=scratch("gliding-stay-blocked-end");
    let src=save(&dir,"arm.json",&r); let out=dir.join("out");
    let v=clear(&src,"fold",&["--joints","arm_0_L.glide,arm_0_R.glide","--out",out.to_str().unwrap()]).unwrap();
    assert_eq!(v["cleared"],false,"{v:#}");
    assert!(v["residual"]["heldBackBy"].to_string().contains("first and last pose")&&num(&v["residual"]["byM"])>0.02,"{v:#}");
    assert!(out.join("recipe.json").is_file(),"editable candidate retained {v}");
    let candidate=File::export(&common::read_json(&out.join("recipe.json")),"fold");
    assert!((baseline.depth(0,"arm_L",0.)-candidate.depth(0,"arm_L",0.)).abs()<0.001,"fixed endpoint was changed");
}

#[test]
fn native_stayed_glide_reports_actual_infeasible_endpoint_in_clear_candidate(){
    let mut r=gliding();
    r["rig"]["glides"]["shoulder"]["end"]=json!("stay");
    // The prescribed fore-aft glide can clear this obstacle, but the
    // explicitly limited articulations cannot fully recover its wrist.
    // The editable result may improve clearance without a false keep.
    let tmp=scratch("native-stay-residual");
    let src=save(&tmp,"arm.json",&r);
    let out=tmp.join("out");
    let v=clear(&src,"fold",&["--joints","arm_0_L.glide,arm_0_R.glide","--out",out.to_str().unwrap()]).unwrap();
    assert_eq!(v["cleared"],false,"{v:#}");
    let broken=v["broken"].as_array().unwrap();
    assert!(broken.iter().any(|row|row["kept"].as_str().is_some_and(|k|k.contains("the stayed glide end arm_2_L"))&&row["offM"].as_f64().is_some_and(|off|off>row["mostM"].as_f64().unwrap())),"{v:#}");
    assert_eq!(v["changed"],true);
    assert!(out.join("recipe.json").is_file(),"editable candidate retained {v}");
}
