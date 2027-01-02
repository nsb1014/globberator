//! `skinSpread` in the exported file, against the same creature without it: a walker's haunch
//! swung well forward and back, and a swimmer's flipper raised and lowered.
mod common;
use common::{cli, scratch, seal, sitter, LodMesh, Skinned, WorldPose};
use gb_core::math::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn haunch() -> Value {
    let mut r = sitter();
    r["clay"]["weightFalloff"] = json!(0.012);
    r["limbs"][0]["sections"] = json!([{"at": -0.45, "front": 0.11, "back": 0.13, "out": 0.07}, {"at": 0.2, "front": 0.13, "back": 0.17, "out": 0.075},
        {"at": 0.75, "front": 0.08, "back": 0.12, "out": 0.06}, {"at": 1, "front": 0.065, "back": 0.06, "out": 0.05, "in": 0.05}]);
    common::clip(&mut r, json!({"bone:hind_0_L.rotation": common::press(-30.0, 0.0, 0.0), "bone:hind_0_R.rotation": common::press(55.0, 0.0, 0.0)}));
    r
}
fn flipper() -> Value {
    let mut r = seal();
    r["clay"] = json!({"voxel": 0.016, "smoothing": 3, "weightFalloff": 0.012});
    common::clip(&mut r, json!({"bone:fin_0_L.rotation": common::press(0.0, 0.0, 40.0), "bone:fin_0_R.rotation": common::press(0.0, 0.0, 40.0)}));
    // The deformation comparison measures just the two prescribed flipper
    // turns against a still trunk, not an unrelated stock idle slither.
    r["motion"]["clips"]["press"]["from"] = json!("rest");
    r
}

struct Made { skin: Skinned, pose: BTreeMap<String, WorldPose> }
fn made(name: &str, r: &Value) -> Made { made_at(name, r, "14000,6000,2500") }
fn made_at(name: &str, r: &Value, lods: &str) -> Made {
    let dir = scratch(&format!("spread-{name}"));
    std::fs::write(dir.join("r.json"), r.to_string()).unwrap();
    cli(&["build", dir.join("r.json").to_str().unwrap(), "--out", dir.to_str().unwrap(), "--lods", lods]).unwrap();
    let path = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).find(|p| p.extension().is_some_and(|e| e == "glb")).unwrap();
    Made { skin: common::glb_skinned(&path), pose: common::glb_world_at(&path, Some("press"), 1.0) }
}
impl Made {
    fn bone(&self, name: &str) -> V3 { self.skin.binds[self.skin.joints.iter().position(|j| j == name).unwrap()] }
    /// How much of a vertex turns with the limb on one side.
    fn share(&self, m: &LodMesh, v: usize, uid: &str, side: &str) -> f64 {
        (0..4).filter(|c| { let n = &self.skin.joints[m.joints[v][*c]]; n.starts_with(uid) && n.ends_with(side) }).map(|c| m.weights[v][c]).sum()
    }
    /// Of the skin near a joint, how far the most stretched tenth is drawn out, along the way it
    /// is drawn furthest.
    fn drawn(&self, m: &LodMesh, joint: V3, near: f64) -> f64 {
        let posed: Vec<V3> = (0..m.positions.len()).map(|i| self.skin.posed(m, i, &self.pose)).collect();
        let mut rows: Vec<(f64, f64)> = m.triangles.iter().filter(|t| len(sub(m.positions[t[0]], joint)) < near).filter_map(|t| {
            let edges = |p: &[V3]| (sub(p[t[1]], p[t[0]]), sub(p[t[2]], p[t[0]]));
            let ((a, b), (c, d)) = (edges(&m.positions), edges(&posed));
            let (aa, ab, bb) = (dot(a, a), dot(a, b), dot(b, b));
            let det = aa * bb - ab * ab;
            if det < 1e-16 { return None; }
            let (cc, cd, dd) = (dot(c, c), dot(c, d), dot(d, d));
            // The stretches squared are the eigenvalues of G^-1 G', whose trace and determinant are:
            let trace = (bb * cc - 2.0 * ab * cd + aa * dd) / det;
            let both = (cc * dd - cd * cd) / det;
            Some(((0.5 * trace + (0.25 * trace * trace - both).max(0.0).sqrt()).sqrt(), 0.5 * det.sqrt()))
        }).collect();
        rows.sort_by(|a, b| b.0.total_cmp(&a.0));
        let all: f64 = rows.iter().map(|r| r.1).sum();
        let (mut sum, mut area) = (0.0, 0.0);
        for (s, a) in rows { if area > 0.1 * all { break; } sum += s * a; area += a; }
        sum / area
    }
}

