//! `soft`: skin that a limb of the same creature presses. Everything is read from the
//! exported file and held against the same creature exported without it, not against what
//! the build says of itself.
mod common;
use common::{cli, clip, press, scratch, sitter};
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

struct File { glb: GlbAsset, hard: GlbAsset, bytes: Vec<u8>, report: Value, built: Value, scale: f64 }
fn build(r: &Value) -> anyhow::Result<File> {
    let b = gb_tools::build_asset(&Recipe::from_value(r.clone())?, &gb_tools::BuildOptions { texture: 128, ao_rays: 4, triangles: vec![14000, 6000, 2500], ..Default::default() })?;
    assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
    let (glb, mut hard) = (GlbAsset::load(&b.glb)?, GlbAsset::load(&b.glb)?);
    // The very same file with nothing playing its shapes. The two differ in nothing else.
    for a in hard.glb.json["animations"].as_array_mut().unwrap() { a["channels"].as_array_mut().unwrap().retain(|c| c["target"]["path"] != "weights"); }
    let scale = glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    Ok(File { glb, hard, bytes: b.glb, report: b.report["clips"].as_array().unwrap().iter().find(|c| c["name"] == "press").unwrap().clone(), built: b.report, scale })
}
// The matched soft press geometry was calibrated over the stock idle
// underlay (including the body sway explicitly exercised by stone contact).
// "tail" is the first spine/body root of this fixture, not an appendage.
// Its measured lateral recenter is about .055 recipe units; preserve the
// intended finite body-root range locally, without changing common fixtures.
fn seal() -> Value {
    let mut r=common::seal();
    r["rig"]["constraints"]["tail"]["translation"]=json!([[-0.08,0.08],[-0.12,0.12],[-0.03,0.03]]);
    r
}
/// Long or nonperiodic idle profiles continue moving the head, unlike
/// the short frozen-breath loop underlying the ordinary press controls.
fn continuing_idle(r:&mut Value){
    r["rig"]["constraints"]["head"]["cone"]=json!(35);
    r["rig"]["constraints"]["head"]["twist"]=json!([-30,30]);
    // The press intentionally moves the shoulder; the inner fin joints
    // stay at bind even during a longer stock idle.
    r["limbs"][0]["articulation"]["joints"]=json!([{"type":"fixed"},{"type":"fixed"}]);
}
/// This deep thigh press used to inherit the standing pose before applying
/// the two rotations. Author the same settled and pressed joint poses
/// explicitly; the fixture compares actual soft and undeformed skins, not
/// a particular animation generator. The two pressing joints retain the
/// original finite ranges.
fn settled_sitter(hip:V3,knee:V3)->Value{
    let mut r=sitter();
    r["limbs"][0]["articulation"]["first"]["cone"]=json!(110);
    // A fixed flexed pose is explicit; the press is then composed
    // on that pose, as in the original test. The same pose is used for all
    // three mesh frequencies rather than feeding back LOD measurements.
    let mut standing = json!({});
    for (part, bends) in [
        ("hind", [[-21.2038,-13.1471,13.6007], [48.4282,3.8604,-16.7002],
                  [-25.782,-1.7287,7.7755], [0.3835,-1.2328,-3.1809]]),
        ("fore", [[7.4043,4.8785,1.4781], [-18.2398,-5.0017,-1.72],
                  [9.7689,0.8604,1.5604], [0.9488,-0.2788,-0.5311]])
    ] {
        for (segment,[x,y,z]) in ["0","1","2","end"].into_iter().zip(bends) {
            for (side, sign) in [("L",1.),("R",-1.)] {
                standing[format!("bone:{part}_{segment}_{side}.rotation")]=
                    json!([[0.,x,sign*y,sign*z],[2.,x,sign*y,sign*z]]);
            }
        }
    }
    standing["bone:pelvis.translation"]=json!([[0.,0.,-0.133638,0.],[2.,0.,-0.133638,0.]]);
    // Compose the authored press with the fixed local starting orientation
    // at the fixture's sample rate, and write ordinary rotation keys.
    // No procedural standing/walking or hidden underlay is involved.
    let euler = |[x,y,z]:V3| {
        let turn = |axis,deg:f64| quat_axis_angle(axis,deg.to_radians());
        quat_mul(quat_mul(turn([0.,1.,0.],y),turn([1.,0.,0.],x)),turn([0.,0.,1.],z))
    };
    for (bone,base,press) in [
        ("hind_0_L",[-21.2038,-13.1471,13.6007],hip),
        ("hind_1_L",[48.4282,3.8604,-16.7002],knee)
    ] {
        let keys:Vec<_>=(0..=60).map(|frame| {
            let t=frame as f64/30.;
            let u=((t-0.4)/0.4).min((1.6-t)/0.4).clamp(0.,1.);
            let p=u*u*(3.-2.*u);
            let q=quat_mul(euler(base),euler(scale(press,p)));
            let m=quat_to_mat3(q);
            [t,(-m[7]).clamp(-1.,1.).asin().to_degrees(),
                m[6].atan2(m[8]).to_degrees(),m[1].atan2(m[4]).to_degrees()]
        }).collect();
        standing[format!("bone:{bone}.rotation")]=json!(keys);
    }
    clip(&mut r, standing);
    r["motion"]["fps"]=json!(30);
    r
}
// The separate shallow root-swelling control is still authored from bind.
fn deep_sitter()->Value{
    let mut r=sitter();
    r["limbs"][0]["articulation"]["first"]["cone"]=json!(110);
    r
}
fn soft(mut r: Value, v: Value) -> Value { r["soft"] = json!({"side": v}); r }

/// The skin of one detail level at a time: where it is without what gives way, which way
/// each place faces there, how far out each goes, where it ends up, and its faces.
struct Skin { was: Vec<V3>, now: Vec<V3>, out: Vec<f64>, tri: Vec<[usize; 3]>, part: Vec<String> }
impl File {
    fn at(&self, lod: usize, t: f64) -> Skin {
        let read = |g: &GlbAsset| { let m = g.scene(lod, Some("press"), t, false).unwrap().meshes.remove(0);
            (m.positions.chunks_exact(3).map(|c| scale([c[0] as f64, c[1] as f64, c[2] as f64], 1.0 / self.scale)).collect::<Vec<V3>>(), m.indices.chunks_exact(3).map(|c| [0, 1, 2].map(|k| c[k] as usize)).collect::<Vec<_>>()) };
        let ((was, tri), (now, _)) = (read(&self.hard), read(&self.glb));
        let j = &self.glb.glb.json;
        let mesh = j["nodes"][self.glb.mesh_nodes()[lod].0]["mesh"].as_u64().unwrap() as usize;
        let own = self.glb.glb.read(j["meshes"][mesh]["primitives"][0]["attributes"]["_REGION"].as_u64().unwrap() as usize).unwrap().0;
        let part = own.iter().map(|r| j["scenes"][0]["extras"]["globberator"]["regions"][*r as usize].as_str().unwrap().to_string()).collect();
        // Vertices are split at texture seams, so which way each faces goes by place.
        let key = |p: V3| p.map(|x| (x * 1e5).round() as i64);
        let mut n = std::collections::HashMap::new();
        for t in &tri { let c = cross(sub(was[t[1]], was[t[0]]), sub(was[t[2]], was[t[0]])); for v in t { let s = n.entry(key(was[*v])).or_insert([0.0; 3]); *s = add(*s, c); } }
        let out = was.iter().zip(&now).map(|(a, b)| n.get(&key(*a)).map_or(0.0, |n| dot(sub(*b, *a), norm(*n)))).collect();
        Skin { was, now, out, tri, part }
    }
    /// How many shapes of soft skin the file has.
    /// Masks are authored in recipe space. The exported bind vertices
    /// (grounded, in metres) carry the same vertex indices as the posed
    /// skin; a stock clip's time zero need not be the bind pose.
    fn bind_positions(&self,lod:usize)->Vec<V3>{
        let m=self.glb.scene(lod,None,0.,false).unwrap().meshes.remove(0);
        m.positions.chunks_exact(3).map(|p|scale([p[0] as f64,p[1] as f64,p[2] as f64],1.0/self.scale)).collect()
    }
    fn targets(&self) -> usize { self.glb.glb.json["meshes"][0]["extras"]["targetNames"].as_array().map_or(0, |n| n.iter().filter(|n| n.as_str().unwrap().starts_with("soft_")).count()) }
    fn row(&self) -> &Value { &self.report["soft"]["side"] }
    /// How deep the two go into each other at a time, as `motion touch` measures the file.
    fn touch(&self, a: &str, b: &str, lod: usize, t: f64) -> Value {
        let dir = scratch(&format!("soft-{a}-{b}-{lod}-{}-{:x}", (t * 1000.0) as i64, self.bytes.len()));
        std::fs::write(dir.join("a.glb"), &self.bytes).unwrap();
        let v = cli(&["motion", "touch", dir.join("a.glb").to_str().unwrap(), "--between", &format!("{a},{b}"), "--lod", &lod.to_string(), "--from", &format!("{}", t - 0.01), "--to", &format!("{}", t + 0.01)]).unwrap();
        v["pairs"][0]["worst"].clone()
    }
    fn overlap(&self, a: &str, b: &str, lod: usize, t: f64) -> f64 { self.touch(a, b, lod, t)["depthM"].as_f64().unwrap_or(0.0) / self.scale }
}
fn volume(p: &[V3], f: &[[usize; 3]]) -> f64 { f.iter().map(|t| dot(p[t[0]], cross(p[t[1]], p[t[2]])) / 6.0).sum() }
fn area(p: &[V3], t: &[usize; 3]) -> V3 { scale(cross(sub(p[t[1]], p[t[0]]), sub(p[t[2]], p[t[0]])), 0.5) }
impl Skin {
    fn deepest(&self) -> f64 { -self.out.iter().copied().fold(0.0, f64::min) }
    fn highest(&self) -> f64 { self.out.iter().copied().fold(0.0, f64::max) }
    /// Faces that the soft shapes turn over, by the share of the skin that they are.
    fn turned(&self) -> f64 {
        let (mut bad, mut all) = (0.0, 0.0);
        for t in &self.tri { let (a, b) = (area(&self.was, t), area(&self.now, t)); all += len(a); if dot(a, b) < 0.0 { bad += len(a); } }
        bad / all
    }
}

