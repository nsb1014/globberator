//! `skin.rings`: edges that run round a joint. A bend is read from the exported file at each
//! detail level, against the same creature with every triangle and without rings.
mod common;
use common::{clip, press, scratch, seal, sitter, Skinned};
use gb_core::{bvh::Bvh, math::*, Recipe};
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

const LEVELS: [usize; 4] = [400000, 14000, 6000, 2500];
struct File { up: std::collections::BTreeMap<String, Option<String>>, glb: GlbAsset, skin: Skinned, path: std::path::PathBuf, report: Value }
fn build(name: &str, r: &Value, triangles: &[usize]) -> File {
    let b = gb_tools::build_asset(&Recipe::from_value(r.clone()).unwrap(), &gb_tools::BuildOptions { texture: 256, ao_rays: 1, triangles: triangles.to_vec(), ..Default::default() }).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(b.report["validation"]["errors"], 0, "{name}: {}", b.report["validation"]);
    let path = scratch(&format!("rings-{name}")).join("a.glb");
    std::fs::write(&path, &b.glb).unwrap();
    File { up: common::glb_parents(&path), glb: GlbAsset::load(&b.glb).unwrap(), skin: common::glb_skinned(&path), path, report: b.report }
}
struct Skin { p: Vec<V3>, tri: Vec<[usize; 3]>, near: Bvh }
impl File {
    fn at(&self, lod: usize, t: Option<f64>) -> Skin {
        let m = self.glb.scene(lod, t.map(|_| "press"), t.unwrap_or(0.0), false).unwrap().meshes.remove(0);
        Skin { p: m.positions.chunks_exact(3).map(|c| [c[0] as f64, c[1] as f64, c[2] as f64]).collect(), tri: m.indices.chunks_exact(3).map(|c| [0, 1, 2].map(|k| c[k] as usize)).collect(), near: Bvh::new(&m.positions, &m.indices) }
    }
    /// How much of each vertex goes with `bone` and what hangs on it.
    fn share(&self, lod: usize, bone: &str) -> Vec<f64> {
        let below: Vec<bool> = self.skin.joints.iter().map(|j| std::iter::successors(Some(j.clone()), |j| self.up.get(j).cloned().flatten()).any(|j| j == bone)).collect();
        let m = &self.skin.meshes[lod];
        m.joints.iter().zip(&m.weights).map(|(j, w)| (0..4).filter(|k| below[j[*k]]).map(|k| w[k]).sum()).collect()
    }
}
/// How far `few` is from the points of `whole` that count: on average, and all but the furthest hundredth, in thousandths.
fn off(whole: &Skin, few: &Skin, counts: &[bool]) -> [f64; 2] {
    let mut d: Vec<f64> = whole.p.iter().zip(counts).filter(|x| *x.1).map(|(p, _)| 1000.0 * few.near.closest(*p, 1.0, |_, _| true).unwrap().t).collect();
    assert!(d.len() > 300, "{} points", d.len());
    d.sort_by(f64::total_cmp);
    [d.iter().sum::<f64>() / d.len() as f64, d[d.len() * 99 / 100]]
}