#[test]
fn a_spread_root_tears_less_on_both_sides_and_every_level() {
    for (name, r, uid) in [("haunch", haunch(), "hind"), ("flipper", flipper(), "fin")] {
        let mut wide = r.clone();
        wide["limbs"][0]["skinSpread"] = json!(0.7);
        let (was, now) = (made(&format!("{name}-was"), &r), made(name, &wide));
        assert_eq!(was.skin.binds, now.skin.binds, "{name}: a joint moved");
        assert_eq!(now.skin.meshes.len(), 3);
        for (lod, (a, b)) in was.skin.meshes.iter().zip(&now.skin.meshes).enumerate() {
            for side in ["_L", "_R"] {
                let joint = |i: usize| now.bone(&format!("{uid}_{i}{side}"));
                let (root, next) = (joint(0), joint(1));
                let long = len(sub(next, root));
                let (x, y) = (was.drawn(a, root, 1.3 * long), now.drawn(b, root, 1.3 * long));
                println!("{name} lod {lod} {side}: {x:.2} -> {y:.2}");
                // How much further than it was made, that is.
                assert!(y - 1.0 < 0.8 * (x - 1.0), "{name} lod {lod} {side}: {x} -> {y}");
                // The limb past its next joint is as firm as before, and the far body stays put.
                let mut seen = [0; 2];
                for (v, p) in b.positions.iter().enumerate() {
                    let sum: f64 = b.weights[v].iter().sum();
                    assert!((sum - 1.0).abs() < 0.01, "{sum}");
                    let s = now.share(b, v, uid, side);
                    let tip = now.bone(&format!("{uid}_end{side}"));
                    if len(sub(*p, tip)) < 0.3 * long { seen[0] += 1; assert!(s > 0.995, "{name} lod {lod} {side} {p:?}: {s}"); }
                    if len(sub(*p, root)) > 3.05 * long && len(sub(*p, tip)) > 2.0 * long && p[0] * root[0] < 0.0 { seen[1] += 1; assert!(s < 0.005, "{name} lod {lod} {side} {p:?}: {s}"); }
                }
                assert!(seen.iter().all(|n| *n > 5), "{seen:?}");
            }
        }
    }
}

/// How wide the band is comes from the creature and not from the clay.
#[test]
fn finer_clay_spreads_as_far() {
    let of = |voxel: f64| {
        let mut r = haunch();
        r["clay"]["voxel"] = json!(voxel);
        r["limbs"][0]["skinSpread"] = json!(0.7);
        made(&format!("clay-{voxel}"), &r)
    };
    let (a, b) = (of(0.02), of(0.011));
    let (ma, mb) = (&a.skin.meshes[0], &b.skin.meshes[0]);
    let hip = b.bone("hind_0_L");
    let long = len(sub(b.bone("hind_1_L"), hip));
    let (mut n, mut off, mut most) = (0, 0.0, 0.0f64);
    for (v, p) in ma.positions.iter().enumerate().filter(|(_, p)| len(sub(**p, hip)) < 1.2 * long) {
        let near = (0..mb.positions.len()).min_by(|i, j| len(sub(mb.positions[*i], *p)).total_cmp(&len(sub(mb.positions[*j], *p)))).unwrap();
        let d = (a.share(ma, v, "hind", "_L") - b.share(mb, near, "hind", "_L")).abs();
        n += 1; off += d; most = most.max(d);
    }
    println!("{n} places, {:.3} apart on average and {most:.3} at most", off / n as f64);
    assert!(n > 200 && off / (n as f64) < 0.03, "{n} {off} {most}");
}