/// The same is asked of a flipper on a round side and a heavy thigh on a flank, at each
/// detail level: the skin goes in under the limb and out beside it, by about as much.
#[test]
fn it_goes_in_under_the_limb_and_swells_beside_it() { gives_way(false); }

/// The same is asked where the limb is cut finer, and the edge of the finer clay runs through
/// the dent it makes in the coarser body. Finer clay has a sharper crease beside the joint, where
/// the skin doesn't give, so there it is held against the same creature with all of its
/// clay fine, at full detail: fewer triangles can lose the crease, and with it what is left there.
#[test]
fn it_gives_way_across_the_edge_of_finer_clay() { gives_way(true); }

fn gives_way(finer: bool) {
    // The walker's thigh also folds into the crease of its own hip, where the skin doesn't give.
    for (name, r, limb, depth, left) in [("seal", seal(), "fin", 0.06, 0.1), ("sitter", settled_sitter([-75.,20.,0.],[60.,0.,0.]), "hind", 0.09, 0.6)] {
        let mut r = r;
        let mut fine = None;
        if finer {
            let voxel = r["clay"]["voxel"].as_f64().unwrap();
            r["clay"]["voxel"] = json!(0.25 * voxel);
            fine = Some(build(&soft(r.clone(), json!({"by": [limb], "depth": depth}))).unwrap());
            r["clay"]["voxel"] = json!(voxel);
            r["clay"]["detail"] = json!({"limb": {"on": limb, "voxel": 0.25 * voxel}});
        }
        let f = build(&soft(r.clone(), json!({"by": [limb], "depth": depth}))).unwrap();
        let hard = build(&r).unwrap();
        println!("{name} {} {}", f.row(), f.built["soft"]);
        println!("{name} {} shapes, {} bytes and {} without", f.targets(), f.bytes.len(), hard.bytes.len());
        let side = format!("{limb}_L");
        // Which few triangles are left at a crease changes with the slightest change to the clay, and
        // what overlaps there by many millimetres with it. So a level that has lost some is looked at
        // in three builds, each against its own without soft skin.
        let others: Vec<[File; 2]> = [0.97, 1.03].into_iter().map(|by| {
            let mut r = r.clone();
            r["clay"]["voxel"] = json!(by * r["clay"]["voxel"].as_f64().unwrap());
            if finer { r["clay"]["detail"]["limb"]["voxel"] = json!(0.25 * r["clay"]["voxel"].as_f64().unwrap()); }
            [build(&r).unwrap(), build(&soft(r, json!({"by": [limb], "depth": depth}))).unwrap()]
        }).collect();
        for lod in 0..3 {
            let s = f.at(lod, 1.0);
            if finer && lod == 0 {
                // Skin that goes in is on both sides of the edge, going by how close its corners are.
                let size: Vec<f64> = s.tri.iter().filter(|t| t.iter().any(|v| s.out[*v] < -0.2 * depth)).map(|t| len(area(&s.was, t)).sqrt()).collect();
                let (small, big) = (size.iter().copied().fold(1.0, f64::min), size.iter().copied().fold(0.0, f64::max));
                let own = f.built["finerClay"].as_array().unwrap();
                let within = |p: V3| own.iter().any(|b| (0..3).all(|k| (b["box"][0][k].as_f64().unwrap()..=b["box"][1][k].as_f64().unwrap()).contains(&p[k])));
                let rest = f.at(0, 0.0);
                let dent: Vec<bool> = (0..s.out.len()).filter(|v| s.out[*v] < -0.2 * depth).map(|v| within(rest.was[v])).collect();
                println!("   dent: {} of {} in finer clay, faces {small:.4} to {big:.4}", dent.iter().filter(|x| **x).count(), dent.len());
                assert!(dent.contains(&true) && dent.contains(&false), "the edge doesn't cross the dent");
            }
            let pairs: Vec<[f64; 2]> = [[&hard, &f]].into_iter().chain(others.iter().filter(|_| lod > 0).map(|[a, b]| [a, b])).map(|p| p.map(|f| f.overlap("body", &side, lod, 1.0))).collect();
            let before = pairs[0][0];
            let mut share: Vec<f64> = pairs.iter().map(|[a, b]| b / a).collect();
            share.sort_by(f64::total_cmp);
            println!("{name} lod {lod}, finer {finer}: in {:.4} out {:.4} turned {:.5} overlap {}, middle {:.2} and worst {:.2}", s.deepest(), s.highest(), s.turned(),
                pairs.iter().map(|[a, b]| format!("{a:.4} to {b:.4}")).collect::<Vec<_>>().join(", "), share[share.len() / 2], share[share.len() - 1]);
            assert!(pairs.iter().all(|[a, b]| *a > 0.025 && b < a), "each build is better than without: {pairs:?}");
            let most = f64::max(left, fine.as_ref().map_or(0.0, |f| f.overlap("body", &side, 0, 1.0) / before));
            assert!(share[share.len() / 2] < most, "{share:?}, and at most {most}");
            assert!(s.deepest() > 0.6 * before && s.deepest() < depth + 1e-4);
            assert!(s.highest() > 0.003 && s.highest() < s.deepest());
            // What goes in comes out: the closed body keeps its volume, to a tenth of the dent.
            let body = |p: &[V3]| volume(p, &s.tri);
            let ins: Vec<V3> = s.was.iter().zip(&s.now).zip(&s.out).map(|((a, b), o)| if *o < 0.0 { *b } else { *a }).collect();
            let took = body(&s.was) - body(&ins);
            println!("   closed: took {took:.6}, body {:.6}", body(&s.now) - body(&s.was));
            assert!(took > 1e-4 && (body(&s.now) - body(&s.was)).abs() < 0.1 * took);
            assert!(s.turned() < 5e-4, "{}", s.turned());
            let far = s.out.iter().zip(&s.was).filter(|x| x.1[0] < -0.2).map(|x| x.0.abs()).fold(0.0, f64::max);
            println!("   far side {far:.5}, at the start {:.5}", f.at(lod, 0.0).deepest());
            // The limb keeps its shape, and so does the other side.
            for (v, p) in s.part.iter().enumerate() { if *p == side || s.was[v][0] < -0.2 { assert!(len(sub(s.now[v], s.was[v])) < 1e-4, "{p} {:?}", s.was[v]); } }
        }
    }
}

/// Flesh gives way over a wide area, and what is pressed out of it rises low and broad. A dent
/// that is cut close round the limb, or a rim round the dent, tilts the skin sharply.
#[test]
fn a_dent_is_a_soft_hollow_and_no_trench_with_a_rim() {
    for (name, r, limb, depth) in [("seal", seal(), "fin", 0.06), ("sitter", sitter(), "hind", 0.05)] {
        let tilt = |spec: Value| -> Vec<f64> {
            let f = build(&soft(r.clone(), spec)).unwrap();
            (0..3).map(|lod| {
                let s = f.at(lod, 1.0);
                let mut by: Vec<(f64, f64)> = s.tri.iter().map(|t| (area(&s.was, t), area(&s.now, t))).filter(|(a, b)| len(sub(*a, *b)) > 1e-9).map(|(a, b)| ((dot(a, b) / (len(a) * len(b)).max(1e-18)).clamp(-1.0, 1.0).acos().to_degrees(), len(a))).collect();
                by.sort_by(|a, b| b.0.total_cmp(&a.0));
                // The angle that a hundredth of the skin that moves is tilted by, or more.
                let (all, mut sum) = (by.iter().map(|x| x.1).sum::<f64>(), 0.0);
                by.iter().find(|x| { sum += x.1; sum > 0.01 * all }).unwrap().0
            }).collect()
        };
        let (own, close) = (tilt(json!({"by": [limb], "depth": depth})), tilt(json!({"by": [limb], "depth": depth, "edge": 1.5 * depth, "spread": 3.0 * depth})));
        println!("{name}: tilted by {own:.1?}, and cut close {close:.1?}");
        for (a, b) in own.iter().zip(&close) { assert!(*a < 45.0 && *a < 0.85 * b, "{name}: {own:.1?} {close:.1?}"); }
    }
}