fn elbow() -> Value { let mut r = seal(); for (side,lo,hi) in [("L",0,100),("R",-100,0)] { common::intent(&mut r,&format!("fin_1_{side}"),json!({"type":"hinge","axis":[0,0,1],"min":lo,"max":hi})); } clip(&mut r, json!({"bone:fin_1_L.rotation": press(0.0, 0.0, 100.0), "bone:fin_1_R.rotation": press(0.0, 0.0, -100.0)})); r["motion"]["clips"]["press"]["from"]=json!("rest"); r }
// The old 35-degree increment was added above a standing flex; the
// historical passing baked pose had about 83 degrees of axial knee flex.
// Author that full far bend on both sides, without a canned standing pose.
fn knee() -> Value {
    let mut r = sitter();
    clip(&mut r, json!({"bone:hind_1_L.rotation": press(83.35, 0.0, 0.0), "bone:hind_1_R.rotation": press(83.35, 0.0, 0.0)}));
    r
}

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
    // The upright benchmark now authors a direct shoulder bend. Retain
    // the fixture’s explicit trunk authority for the as-built comparison.
    for n in ["pelvis","belly","chest","head"] {
        common::intent(&mut r,n,common::swing([0.,0.,1.],[0.,1.,0.],35.,[-25.,25.]));
    }
    common::intent(&mut r,"pelvis",json!({"translation":[[-0.15,0.15],[-0.05,0.05],[-0.04,0.04]]}));
    for (side,lo,hi) in [("L",-by,0.),("R",0.,by)] {
        common::intent(&mut r,&format!("arm_0_{side}"),json!({"type":"hinge","axis":[0,0,1],"min":lo,"max":hi}));
    }
    clip(&mut r, json!({"bone:arm_0_L.rotation": press(0.0, 0.0, -by), "bone:arm_0_R.rotation": press(0.0, 0.0, by)}));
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
        common::intent(&mut r,&format!("hind_0_{side}"),json!({"type":"hinge","axis":[1,0,0],"min":0,"max":by}));
    }
    clip(&mut r, json!({"bone:hind_0_L.rotation": press(by, 0.0, 0.0), "bone:hind_0_R.rotation": press(by, 0.0, 0.0)}));
    r["motion"]["clips"]["press"]["from"]=json!("rest");
    r
}

fn pinned(mut r: Value, bone: &str) -> Value {
    let lay = gb_rig::layout::layout(&Recipe::from_value(r.clone()).unwrap()).unwrap();
    for (j, side) in lay.joins.iter().zip(["L", "R"]) { r["rig"]["pivots"][format!("{bone}_{side}")] = json!(j.root); }
    r
}

/// A shoulder and a hip that come down or swing, an elbow and a knee.
fn bends() -> Vec<(&'static str, &'static str, Value)> {
    let mut all = vec![("shoulder", "arm_0", pinned(upright(70.0, 90.0), "arm_0")), ("hip", "hind_0", pinned(striding(0.0, 60.0), "hind_0")), ("elbow", "fin_1", elbow()), ("knee", "hind_1", knee())];
    for b in &mut all { b.2["clay"]["voxel"] = json!(0.01); }
    all
}
fn ringed(r: &Value, on: Value) -> Value { let mut r = r.clone(); r["skin"]["rings"] = on; r }

/// With as many triangles as before, a far bend is nearer to the full skin at the two smaller levels, on both
/// sides. The largest has enough triangles either way. What it costs the form at rest, and the rest of the body, is small.
#[test]
fn a_far_bend_keeps_its_form_with_fewer_triangles() {
    std::thread::scope(|s| for (name, bone, r) in bends() { s.spawn(move || {
        let (whole, plain, ring) = (build(&format!("{name}-whole"), &r, &LEVELS[..1]), build(&format!("{name}-plain"), &r, &LEVELS[1..]), build(&format!("{name}-ringed"), &ringed(&r, json!([bone])), &LEVELS[1..]));
        let shares = ["L", "R"].map(|s| whole.share(0, &format!("{bone}_{s}")));
        let bent: Vec<Vec<bool>> = shares.iter().map(|w| w.iter().map(|w| *w > 0.02 && *w < 0.98).collect()).collect();
        let else_: Vec<bool> = (0..shares[0].len()).map(|v| shares.iter().all(|w| w[v] <= 0.02)).collect();
        for lod in 0..3 {
            let count = |f: &File| f.skin.meshes[lod].triangles.len();
            assert!(count(&ring) <= count(&plain) && count(&ring) + 50 > count(&plain), "{name} {lod}: {} {}", count(&ring), count(&plain));
            let at = |t: Option<f64>| [whole.at(0, t), plain.at(lod, t), ring.at(lod, t)];
            let ([w0, p0, r0], [w1, p1, r1]) = (at(None), at(Some(1.0)));
            for (side, on) in ["L", "R"].iter().zip(&bent) {
                let (rest, full) = ([off(&w0, &p0, on), off(&w0, &r0, on)], [off(&w1, &p1, on), off(&w1, &r1, on)]);
                println!("{name} {side} lod{lod}: rest {:.2?} to {:.2?}, bent {:.2?} to {:.2?}", rest[0], rest[1], full[0], full[1]);
                if lod > 0 { assert!(full[1][1] < 0.9 * full[0][1] && full[1][0] < 0.95 * full[0][0], "{name} {side} lod{lod}: {full:?}"); }
                else { assert!(full[1][1] < 1.15 * full[0][1], "{name} {side}: {full:?}"); }
                assert!(rest[1][0] < if lod < 2 { 1.25 } else { 1.4 } * rest[0][0], "{name} {side} lod{lod}: {rest:?}");
            }
            let away = [off(&w1, &p1, &else_), off(&w1, &r1, &else_)];
            println!("{name} lod{lod}: elsewhere {:.2?} to {:.2?}", away[0], away[1]);
            assert!(away[1][0] < 1.2 * away[0][0], "{name} lod{lod}: {away:?}");
        }
    }); });
}