#[test]
fn a_spread_that_cant_be_says_why() {
    let dir = scratch("spread-wrong");
    for (value, surface, _what) in [(json!(2), None, "from 0 to 1.5"), (json!([0.5, 0.2, 0.1, 0.1]), None, "more spreads than segments"), (json!("wide"), None, "a spread is a number"), (json!(0.5), Some("independent"), "surface of its own")] {
        let mut r = haunch();
        r["limbs"][0]["skinSpread"] = value;
        if let Some(s) = surface { r["limbs"][0]["surface"] = json!(s); }
        std::fs::write(dir.join("r.json"), r.to_string()).unwrap();
        let e=cli(&["build",dir.join("r.json").to_str().unwrap(),"--out",dir.to_str().unwrap()]).unwrap_err();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("rig.invalidSkinSpread","/limbs/0/skinSpread"));assert_eq!(d.received.as_ref(),Some(&r["limbs"][0]["skinSpread"]));if surface.is_some(){assert!(d.allowed["const"].is_null());}else{assert_eq!(d.allowed["oneOf"][0]["maximum"].as_f64(),Some(1.5));}
    }
}

/// The densest detail level, as (place, weight on each bone), and the rest of the build.
fn dense(name: &str, r: &Value) -> (Made, Value) {
    let m = made(name, r);
    let dir = scratch(&format!("spread-{name}-again"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("r.json"), r.to_string()).unwrap();
    cli(&["build", dir.join("r.json").to_str().unwrap(), "--out", dir.to_str().unwrap(), "--lods", "14000,6000,2500"]).unwrap();
    let report = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).find(|p| p.to_str().unwrap().ends_with(".report.json")).unwrap();
    (m, common::read_json(&report))
}
/// The walker with paint at a hip and forelegs that glide, both of which change the skin that
/// joints are centred on.
fn busy() -> Value {
    let mut r = haunch();
    r["rig"]["glides"] = json!({"blade": {"bone": "fore_0", "pair": true, "along": {"way": [0, 0, 1], "range": [-0.05, 0.05]}}});
    r["skin"] = json!({"paint": [{"op": "smooth", "iterations": 12, "strength": 1, "region": {"bone": "hind_0_R", "within": 0.2}}, {"op": "smooth", "iterations": 12, "strength": 1, "region": {"bone": "fore_0_L", "within": 0.2}}]});
    r
}

/// No spread, however it is written, is the same serialized asset apart from source provenance. A spread on one pair leaves every joint
/// and every foot where paint and glides had put them.
#[test]
fn it_moves_no_joint_and_no_foot() {
    let bytes = |name: &str, spread: Option<Value>| {
        let mut r = busy();
        if let Some(s) = spread { r["limbs"][0]["skinSpread"] = s; }
        let dir = scratch(&format!("spread-{name}"));
        std::fs::write(dir.join("r.json"), r.to_string()).unwrap();
        cli(&["build", dir.join("r.json").to_str().unwrap(), "--out", dir.to_str().unwrap()]).unwrap();
        let path = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).find(|p| p.extension().is_some_and(|e| e == "glb")).unwrap();
        std::fs::read(path).unwrap()
    };
    // The exact source fingerprint deliberately differs for different
    // written recipes. Every other JSON field and every binary byte
    // must still be identical for these semantically absent spreads.
    let parse = |data: Vec<u8>| {
        let mut g = gb_gltf::Glb::parse(&data).unwrap();
        let fingerprint = g.json["scenes"][0]["extras"]["globberator"]["jointMotionContract"]
            .as_object_mut().unwrap().remove("sourceFingerprint").unwrap();
        let f = fingerprint.as_str().unwrap();
        assert!(f.len() == 64 && f.bytes().all(|c| c.is_ascii_hexdigit()), "{f}");
        (g,f.to_owned())
    };
    let (none,source) = parse(bytes("none",None));
    let mut sources = std::collections::BTreeSet::from([source]);
    for (name,spread) in [("zero",json!(0)),("empty",json!([])),("zeros",json!([0,0]))] {
        let (g,source) = parse(bytes(name,Some(spread)));
        assert!(sources.insert(source), "distinct written source: {name}");
        assert!(g.bin == none.bin, "nonzero binary difference for {name}");
        assert!(g.json == none.json, "non-provenance JSON difference for {name}");
    }
    let mut plain = busy();
    plain["skin"] = Value::Null;
    let mut wide = busy();
    wide["limbs"][0]["skinSpread"] = json!([0.7, 0.4]);
    let ((unpainted, _), (was, a), (now, b)) = (dense("plain", &plain), dense("busy", &busy()), dense("busy-wide", &wide));
    assert_ne!(unpainted.skin.binds, was.skin.binds, "the paint has to matter to a joint here");
    assert_eq!(was.skin.joints, now.skin.joints);
    assert_eq!(was.skin.binds, now.skin.binds);
    assert_eq!(a["fittedContacts"], b["fittedContacts"]);
    assert_eq!(a["pivots"], b["pivots"]);
    let rows = b["skinSpread"].as_array().unwrap();
    println!("{rows:?}");
    assert!(rows.len() == 4 && rows.iter().all(|r| r["settled"] == true) && a.get("skinSpread").is_none());
}