/// All round a limb's root the skin swells, but the limb doesn't rise with it. Where nothing presses
/// there, it goes over into the limb smoothly, on coarse clay and on fine, and leaves no groove.
#[test]
fn swelling_leaves_no_groove_round_the_root_of_the_limb() {
    for (name, r, limb) in [("seal", seal(), "fin_L"), ("sitter", deep_sitter(), "hind_L")] {
        for finer in [1.0, 0.5] {
            let mut r = r.clone();
            r["clay"]["voxel"] = json!(finer * r["clay"]["voxel"].as_f64().unwrap());
            let f = build(&soft(r, json!({"by": [limb.trim_end_matches("_L")], "depth": 0.06}))).unwrap();
            for lod in 0..3 {
                let s = f.at(lod, 1.0);
                let root: Vec<V3> = s.tri.iter().filter(|t| t.iter().any(|v| s.part[*v] == limb) && t.iter().any(|v| s.part[*v] == "body")).flatten().map(|v| s.was[*v]).collect();
                assert!(!root.is_empty());
                let near = |t: &[usize; 3]| t.iter().all(|v| s.out[*v] > -1e-4) && t.iter().any(|v| s.out[*v] > 1e-4) && root.iter().any(|p| len(sub(*p, s.was[t[0]])) < 0.08);
                let mut by: Vec<(f64, f64)> = s.tri.iter().filter(|t| near(t)).map(|t| (area(&s.was, t), area(&s.now, t))).filter(|(a, _)| len(*a) > 1e-9).map(|(a, b)| ((dot(a, b) / (len(a) * len(b)).max(1e-18)).clamp(-1.0, 1.0).acos().to_degrees(), len(a))).collect();
                by.sort_by(|a, b| b.0.total_cmp(&a.0));
                let (all, mut sum) = (by.iter().map(|x| x.1).sum::<f64>(), 0.0);
                let tilt = by.iter().find(|x| { sum += x.1; sum > 0.05 * all }).unwrap().0;
                println!("{name} clay {finer} lod {lod}: {} faces that swell beside the root, tilted by {tilt:.1}, rising {:.4}", by.len(), s.highest());
                assert!(by.len() > 5 && tilt < [8.0, 10.0, 10.0][lod], "{name} clay {finer} lod {lod}: {tilt}");
            }
        }
    }
}

/// Nothing plays where nothing presses, and a dent is gone soon after the limb is.
#[test]
fn it_fills_again_and_does_nothing_when_nothing_presses() {
    let mut r = soft(seal(), json!({"by": ["fin"], "depth": 0.06, "release": 0.2}));
    let f = build(&r).unwrap();
    let deep = |f: &File, t: f64| f.at(0, t).deepest();
    // In at once and not before, out a little later, and none left at the loop's ends.
    assert!(deep(&f, 0.3) < 1e-4 && deep(&f, 1.0) > 0.03);
    let (on, off) = ((1..=20).map(|i| i as f64 / 20.0).find(|t| deep(&f, *t) > 0.005).unwrap(), (20..=40).map(|i| i as f64 / 20.0).find(|t| deep(&f, *t) < 0.005).unwrap());
    println!("on at {on}, off at {off}");
    assert!(off - 1.0 > 1.0 - on + 0.02 && off < 1.75);
    assert!(deep(&f, 0.0) < 1e-3 && deep(&f, 2.0) < 1e-3);
    // No key jumps: from each to the next it goes no further than a tenth of a second allows.
    let row: Vec<f64> = (0..=60).map(|i| deep(&f, i as f64 / 30.0)).collect();
    assert!(row.windows(2).all(|w| (w[1] - w[0]).abs() < 0.02), "{row:?}");
    // A clip beside it that presses nothing plays none of its shapes.
    let mut two = r.clone();
    two["motion"]["include"] = json!(["press", "calm"]);
    two["motion"]["clips"]["calm"] = json!({"length": 1, "loop": true, "ground": false, "tracks": {"bone:head.rotation": [[0, 0, 0, 0], [0.5, 0, 10, 0], [1, 0, 0, 0]]}});
    let f = build(&two).unwrap();
    let plays = |f: &File, name: &str| f.glb.glb.json["animations"].as_array().unwrap().iter().find(|a| a["name"] == name).unwrap()["channels"].as_array().unwrap().iter().any(|c| c["target"]["path"] == "weights");
    assert!(plays(&f, "press") && !plays(&f, "calm") && deep(&f, 1.0) > 0.03);
    // Held away, no shape plays at all, and the clip is what it was.
    clip(&mut r, json!({"bone:fin_0_L.rotation": press(0.0, 5.0, 0.0)}));
    let f = build(&r).unwrap();
    assert_eq!(f.row()["pressed"], 0.0);
    assert!(!plays(&f, "press") && f.targets() == 0);
}

/// It goes by how the body is posed. Turned over, up in the air or with a shape on, the
/// dent is the same one.
#[test]
fn it_is_the_same_dent_whichever_way_the_body_lies() {
    let area = json!({"by": ["fin"], "depth": 0.06});
    let with = |more: Value| {
        let mut r = soft(seal(), area.clone());
        // Only the deliberately overturned and elevated whole-body
        // control requests an arbitrary rigid orientation and 1.5u lift.
        if more.get("bone:tail.rotation").is_some(){
            r["rig"]["constraints"]["tail"]=json!({"type":"free","forward":[0,0,1],"up":[0,1,0],
                "translation":[[-0.08,0.08],[-0.12,1.62],[-0.03,0.03]]});
        }
        for (k, v) in more.as_object().unwrap() { r["motion"]["clips"]["press"]["tracks"][k] = v.clone(); }
        build(&r).unwrap()
    };
    let plain = with(json!({}));
    let turned = with(json!({"bone:tail.rotation": [[0, 40, 20, 110], [2, 40, 20, 110]], "bone:tail.translation": [[0, 0, 1.5, 0], [2, 0, 1.5, 0]]}));
    let (a, b) = (plain.at(0, 1.0), turned.at(0, 1.0));
    assert!(len(sub(a.was[0], b.was[0])) > 0.5);
    for (x, y) in a.out.iter().zip(&b.out) { assert!((x - y).abs() < 1e-4, "{x} {y}"); }
    // A body that has swelled to meet the limb is pressed further.
    let mut r = soft(seal(), area);
    r["shapes"] = json!({"full": {"ops": [{"op": "inflate", "mask": {"sphere": [0.25, 0.45, -0.05]}, "radius": 0.15, "falloff": 0.15, "strength": 0.02}]}});
    r["motion"]["clips"]["press"]["tracks"]["shape:full"] = json!([[0, 1], [2, 1]]);
    let full = build(&r).unwrap();
    let (more, less) = (full.row()["pressed"].as_f64().unwrap(), plain.row()["pressed"].as_f64().unwrap());
    assert!(more > less + 0.005, "{more} {less}");
}

/// Two limbs press one belly at once, and each has its own dent. Neither fills the other.
#[test]
fn two_that_press_at_once_each_have_their_dent() {
    let mut r = soft(seal(), json!({"by": ["fin"], "depth": 0.06}));
    let one = build(&r).unwrap().at(0, 1.0);
    r["motion"]["clips"]["press"]["tracks"]["bone:fin_0_R.rotation"] = press(0.0, -46.0, 0.0);
    let f = build(&r).unwrap();
    let two = f.at(0, 1.0);
    let half = |s: &Skin, side: f64| s.was.iter().zip(&s.out).filter(|(p, _)| p[0] * side > 0.0).map(|x| -*x.1).fold(0.0, f64::max);
    let hard = build(&{ let mut h = r.clone(); h.as_object_mut().unwrap().remove("soft"); h }).unwrap();
    println!("hard {:.4} {:.4}, soft {:.4} {:.4} {}", hard.overlap("body", "fin_L", 0, 1.0), hard.overlap("body", "fin_R", 0, 1.0), f.overlap("body", "fin_L", 0, 1.0), f.overlap("body", "fin_R", 0, 1.0), f.row());
    println!("one {:.4} {:.4}, two {:.4} {:.4}", half(&one, 1.0), half(&one, -1.0), half(&two, 1.0), half(&two, -1.0));
    assert!(half(&one, -1.0) < 1e-3);
    assert!((half(&two, 1.0) - half(&one, 1.0)).abs() < 1e-3);
    for side in ["fin_L", "fin_R"] { let was = hard.overlap("body", side, 0, 1.0); assert!(was > 0.03 && f.overlap("body", side, 0, 1.0) < 0.1 * was); }
}