/// Two short legs close together, whose joints' blends run into each other and into the other side's.
fn crowded() -> Value {
    let mut r = striding(0.0, 60.0);
    r["limbs"][0]["segments"] = json!([[0.02, -0.13, 0.03], [0.0, -0.16, -0.04]]);
    r["clay"] = json!({"voxel": 0.01, "smoothing": 3, "weightFalloff": 0.06});
    pinned(r, "hind_0")
}

/// Every ring that the report says a level kept goes all the way round in the file, also where the rings of two
/// joints cross: no triangle has one corner on the body's side of it and one on the limb's.
#[test]
fn no_triangle_crosses_a_ring_that_a_level_kept() {
    let mut crossed = 0;
    for (name, on, r) in [("hip", json!(["hind_0"]), bends().remove(1).2), ("knee", json!(["hind_1"]), knee()), ("crowded", json!(["hind"]), crowded())] {
        let (f, plain) = (build(&format!("{name}-round"), &ringed(&r, on), &LEVELS[1..]), build(&format!("{name}-none"), &r, &LEVELS[1..]));
        for lod in 0..3 {
            let (mut rings, mut cut) = (vec![], 0);
            for row in f.report["skinRings"].as_array().unwrap() {
                if row["rings"] == 0 { println!("{row}"); assert!(row["why"].is_string() && name == "crowded"); continue; }
                let (bone, level) = (row["bone"].as_str().unwrap(), &row["levels"][lod]);
                assert_eq!(level["triangles"].as_u64().unwrap() as usize, f.skin.meshes[lod].triangles.len());
                let (w, was) = (f.share(lod, bone), plain.share(lod, bone));
                let list = |k: &str| level[k].as_array().unwrap().iter().map(|a| a.as_f64().unwrap()).collect::<Vec<_>>();
                assert_eq!(list("at").len() + level["leftOut"].as_u64().unwrap() as usize, row["rings"].as_u64().unwrap() as usize);
                assert_eq!(list("at").len(), list("points").len());
                for (at, points) in list("at").into_iter().zip(list("points")).map(|(a, p)| (a, p as usize)) {
                    // A point holds four bones at most, which moves a few a little off the line.
                    let across = |f: &File, w: &[f64]| f.skin.meshes[lod].triangles.iter().filter(|t| t.iter().any(|v| w[*v] < at - 0.012) && t.iter().any(|v| w[*v] > at + 0.012)).count();
                    let on: std::collections::BTreeSet<[u64; 3]> = (0..w.len()).filter(|v| (w[*v] - at).abs() < 0.012).map(|v| f.skin.meshes[lod].positions[v].map(f64::to_bits)).collect();
                    assert!(across(&f, &w) == 0 && on.len() >= points && points > 2, "{name} {bone} lod{lod} at {at}: {} across, {} on it", across(&f, &w), on.len());
                    cut += across(&plain, &was);
                    rings.push((bone.to_string(), at, on));
                }
            }
            for (i, a) in rings.iter().enumerate() { crossed += rings[..i].iter().filter(|b| a.0 != b.0 && a.2.intersection(&b.2).next().is_some()).count(); }
            println!("{name} lod{lod}: {} rings, {cut} across without", rings.len());
            assert!(if name == "crowded" { lod > 0 || !rings.is_empty() } else { rings.len() >= 2 && cut > 6 }, "{}", f.report["skinRings"]);
        }
    }
    println!("{crossed} pairs of rings cross");
    assert!(crossed > 4, "{crossed}");
}