/// A joint's spread changes how much of a place turns with the limb, and nothing else: what is
/// left on each side keeps its own mix of bones, and a slight spread is a slight change.
#[test]
fn it_keeps_the_mix_on_each_side() {
    // A short thigh, whose knee is close enough to blend with the hip.
    let of = |name: &str, spread: f64| {
        let mut r = haunch();
        r["limbs"][0]["segments"] = json!([[0.05, -0.1, 0.05], [0.0, -0.24, -0.1], [0.0, -0.13, 0.05]]);
        r["limbs"][0]["sections"] = Value::Null;
        r["clay"]["weightFalloff"] = json!(0.03);
        if spread > 0.0 { r["limbs"][0]["skinSpread"] = json!(spread); }
        // Every triangle there is, so that the two have the same ones.
        made_at(name, &r, "400000")
    };
    let was = of("mix", 0.0);
    let on = |m: &Made, v: usize| { let l = &m.skin.meshes[0]; let mut w = vec![0.0; m.skin.joints.len()]; for c in 0..4 { w[l.joints[v][c]] += l.weights[v][c]; } w };
    let mut last = 0.0;
    for spread in [0.02, 0.2, 0.7] {
        let now = of(&format!("mix-{spread}"), spread);
        // By place, since the export orders vertices by their weights too.
        let key = |p: V3| p.map(|x| (x * 1e6).round() as i64);
        let there: BTreeMap<[i64; 3], usize> = now.skin.meshes[0].positions.iter().enumerate().map(|(i, p)| (key(*p), i)).collect();
        let limb = |side: &str| -> Vec<bool> { was.skin.joints.iter().map(|n| n.starts_with("hind_") && n.ends_with(side)).collect() };
        let (left, right) = (limb("_L"), limb("_R"));
        let shin = was.skin.joints.iter().position(|n| n == "hind_1_L").unwrap();
        let (mut total, mut mixed, mut met) = (0.0, 0, 0);
        for v in 0..was.skin.meshes[0].positions.len() {
            let Some(u) = there.get(&key(was.skin.meshes[0].positions[v])) else { continue };
            met += 1;
            let (a, b) = (on(&was, v), on(&now, *u));
            let moved: f64 = a.iter().zip(&b).map(|(a, b)| (a - b).abs()).sum();
            total += moved;
            let share = |w: &[f64], limb: &[bool]| w.iter().zip(limb).filter(|e| *e.1).map(|e| e.0).sum::<f64>();
            let (x, y) = (share(&a, &left), share(&b, &left));
            let other = (share(&a, &right) - share(&b, &right)).abs();
            // What leaves one side and arrives at the other is the change in the share, twice.
            // A fifth bone may have to go too, and weights are stored in 255 steps.
            assert!(moved < 2.0 * ((x - y).abs() + other) + 0.06, "{spread} {:?}: {x} {y} {a:?} {b:?}", was.skin.meshes[0].positions[v]);
            if a[shin] > 0.2 && x < 0.98 { mixed += 1; }
        }
        assert!(met * 10 > was.skin.meshes[0].positions.len() * 9, "only {met} places are in both");
        println!("{spread}: {total:.1}, {mixed} with a shin in the hip's band");
        assert!(mixed > 20 && total > 1.5 * last, "{spread}: {total} {last} {mixed}");
        if spread < 0.05 { assert!(total < 0.01 * was.skin.meshes[0].positions.len() as f64, "{total}"); }
        last = total;
    }
}