/// What it can't give is told, with where and when. Skin over bone stays where it is.
#[test]
fn what_it_cannot_give_is_left_to_the_motion_and_bone_is_firm() {
    let shallow = build(&soft(seal(), json!({"by": ["fin"], "depth": 0.015}))).unwrap();
    let still = &shallow.row()["stillIn"];
    assert!(still["part"] == "fin_L" && still["into"] == "body" && (0.75..1.3).contains(&still["time"].as_f64().unwrap()), "{still}");
    let left = shallow.overlap("body", "fin_L", 0, 1.0);
    println!("{still} measured {left}");
    assert!(left > 0.015 && shallow.at(0, 1.0).deepest() < 0.0151);
    assert!(shallow.row()["pressed"].as_f64().unwrap()>0., "{}", shallow.row());
    // The skin under the limb is held by bone.
    let f = build(&soft(seal(), json!({"by": ["fin"], "depth": 0.06}))).unwrap();
    assert!(f.row()["stillIn"].is_null() && f.row()["off"]["ranOut"].as_u64().unwrap_or(0)==0, "{}", f.row());
    let s = f.at(0, 1.0);
    let low = (0..s.out.len()).min_by(|a, b| s.out[*a].total_cmp(&s.out[*b])).unwrap();
    // Its place as built, not the stock idle clip's recentered time zero.
    let p = f.bind_positions(0)[low];
    let firm = build(&soft(seal(), json!({"by": ["fin"], "depth": 0.06, "protect": [{"mask": {"sphere": [p[0], p[1] + shift(&f), p[2]]}, "radius": 0.06, "band": 0.04}]}))).unwrap();
    let held = firm.at(0, 1.0);
    let built = firm.bind_positions(0);
    let near = built.iter().zip(&held.out).filter(|(q, _)| len(sub(**q, p)) < 0.05).map(|x| x.1.abs()).fold(0.0, f64::max);
    println!("over bone {near} instead of {}", s.deepest());
    assert!(near < 1e-4 && !firm.row()["stillIn"].is_null(), "{near} {}", firm.row());
}
/// How much lower the recipe has things than the file, which stands on the ground.
fn shift(f: &File) -> f64 { 0.45 - f.glb.joint_positions(None, 0.0).unwrap().into_iter().find(|b| b.0 == "belly").unwrap().1[1] / f.scale }

#[test]
fn what_makes_no_sense_is_refused_with_where_it_is() {
    use gb_core::diagnostic::Diagnostic;
    let numbers=|s:&str|s.split_whitespace().filter_map(|x|x.trim_end_matches([';',',',':']).parse::<f64>().ok()).collect::<Vec<_>>();
    for (v,code,path) in [
        (json!({"depth":0.05}),"recipe.invalidField","/soft/side/by"),
        (json!({"by":["fin"]}),"recipe.invalidField","/soft/side/depth"),
        (json!({"by":["wing"],"depth":0.05}),"recipe.invalidField","/soft/side/by/0"),
        (json!({"by":["fin"],"depth":0.4}),"soft.tooDeep","/soft/side/depth"),
        (json!({"by":["fin"],"depth":0.05,"edge":0.03}),"recipe.invalidField","/soft/side/edge"),
        (json!({"by":["fin"],"depth":0.05,"mask":{"sphere":[3,3,3]}}),"soft.missesSkin","/soft/side/mask"),
        (json!({"by":["fin"],"depth":0.05,"bounce":1}),"recipe.unknownField","/soft/side/bounce"),
    ] {
        let e=build(&soft(seal(),v.clone())).err().expect("it built");
        let d=e.downcast_ref::<Diagnostic>().unwrap_or_else(||panic!("expected typed refusal for {v}: {e:#}"));
        assert_eq!((d.code,d.path.as_str()),(code,path),"{v}: {d}");
        match (code,path) {
            ("soft.tooDeep",_)=>{
                let a=numbers(&d.message);let max=numbers(&d.fix);
                assert_eq!((a.len(),max.len()),(2,1),"{d}");
                assert_eq!(a[0],0.4);
                assert!((max[0]-0.4*a[1]).abs()<0.0001 && a[0]>max[0],"{d}");
            },
            ("soft.missesSkin",_)=>assert_eq!(numbers(&d.fix),[0.,3.],"{d}"),
            (_,"/soft/side/by/0")=>{
                assert!(d.message.contains("wing"),"{d}");
                assert!(d.fix.contains("body")&&d.fix.contains("fin_L"),"{d}");
            },
            (_,"/soft/side/edge")=>{
                assert_eq!(numbers(&d.message),[0.03,0.05],"{d}");
                assert_eq!(numbers(&d.fix),[0.0375],"{d}");
            },
            _=>{},
        }
    }
}

/// The furthest in and out over a clip, at its keys and between them, straight from the file.
fn range(f: &File, lod: usize) -> [f64; 2] {
    (0..=120).map(|i| f.at(lod, i as f64 / 60.0)).fold([0.0, 0.0], |[a, b], s| [f64::max(a, s.deepest()), f64::max(b, s.highest())])
}

/// Two areas over the same skin give no more than one of them, wherever it is written, and
/// each area's row says what all of them do together.
#[test]
fn areas_that_overlap_share_one_depth_and_what_is_bone_to_one_is_bone_to_all() {
    let one = json!({"by": ["fin"], "depth": 0.03});
    let single = build(&soft(seal(), one.clone())).unwrap();
    let mut r = soft(seal(), one.clone());
    // The second has more to give, but only near the front.
    r["soft"]["again"] = one.clone();
    let twice = build(&r).unwrap();
    let (a, b) = (range(&single, 0), range(&twice, 0));
    println!("one {a:?} two {b:?} {} {}", twice.report["soft"]["side"], twice.report["soft"]["again"]);
    // It needs more than 0.03, so a second area on top would go on to 0.06.
    assert!(a[0] > 0.029 && b[0] < 0.0302 && (a[0] - b[0]).abs() < 1e-3 && b[1] < a[1] + 2e-3);
    for name in ["side", "again"] { assert!((twice.report["soft"][name]["pressed"].as_f64().unwrap() - b[0]).abs() < 1e-3); }
    // Written the other way round, with one of them deeper, it is as deep as the deeper one.
    let deeper = |first: f64, second: f64| { let mut r = soft(seal(), json!({"by": ["fin"], "depth": first})); r["soft"]["again"] = json!({"by": ["fin"], "depth": second}); range(&build(&r).unwrap(), 0)[0] };
    let (x, y) = (deeper(0.02, 0.035), deeper(0.035, 0.02));
    println!("{x} {y}");
    assert!(x < 0.0352 && y < 0.0352 && x > 0.032 && y > 0.032);
    // Bone in one of them.
    let s = single.at(0, 1.0);
    let low = (0..s.out.len()).min_by(|a, b| s.out[*a].total_cmp(&s.out[*b])).unwrap();
    let p = single.bind_positions(0)[low];
    r["soft"]["again"]["protect"] = json!([{"mask": {"sphere": [p[0], p[1] + shift(&single), p[2]]}, "radius": 0.06, "band": 0.04}]);
    let firm = build(&r).unwrap();
    let (built, held) = (firm.bind_positions(0), firm.at(0, 1.0));
    let near = built.iter().zip(&held.out).filter(|(q, _)| len(sub(**q, p)) < 0.04).map(|x| x.1.abs()).fold(0.0, f64::max);
    assert!(near < 1e-4, "{near}");
}

/// What is said to be still in it is what motion touch finds in the file: where the skin can't
/// give at all, and where the limb was in it as built and goes deeper.
#[test]
fn what_is_still_in_it_is_measured_on_the_finished_skin() {
    // All that the limb comes to is bone.
    let f = build(&soft(seal(), json!({"by": ["fin"], "depth": 0.06, "protect": [{"mask": {"sphere": [0.25, 0.45, -0.05]}, "radius": 0.3, "band": 0.05}]}))).unwrap();
    let still = &f.row()["stillIn"];
    let measured = |f: &File, still: &Value| f.overlap("body", still["part"].as_str().unwrap(), 0, still["time"].as_f64().unwrap());
    println!("bone {} {}", f.row(), measured(&f, still));
    assert!(range(&f, 0)[0] < 0.01 && (still["by"].as_f64().unwrap() - measured(&f, still)).abs() < 0.1 * measured(&f, still) + 1e-3);
    // A stone set 0.03 into the side as it is built, and then pushed further in.
    let stone_in = |by: f64, depth: f64| {
        let mut r = seal();
        r["parts"] = json!([{"uid": "stone", "part": "prims", "surface": "separate", "orient": "surface", "mount": {"bind": ["r1", "r2", 0.9], "theta": 0}, "params": {"joint": true, "shapes": [{"type": "ellipsoid", "center": [0, 0.04, 0], "radii": [0.07, 0.07, 0.07]}]}}]);
        r["rig"]["constraints"]["stone"]=json!({"translation":[[-by,0],[0,0],[0,0]]});
        clip(&mut r, json!({"bone:stone.translation": [[0, 0, 0, 0], [0.4, 0, 0, 0], [0.8, -by, 0, 0], [1.2, -by, 0, 0], [1.6, 0, 0, 0], [2, 0, 0, 0]]}));
        build(&soft(r, json!({"by": ["stone"], "depth": depth}))).unwrap()
    };
    let stone = |by: f64| stone_in(by, 0.06);
    let (none, more) = (stone(0.0), stone(0.025));
    let set = |f: &File, t: f64| f.touch("body", "stone", 0, t)["setInM"].as_f64().unwrap() / f.scale;
    println!("as built {} {}, more {} {}", none.row(), set(&none, 1.0), more.row(), set(&more, 1.0));
    // What was there isn't pressed by a clip, but for the sway of the body itself, and only
    // what is more is given way to.
    let was = set(&none, 1.0);
    assert!(was > 0.02 && none.row()["pressed"].as_f64().unwrap() < 0.006 && none.row()["stillIn"].is_null());
    assert!((more.row()["pressed"].as_f64().unwrap() - 0.025).abs() < 0.007);
    assert!((set(&more, 1.0) - was).abs() < 0.007 && more.row()["stillIn"].is_null(), "{was}");
    // With too little depth it is told, with how much of it was there as built.
    let firm = stone_in(0.025, 0.004);
    let still = &firm.row()["stillIn"];
    println!("firm {} {}", firm.row(), set(&firm, 1.0));
    assert!((still["by"].as_f64().unwrap() - set(&firm, still["time"].as_f64().unwrap())).abs() < 2e-3 && (still["asBuilt"].as_f64().unwrap() - was).abs() < 5e-3 && still["by"].as_f64().unwrap() > 0.97 * set(&firm, 1.0));
}