/// A smaller level is made from the largest, so it can't have a ring that one lost, however tight they are.
#[test]
fn a_smaller_level_has_no_ring_that_the_largest_lost() {
    let r = ringed(&knee(), json!(["hind_0", "hind_1"]));
    for levels in [[3000, 2900, 1500], [1500, 1400, 700], [900, 2500, 500]] {
        let f = build(&format!("tight-{}", levels[0]), &r, &levels);
        for row in f.report["skinRings"].as_array().unwrap() {
            let at = |l: usize| row["levels"][l]["at"].as_array().unwrap().clone();
            println!("{levels:?} {} {:?} {:?} {:?}", row["bone"], at(0), at(1), at(2));
            for lod in 0..3 {
                assert!(at(lod).iter().all(|a| at(0).contains(a)), "{levels:?} {row}");
                let w = f.share(lod, row["bone"].as_str().unwrap());
                for a in at(lod).iter().map(|a| a.as_f64().unwrap()) {
                    assert_eq!(f.skin.meshes[lod].triangles.iter().filter(|t| t.iter().any(|v| w[*v] < a - 0.012) && t.iter().any(|v| w[*v] > a + 0.012)).count(), 0, "{levels:?} lod{lod} {a} {row}");
                }
            }
        }
    }
}

/// A level keeps the same rings whatever size the creature is delivered at.
#[test]
fn a_creatures_size_changes_none_of_it() {
    let r = ringed(&knee(), json!(["hind_1"]));
    let kept = [1.0, 0.05, 20.0].map(|s| { let mut r = r.clone(); r["scale"] = json!({"metersPerUnit": s}); let f = build(&format!("size-{s}"), &r, &LEVELS[1..]); f.report["skinRings"].as_array().unwrap().iter().flat_map(|r| r["levels"].as_array().unwrap().iter().map(|l| l["at"].to_string()).collect::<Vec<_>>()).collect::<Vec<_>>() });
    println!("{:?}", kept[0]);
    assert!(kept[0] == kept[1] && kept[0] == kept[2] && kept[0].iter().all(|k| k != "[]"), "{kept:?}");
}