/// Two flippers so close that their bands overlap: neither takes the other's bones, and the left
/// is as good a mirror of the right as it was.
#[test]
fn close_limbs_keep_to_their_own_side() {
    for transfer in ["proximity", "connected"] {
        let of = |spread: f64| {
            let mut r = flipper();
            r["skin"] = json!({"transfer": transfer});
            r["limbs"][0]["mount"]["theta"] = json!(-72);
            if spread > 0.0 { r["limbs"][0]["skinSpread"] = json!(spread); }
            made(&format!("close-{transfer}-{spread}"), &r)
        };
        let (was, now) = (of(0.0), of(1.2));
        let gap = 2.0 * now.bone("fin_0_L")[0];
        assert!(gap < len(sub(now.bone("fin_1_L"), now.bone("fin_0_L"))), "they have to be close: {gap}");
        let look = |m: &Made, lod: usize| {
            let l = &m.skin.meshes[lod];
            let (mut taken, mut uneven, mut n) = (0.0f64, 0.0, 0);
            for (v, p) in l.positions.iter().enumerate() {
                let (a, b) = (m.share(l, v, "fin", "_L"), m.share(l, v, "fin", "_R"));
                if l.regions[v] == "fin_L" { taken = taken.max(b); }
                if l.regions[v] == "fin_R" { taken = taken.max(a); }
                if p[0] > 0.0 && a > 0.02 && a < 0.98 {
                    let q = [-p[0], p[1], p[2]];
                    let near = (0..l.positions.len()).min_by(|i, j| len(sub(l.positions[*i], q)).total_cmp(&len(sub(l.positions[*j], q)))).unwrap();
                    uneven += (a - m.share(l, near, "fin", "_R")).abs();
                    n += 1;
                }
            }
            (taken, uneven / n as f64)
        };
        for lod in 0..3 {
            let (a, b) = (look(&was, lod), look(&now, lod));
            println!("{transfer} lod {lod}: takes {:.3} -> {:.3}, uneven {:.3} -> {:.3}", a.0, b.0, a.1, b.1);
            assert!(b.0 <= a.0 + 0.01 && b.1 < a.1.max(0.02) + 0.01, "{transfer} lod {lod}: {a:?} {b:?}");
            if transfer == "connected" { assert_eq!(b.0, 0.0); }
        }
    }
}

/// A little limb sunk in a big body holds more of the body's skin than of its own. It is still
/// not the body, so the leg beside it, which it isn't joined to, takes none of it.
#[test]
fn a_small_limb_in_a_big_body_is_not_the_body() {
    for (transfer, clear) in [("proximity", false), ("proximity", true), ("connected", true)] {
        let of = |spread: f64| {
            let mut r = haunch();
            r["skin"] = json!({"transfer": transfer});
            r["clay"]["weightFalloff"] = json!(0.05);
            r["limbs"][0]["sections"] = Value::Null;
            r["limbs"][1] = common::limb("stub", "arm", json!(["r0", "r1", 0.6]), -35.0, 0.6, json!([[0.09, 0.0, 0.0], [0.02, 0.0, 0.0]]), json!([0.035, 0.03, 0.025]));
            if clear { r["limbs"][1]["connect"] = json!({"to": "hind", "mode": "clear"}); }
            if spread > 0.0 { r["limbs"][0]["skinSpread"] = json!(spread); }
            made_at(&format!("stub-{transfer}-{clear}-{spread}"), &r, "400000,14000,2500")
        };
        let (was, now) = (of(0.0), of(0.9));
        let on = |m: &Made, lod: usize, side: &str, region: &str| -> f64 {
            let l = &m.skin.meshes[lod];
            (0..l.positions.len()).filter(|v| l.regions[*v] == region).map(|v| m.share(l, v, "stub", side)).sum::<f64>()
        };
        for side in ["_L", "_R"] {
            assert!(on(&was, 0, side, "body") > 1.2 * on(&was, 0, side, &format!("stub{side}")), "the body has to hold most of the stub's skin");
            for lod in 0..3 {
                let (a, b) = (on(&was, lod, side, &format!("hind{side}")), on(&now, lod, side, &format!("hind{side}")));
                println!("{transfer} {clear} lod {lod} {side}: {a:.2} -> {b:.2}");
                // Taken for the body, it would be three times as much.
                assert!(b <= 1.5 * a + 0.1, "{transfer} lod {lod} {side}: the leg took the stub's skin, {a} -> {b}");
                if transfer == "connected" { assert_eq!(b, 0.0); }
            }
        }
    }
}