/// Something can touch the skin and make no dent. It is told of each part by itself, and why.
#[test]
fn what_touches_and_makes_no_dent_is_told() {
    let none = |f: &File| f.row()["noDent"].clone();
    // One flipper presses soft skin and the other, on the same area, skin over bone.
    let mut r = seal();
    let back = r["motion"]["clips"]["press"]["tracks"]["bone:fin_0_L.rotation"].clone();
    let mirrored: Vec<Value> = back.as_array().unwrap().iter().map(|k| json!([k[0], 0, -k[2].as_f64().unwrap(), 0])).collect();
    r["motion"]["clips"]["press"]["tracks"]["bone:fin_0_R.rotation"] = json!(mirrored);
    let both = build(&soft(r.clone(), json!({"by": ["fin"], "depth": 0.06}))).unwrap();
    let bone = json!([{"mask": {"sphere": [-0.3, 0.45, 0]}, "radius": 0.28, "band": 0.02}]);
    let one = build(&soft(r, json!({"by": ["fin"], "depth": 0.06, "protect": bone}))).unwrap();
    println!("both {} one {}", both.row(), one.row());
    assert!(none(&both).is_null() && one.row()["pressed"].as_f64().unwrap() > 0.02);
    assert!(none(&one).as_array().unwrap().len() == 1 && none(&one)[0]["part"] == "fin_R" && none(&one)[0]["because"] == "firm", "{}", none(&one));
    // A thigh that swings away still meets the skin round its own root.
    let r = settled_sitter([30.,0.,0.],[0.,0.,0.]);
    let f = build(&soft(r, json!({"by": ["hind_L"], "depth": 0.075}))).unwrap();
    println!("root {}", f.row());
    assert!(f.row()["pressed"] == 0.0 && f.row()["touches"].as_f64().unwrap() > 0.3 && none(&f)[0]["part"] == "hind_L" && none(&f)[0]["because"] == "small", "{}", f.row());
}

/// The shank of a stout leg folds up under skin that its own thigh carries. The fold at the root
/// looks deeper than that at another time, and it is no contact.
#[test]
fn a_shank_that_folds_up_under_the_skin_is_found() {
    let mut r = sitter();
    let mut leg = common::limb("hind", "leg", json!(["r0", "r1", 0.45]), -35.0, 0.67, json!([[0.065, -0.18, 0.11], [0.01, -0.18, -0.09], [0, -0.07, 0.055]]), json!([0.108, 0.09, 0.055, 0.045]));
    leg["skinSpread"] = json!(0.7);
    r["limbs"] = json!([leg]);
    // The old standing underlay contributed roughly -10° at the hip and
    // +23° at the knee. Explicitly fold a comparable amount from bind
    // so the shank (not the crease at its own root) enters the body.
    r["limbs"][0]["articulation"]=json!({
        "first":common::swing([0.,-1.,0.],[0.,0.,1.],100.,[-80.,80.]),
        "joints":[common::swing([0.,-1.,0.],[0.,0.,1.],160.,[-80.,80.]),
                  common::swing([0.,-1.,0.],[0.,0.,1.],110.,[-80.,80.])],
        "last":common::swing([0.,0.,1.],[0.,1.,0.],80.,[-65.,65.])
    });
    clip(&mut r, json!({"bone:hind_0_L.rotation": press(-50.0, 0.0, 0.0), "bone:hind_1_L.rotation": press(130.0, 0.0, 0.0)}));
    let f = build(&soft(r, json!({"by": ["hind_L"], "depth": 0.05}))).unwrap();
    let still = f.row()["stillIn"].clone();
    let seen = f.overlap("body", "hind_L", 0, still["time"].as_f64().expect("it is told"));
    println!("{} seen {seen}", f.row());
    assert!(seen > 0.05 && (still["by"].as_f64().unwrap() - seen).abs() < 0.1 * seen, "{still} {seen}");
}

/// A part that is far under the skin all through the clip gives no dent, and that isn't the
/// same as nothing to do. A second area on skin that the first has moved says how it lies.
#[test]
fn what_makes_no_dent_is_told_from_what_needs_none() {
    let stone = |by: f64| {
        let mut r = seal();
        r["parts"] = json!([{"uid": "stone", "part": "prims", "surface": "separate", "orient": "surface", "mount": {"bind": ["r1", "r2", 0.9], "theta": 0}, "params": {"joint": true, "shapes": [{"type": "ellipsoid", "center": [0, 0.09, 0], "radii": [0.05, 0.05, 0.05]}]}}]);
        r["rig"]["constraints"]["stone"]=json!({"translation":[[-by,0],[0,0],[0,0]]});
        clip(&mut r, json!({"bone:stone.translation": [[0, -by, 0, 0], [2, -by, 0, 0]]}));
        build(&soft(r, json!({"by": ["stone"], "depth": 0.01}))).unwrap()
    };
    let (clear, sunk) = (stone(0.0), stone(0.2));
    println!("clear {} sunk {}", clear.row(), sunk.row());
    assert!(clear.row()["stillIn"].is_null() && clear.row()["touches"] == 0.0 && clear.overlap("body", "stone", 0, 1.0) == 0.0);
    let still = &sunk.row()["stillIn"];
    let seen = sunk.touch("body", "stone", 0, still["time"].as_f64().unwrap());
    println!("{seen}");
    assert!(sunk.row()["touches"] == 0.0 && still["part"] == "stone" && still["into"] == "body" && still["by"].as_f64().unwrap() > 0.05, "{still}");
    // Raw measured skin response, not a prescribed correction.
    assert_eq!(sunk.row()["pressed"].as_f64().unwrap_or(0.),0.);

    let mut r = soft(seal(), json!({"by": ["fin"], "depth": 0.06}));
    r["soft"]["again"] = json!({"by": ["fin"], "depth": 0.06});
    let f = build(&r).unwrap();
    let (one, two) = (&f.report["soft"]["side"], &f.report["soft"]["again"]);
    println!("one {one} two {two}");
    let deep = range(&f, 0)[0];
    assert!([one, two].iter().all(|x| (x["pressed"].as_f64().unwrap() - deep).abs() < 1e-3 && x["stillIn"].is_null()), "{deep}");
}

/// With too few shapes it says how far off they are, and still never goes past the depth: at
/// the keys, between them, or where two shapes are on at once.
#[test]
fn too_few_shapes_are_told_and_stay_within_the_depth() {
    let sweep = |shapes: usize| {
        let mut r = seal();
        // Over the skin from front to back while it presses, and the other fin out of step.
        clip(&mut r, json!({"bone:fin_0_L.rotation": [[0, 0, 0, 0], [0.4, 0, 44, 25], [0.8, 0, 50, 0], [1.2, 0, 44, -25], [1.6, 0, 0, 0], [2, 0, 0, 0]],
            "bone:fin_0_R.rotation": [[0, 0, 0, 0], [0.6, 0, 0, 0], [1.0, 0, -44, -25], [1.4, 0, -50, 25], [1.8, 0, 0, 0], [2, 0, 0, 0]]}));
        build(&soft(r, json!({"by": ["fin"], "depth": 0.03, "shapes": shapes}))).unwrap()
    };
    let (few, many) = (sweep(3), sweep(80));
    println!("few {} many {}", few.row(), many.row());
    assert!(few.targets() == 3 && few.row()["off"]["ranOut"] == 3 && many.row()["off"].get("ranOut").is_none());
    for f in [&few, &many] { for lod in 0..2 { let r = range(f, lod); println!("{lod} {r:?}"); assert!(r[0] < 0.0305 && r[1] < 0.0305, "{r:?}"); } }
    // As far off as it says, against the one with enough.
    let off = few.row()["off"]["most"].as_f64().unwrap();
    let t = few.row()["off"]["time"].as_f64().unwrap();
    // The two files may keep other vertices, so each is held against the one in the same place.
    let (a, b) = (few.at(0, t), many.at(0, t));
    let key = |p: &V3| p.map(|x| (x * 1e5).round() as i64);
    let there: std::collections::HashMap<_, f64> = b.was.iter().map(key).zip(b.out.iter().copied()).collect();
    let off_by: Vec<f64> = a.was.iter().zip(&a.out).filter_map(|(p, x)| Some((x - there.get(&key(p))?).abs())).collect();
    assert!(off_by.len() > a.was.len() / 2, "{} of {}", off_by.len(), a.was.len());
    let seen = off_by.into_iter().fold(0.0, f64::max);
    println!("off {off} seen {seen}");
    assert!((off - seen).abs() < 0.25 * off + 1e-3);
    let off=&few.row()["off"]; assert!(off["ranOut"].is_u64() && off["most"].as_f64().unwrap()>0. && off["time"].as_f64().unwrap().is_finite(), "{off}");
}