/// The cuts themselves move nothing, bent or not, whatever else the skin does: slide, dent, stretch, or
/// go with a sculpt and a cage. An omitted or empty list produces identical geometry and playback;
/// the exact frozen source fingerprint intentionally distinguishes the two authored forms.
#[test]
fn a_cut_moves_no_skin() {
    let mut busy = seal();
    busy["motion"]["clips"]["press"]["from"]=json!("rest");
    busy["rig"]["glides"] = json!({"girdle": {"bone": "fin_0", "pair": true, "along": {"way": [0, 0, 1], "range": [-0.04, 0.04]}}});
    busy["soft"] = json!({"side": {"by": ["fin"], "depth": 0.06}});
    busy["loose"] = json!({"rump": {"host": "tail", "mask": {"sphere": [0, 0.62, -0.35]}, "radius": 0.02, "falloff": 0.12}});
    busy["shapes"] = json!({"root": {"pair": true, "follow": {"bones": ["fin_0"], "by": [0, 46, 0]}, "ops": [{"op": "inflate", "mask": {"sphere": [0.25, 0.42, 0.2]}, "radius": 0.02, "falloff": 0.08, "strength": 0.015}]}});
    let mut caged = knee();
    caged["cages"] = json!({"snout": {"box": [[-0.12, 0.6, 0.5], [0.12, 0.85, 0.72]], "points": [{"z": -1, "by": [0, 0, 0.05]}], "falloff": 0.2}});
    for (name, r, on) in [("busy", busy, json!(["fin_0", "fin_1"])), ("caged", caged, json!(["hind"]))] {
        let (a, b, none) = (build(&format!("{name}-as-is"), &r, &LEVELS[..1]), build(&format!("{name}-cut"), &ringed(&r, on), &LEVELS[..1]), build(&format!("{name}-empty"), &ringed(&r, json!([])), &LEVELS[..1]));
        assert!(b.report["skinRings"].as_array().is_some_and(|l| !l.is_empty()) && a.report.get("skinRings").is_none(), "{}", b.report["skinRings"]);
        let names = |f: &File| f.report["skinRings"].as_array().unwrap().iter().map(|r| r["bone"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert!(names(&b).iter().filter(|n| n.ends_with("_L")).count() * 2 == names(&b).len(), "{:?}", names(&b));
        // How much the same body moves for clay a little finer.
        let mut near = r.clone();
        near["clay"]["voxel"] = json!(0.97 * r["clay"]["voxel"].as_f64().unwrap());
        let near = build(&format!("{name}-near"), &near, &LEVELS[..1]);
        for t in [None, Some(0.5), Some(1.0)] {
            let (a, b, near) = (a.at(0, t), b.at(0, t), near.at(0, t));
            assert!(b.tri.len() > a.tri.len() + 500);
            let all = |n: usize| vec![true; n];
            // A cut edge bends where a whole one is straight, and a dent under a swelling settles a little
            // otherwise on any other triangles, by up to 5 thousandths here for finer clay as well.
            let (x, y, z) = (off(&a, &b, &all(a.p.len())), off(&b, &a, &all(b.p.len())), off(&a, &near, &all(a.p.len())));
            println!("{name} {t:?}: {x:.4?} {y:.4?}, finer clay {z:.4?}");
            let cell = 1000.0 * r["clay"]["voxel"].as_f64().unwrap();
            let most = if t.is_none() { [0.01; 2] } else { [z[0], cell / 3.0] };
            assert!((0..2).all(|k| x[k].max(y[k]) < most[k]), "{name} {t:?}: {x:?} {y:?} {z:?}");
        }
        common::same_export_except_source(&a.path,&none.path);
    }
}

#[test]
fn what_it_cannot_do_it_says_and_where() {
    let root = gb_rig::assemble(&Recipe::from_value(seal()).unwrap(), &Default::default()).unwrap().bones[0].name.clone();
    let mut many = seal();
    let mut long = many["limbs"][0].clone();
    long["uid"] = json!("long");
    long["segments"] = json!(vec![[0.02, 0.0, 0.0]; 13]);
    long["radii"] = json!(vec![0.03; 14]);
    many["limbs"].as_array_mut().unwrap().push(long);
    for (v, at, what) in [(json!(true), "/skin/rings", "list of the joints"), (json!([1]), "/skin/rings", "list of the joints"), (json!(["long"]), "/skin/rings", "24 is the most"), (json!(["fin", "wing"]), "/skin/rings/1", "Bones are"), (json!([root]), "/skin/rings/0", "is the root")] {
        let e = gb_rig::assemble(&Recipe::from_value(ringed(&many, v)).unwrap(), &Default::default()).err().unwrap();
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("recipe.invalidField",at));assert!(d.allowed.is_object());if what=="24 is the most"{assert_eq!(d.allowed["maximum"],24);assert!(d.received.as_ref().unwrap().as_u64().unwrap()>24);}else{assert!(d.received.is_some());}
    }
}