/// How soon a dent begins is in seconds, whatever the clip's keys, and 0 is not at all.
#[test]
fn a_dent_begins_when_it_is_told_to_at_any_rate() {
    let at = |fps: f64, ease: f64, release: f64, length: f64| {
        let mut r = soft(seal(), json!({"by": ["fin"], "depth": 0.06, "ease": ease, "release": release}));
        r["motion"]["fps"] = json!(fps);
        r["motion"]["clips"]["press"]["length"] = json!(length);
        if length>3.0 {continuing_idle(&mut r);}
        let f = build(&r).unwrap();
        // When its dent is first and last there, and the first key at which it is touched.
        let deep = |t: f64| f.at(0, t).deepest() > 1e-3;
        let on = (0..=200).map(|i| i as f64 / 100.0).find(|t| deep(*t)).unwrap();
        let off = (0..=200).rev().map(|i| i as f64 / 100.0).find(|t| deep(*t)).unwrap();
        (on, off, f)
    };
    let (exact, slow, fast) = (at(60.0, 0.0, 0.0, 2.0), at(30.0, 0.2, 0.0, 2.0), at(60.0, 0.2, 0.0, 2.0));
    println!("exact {} {}, eased {} {} at 30 and {} {} at 60", exact.0, exact.1, slow.0, slow.1, fast.0, fast.1);
    // Up to 0.2 s sooner and later, and the same at both rates.
    assert!((0.08..=0.22).contains(&(exact.0 - fast.0)) && (0.08..=0.22).contains(&(fast.1 - exact.1)));
    assert!((slow.0 - fast.0).abs() < 0.04 && (slow.1 - fast.1).abs() < 0.04);
    // With neither, it is there only while something is in the skin.
    let mut r = seal();
    r["motion"]["fps"] = json!(60);
    let hard_file = build(&r).unwrap();
    let hard = |t: f64| hard_file.overlap("body", "fin_L", 0, t);
    assert!(hard(exact.0 + 0.02) > 0.0 && hard(exact.0 - 0.03) < 2e-3);
    // The ends of the loop meet, with a longer one too.
    let long = at(30.0, 0.07, 0.1, 4.0);
    for f in [&slow.2, &fast.2, &long.2] { let (a, b) = (f.at(0, 0.0), f.at(0, f.report["duration"].as_f64().unwrap_or(2.0))); assert!(a.out.iter().zip(&b.out).all(|(a, b)| (a - b).abs() < 1e-4)); }
}

/// A pad that is pressed after the dent, on the same skin, is in what the row says.
#[test]
fn the_row_counts_a_pad_on_the_same_skin() {
    let mut r = soft(sitter(), json!({"by": ["hind"], "depth": 0.05}));
    let plain = build(&r).unwrap();
    r["pads"] = json!({"belly": {"mask": {"region": "body"}, "depth": 0.05}});
    // Down onto the ground while the leg is folded.
    r["motion"]["clips"]["press"]["ground"] = json!(true);
    // Deliberately lower the existing support body onto the pad by .42u,
    // in addition to its ordinary finite torso/breath displacement.
    r["rig"]["constraints"]["pelvis"]["translation"][1]=json!([-0.60,0.18]);
    r["motion"]["clips"]["press"]["tracks"]["bone:pelvis.translation"] = json!([[0, 0, 0, 0], [0.8, 0, -0.42, 0], [1.2, 0, -0.42, 0], [2, 0, 0, 0]]);
    let f = build(&r).unwrap();
    let t = f.row()["time"].as_f64().unwrap();
    let s = f.at(0, t);
    let deep = s.out.iter().zip(&s.part).filter(|x| !x.1.starts_with("hind")).map(|x| -x.0).fold(0.0, f64::max);
    println!("plain {} padded {} file {deep} {}", plain.row(), f.row(), f.report["pads"]);
    assert!((f.row()["pressed"].as_f64().unwrap() - deep).abs() < 0.1 * deep + 1e-3);
}

/// Prescribing the same pressure and thickness on the same contact geometry
/// changes the allowable strain, not the export rig or the desired motion.
/// Sample the actual baked GLBs, including across a key and at every LOD.
#[test]
fn physical_pressure_limits_the_exported_dent() {
    let area = |preset: &str, pressure: f64| json!({
        "by": ["fin"], "depth": 0.06, "physical": {"preset":preset,"pressurePa":pressure,"thickness":0.2}
    });
    let hard = build(&soft(seal(), area("rigid", 20000.0))).unwrap();
    let loaded = build(&soft(seal(), area("soft", 20000.0))).unwrap();
    let unloaded = build(&soft(seal(), area("soft", 0.0))).unwrap();
    let ordinary = build(&soft(seal(), json!({"by":["fin"],"depth":0.06}))).unwrap();
    println!("physical loaded {} and rigid {}", loaded.built["soft"], hard.built["soft"]);
    assert!((loaded.built["soft"][0]["physical"]["compressionLimitUnits"].as_f64().unwrap() - 0.04).abs() < 1e-10);
    assert!((hard.built["soft"][0]["physical"]["compressionLimitUnits"].as_f64().unwrap() - 0.000004).abs() < 1e-10);
    assert_eq!(unloaded.targets(), 0);
    assert_eq!(unloaded.at(0, 1.0).deepest(), 0.0);
    assert_eq!(loaded.glb.joint_positions(Some("press"), 1.0).unwrap(), hard.glb.joint_positions(Some("press"), 1.0).unwrap());
    for lod in 0..3 {
        let (rigid, gives, plain) = (hard.at(lod, 1.0).deepest(), loaded.at(lod, 1.0).deepest(), ordinary.at(lod, 1.0).deepest());
        println!("LOD{lod}: rigid {rigid:.6}; prescribed {gives:.6}; geometric {plain:.6}");
        assert!(rigid < 0.0001 && gives > 0.020 && gives <= 0.0405 && plain >= gives - 0.0005);
        assert!(loaded.at(lod, 1.018).deepest() <= 0.0405);
    }
    let (before, after) = (hard.overlap("body", "fin_L", 0, 1.0), loaded.overlap("body", "fin_L", 0, 1.0));
    println!("contact depth {before:.5} -> {after:.5}");
    assert!(after < 0.8 * before);
    assert!(!hard.row()["stillIn"].is_null());
    assert!(!unloaded.row()["stillIn"].is_null(), "zero-pressure contact was hidden: {}", unloaded.row());
    assert_eq!(hard.row()["materialConstrained"], true, "{}", hard.row());
    assert!(unloaded.row()["physical"]["pressurePa"] == 0.0);
}

#[test]
fn physical_pressure_scales_with_layer_thickness_and_export_units() {
    let make = |mpu: f64, voxel: f64| {
        let mut r = soft(seal(), json!({"by":["fin"],"depth":0.06,
            "physical":{"preset":"soft","pressurePa":40000,"thickness":0.2,"maxStrain":0.15}}));
        r["scale"] = json!({"metersPerUnit": mpu});
        r["clay"]["voxel"] = json!(voxel);
        build(&r).unwrap()
    };
    let (small, big, fine) = (make(0.5, 0.018), make(2.0, 0.018), make(0.5, 0.012));
    for (f, expected) in [(&small, 0.015), (&big, 0.060), (&fine, 0.015)] {
        let p = &f.built["soft"][0]["physical"];
        assert!(p["strainLimited"] == true);
        assert!((p["compressionLimitM"].as_f64().unwrap() - expected).abs() < 1e-10);
        assert!((p["thicknessM"].as_f64().unwrap() - f.scale * 0.2).abs() < 1e-10);
        let d = f.at(0, 1.0).deepest();
        println!("scale {}: resolved {p}, actual {} m", f.scale, d * f.scale);
        assert!(d > 0.015 && d <= 0.0305, "{d}");
    }
    assert!((small.at(0, 1.0).deepest() - big.at(0, 1.0).deepest()).abs() < 0.0001);
    assert!((small.at(0, 1.0).deepest() - fine.at(0, 1.0).deepest()).abs() < 0.006);
}

/// A second geometric area cannot make pressure-limited skin more compliant;
/// a different, nonoverlapping patch can still dent as before.
#[test]
fn physical_pressure_is_shared_by_overlapping_areas_only() {
    let ordinary = json!({"by":["fin"],"depth":0.06});
    let limited = json!({"by":["fin"],"depth":0.06,
        "physical":{"preset":"soft","pressurePa":0,"thickness":0.2}});
    for names in [("first", "second"), ("second", "first")] {
        let mut r = seal();
        r["soft"][names.0] = ordinary.clone();
        r["soft"][names.1] = limited.clone();
        let f = build(&r).unwrap();
        assert!(f.at(0, 1.0).deepest() < 1e-4, "{}", f.built["soft"]);
        assert_eq!(f.report["soft"][names.0]["materialConstrained"], true);
    }
    // Even a material allowance equal to the geometric allowance is not an
    // additional tolerance to spend on the next area's morph mixture.
    let mut equal = seal();
    equal["soft"] = json!({"side":{"by":["fin"],"depth":0.03,"physical":{"preset":"soft","pressurePa":15000,"thickness":0.2}},
        "again":{"by":["fin"],"depth":0.03}});
    let f = build(&equal).unwrap();
    assert!(range(&f, 0)[0] <= 0.0305, "{}", f.built["soft"]);
    let mut r = seal();
    r["motion"]["clips"]["press"]["tracks"]["bone:fin_0_R.rotation"] = press(0.0, -46.0, 0.0);
    let side = |name: &str, sign: f64| json!({"by":[name],"depth":0.06,"edge":0.08,"spread":0.12,"falloff":0.02,
        "mask":{"intersect":[{"region":"body"},{"plane":[0.08*sign,0,0],"normal":[-sign,0,0]}]}});
    // Identify which named fin lies on which side rather than assume the sign.
    let a = gb_rig::assemble(&Recipe::from_value(r.clone()).unwrap(), &Default::default()).unwrap();
    let sign = a.bone("fin_0_L").unwrap().rest[0].signum();
    r["soft"] = json!({"side":side("fin_L",sign),"other":side("fin_R",-sign)});
    let baseline = build(&r).unwrap();
    r["soft"]["other"]["physical"] = limited["physical"].clone();
    let mixed = build(&r).unwrap();
    let half = |s: &Skin, sgn: f64| s.was.iter().zip(&s.out).filter(|(p,_)| p[0]*sgn>0.12).map(|x|-*x.1).fold(0.0,f64::max);
    let (before, after) = (baseline.at(0,1.0),mixed.at(0,1.0));
    println!("nonoverlap ordinary {:.5}->{:.5}, limited {:.5}->{:.5}",half(&before,sign),half(&after,sign),half(&before,-sign),half(&after,-sign));
    assert!(half(&before,sign) > 0.02 && half(&before,-sign) > 0.02);
    assert!((half(&before,sign)-half(&after,sign)).abs() < 0.002);
    assert!(half(&after,-sign) < 0.0005);
}

fn creep_recipe(eta: f64, fps: usize, looped: bool) -> Value {
    let mut r = soft(seal(), json!({"by":["fin"],"depth":0.06,
        "physical":{"preset":"soft","pressurePa":20000,"thickness":0.2,"viscosityPaS":eta}}));
    r["motion"]["fps"] = json!(fps);
    r["motion"]["clips"]["press"]["loop"] = json!(looped);
    if !looped {continuing_idle(&mut r);}
    r
}

/// Identical pressing motion and pressure: viscous skin yields more slowly and
/// retains a dent as the contact has left. The pressing pose is still prescribed;
/// a pressure-limited tissue can have real residual overlap, not fictitious clearance.
#[test]
fn physical_creep_loading_and_recovery_on_the_exported_skin() {
    let recipe = creep_recipe(40000.0, 30, false);
    let slow = build(&recipe).unwrap();
    let fast = build(&creep_recipe(1000.0, 30, false)).unwrap();
    let mut static_recipe = recipe.clone();
    static_recipe["soft"]["side"]["physical"].as_object_mut().unwrap().remove("viscosityPaS");
    let artist = build(&static_recipe).unwrap();
    // All three use exactly the same joint motion. Time-dependent response only moves skin.
    for t in [0.0, 0.41, 0.8, 1.0, 1.4, 1.8, 2.0] {
        assert_eq!(slow.glb.joint_positions(Some("press"),t).unwrap(), fast.glb.joint_positions(Some("press"),t).unwrap());
        assert_eq!(slow.glb.joint_positions(Some("press"),t).unwrap(), artist.glb.joint_positions(Some("press"),t).unwrap());
    }
    let d = |f: &File, t| f.at(0,t).deepest();
    for t in [0.0,0.2,0.4,0.6,0.7,0.8,0.9,1.0,1.1,1.2,1.4,1.6,1.8,2.0] {
        println!("creep_curve,{t:.3},{:.6},{:.6},{:.6}", d(&artist,t), d(&fast,t), d(&slow,t));
    }
    assert!(d(&slow,0.3)<1e-5 && d(&fast,0.3)<1e-5);
    assert!(d(&fast,0.85)>d(&slow,0.85)+0.004);
    assert!(d(&slow,1.2)>d(&slow,0.8)+0.005);
    assert!(d(&slow,1.8)>d(&fast,1.8)+0.003);
    assert!(d(&slow,1.8)>d(&slow,2.0));
    assert!(d(&slow,2.0)>0.0005);
    for lod in 0..3 {
        for t in [0.31,0.815,1.0,1.215,1.618,1.8,2.0] {
            assert!(slow.at(lod,t).deepest()<=0.0405);
            assert!(fast.at(lod,t).deepest()<=0.0405);
        }
    }
    let left = slow.overlap("body","fin_L",0,0.9);
    let right = fast.overlap("body","fin_L",0,0.9);
    println!("same pose actual residual slow {left:.6} fast {right:.6}, {}",slow.row());
    assert!(left>right+0.002 && !slow.row()["stillIn"].is_null());
    let c=&slow.row()["creep"];
    assert!(c["initial"]=="unloaded" && c["retardationSeconds"]==0.4 && c["targetEndUnits"]==0.0);
    assert!(c["endUnits"].as_f64().unwrap()>0.0005 && c["retained"]["byUnits"].as_f64().unwrap()>0.003);
    assert!(artist.row().get("creep").is_none());
    // A causal memory of a dent must not move a protected patch, even on release.
    let peak=slow.at(0,1.2);
    let low=(0..peak.out.len()).min_by(|a,b| peak.out[*a].total_cmp(&peak.out[*b])).unwrap();
    let rest=slow.at(0,0.0).was[low];
    let mut protected=recipe.clone();
    protected["soft"]["side"]["protect"]=json!([{"mask":{"sphere":[rest[0],rest[1]+shift(&slow),rest[2]]},"radius":0.06,"band":0.04}]);
    let firm=build(&protected).unwrap();
    let built=firm.at(0,0.0).was;
    for t in [1.2,1.8] {
        let held=firm.at(0,t);
        let near=built.iter().zip(&held.out).filter(|(q,_)| len(sub(**q,rest))<0.04).map(|x|x.1.abs()).fold(0.0,f64::max);
        assert!(near<0.0001,"protected patch at {t}: {near}");
    }
    let mut no_load = recipe.clone();
    no_load["soft"]["side"]["physical"]["pressurePa"] = json!(0.0);
    let no_load=build(&no_load).unwrap();
    assert!(no_load.targets()==0 && !no_load.row()["stillIn"].is_null(), "{}", no_load.row());
    assert_eq!(no_load.row()["creep"]["endUnits"],0.0);
}

/// Same sampled physical time at different frame rates, voxel resolution and
/// export scale. Morph approximation residuals remain visible in the report.
#[test]
fn physical_creep_converges_in_time_and_keeps_its_scale() {
    let make = |fps, voxel, mpu| {
        let mut r=creep_recipe(40000.0,fps,false);
        r["clay"]["voxel"]=json!(voxel); r["scale"]=json!({"metersPerUnit":mpu});
        build(&r).unwrap()
    };
    let (base, mid, finer_time, fine, big) = (make(30,0.018,0.5),make(60,0.018,0.5),
        make(120,0.018,0.5),make(60,0.012,0.5),make(30,0.018,2.0));
    for t in [0.85,1.0,1.2,1.6,1.8,2.0] {
        let values=[&base,&mid,&finer_time,&fine,&big].map(|f| f.at(0,t).deepest());
        println!("creep time {t}: 30 / 60 / 120 / finer clay / 4x scale = {values:?}");
        assert!((values[0]-values[1]).abs()<0.0035 && (values[1]-values[2]).abs()<0.0035);
        assert!((values[1]-values[3]).abs()<0.005);
        assert!((values[0]-values[4]).abs()<0.0001);
    }
    assert_eq!(base.built["soft"][0]["physical"]["retardationSeconds"], 0.4);
    assert!((big.built["soft"][0]["physical"]["compressionLimitM"].as_f64().unwrap()-0.08).abs()<1e-10);
    assert!((base.built["soft"][0]["physical"]["compressionLimitM"].as_f64().unwrap()-0.02).abs()<1e-10);
}

#[test]
fn physical_creep_periodic_state_and_overlap_respect_the_cap() {
    let recipe=creep_recipe(200000.0, 30, true);
    let looped=build(&recipe).unwrap();
    let c=&looped.row()["creep"];
    println!("looped creep {c}, {}",looped.row());
    assert!(c["initial"]=="periodic" && c["retardationSeconds"]==2.0);
    assert!(c["stateSeamMaxUnits"].as_f64().unwrap()<1e-8 && c["startUnits"].as_f64().unwrap()>0.001);
    for lod in 0..3 {
        let a=looped.at(lod,0.0); let b=looped.at(lod,2.0);
        let seam=a.now.iter().zip(&b.now).map(|(a,b)|len(sub(*a,*b))).fold(0.0,f64::max);
        assert!(seam<1e-5 && a.deepest()>0.001, "LOD{lod} seam {seam}");
        assert!(looped.at(lod,0.918).deepest()<=0.0405);
    }
    // The earlier area's geometric deformation occupies part of the very same
    // material allowance. A delayed dent cannot spend it a second time.
    let ordinary=json!({"by":["fin"],"depth":0.04});
    let mut mixed=recipe.clone();
    mixed["soft"]["again"]=ordinary.clone();
    let f=build(&mixed).unwrap();
    assert!(range(&f,0)[0]<=0.0405,"{}",f.built["soft"]);
    let mut other=recipe.clone();
    let viscous=other["soft"]["side"].clone();
    other["soft"]=json!({"side":ordinary,"again":viscous});
    let f=build(&other).unwrap();
    assert!(range(&f,0)[0]<=0.0405,"{}",f.built["soft"]);
    // Explicit artist's timing and causal physical timing are incompatible.
    for key in ["ease","release"] {
        let mut bad=recipe.clone(); bad["soft"]["side"][key]=json!(0.1);
        let err=gb_rig::layout(&Recipe::from_value(bad).unwrap()).err().expect("ambiguous timing was accepted");
        assert!(format!("{err:#}").contains(&format!("/soft/side/{key}")));
    }
}

/// Same review geometry/pressure, two degrees of contact and two relaxation times.
#[test]
fn review_pressure_probe() {
    for angle in [38.0,46.0] {
        let mut still=creep_recipe(20000.0,30,false);
        still["motion"]["clips"]["press"]["tracks"]["bone:fin_0_L.rotation"]=press(0.0,angle,0.0);
        still["soft"]["side"]["physical"].as_object_mut().unwrap().remove("viscosityPaS");
        still["soft"]["side"]["ease"]=json!(0.0); still["soft"]["side"]["release"]=json!(0.0);
        let static_f=build(&still).unwrap();
        for eta in [20000.0,80000.0] {
            let mut r=creep_recipe(eta,30,false);
            r["motion"]["clips"]["press"]["tracks"]["bone:fin_0_L.rotation"]=press(0.0,angle,0.0);
            let f=build(&r).unwrap();
            let d=|g:&File,t| g.at(0,t).deepest();
            println!("review_pressure eta {eta}, angle {angle}, over hold dynamic {:?}, static {:?}, row {}", [0.8,0.9,1.0,1.1,1.2].map(|t|d(&f,t)),[0.8,0.9,1.0,1.1,1.2].map(|t|d(&static_f,t)),f.row());
            for lod in 0..3 {
                for t in [0.8, 0.9, 1.0, 1.0+1.0/60.0, 1.1, 1.2] {
                    assert!(f.at(lod,t).deepest() <= 0.0405, "material cap exceeded at {lod}/{t}");
                }
            }
            if angle == 38.0 {
                // Both time constants reach the shallower unilateral stop.
                assert!(d(&f,1.2) >= 0.94*d(&static_f,1.2));
            } else if eta == 80000.0 {
                // Same pressure, deeper stop, still incomplete at the end of the hold.
                assert!(d(&f,1.2) < 0.9*d(&static_f,1.2));
            }
        }
    }
}

/// The review concerned a partially overlapping material area at the back of the trunk.
/// Sweep a few choices of its boundary to locate the actual overlap, not a species tuning.
#[test]
fn review_overlap_probe() {
    for z in [-0.2,-0.05,0.1] {
        let mut first = None;
        let material=json!({"by":["fin"],"depth":0.06,"physical":{"preset":"soft","pressurePa":10000,"thickness":0.2},
            "mask":{"intersect":[{"region":"body"},{"plane":[0,0,z],"normal":[0,0,1]}]},"falloff":0.08});
        let ordinary=json!({"by":["fin"],"depth":0.06});
        for reversed in [false,true] {
            let mut r=seal();
            r["motion"]["clips"]["press"]["from"]=json!("rest");
            r["soft"]=if reversed {json!({"ordinary":ordinary,"side":material})} else {json!({"side":material,"ordinary":ordinary})};
            let f=build(&r).unwrap();
            let downs:Vec<f64>=(15..44).map(|k|f.at(0,k as f64/30.0).deepest()).collect();
            let peak=downs.iter().copied().fold(0.0,f64::max);
            let normalized: Vec<f64>=downs.iter().map(|d| d/peak).collect();
            if z == -0.2 {
                if let Some(prev) = &first { assert_eq!(&downs,prev, "a separate material area changed ordinary skin"); }
                else { first=Some(downs.clone()); }
            }
            if z == 0.1 && !reversed {
                assert!(normalized[8]>0.98, "overlapping fit lost its smooth approach: {normalized:?}");
                assert!(f.report["soft"]["ordinary"]["off"]["most"].as_f64().unwrap() < 0.0018);
            }
            // The stronger overlap still has an advisory approximation error.
            // Do not permit a larger global material limit merely to hide it.
            println!("review_overlap plane {z}, reversed {reversed}, peak {peak:.6}, frames {:?}, ordinary off {}, material off {}",normalized,f.report["soft"]["ordinary"]["off"],f.row()["off"]);
        }
    }
}

/// Local pressure patches on one broad contact should not create separate
/// deformation bases or acquire order-dependent timing/smoothing.
#[test]
fn local_material_layers_share_one_dent_and_static_caps() {
    let all = json!({"mask":{"sphere":[0,0,0],"radius":3.0},"physical":{"preset":"soft","pressurePa":20000,"thickness":0.2}});
    let patch = json!({"mask":{"intersect":[{"region":"body"},{"plane":[0,0,0],"normal":[0,0,1]}]},
        "physical":{"preset":"soft","pressurePa":10000,"thickness":0.2}});
    let make = |layers:Value| soft(seal(), json!({"by":["fin"],"depth":0.06,"materials":layers}));
    let r=make(json!({"all":all,"local":patch}));
    let f=build(&r).unwrap();
    let reversed=build(&make(json!({"local":patch,"all":all}))).unwrap();
    let plain=build(&soft(seal(),json!({"by":["fin"],"depth":0.06}))).unwrap();
    let empty=build(&make(json!({}))).unwrap();
    assert_eq!(plain.bytes,empty.bytes,"empty materials should not change the export");
    println!("one contact plain timing {}, local materials timing {}, reversed timing {}",
        plain.built["timings"],f.built["timings"],reversed.built["timings"]);
    assert!(f.targets()>0);
    assert!(f.glb.glb.json["meshes"][0]["extras"]["targetNames"].as_array().unwrap().iter().all(|n|n.as_str().unwrap().starts_with("soft_side_")));
    let row=&f.built["soft"][0]["materials"];
    assert!(row["local"]["vertices"].as_u64().unwrap()>0 && row["all"]["vertices"].as_u64().unwrap()>row["local"]["vertices"].as_u64().unwrap());
    assert!(row["local"]["physical"]["compressionLimitM"].as_f64().unwrap()>0.0);
    for lod in 0..3 {
        let rest=f.at(lod,0.0);
        for k in 0..=120 {
            let t=k as f64/60.0;
            let a=f.at(lod,t); let b=reversed.at(lod,t);
            assert_eq!(a.now,b.now,"material layer order changes skin at {lod}/{t}");
            assert!(a.deepest()<=0.0405,"shared cap exceeded at {lod}/{t}: {}",a.deepest());
            // The local rear patch has a 20 mm full-weight cap. Sample
            // comfortably inside its region (away from the mask fade and
            // simplified silhouette seams); use the actual posed normal.
            let rear=rest.was.iter().zip(&rest.part).zip(&a.out)
                .filter(|((p,region),_)|p[2]< -0.12 && *region=="body")
                .map(|(_,x)| -*x).fold(0.0,f64::max);
            assert!(rear<=0.0215,"local cap exceeded at {lod}/{t}: {rear}");
            assert!(a.turned()<0.01,"fold at {lod}/{t}");
            let v=volume(&a.was,&a.tri);
            assert!((volume(&a.now,&a.tri)-v).abs()<0.02*v.abs(),"volume change at {lod}/{t}");
        }
        let a=f.at(lod,0.0);let b=f.at(lod,2.0);
        assert!(a.now.iter().zip(&b.now).map(|(a,b)|len(sub(*a,*b))).fold(0.0,f64::max)<1e-5);
    }
    let mut unloaded=all.clone();unloaded["physical"]["pressurePa"]=json!(0);
    let no_load=build(&make(json!({"zero":unloaded,"local":patch}))).unwrap();
    assert_eq!(no_load.targets(),0);
    assert!(!no_load.row()["stillIn"].is_null(),"unpaid contact should remain visible");
    let mut invalid=r.clone();invalid["soft"]["side"]["materials"]["local"]["physical"]["viscosityPaS"]=json!(10000);
    let err=gb_rig::layout(&Recipe::from_value(invalid).unwrap()).err().expect("unsupported local causal timing was accepted");
    assert!(format!("{err:#}").contains("/soft/side/materials/local/physical/viscosityPaS"));
}
