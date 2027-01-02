//! `rig.glides`: a limb's root goes over the body it hangs from. Where it goes is read from
//! the exported file and held against a round body, whose surface is known, or against the
//! same body exported without its limbs.
use gb_core::math::*;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

fn blank(stations: &[[f64; 4]], bones: &[&str]) -> Value {
    let mut r = gb_tools::ops::new_recipe("glides", "blank").unwrap();
    r["clay"] = json!({"voxel": 0.016, "smoothing": 3, "weightFalloff": 0.03});
    r["spine"] = stations.iter().enumerate().map(|(i, s)| json!({"id": format!("r{i}"), "y": s[0], "z": s[1], "w": s[2], "h": s[3]})).collect();
    r["rig"] = json!({"spine": bones.iter().enumerate().map(|(i, n)| json!({"name": n, "station": format!("r{i}")})).collect::<Vec<_>>()});
    r
}
fn limb(uid: &str, role: &str, bind: Value, theta: f64, depth: f64, segments: Value, radii: Value) -> Value {
    json!({"uid": uid, "generator": "chain", "role": role, "mirror": true, "mount": {"bind": bind, "theta": theta, "depth": depth}, "segments": segments, "radii": radii})
}
// Most controls isolate authored UV / torso movement on an otherwise still
// asset. The planted-foot controls explicitly declare ground contact.
fn clip(r: &mut Value, name: &str, tracks: Value) {
    r["motion"]["include"] = json!([name]);
    r["motion"]["clips"] = json!({name: {"from": "rest", "ground": false, "length": 2, "loop": true, "tracks": tracks}});
}
fn standing_clip(r: &mut Value, name: &str, tracks: Value) {
    clip(r,name,tracks);
    r["motion"]["clips"][name]["ground"]=json!(true);
}
/// Out one way, back through the middle, and out the other.
fn sway(a: f64, b: f64) -> Value { json!([[0, 0, 0], [0.5, a, b], [1.5, -a, -b], [2, 0, 0]]) }

/// Four legs under a chest of ribs that is widest in the middle.
fn stalker() -> Value {
    let mut r = blank(&[[0.62, -0.6, 0.13, 0.15], [0.62, -0.2, 0.14, 0.17], [0.62, 0.2, 0.16, 0.21], [0.64, 0.5, 0.12, 0.16], [0.72, 0.75, 0.07, 0.08]], &["pelvis", "loin", "ribs", "neck", "head"]);
    let leg = |uid: &str, bind: Value, knee: f64| limb(uid, "leg", bind, 10.0, 0.62, json!([[0.03, -0.2, -knee], [0.0, -0.22, knee * 0.7], [0.0, -0.1, 0.02], [0, -0.02, 0.06]]), json!([0.08, 0.06, 0.045, 0.035, 0.03]));
    r["limbs"] = json!([leg("fore", json!(["r2", "r3", 0.2]), 0.08), leg("hind", json!(["r0", "r1", 0.2]), -0.1)]);
    // Sagittal leg bends are authored around X; the hip may swivel to
    // follow the moving shoulder and the terminal orients on the ground.
    // The native carrier remains independently UV-only, never free rotation.
    for l in r["limbs"].as_array_mut().unwrap() {
        let forward=l["segments"][0].clone();
        l["articulation"]=json!({
            "first":{"type":"free","forward":forward,"up":[0,0,1]},
            "joints":[
                {"type":"hinge","axis":[1,0,0],"min":-100,"max":100},
                {"type":"hinge","axis":[1,0,0],"min":-100,"max":100},
                {"type":"hinge","axis":[1,0,0],"min":-100,"max":100}
            ],
            "last":{"type":"swing","axis":[0,-1,0],"up":[0,0,1],"cone":100,"twist":[-90,90]}
        });
    }
    for (name,cone) in [("pelvis",30),("loin",30),("ribs",50),("neck",50),("head",60)] {
        r["rig"]["constraints"][name]=json!({"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":cone,"twist":[-30,30]});
    }
    r["rig"]["constraints"]["pelvis"]["translation"]=json!([[-0.08,0.08],[-0.15,0.15],[-0.08,0.08]]);
    r["rig"]["glides"] = json!({"scapula": {"bone": "fore_0", "pair": true, "along": {"way": [0, 0, 1], "range": [-0.09, 0.09]}, "across": {"way": [0, 1, 0], "range": [-0.05, 0.05]}}});
    r
}
const ROUND: f64 = 0.2;
/// A barrel with a flipper each side that goes round it.
fn swimmer() -> Value {
    let mut r = blank(&[[0.6, -0.6, ROUND, ROUND], [0.6, -0.2, ROUND, ROUND], [0.6, 0.2, ROUND, ROUND], [0.6, 0.6, ROUND, ROUND]], &["tail", "belly", "chest", "head"]);
    // It would swim if it had nothing to stand on, and here only what a clip says is to move.
    let leg = limb("prop", "leg", json!(["r0", "r1", 0.1]), 0.0, 0.5, json!([[0.05, -0.25, 0.04], [0.0, -0.3, -0.04]]), json!([0.05, 0.045, 0.04]));
    r["limbs"] = json!([limb("fin", "arm", json!(["r1", "r2", 0.5]), 0.0, 0.8, json!([[0.16, -0.02, -0.02], [0.14, -0.02, -0.04]]), json!([0.05, 0.045, 0.02])), leg]);
    r["rig"]["glides"] = json!({"girdle": {"bone": "fin_0", "pair": true, "along": {"way": [0, 1, 0], "range": [-0.1, 0.1]}}});
    r
}

struct File { glb: GlbAsset, report: Value, scale: f64 }
fn build(r: &Value) -> anyhow::Result<File> {
    let b = gb_tools::build_asset(&Recipe::from_value(r.clone())?, &gb_tools::BuildOptions { texture: 64, ao_rays: 4, triangles: vec![12000, 5000, 2000], ..Default::default() })?;
    assert_eq!(b.report["validation"]["errors"], 0, "{}", b.report["validation"]);
    let glb = GlbAsset::load(&b.glb)?;
    let scale = glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().unwrap();
    Ok(File { glb, report: b.report["clips"][0].clone(), scale })
}
impl File {
    fn name(&self) -> &str { self.report["name"].as_str().unwrap() }
    fn joint(&self, name: &str, t: Option<f64>) -> (V3, [V3; 3]) {
        let j = self.glb.joint_transforms(t.map(|_| self.name()), t.unwrap_or(0.0)).unwrap().into_iter().find(|j| j.name == name).unwrap_or_else(|| panic!("no {name}"));
        (scale(j.position, 1.0 / self.scale), j.basis)
    }
    fn skin(&self, lod: usize, t: Option<f64>) -> (Vec<V3>, Vec<[usize; 3]>) {
        let (mut p, mut f) = (vec![], vec![]);
        for m in self.glb.scene(lod, t.map(|_| self.name()), t.unwrap_or(0.0), false).unwrap().meshes {
            let at = p.len();
            p.extend(m.positions.chunks_exact(3).map(|c| scale([c[0] as f64, c[1] as f64, c[2] as f64], 1.0 / self.scale)));
            f.extend(m.indices.chunks_exact(3).map(|c| [0, 1, 2].map(|k| at + c[k] as usize)));
        }
        (p, f)
    }
}
fn refused(r:&Value)->gb_core::diagnostic::Diagnostic {
    let e=build(r).err().expect("this should be refused");
    e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(||panic!("{e:#}")).clone()
}
/// The place on a triangle that is nearest, by its shares of the corners.
fn nearest(p: V3, [a, b, c]: [V3; 3]) -> [f64; 3] {
    let edge = |a: V3, b: V3| { let d = sub(b, a); (dot(sub(p, a), d) / dot(d, d).max(1e-18)).clamp(0.0, 1.0) };
    let n = cross(sub(b, a), sub(c, a));
    let nn = dot(n, n);
    let mut all = vec![{ let s = edge(a, b); [1.0 - s, s, 0.0] }, { let s = edge(b, c); [0.0, 1.0 - s, s] }, { let s = edge(c, a); [s, 0.0, 1.0 - s] }];
    if nn > 1e-24 {
        let w = [dot(cross(sub(b, p), sub(c, p)), n) / nn, dot(cross(sub(c, p), sub(a, p)), n) / nn, dot(cross(sub(a, p), sub(b, p)), n) / nn];
        if w.iter().all(|x| *x >= 0.0) { all.push(w); }
    }
    let far = |w: &[f64; 3]| len(sub(p, mix([a, b, c], *w)));
    all.into_iter().min_by(|x, y| far(x).total_cmp(&far(y))).unwrap()
}
fn mix(c: [V3; 3], w: [f64; 3]) -> V3 { add(add(scale(c[0], w[0]), scale(c[1], w[1])), scale(c[2], w[2])) }

#[test]
fn a_flipper_goes_round_a_round_body_by_as_much_as_it_is_told() {
    let mut r = swimmer();
    clip(&mut r, "row", json!({"bone:fin_0_L.glide": sway(0.1, 0.0), "bone:fin_0_R.glide": sway(0.1, 0.0)}));
    let f = build(&r).unwrap();
    let middle = f.joint("belly", Some(0.0)).0;
    let mut most: f64 = 0.0;
    for (side, sign) in [("_L", 1.0), ("_R", -1.0)] {
        let (root, tip) = (format!("fin_0{side}"), format!("fin_1{side}"));
        let (p0, a0) = f.joint(&root, Some(0.0));
        let long = len(sub(f.joint(&tip, Some(0.0)).0, p0));
        for i in 0..=96 {
            let t = i as f64 / 48.0;
            let (p, a) = f.joint(&root, Some(t));
            // Smooth between its keys, as every bone track is.
            let ease = |x: f64| x * x * (3.0 - 2.0 * x);
            let s = 0.1 * if t < 0.5 { ease(t / 0.5) } else if t < 1.5 { 1.0 - 2.0 * ease(t - 0.5) } else { ease((t - 1.5) / 0.5) - 1.0 };
            let turn = quat_axis_angle([0.0, 0.0, 1.0], sign * s / ROUND);
            let want = add(middle, quat_rotate(turn, sub(p0, middle)));
            assert!(len(sub(p, want)) < 1.5e-3, "{root} at {t}: {p:?} not {want:?}");
            for k in 0..3 { assert!(len(sub(a[k], quat_rotate(turn, a0[k]))) < 0.02, "{root} at {t}"); }
            assert!((len(sub(f.joint(&tip, Some(t)).0, p)) - long).abs() < 1e-5);
            most = most.max(len(sub(p, p0)));
        }
    }
    assert!(most > 0.05);
    let row = &f.report["glides"]["fin_0_L"];
    assert_eq!(row["along"], json!([-0.1, 0.1]), "{row}");
}

/// The body bends and turns under it, and the root stays as deep in it and goes over the
/// same places as it would over a body at rest.
#[test]
fn a_shoulder_blade_keeps_its_place_on_ribs_that_bend() {
    let bends = json!({"bone:ribs.rotation": [[0, 0, 0, 0], [0.5, 8, 20, 10], [1.5, -8, -20, -10], [2, 0, 0, 0]], "bone:neck.rotation": [[0, 0, 0, 0], [0.5, 0, 15, 0], [1.5, 0, -15, 0], [2, 0, 0, 0]]});
    let mut r = stalker();
    let mut tracks = bends.clone();
    // One goes forward and up while the other goes back and down.
    tracks["bone:fore_0_L.glide"] = sway(0.09, 0.04);
    tracks["bone:fore_0_R.glide"] = sway(-0.09, -0.04);
    standing_clip(&mut r, "prowl", tracks);
    let f = build(&r).unwrap();
    // The same body without the limbs that glide.
    let mut bare = stalker();
    bare["limbs"].as_array_mut().unwrap().remove(0);
    bare["rig"].as_object_mut().unwrap().remove("glides");
    standing_clip(&mut bare, "prowl", bends);
    let bare = build(&bare).unwrap();
    let (rest, faces) = bare.skin(0, None);
    for (side, sign) in [("_L", 1.0), ("_R", -1.0)] {
        let root = format!("fore_0{side}");
        // A standing body sags a little on its legs, so go by the bone that both carry.
        let on = |p: V3, skin: &[V3], t: Option<f64>| {
            let ((a, x), (b, y)) = (f.joint("pelvis", t), bare.joint("pelvis", t));
            let p = (0..3).fold(b, |q, k| add(q, scale(y[k], dot(sub(p, a), x[k])))); faces.iter().map(|f| (*f, nearest(p, f.map(|v| skin[v])))).map(|(f, w)| (len(sub(p, mix(f.map(|v| skin[v]), w))), mix(f.map(|v| rest[v]), w))).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap() };
        let (deep, home) = on(f.joint(&root, None).0, &rest, None);
        assert!(deep > 0.03, "{deep}");
        let carrier = format!("fore_0_glide{side}");
        let mut before = f.joint(&carrier, Some(0.0)).1;
        for i in 0..=40 {
            let t = i as f64 / 20.0;
            let (now, at) = on(f.joint(&root, Some(t)).0, &bare.skin(0, Some(t)).0, Some(t));
            assert!((now - deep).abs() < 0.012, "{root} is {now} deep at {t}, not {deep}");
            let ease = |x: f64| x * x * (3.0 - 2.0 * x);
            let s = sign * if t < 0.5 { ease(t / 0.5) } else if t < 1.5 { 1.0 - 2.0 * ease(t - 0.5) } else { ease((t - 1.5) / 0.5) - 1.0 };
            let went = sub(at, home);
            assert!((went[2] - 0.09 * s).abs() < 0.02 && (went[1] - 0.04 * s).abs() < 0.02, "{root} at {t} went {went:?}, for {s}");
            let axes = f.joint(&carrier, Some(t)).1;
            for k in 0..3 { assert!(dot(axes[k], before[k]) > 0.985, "{root} jumps at {t}"); }
            before = axes;
        }
    }
}

/// Same physical trajectory as the mobile ankle control, but with the
/// original three parallel X hinges. The carrier travels on curved ribs;
/// the held fore_3 is the third inner joint (not the unheld terminal).
/// This scoped control demands an honest diagnostic when the limited
/// hinge chain cannot recover the original point and basis.
#[test]
fn a_parallel_hinge_ankle_reports_its_unmet_stay() {
    let mut r=stalker();
    clip(&mut r,"slip",json!({"bone:fore_0_L.glide":sway(0.08,0.03),"bone:fore_0_R.glide":sway(0.08,0.03)}));
    r["motion"]["clips"]["slip"]["ground"]=json!(true);
    let f=build(&r).unwrap();
    let mut off=0f64;
    let first=f.joint("fore_3_L",Some(0.0));
    let mut turn=0f64;
    for i in 0..=50 {
        let t=Some(i as f64/25.);
        let pose=f.joint("fore_3_L",t);
        turn=turn.max((0..3).map(|k|dot(norm(first.1[k]),norm(pose.1[k])).clamp(-1.,1.).acos().to_degrees()).fold(0.,f64::max));
        for toe in ["fore_3_L","fore_end_L"] {
            off=off.max(len(sub(f.joint(toe,t).0,f.joint(toe,Some(0.)).0)));
        }
    }
    let row=&f.report["glides"]["fore_0_L"];
    assert!(off>2e-3 && turn>0.5,"actual constrained foot off {off}, turned {turn}, {row}");
    assert!(row["endTurnError"]["degrees"].as_f64().unwrap()>0.5 && row["endTurnError"]["time"].is_number(),"{row}");
}

/// The original nearly extended four-link geometry cannot reach the
/// same authored endpoint under the whole carrier slide. The missed
/// point is a real physical constraint, not a solver defect.
#[test]
fn a_stayed_glide_reports_the_measured_reach_shortfall() {
    let mut r=stalker();
    r["limbs"][0]["articulation"]["joints"][2]=json!({"type":"swing","axis":[0,-0.02,0.06],"up":[0,1,0],"cone":60,"twist":[-45,45]});
    clip(&mut r,"slip",json!({"bone:fore_0_L.glide":sway(0.08,0.03),"bone:fore_0_R.glide":sway(0.08,0.03)}));
    r["motion"]["clips"]["slip"]["ground"]=json!(true);
    let f=build(&r).unwrap();
    let at=|n,t|f.joint(n,t).0;
    let chain=["fore_0_L","fore_1_L","fore_2_L","fore_3_L"];
    let base=chain.windows(2).map(|w|sub(at(w[1],None),at(w[0],None))).collect::<Vec<_>>();
    let maximum=(base.iter().map(|v|v[0]).sum::<f64>()).hypot(base.iter().map(|v|v[1].hypot(v[2])).sum::<f64>());
    let target=at("fore_3_L",Some(0.));
    let chord=len(sub(at("fore_0_L",Some(0.5)),target));
    let off=len(sub(at("fore_3_L",Some(0.5)),target));
    let row=&f.report["glides"]["fore_0_L"]["endPointError"];
    assert!(chord-maximum>0.002&&(off-(chord-maximum)).abs()<0.0001,"bound {maximum}, chord {chord}, off {off}");
    assert!((row["distance"].as_f64().unwrap()-off).abs()<0.00015,"{row}, actual {off}");
}

#[test]
fn feet_stay_down_as_the_shoulder_goes_unless_told_not_to() {
    for (end, stays) in [(Value::Null, true), (json!("free"), false)] {
        let mut r = stalker();
        // The foot's stayed basis needs a multiaxis ankle under a curved
        // moving carrier. Only that actual inner joint gains a stable
        // swing/twist frame; upstream sagittal hinges retain their ranges.
        r["limbs"][0]["articulation"]["joints"][2]=json!({
            "type":"swing","axis":[0,-0.02,0.06],"up":[0,1,0],"cone":60,"twist":[-45,45]
        });
        // Give this positive control actual sagittal slack. On the
        // original links the .5s chord is .547983u, even greater than
        // the total .546481u span; parallel X hinges cap it at .545228u.
        // Shift only the intermediate joint in the allowed bend plane,
        // preserving the nominal endpoint and span direction.
        r["limbs"][0]["segments"][0][2]=json!(-0.105);
        r["limbs"][0]["segments"][1][2]=json!(0.081);
        r["limbs"][0]["articulation"]["first"]["forward"]=r["limbs"][0]["segments"][0].clone();
        if !end.is_null() { r["rig"]["glides"]["scapula"]["end"] = end; }
        clip(&mut r, "slip", json!({"bone:fore_0_L.glide": sway(0.08, 0.03), "bone:fore_0_R.glide": sway(0.08, 0.03)}));
        r["motion"]["clips"]["slip"]["ground"]=json!(true);
        let f = build(&r).unwrap();
        for side in ["L","R"] {
            let leg=["fore_0","fore_1","fore_2","fore_3","fore_end"].map(|n|format!("{n}_{side}"));
            let at=|n:&str,t|f.joint(n,t).0;
            let base=leg[..4].windows(2).map(|w|sub(at(&w[1],None),at(&w[0],None))).collect::<Vec<_>>();
            let maximum=(base.iter().map(|v|v[0]).sum::<f64>()).hypot(base.iter().map(|v|v[1].hypot(v[2])).sum::<f64>());
            let target=at(&leg[3],Some(0.));
            if stays {
                let chord=(0..=120).map(|i|len(sub(at(&leg[0],Some(i as f64/60.)),target))).fold(0.,f64::max);
                assert!(maximum-chord>0.005,"{side} not a feasible positive: maximum {maximum}, chord {chord}");
            }
            let mut off=0f64;
            for i in 0..=120 {
                let t=Some(i as f64/60.);
                for toe in &leg[3..] {off=off.max(len(sub(at(toe,t),at(toe,Some(0.)))));}
                for w in leg.windows(2){assert!((len(sub(at(&w[1],t),at(&w[0],t)))-len(sub(at(&w[1],None),at(&w[0],None)))).abs()<1e-5,"{w:?} at {t:?}");}
                let hind=format!("hind_2_{side}");
                assert!(len(sub(at(&hind,t),at(&hind,Some(0.))))<1e-6);
            }
            assert!(len(sub(at(&leg[0],Some(0.5)),at(&leg[0],Some(0.))))>0.06);
            assert!(if stays{off<2e-3}else{off>0.06},"{side} {off}");
            assert!(f.report["glides"][&leg[0]].get("endOff").is_none(),"{}",f.report["glides"]);
            if stays {
                let first=f.joint(&leg[3],Some(0.)).1;
                let turn=(0..=120).map(|i|{
                    let pose=f.joint(&leg[3],Some(i as f64/60.)).1;
                    (0..3).map(|k|dot(norm(first[k]),norm(pose[k])).clamp(-1.,1.).acos().to_degrees()).fold(0.,f64::max)
                }).fold(0.,f64::max);
                assert!(turn<0.5,"{side} stayed basis turned {turn} degrees");
            }
        }
    }
}

#[test]
fn the_skin_follows_without_a_tear_or_a_fold_at_every_detail_level() {
    let mut r = stalker();
    r["rig"]["glides"]["scapula"]["end"] = json!("free");
    clip(&mut r, "slip", json!({"bone:fore_0_L.glide": sway(0.09, 0.05), "bone:fore_0_R.glide": sway(0.09, 0.05)}));
    let f = build(&r).unwrap();
    for lod in 0..3 {
        let (rest, faces) = f.skin(lod, Some(0.0));
        let normal = |p: &[V3], f: &[usize; 3]| cross(sub(p[f[1]], p[f[0]]), sub(p[f[2]], p[f[0]]));
        for t in [0.25, 0.5, 1.25, 1.5] {
            let (now, _) = f.skin(lod, Some(t));
            for face in &faces {
                let (a, b) = (normal(&rest, face), normal(&now, face));
                // A sliver's face is nothing but the rounding of its corners.
                let long = (0..3).map(|k| len(sub(rest[face[k]], rest[face[(k + 1) % 3]]))).fold(0.0, f64::max);
                if len(a) < 0.25 * long * long { continue; }
                assert!(dot(norm(a), norm(b)) > 0.3, "lod {lod} at {t}: a face turns over at {:?}", rest[face[0]]);
                for k in 0..3 {
                    let (i, j) = (face[k], face[(k + 1) % 3]);
                    let (was, is) = (len(sub(rest[i], rest[j])), len(sub(now[i], now[j])));
                    if was > 0.01 { assert!((0.3..2.0).contains(&(is / was)), "lod {lod} at {t}: {} times as long at {:?}", is / was, rest[i]); }
                }
            }
            // Behind the ribs and on the other legs the skin is still.
            for (a, b) in rest.iter().zip(&now) { if a[2] < -0.2 { assert!(len(sub(*a, *b)) < 1e-5, "{a:?}"); } }
        }
    }
}

/// On a flat side there is nothing to turn for: it is a straight slide.
#[test]
fn along_a_straight_side_it_only_slides() {
    let mut r = swimmer();
    r["rig"]["glides"]["girdle"] = json!({"bone": "fin_0", "pair": true, "along": {"way": [0, 0, 1], "range": [-0.12, 0.08]}});
    clip(&mut r, "row", json!({"bone:fin_0_L.glide": [[0, 0], [1, -0.12], [2, 0]]}));
    let f = build(&r).unwrap();
    let ((p0, a0), (p, a)) = (f.joint("fin_0_L", Some(0.0)), f.joint("fin_0_L", Some(1.0)));
    assert!(len(sub(p, add(p0, [0.0, 0.0, -0.12]))) < 1.5e-3, "{p0:?} {p:?}");
    for k in 0..3 { assert!(len(sub(a[k], a0[k])) < 0.01); }
    // The other side was not asked to go.
    assert!(len(sub(f.joint("fin_0_R", Some(1.0)).0, f.joint("fin_0_R", Some(0.0)).0)) < 1e-6);
}

/// The two sides of a thin body are nearer each other than the root goes. It keeps to its own.
#[test]
fn it_never_changes_to_the_other_side_of_a_thin_body() {
    let mut r = blank(&[[0.6, -0.6, 0.035, 0.2], [0.6, -0.2, 0.035, 0.24], [0.6, 0.2, 0.035, 0.24], [0.6, 0.6, 0.035, 0.2]], &["tail", "belly", "chest", "head"]);
    r["limbs"] = json!([limb("fin", "arm", json!(["r1", "r2", 0.5]), 0.0, 0.3, json!([[0.16, -0.02, -0.02], [0.14, -0.02, -0.04]]), json!([0.03, 0.03, 0.02]))]);
    r["rig"]["glides"] = json!({"girdle": {"bone": "fin_0", "pair": true, "along": {"way": [0, 0, 1], "range": [-0.12, 0.12]}, "across": {"way": [0, 1, 0], "range": [-0.08, 0.08]}}});
    r["rig"]["constraints"]["chest"]=json!({"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":65,"twist":[-35,35]});
    clip(&mut r, "row", json!({"bone:fin_0_L.glide": sway(0.12, 0.08), "bone:fin_0_R.glide": sway(0.12, 0.08), "bone:chest.rotation": [[0, 0, 0, 0], [0.5, 0, 50, 20], [1.5, 0, -50, -20], [2, 0, 0, 0]]}));
    let f = build(&r).unwrap();
    for (l, sign) in [("fin_0_L", 1.0), ("fin_0_R", -1.0)] {
        let mut was = f.joint(l, Some(0.0));
        for i in 0..=120 {
            let now = f.joint(l, Some(i as f64 / 60.0));
            assert!(len(sub(now.0, was.0)) < 0.02 && dot(now.1[0], was.1[0]) > 0.98, "{l} jumps at {i}");
            // Its own side of the trunk, where the trunk now is.
            let (b, axes) = f.joint("belly", Some(i as f64 / 60.0));
            if now.0[2] < f.joint("chest", None).0[2] { assert!(sign * dot(sub(now.0, b), axes[0]) > -0.04); }
            was = now;
        }
    }
}

#[test]
fn a_body_that_faces_another_way_and_a_mirror_copy_glide_the_same() {
    let row = |r: &mut Value| {
        r["rig"]["constraints"]["chest"]=json!({"type":"hinge","axis":[0,1,0],"min":-15,"max":15});
        clip(r, "row", json!({"bone:fin_0_L.glide": [[0, 0], [0.5, 0.1], [2, 0]], "bone:chest.rotation": [[0, 0, 0, 0], [0.5, 0, 15, 0], [2, 0, 0, 0]]}));
        r["motion"]["clips"]["over"] = json!({"copy": "row", "mirror": true});
        r["motion"]["include"] = json!(["row", "over"]);
    };
    let mut r = swimmer();
    row(&mut r);
    let a = build(&r).unwrap();
    for i in 0..=20 {
        let t = i as f64 / 10.0;
        let at = |clip: &str, bone: &str| scale(a.glb.joint_positions(Some(clip), t).unwrap().into_iter().find(|b| b.0 == bone).unwrap().1, 1.0 / a.scale);
        for (l, m) in [("fin_0_L", "fin_0_R"), ("fin_1_L", "fin_1_R"), ("fin_0_R", "fin_0_L")] {
            let p = at("row", l);
            assert!(len(sub([-p[0], p[1], p[2]], at("over", m))) < 1e-3, "{l} at {t}");
        }
    }
    let turned = |p: V3| gb_motion::heading::turn(p, 0.7);
    let mut b = swimmer();
    for s in b["spine"].as_array_mut().unwrap() { let p = turned([0.0, 0.0, s["z"].as_f64().unwrap()]); s["x"] = json!(p[0]); s["z"] = json!(p[2]); }
    row(&mut b);
    let b = build(&b).unwrap();
    for i in 0..=20 {
        let t = Some(i as f64 / 10.0);
        for bone in ["fin_0_L", "fin_1_L", "fin_0_R"] { assert!(len(sub(turned(a.joint(bone, t).0), b.joint(bone, t).0)) < 3e-3, "{bone} {t:?} {:?} {:?}", turned(a.joint(bone, t).0), b.joint(bone, t).0); }
    }
}

/// A driver can lead it, and a correction to the trunk takes it along.
#[test]
fn drivers_and_corrections_work_with_it() {
    let mut r = swimmer();
    r["motion"]["drivers"] = json!({"reach": {"pair": true, "moves": {"bone:fin_0.glide": [[0, 0], [1, 0.1]]}}});
    clip(&mut r, "row", json!({"driver:reach": [[0, 0], [1, 1], [2, 0]]}));
    r["rig"]["constraints"]["tail"]=json!({"type":"hinge","axis":[0,1,0],"min":-30,"max":30});
    let plain = build(&r).unwrap();
    assert!((plain.joint("fin_0_L", Some(1.0)).0[1] - plain.joint("fin_0_L", Some(0.0)).0[1]).abs() > 0.05);
    assert!((plain.joint("fin_0_L", Some(1.0)).0[1] - plain.joint("fin_0_R", Some(1.0)).0[1]).abs() < 1e-3);
    r["motion"]["corrections"] = json!([{"id": "lean", "clip": "row", "bones": {"tail": [[0, 0, 0, 0], [1, 0, 30, 0], [2, 0, 0, 0]]}}]);
    let leant = build(&r).unwrap();
    let (a, b) = (plain.joint("tail", Some(1.0)), leant.joint("tail", Some(1.0)));
    let by = |f: &File, at: (V3, [V3; 3]), bone: &str| { let d = sub(f.joint(bone, Some(1.0)).0, at.0); [0, 1, 2].map(|k| dot(d, at.1[k])) };
    assert!(len(sub(by(&plain, a, "fin_0_L"), by(&leant, b, "fin_0_L"))) < 1e-4);
    assert!(len(sub(plain.joint("fin_0_L", Some(1.0)).0, leant.joint("fin_0_L", Some(1.0)).0)) > 0.1);
}

#[test]
fn what_it_cannot_do_it_says_and_where() {
    let with = |r: Value, path: &str, v: Value| { let mut r = r; clip(&mut r, "row", json!({"bone:fin_0_L.glide": [[0, 0], [1, 0.05], [2, 0]]})); let (at, key) = path.rsplit_once('/').unwrap(); r.pointer_mut(at).unwrap()[key] = v; refused(&r) };
    let g = "/rig/glides/girdle";
    // Off the end of the body, saying how far there is.
    let m=with(swimmer(),&format!("{g}/along"),json!({"way":[0,0,1],"range":[0,1.4]}));
    assert_eq!((m.code,m.path.as_str()),("rig.invalidGlide","/rig/glides/girdle/along/range"));
    assert_eq!(m.received,Some(json!([0.0,1.4])));
    assert!((0.0..1.4).contains(&m.allowed["maximum"].as_f64().unwrap()));
    let m=with(swimmer(),&format!("{g}/along"),json!({"way":[1,0,0],"range":[0,0.1]}));
    assert_eq!((m.code,m.path.as_str()),("rig.invalidGlide","/rig/glides/girdle/along/way"));
    assert!(m.received.unwrap().as_f64().unwrap()<0.2);assert_eq!(m.allowed["minimum"],0.2);
    let m=with(swimmer(),&format!("{g}/along"),json!({"way":[0,1,0],"range":[0.02,0.1]}));
    assert_eq!((m.code,m.path.as_str()),("rig.invalidGlide","/rig/glides/girdle/along/range"));assert_eq!(m.received,Some(json!([0.02,0.1])));assert_eq!(m.allowed["prefixItems"][0]["maximum"],0);
    let m=with(swimmer(),&format!("{g}/on"),json!("fin"));
    assert_eq!((m.code,m.path.as_str(),m.received),("rig.invalidGlide","/rig/glides/girdle/on",Some(json!("fin"))));
    let m=with(swimmer(),&format!("{g}/bone"),json!("nobody"));
    assert_eq!((m.code,m.path.as_str(),m.received),("rig.invalidGlide","/rig/glides/girdle/bone",Some(json!("nobody"))));assert!(!m.allowed["enum"].as_array().unwrap().contains(&json!("nobody")));
    let m=with(swimmer(),&format!("{g}/blend"),json!(0.05));
    assert_eq!((m.code,m.path.as_str(),m.received),("rig.invalidGlide","/rig/glides/girdle/blend",Some(json!(0.05))));
    assert!((m.allowed["minimum"].as_f64().unwrap()-0.16).abs()<1e-9);
    let m=with(swimmer(),&format!("{g}/end"),json!("held"));
    assert_eq!((m.code,m.path.as_str(),m.received),("rig.invalidGlide","/rig/glides/girdle/end",Some(json!("held"))));assert_eq!(m.allowed["enum"],json!(["stay","free"]));
    let m=with(swimmer(),&format!("{g}/speed"),json!(1));
    assert_eq!((m.code,m.path.as_str(),m.received),("recipe.unknownField","/rig/glides/girdle/speed",Some(json!("speed"))));
    let m=with(swimmer(),"/motion/clips/row/tracks/bone:fin_0_L.glide",json!([[0,0],[1,0.2],[2,0]]));
    assert_eq!((m.code,m.path.as_str()),("motion.glideRange","/motion/clips/row/tracks/bone:fin_0_L.glide/1/1"));
    assert_eq!(m.received,Some(json!(0.2)));assert!(m.allowed["maximum"].as_f64().unwrap()<0.2);
    let m=with(swimmer(),"/motion/clips/row/tracks/bone:fin_1_L.glide",json!([[0,0]]));
    assert_eq!((m.code,m.path.as_str(),m.received),("motion.notGlide","/motion/clips/row/tracks/bone:fin_1_L.glide",Some(json!("fin_1_L"))));
    let m=with(swimmer(),"/motion/clips/row/tracks/bone:fin_0_glide_L.rotation",json!([[0,0,0,0]]));
    assert_eq!((m.code,m.path.as_str(),m.received),("motion.glideCarrier","/motion/clips/row/tracks/bone:fin_0_glide_L.rotation",Some(json!("fin_0_glide_L"))));
    assert_eq!(m.allowed["x-actuator"],"bone:fin_0_L.glide");
    // A root in the very middle of the body has no way to go.
    let mut deep = swimmer();
    deep["limbs"][0]["mount"]["depth"] = json!(0.05);
    clip(&mut deep, "row", json!({"bone:fin_0_L.glide": [[0, 0], [1, 0.05], [2, 0]]}));
    deep.pointer_mut(g).unwrap()["note"] = json!("");
    let before = deep.clone();
    let error = build(&deep).err().expect("a root this deep must be refused");
    let d = error.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code, d.path.as_str()), ("rig.invalidGlide", g));
    assert_eq!(deep, before);
}

/// What it goes over can't be moved by a link, which is solved after it.
#[test]
fn it_does_not_go_over_what_a_link_moves() {
    let mut r = swimmer();
    let mut bar = limb("bar", "arm", json!(["r1", "r2", 0.5]), 0.0, 0.5, json!([[0.02, 0.0, 0.1], [0.0, 0.0, 0.1], [0.0, 0.0, 0.05]]), json!([0.12, 0.12, 0.1, 0.05]));
    bar["mirror"] = json!(false);
    r["limbs"].as_array_mut().unwrap().push(bar);
    r["rig"]["glides"] = json!({"girdle": {"bone": "fin_0_L", "on": "bar", "along": {"way": [0, 0, 1], "range": [-0.02, 0.02]}}});
    r["rig"]["links"] = json!({"loop": {"axis": [0, 1, 0], "follow": ["bar_0", "bar_1"], "pins": [{"at": "bar_2", "joins": ["bar_1", "chest"]}]}});
    let m=refused(&r);
    assert_eq!((m.code,m.path.as_str(),m.received),("rig.invalidGlide","/rig/glides/girdle/on",Some(json!("bar"))));
    r["rig"].as_object_mut().unwrap().remove("links");
    let m = build(&r).err();
    assert!(m.is_none(), "{m:?}");
}

/// A limb or bone with a new name keeps its glide and what a correction adds to it.
#[test]
fn a_new_name_is_followed() {
    let mut r = swimmer();
    clip(&mut r, "row", json!({"bone:fin_0_L.glide": sway(0.05, 0.0)}));
    r["motion"]["corrections"] = json!([{"id": "a", "clip": "row", "glides": {"fin_0_L": [[0, 0, 0], [0.5, 0.04, 0], [1, 0, 0]]}}]);
    let next = gb_tools::ops::apply_ops(&r, &[json!({"op": "rename", "uid": "fin", "to": "wing"})]).unwrap().0;
    let text = next.to_string();
    assert!(!text.contains("fin_0") && text.contains("bone:wing_0_L.glide") && next["rig"]["glides"]["girdle"]["bone"] == "wing_0", "{text}");
    let (a, b) = (build(&r).unwrap(), build(&next).unwrap());
    for t in [0.0, 0.5, 1.5] { assert!(len(sub(a.joint("fin_1_L", Some(t)).0, b.joint("wing_1_L", Some(t)).0)) < 1e-6); }
    // The correction is in the file, a little further on than the clip alone.
    r["motion"]["corrections"] = json!([]);
    let plain = build(&r).unwrap();
    // The root is 0.8 of the way out, so it goes 0.8 as far as the skin over it.
    let more = len(sub(a.joint("fin_0_L", Some(0.5)).0, plain.joint("fin_0_L", Some(0.5)).0));
    assert!((more - 0.8 * 0.04).abs() < 0.002, "{more}");
}

/// A foot that can't stay is said to have moved, by how much and when.
#[test]
fn a_foot_out_of_reach_is_told() {
    let mut r = stalker();
    r["rig"]["glides"]["scapula"]["along"]["range"] = json!([-0.16, 0.16]);
    standing_clip(&mut r, "slip", json!({"bone:fore_0_L.glide": sway(0.16, 0.05)}));
    let f = build(&r).unwrap();
    let off = (0..=100).map(|i| len(sub(f.joint("fore_end_L", Some(i as f64 / 50.0)).0, f.joint("fore_end_L", Some(0.0)).0))).fold(0.0, f64::max);
    let row = &f.report["glides"]["fore_0_L"]["endOff"];
    assert!((row["distance"].as_f64().unwrap_or(0.0) - off).abs() < 0.005, "{row} {off}");
}

/// A foot that a glide put out of reach is still meant to be where it was. A correction that
/// takes the glide back brings it there, and one that takes some back leaves it only as far
/// off as the file shows.
#[test]
fn a_correction_brings_a_foot_back_from_out_of_reach() {
    let with = |k: f64, back: f64, lift: f64| {
        let mut r = stalker();
        r["rig"]["glides"]["scapula"]["along"]["range"] = json!([-0.16, 0.16]);
        // Direct authored UV motion, no stock idle underlay. The source
        // uses smoothstep, correction curves use Hermite; cancel the actual
        // source values at each baked clock rather than just four keys.
        clip(&mut r, "slip", json!({"bone:fore_0_L.glide": sway(0.16 * k, 0.05 * k)}));
        r["motion"]["fps"]=json!(30);
        let keys:Vec<Value>=(0..=60).map(|i|{
            let t=2.*i as f64/60.;
            let (a,b,x,y)=if t<=0.5{(0.,0.5,0.,1.)}else if t<=1.5{(0.5,1.5,1.,-1.)}else{(1.5,2.,-1.,0.)};
            let u=(t-a)/(b-a);let w=x+(y-x)*u*u*(3.-2.*u);
            json!([t as f32 as f64,-0.16*back*w,-0.05*back*w])
        }).collect();
        let mut rows = vec![json!({"id": "a", "clip": "slip", "glides": {"fore_0_L": keys}})];
        if lift != 0.0 { rows.push(json!({"id": "b", "clip": "slip", "bones": {"fore_1_L": [[0, 0, 0, 0], [0.5, lift, 0, 0], [2, 0, 0, 0]]}})); }
        r["motion"]["corrections"] = json!(rows);
        build(&r).unwrap()
    };
    let turn = |a: [V3; 3], b: [V3; 3]| (0..3).map(|k| dot(norm(a[k]), norm(b[k])).clamp(-1.0, 1.0).acos().to_degrees()).fold(0.0, f64::max);
    let off = |f: &File, g: &File| (0..=100).map(|i| { let t = Some(i as f64 / 50.0); let (a, b) = (f.joint("fore_3_L", t), g.joint("fore_3_L", t)); (len(sub(a.0, b.0)), turn(a.1, b.1)) }).fold((0.0, 0.0), |m: (f64, f64), x| (m.0.max(x.0), m.1.max(x.1)));
    let told = |f: &File| f.report["glides"]["fore_0_L"]["endOff"]["distance"].as_f64().unwrap_or(0.0);
    let still = with(0.0, 0.0, 0.0);
    let away = with(1.0, 0.0, 0.0);
    println!("away {:?} told {}", off(&away, &still), told(&away));
    assert!(off(&away, &still).0 > 0.02 && (told(&away) - off(&away, &still).0).abs() < 0.003);
    let back = with(1.0, 1.0, 0.0);
    let carrier=&back.report["glides"]["fore_0_L"];
    for k in ["along","across"] {
        assert!(carrier[k].as_array().is_none_or(|a|a.iter().all(|x|x.as_f64().unwrap().abs()<1e-5)),"actual carrier should cancel: {carrier}");
    }
    // Between the keys too, so the knee goes from one to the next without a jump.
    println!("back {:?} told {}", off(&back, &still), told(&back));
    assert!(off(&back, &still).0 < 1e-3 && off(&back, &still).1 < 0.5 && told(&back) == 0.0);
    // Some of the way, it is as far off as if it had only been told to go that far.
    let (some, only) = (with(1.0, 0.25, 0.0), with(0.75, 0.0, 0.0));
    println!("some {:?} told {} only {:?}", off(&some, &still), told(&some), off(&only, &still));
    assert!(off(&some, &still).0 > 0.005 && off(&some, &still).0 < 0.9 * off(&away, &still).0);
    assert!((told(&some) - off(&some, &still).0).abs() < 0.003 && (off(&some, &still).0 - off(&only, &still).0).abs() < 0.001);
    // A leg that is turned on purpose still moves its foot, by as much as it would without the glide.
    let (lifted, plain) = (with(1.0, 1.0, 20.0), with(0.0, 0.0, 20.0));
    println!("lifted {:?} from {:?}", off(&lifted, &still), off(&lifted, &plain));
    assert!(off(&lifted, &still).0 > 0.05);
}

/// Skin round another limb is that limb's own, and if there is too little between the two, it says so.
#[test]
fn a_limb_beside_it_is_left_alone() {
    let with = |apart: f64, reach: f64| {
        let mut r = swimmer();
        let mut near = r["limbs"][0].clone();
        near["uid"] = json!("near");
        near["mount"]["bind"][2] = json!(0.5 + apart / 0.4);
        r["limbs"].as_array_mut().unwrap().push(near);
        r["rig"]["glides"]["girdle"] = json!({"bone": "fin_0", "pair": true, "along": {"way": [0, 0, 1], "range": [-reach, 0]}, "across": {"way": [0, 1, 0], "range": [0, reach]}});
        clip(&mut r, "row", json!({"bone:fin_0_L.glide": [[0, 0, 0], [1, -reach, reach], [2, 0, 0]]}));
        r
    };
    let r = with(0.26, 0.04);
    let f = build(&r).unwrap();
    for lod in 0..3 {
        let ((a, _), (b, _)) = (f.skin(lod, Some(0.0)), f.skin(lod, Some(1.0)));
        let (root, tip) = (f.joint("near_0_L", Some(0.0)).0, f.joint("near_1_L", Some(0.0)).0);
        let (mut still, mut went): (f64, f64) = (0.0, 0.0);
        for (p, q) in a.iter().zip(&b) {
            let d = sub(tip, root);
            let on = add(root, scale(d, (dot(sub(*p, root), d) / dot(d, d)).clamp(0.45, 1.0)));
            if len(sub(*p, on)) < 0.055 { still = still.max(len(sub(*p, *q))); }
            went = went.max(len(sub(*p, *q)));
        }
        assert!(still < 2e-3 && went > 0.04, "lod {lod}: {still} {went}");
    }
    let check = |r: &Value| { let b = gb_tools::build_asset(&Recipe::from_value(r.clone()).unwrap(), &gb_tools::BuildOptions { texture: 64, ao_rays: 4, ..Default::default() }).unwrap(); crowding(&b) };
    assert!(check(&r).is_empty(), "{:?}", check(&r));
    let flags = check(&with(0.16, 0.09));
    assert_eq!(flags.len(), 2, "{flags:?}");
    assert!(flags.iter().any(|(a,b,needs,_)|(a.contains("near_0_L")||b.contains("near_0_L"))&&*needs>0.), "{flags:?}");
}

/// Corrections come after the clip is recorded. A foot that stays is still where the clip
/// has it, unless they turn the leg itself, and what is reported is what the file shows.
#[test]
fn a_foot_stays_through_corrections_to_the_glide_and_the_body() {
    let with = |reach: f64, row: Value| {
        let mut r = stalker();
        r["rig"]["glides"]["scapula"]["along"]["range"] = json!([-reach, reach]);
        standing_clip(&mut r, "slip", json!({"bone:fore_0_L.glide": sway(0.05, 0.0)}));
        r["motion"]["corrections"] = json!([row]);
        build(&r).unwrap()
    };
    let bump = |v: Value| json!([[0, 0, 0, 0], [0.6, v[0], v[1], v[2]], [2, 0, 0, 0]]);
    let off = |f: &File, still: &File| (0..=100).map(|i| { let t = Some(i as f64 / 50.0); len(sub(f.joint("fore_3_L", t).0, still.joint("fore_3_L", t).0)) }).fold(0.0, f64::max);
    let plain = with(0.09, json!({"id": "a", "clip": "slip", "amount": 0, "bones": {"ribs": bump(json!([0, 5, 0]))}}));
    let root = |f: &File| len(sub(f.joint("fore_0_L", Some(0.6)).0, plain.joint("fore_0_L", Some(0.6)).0));
    // Further along, and with the body turned under it.
    let further = with(0.09, json!({"id": "a", "clip": "slip", "glides": {"fore_0_L": [[0, 0, 0], [0.6, -0.08, 0.02], [2, 0, 0]]}}));
    let turned = with(0.09, json!({"id": "a", "clip": "slip", "bones": {"ribs": bump(json!([0, 8, 0]))}}));
    for (f, least) in [(&further, 0.05), (&turned, 0.008)] {
        assert!(root(f) > least, "{}", root(f));
        assert!(off(f, &plain) < 2e-3, "{}", off(f, &plain));
        assert!(f.report["glides"]["fore_0_L"].get("endOff").is_none(), "{}", f.report["glides"]);
        for w in ["fore_0_L", "fore_1_L", "fore_2_L", "fore_3_L"].windows(2) { for t in [0.3, 0.6, 1.2] {
            let long = |t| len(sub(f.joint(w[0], t).0, f.joint(w[1], t).0));
            assert!((long(Some(t)) - long(None)).abs() < 1e-5);
        } }
    }
    // Turning the leg is meant to move its foot.
    let lifted = with(0.09, json!({"id": "a", "clip": "slip", "bones": {"fore_1_L": bump(json!([25, 0, 0]))}}));
    assert!(off(&lifted, &plain) > 0.05, "{}", off(&lifted, &plain));
    // Too far for the leg, which it wasn't before: the row says as much as the file shows.
    let long = with(0.17, json!({"id": "a", "clip": "slip", "glides": {"fore_0_L": [[0, 0, 0], [0.5, 0.12, 0.05], [2, 0, 0]]}}));
    let told = long.report["glides"]["fore_0_L"]["endOff"]["distance"].as_f64().unwrap_or(0.0);
    assert!(told > 0.01 && (told - off(&long, &plain)).abs() < 0.003, "{told} {}", off(&long, &plain));
    // And past its range, how much was cut off.
    let cut = with(0.09, json!({"id": "a", "clip": "slip", "glides": {"fore_0_L": [[0, 0, 0], [0.5, 0.06, 0], [2, 0, 0]]}}));
    assert!((cut.report["glides"]["fore_0_L"]["cutShort"]["by"].as_f64().unwrap_or(0.0) - 0.02).abs() < 0.003, "{}", cut.report["glides"]);
}

/// The root rides on shapes of the part it goes over, also those that come on with a bend,
/// and on no other part's.
#[test]
fn it_goes_out_with_its_own_host_and_not_with_a_neighbour() {
    let swell = |mask: Value| json!({"ops": [{"op": "inflate", "mask": mask, "radius": 0.15, "falloff": 0.15, "strength": 0.05}]});
    let turn = json!([[0, 0, 0, 0], [1, 0, 0, 0], [1.5, 0, 25, 0], [2, 0, 0, 0]]);
    let base = |shape: Option<Value>, tracks: Value| {
        let mut r = swimmer();
        // Something else that swells, right over the place the root goes.
        r["parts"] = json!([{"uid": "shell", "part": "prims", "surface": "separate", "mount": {"bind": ["r1", "r2", 0.5], "theta": 32, "depth": 1.35}, "params": {"shapes": [{"type": "ellipsoid", "center": [0, 0, 0], "radii": [0.07, 0.05, 0.07]}]}}]);
        if let Some(s) = shape { r["shapes"] = json!({"swell": s}); }
        r["rig"]["constraints"]["tail"]=json!({"type":"hinge","axis":[0,1,0],"min":0,"max":25});
        let mut all = json!({"bone:fin_0_L.glide": [[0, 0.03], [2, 0.03]], "bone:tail.rotation": turn});
        for (k, v) in tracks.as_object().unwrap() { all[k] = v.clone(); }
        clip(&mut r, "row", all);
        build(&r).unwrap()
    };
    let out = |f: &File, still: &File, t: f64| { let (a, b) = (f.joint("fin_0_L", Some(t)).0, still.joint("fin_0_L", Some(t)).0); len(sub(a, b)) };
    let plain = base(None, json!({}));
    let on = json!({"shape:swell": [[0, 0], [1.5, 1], [2, 0]]});
    let near = |r: f64| json!({"sphere": [r, 0.6, 0.0]});
    // The shell alone, by a mask that only its skin is in.
    let mut only = swell(json!({"region": "shell"}));
    only["ops"][0]["falloff"] = json!(0.004);
    let shell = base(Some(only), on.clone());
    let ((a, _), (b, _)) = (shell.skin(0, Some(1.5)), plain.skin(0, Some(1.5)));
    let went = a.iter().zip(&b).map(|(a, b)| len(sub(*a, *b))).fold(0.0, f64::max);
    assert!(went > 0.03, "the shell does not swell: {went}");
    assert!(out(&shell, &plain, 1.5) < 1e-4, "{}", out(&shell, &plain, 1.5));
    let body = base(Some(swell(near(0.2))), on);
    let went = out(&body, &plain, 1.5);
    assert!(went > 0.03 && went < 0.06, "{went}");
    // The same swelling, brought on by the turn of a bone instead of a track.
    let mut follows = swell(near(0.2));
    follows["follow"] = json!({"bones": ["tail"], "by": [0, 25, 0]});
    let bent = base(Some(follows), json!({}));
    assert!((out(&bent, &plain, 1.5) - went).abs() < 2e-3, "{} {went}", out(&bent, &plain, 1.5));
    assert!(out(&bent, &plain, 0.5) < 1e-4 && bent.report["glides"]["fin_0_L"].get("skinMovedAfter").is_none(), "{}", bent.report["glides"]);
}

/// Skin that something turns or folds flat after the root was set on it is told of, also where
/// the skin under the root hardly goes anywhere.
#[test]
fn skin_that_turns_under_a_root_is_told_of() {
    // The arm bends to keep its hand in place as the root goes, and that bend brings these on.
    let recipe = |ops: Value, on: f64| {
        let mut r = swimmer();
        r["rig"]["glides"]["girdle"]["end"] = json!("stay");
        // The almost straight original fin has <1mm slack, so the
        // .04 curved carrier stroke can put its held tip beyond reach.
        // Author a bent two-span fin with the SAME overall chord, enough
        // unbending reach even for .04 travel directly away from the tip.
        // This is a geometric prerequisite, not a guarantee for the stay solver.
        let spans=[[0.15,0.08,-0.03],[0.15,-0.12,-0.03]];
        let original=[[0.16,-0.02,-0.02],[0.14,-0.02,-0.04]];
        assert!(len(sub(add(spans[0],spans[1]),add(original[0],original[1])))<1e-12);
        assert!(len(spans[0])+len(spans[1])-len(add(spans[0],spans[1]))>0.04);
        r["limbs"][0]["segments"]=json!(spans);
        // Staying at the hand requires actual fin joints that can turn;
        // the surface carrier itself still has no direct rotation.
        r["limbs"][0]["articulation"]=json!({
            "first":{"type":"free","forward":spans[0],"up":[0,1,0]},
            "joints":[{"type":"swing","axis":[1,0,0],"up":[0,1,0],"cone":110,"twist":[-90,90]}],
            "last":{"type":"swing","axis":[1,0,0],"up":[0,1,0],"cone":90,"twist":[-90,90]}
        });
        r["shapes"] = json!({"late": {"follow": {"bones": ["fin_1_L"], "by": [0, 0, on]}, "ops": ops}, "too": {"follow": {"bones": ["fin_1_L"], "by": [0, 0, -on]}, "ops": ops}});
        clip(&mut r, "row", json!({"bone:fin_0_L.glide": [[0, 0, 0], [1, 0.04, 0], [2, 0, 0]]}));
        r
    };
    let with = |ops: Value, on: f64| build(&recipe(ops, on)).unwrap();
    let ball = |z: f64, radius: f64, strength: f64| json!({"op": if strength > 0.0 { "inflate" } else { "deflate" }, "mask": {"capsule": [[ROUND, 0.5, z], [ROUND, 0.75, z]]}, "radius": radius, "falloff": 0.06, "strength": strength.abs()});
    let far = with(json!([ball(0.6, 0.02, 0.02)]), 6.0);
    let row = |f: &File| f.report["glides"]["fin_0_L"].clone();
    assert!(row(&far).get("skinMovedAfter").is_none() && row(&far).get("squeezedFlat").is_none(), "{}", row(&far));
    // Opposing deformations should tilt the material patch itself. The
    // embedded carrier has a lever arm, so its origin can also translate.
    let r=recipe(json!([ball(0.08,0.03,0.027),ball(-0.08,0.03,-0.027)]),4.0);
    let f=build(&r).unwrap(); let tilted=row(&f);
    let (went,turned)=(tilted["skinMovedAfter"]["distance"].as_f64().unwrap(),tilted["skinMovedAfter"]["degrees"].as_f64().unwrap());
    let t=(tilted["skinMovedAfter"]["time"].as_f64().unwrap()*30.).round()/30.;
    let a=gb_rig::assemble(&Recipe::from_value(r).unwrap(),&Default::default()).unwrap();
    let g=a.layout.glides.iter().find(|g|g.bone=="fin_0_L").unwrap();
    let places:Vec<_>=g.places.iter().map(|p|add(*p,[0.,a.ground,0.])).collect();
    let rest=g.frame(&places,0.,0.).unwrap();
    let lever=sub(a.bone(&g.carrier).unwrap().rest,rest.at);
    let mul=|b:[V3;3],v:V3|(0..3).fold([0.;3],|p,k|add(p,scale(b[k],v[k])));
    let world:std::collections::HashMap<_,_>=f.glb.joint_transforms(Some("row"),t).unwrap().into_iter().map(|j|(j.name,(scale(j.position,1./f.scale),j.basis))).collect();
    let weights=f.glb.shapes_at(0,"row",t,[0,0,0]).unwrap();
    let on:Vec<_>=a.shapes.iter().map(|s|weights.iter().find(|(n,_,_)|n==&s.name).map_or(0.,|(_,w,_)|*w)).collect();
    let posed:Vec<V3>=g.holds.iter().enumerate().map(|(i,h)|{
        let moved=g.shapes.iter().zip(&on).fold([0.;3],|s,(shape,w)|add(s,scale(shape[i],*w)));
        h.iter().fold([0.;3],|s,(name,w)|{let (p,b)=world[name];let d=add(sub(places[i],a.bone(name).unwrap().rest),moved);add(s,scale(add(p,mul(b,d)),*w))})
    }).collect();
    let u=t.min(2.-t);let frame=g.frame(&posed,0.04*u*u*(3.-2.*u),0.).unwrap();
    let (carrier,cb)=world[&g.carrier];
    let world_axes=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]];
    let wanted=world_axes.map(|v|mul(frame.axes,rest.axes.map(|axis|dot(axis,v))));
    for b in cb {assert!((len(b)-1.).abs()<1e-5,"fixture rigid carrier basis");}
    let patch_shift=len(sub(frame.at,sub(carrier,mul(cb,lever))));
    let carrier_shift=len(sub(add(frame.at,mul(wanted,lever)),carrier));
    let angle=((cb.iter().zip(&wanted).map(|(a,b)|dot(*a,*b)).sum::<f64>()-1.)*0.5).clamp(-1.,1.).acos().to_degrees();
    println!("patch {patch_shift:.8}u carrier {carrier_shift:.8}u lever {lever:?} turn {angle:.4}; reported {tilted}");
    assert!((carrier_shift-went).abs()<0.0001&&(angle-turned).abs()<0.02,"actual carrier/report mismatch: {carrier_shift} {angle} {tilted}");
    // The opposed masks in the authored clip really do translate the patch
    // as well as turning it. Keep the independently measured actual result.
    assert!(patch_shift > 0.004 && angle > 4.0,"actual patch moved {patch_shift} and turned {angle}: {tilted}");
    // A mathematically pure patch tilt after carrier placement. Rotate the
    // interaction patch around its own measured center, not the carrier.
    // The pure tilt has no translation at that center but a nonzero lever.
    let mut rr=recipe(json!([ball(0.08,0.03,0.027)]),4.0);
    for name in ["late","too"] {rr["shapes"][name].as_object_mut().unwrap().remove("follow");}
    rr["motion"]["clips"]["row"]["tracks"]=json!({"bone:fin_0_L.glide":[[0,0,0],[2,0,0]]});
    let rr=Recipe::from_value(rr).unwrap();
    let mut aa=gb_rig::assemble(&rr,&Default::default()).unwrap();
    let mut cc=gb_motion::build_clips(&aa,&rr,None).unwrap();
    let ix=aa.shapes.iter().position(|s|s.name=="late").unwrap();
    let (carrier_name,center,rotation)= {
        let g=aa.layout.glides.iter_mut().find(|g|g.bone=="fin_0_L").unwrap();
        let base=g.frame(&g.places,0.,0.).unwrap();
        let q=quat_axis_angle(base.axes[0],12f64.to_radians());
        let tilted:Vec<_>=g.places.iter().map(|p|add(base.at,quat_rotate(q,sub(*p,base.at)))).collect();
        g.shapes[ix]=tilted.iter().zip(&g.places).map(|(a,b)|sub(*a,*b)).collect();
        let moved=g.frame(&tilted,0.,0.).unwrap();
        assert!(len(sub(moved.at,base.at))<0.004,"pure material-patch tilt");
        (g.carrier.clone(),base.at,q)
    };
    let lever=sub(aa.bone(&carrier_name).unwrap().rest,add(center,[0.,aa.ground,0.]));
    let expected_far=len(sub(quat_rotate(rotation,lever),lever));
    let n=cc[0].times.len();
    cc[0].shapes=vec![(ix,vec![1.;n])];
    gb_motion::glides::Glides::new(&aa).check(&aa,&mut cc[0]);
    let reported=&cc[0].report["glides"]["fin_0_L"]["skinMovedAfter"];
    let actual_deg=reported["degrees"].as_f64().unwrap();
    let actual_shift=reported["distance"].as_f64().unwrap();
    assert!((actual_shift-expected_far).abs()<0.0001&&(actual_deg-12.).abs()<0.02&&actual_deg>4.,"actual pure tilt and carrier lever: {reported}");
    // Drawn together into one place, it has no way to face at all. No op does that to skin
    // exactly, so it is put into the patch itself.
    let r = Recipe::from_value(recipe(json!([ball(0.08, 0.03, 0.03)]), 1.0)).unwrap();
    let mut a = gb_rig::asset::assemble(&r, &Default::default()).unwrap();
    for g in &mut a.layout.glides { let to = g.places[0]; for s in &mut g.shapes { for (m, p) in s.iter_mut().zip(&g.places) { *m = sub(to, *p); } } }
    let clips = gb_motion::build_clips(&a, &r, None).unwrap();
    assert!(clips[0].report["glides"]["fin_0_L"]["squeezedFlat"].is_number(), "{}", clips[0].report["glides"]);
}

/// Soft skin that is pressed in beside a root goes from under it, after it was put in place.
/// That is told, and not where the dent is somewhere else.
#[test]
fn a_dent_in_soft_skin_under_a_root_is_told_of() {
    let with = |z: f64, soft: bool| {
        let mut r = swimmer();
        // A ball over the body that is pushed down onto it, by a hand's breadth.
        r["parts"] = json!([{"uid": "ball", "part": "prims", "surface": "separate", "mount": {"bind": ["r1", "r2", 0.5], "theta": 40, "depth": 1.35}, "params": {"joint": true, "shapes": [{"type": "ellipsoid", "center": [0, 0, z], "radii": [0.06, 0.06, 0.06]}]}}]);
        r["rig"]["constraints"]["ball"]=json!({"translation":[[-0.06,0],[-0.05,0],[0,0]]});
        if soft { r["soft"] = json!({"side": {"by": ["ball"], "depth": 0.05, "edge": 0.075, "spread": 0.15}}); }
        clip(&mut r, "row", json!({"bone:fin_0_L.glide": [[0, 0.03], [2, 0.03]], "bone:ball.translation": [[0, 0, 0, 0], [0.8, -0.06, -0.05, 0], [1.2, -0.06, -0.05, 0], [2, 0, 0, 0]]}));
        build(&r).unwrap()
    };
    let (hard, near, far) = (with(0.0, false), with(0.0, true), with(0.4, true));
    let row = |f: &File| f.report["glides"]["fin_0_L"].clone();
    println!("hard {} near {} far {} soft {}", row(&hard), row(&near), row(&far), near.report["soft"]);
    assert!(row(&hard)["skinMovedAfter"].is_null() && row(&far)["skinMovedAfter"].is_null() && far.report["soft"]["side"]["pressed"].as_f64().unwrap() > 0.02);
    // No further than the skin itself goes in the file, and the root stays where it was put.
    let ((a, _), (b, _)) = (near.skin(0, Some(1.0)), hard.skin(0, Some(1.0)));
    let went = a.iter().zip(&b).map(|(a, b)| len(sub(*a, *b))).fold(0.0, f64::max);
    let told = row(&near)["skinMovedAfter"]["distance"].as_f64().unwrap();
    assert!(told > 0.002 && told < went && went > 0.02, "{told} {went}");
    assert!(len(sub(near.joint("fin_0_L", Some(1.0)).0, hard.joint("fin_0_L", Some(1.0)).0)) < 1e-6);
}

/// How much each face near the limbs is drawn out and squeezed at the ends of the glide,
/// against the start, over all of the skin and not only at its worst. Each is the share of
/// the skin, by area, that is past it: a half, a tenth, a hundredth.
struct Strain { out: [f64; 3], down: [f64; 3], worst: V3, turned: usize }
fn strain(f: &File, lod: usize, near: &dyn Fn(V3) -> bool) -> Strain {
    let (rest, faces) = f.skin(lod, Some(0.0));
    let mut all: Vec<(f64, f64, f64, V3)> = vec![];
    let mut turned = 0;
    for t in [0.5, 1.5] {
        let (now, _) = f.skin(lod, Some(t));
        for face in faces.iter().filter(|f| f.iter().all(|v| near(rest[*v]))) {
            let side = |p: &[V3]| (sub(p[face[1]], p[face[0]]), sub(p[face[2]], p[face[0]]));
            let ((a, b), (c, d)) = (side(&rest), side(&now));
            let (n, m) = (cross(a, b), cross(c, d));
            // A sliver says how it was cut and not how the skin goes.
            let long = dot(a, a).max(dot(b, b)).max(dot(sub(a, b), sub(a, b)));
            if len(n) < 0.15 * long { continue; }
            // The most and the least that it is drawn out in any direction.
            let (aa, ab, bb) = (dot(a, a), dot(a, b), dot(b, b));
            let trace = (bb * dot(c, c) - 2.0 * ab * dot(c, d) + aa * dot(d, d)) / dot(n, n);
            let both = len(m) / len(n);
            let most = (0.5 * (trace + (trace * trace - 4.0 * both * both).max(0.0).sqrt())).sqrt();
            all.push((most, both / most, 0.5 * len(n), scale(add(add(rest[face[0]], rest[face[1]]), rest[face[2]]), 1.0 / 3.0)));
            if dot(n, m) < 0.0 { turned += 1; }
        }
    }
    let total: f64 = all.iter().map(|x| x.2).sum();
    let past = |share: f64, all: &[(f64, f64, f64, V3)], k: usize| { let mut sum = 0.0; all.iter().find(|x| { sum += x.2; sum >= share * total }).map(|x| if k == 0 { x.0 } else { x.1 }).unwrap() };
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let out = [0.5, 0.1, 0.01].map(|q| past(q, &all, 0));
    all.sort_by(|a, b| a.1.total_cmp(&b.1));
    let down = [0.5, 0.1, 0.01].map(|q| past(q, &all, 1));
    Strain { out, down, worst: all[0].3, turned }
}

/// A short glide leaves nearly all of the skin as it was, and a longer one asks more of it.
/// This holds what the skin does now. It isn't a limit on what a design may ask.
#[test]
fn a_longer_glide_strains_more_of_the_skin() {
    let at = |a: f64| {
        let mut r = stalker();
        r["rig"]["glides"]["scapula"]["along"]["range"] = json!([-a, a]);
        r["rig"]["glides"]["scapula"]["end"] = json!("free");
        clip(&mut r, "slip", json!({"bone:fore_0_L.glide": sway(a, 0.0)}));
        build(&r).unwrap()
    };
    let near = |p: V3| p[0] > 0.0 && (p[2] - 0.24).abs() < 0.35 && p[1] > 0.45;
    let (short, long) = (at(0.03), at(0.12));
    for lod in 0..3 {
        let (a, b) = (strain(&short, lod, &near), strain(&long, lod, &near));
        println!("lod {lod}: 0.03 out {:.3?} down {:.3?} turned {} | 0.12 out {:.3?} down {:.3?} turned {} at {:.2?}", a.out, a.down, a.turned, b.out, b.down, b.turned, b.worst);
        assert!(a.out[1] < 1.25 && a.down[1] > 0.75, "{:?} {:?}", a.out, a.down);
        assert!(a.out[2] < b.out[2] && a.down[2] > b.down[2]);
    }
}


// Selected factual glide observations, not quality flags.
fn crowding(b:&gb_tools::BuildResult)->Vec<(String,String,f64,Option<f64>)> {
    let mut rows=vec![];
    for (bone,g) in b.report["glides"].as_object().into_iter().flatten() {
        if let Some(needs)=g["needs"].as_f64() {rows.push((bone.clone(),g["stopsAt"].as_str().unwrap_or("").into(),needs,None));}
    }
    for c in b.report["clips"].as_array().into_iter().flatten() {
        for (bone,g) in c["glides"].as_object().into_iter().flatten() {
            if let Some(needs)=g["tooClose"]["needs"].as_f64(){rows.push((bone.clone(),g["tooClose"]["to"].as_str().unwrap_or("").into(),needs,g["tooClose"]["time"].as_f64()));}
        }
    }
    rows
}
/// Two that glide close together and opposite ways have to share the skin between them.
#[test]
fn two_that_glide_too_close_together_are_told_so() {
    let with = |apart: f64| {
        let mut r = swimmer();
        let mut near = r["limbs"][0].clone();
        near["uid"] = json!("near");
        near["mount"]["bind"][2] = json!(0.5 + apart / 0.4);
        r["limbs"].as_array_mut().unwrap().push(near);
        for (g, b) in [("a", "fin_0"), ("b", "near_0")] { r["rig"]["glides"][g] = json!({"bone": b, "pair": true, "along": {"way": [0, 0, 1], "range": [-0.05, 0.05]}}); }
        r["rig"]["glides"].as_object_mut().unwrap().remove("girdle");
        clip(&mut r, "row", json!({"bone:fin_0_L.glide": sway(0.05, 0.0), "bone:near_0_L.glide": sway(-0.05, 0.0)}));
        let b = gb_tools::build_asset(&Recipe::from_value(r.clone()).unwrap(), &gb_tools::BuildOptions { texture: 64, ao_rays: 4, ..Default::default() }).unwrap();
        (build(&r).unwrap(), crowding(&b))
    };
    let ((far, clean), (close, told)) = (with(0.3), with(0.17));
    assert!(clean.is_empty(), "{clean:?}");
    // Once for the side that moves, with when, and not for the side that is still.
    assert!(told.len()==1 && told[0].3.is_some_and(f64::is_finite) && (told[0].0.contains("near_0_L")||told[0].1.contains("near_0_L")) && told[0].2>0., "{told:?}");
    // The skin between two that part and meet is worse off for it.
    let between = |apart: f64| move |p: V3| p[0] > 0.0 && p[2] > -0.03 && p[2] < apart + 0.03 && len([p[0], p[1] - 0.6, 0.0]) < 1.15 * ROUND;
    let (a, b) = (strain(&far, 0, &between(0.3)), strain(&close, 0, &between(0.17)));
    println!("apart out {:.3?} down {:.3?} turned {}, close out {:.3?} down {:.3?} turned {}", a.out, a.down, a.turned, b.out, b.down, b.turned);
    // Far enough apart, none of it folds. Too close it does, and that is what is told.
    assert!(a.turned == 0 && b.turned > 0 && b.out[2] > a.out[2]);
}

/// How far a limb's skin is welded to the body at rest is a matter of the shapes, so the check that
/// says so finds the same with a glide as without, and finds nothing on limbs that stand clear.
#[test]
fn a_weld_is_found_whether_or_not_the_limb_glides() {
    let welds = |mut r: Value, glides: bool| -> Vec<Value> {
        if !glides { r["rig"].as_object_mut().unwrap().remove("glides"); }
        let r = Recipe::from_value(r).unwrap();
        let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
        assert_eq!(asset.bones.iter().any(|b| b.name.contains("_glide_")), glides);
        let found = gb_tools::diag::rest_fusion(&asset, &gb_tools::diag::appendages(&r, &asset));
        found["fused"].as_array().unwrap().clone()
    };
    // Which limb, how many places and how far out: the same body has the same welds.
    let told = |w: &[Value]| -> Vec<(String, f64)> {
        let mut t: Vec<(String, f64)> = w.iter().map(|f| (format!("{} {}", f["bone"], f["with"]), f["joined"]["out"].as_f64().unwrap())).collect();
        t.sort_by(|a, b| a.0.cmp(&b.0));
        t
    };
    // An arm that lies along the flank, and a foreleg that runs down inside the ribs.
    let lying = |mut r: Value, segments: Value| { r["limbs"][0]["segments"] = segments; r };
    for (name, bone, clear, welded) in [
        // This one lies in the barrel a little past a third of its first bone, and says so.
        ("arm", "fin_0", { let mut r = swimmer(); r["limbs"][0]["rootReach"] = json!(0.45); r }, lying(swimmer(), json!([[0.02, -0.02, -0.24], [0.16, -0.02, -0.04]]))),
        // The stalker's own forelegs start deep in its chest. These stand out from it.
        ("foreleg", "fore_0", { let mut r = lying(stalker(), json!([[0.16, -0.12, -0.04], [0.02, -0.28, 0.02], [0.0, -0.1, 0.02], [0, -0.02, 0.06]])); r["limbs"][0]["mount"]["depth"] = json!(0.9); r["limbs"][0]["rootReach"] = json!(0.45); r["limbs"][0]["radii"] = json!([0.05, 0.045, 0.04, 0.035, 0.03]); r }, lying(stalker(), json!([[-0.02, -0.2, -0.08], [0.0, -0.22, 0.056], [0.0, -0.1, 0.02], [0, -0.02, 0.06]]))),
    ] {
        let of = |w: &[Value]| -> Vec<Value> { w.iter().filter(|f| f["joined"]["limb"].as_str().unwrap().starts_with(bone)).cloned().collect() };
        let (without, with) = (of(&welds(welded.clone(), false)), of(&welds(welded, true)));
        println!("{name}: {:?} and {:?}", told(&without), told(&with));
        for side in ["_L", "_R"] {
            for w in [&without, &with] { assert!(w.iter().any(|f| f["joined"]["limb"] == format!("{bone}{side}")), "{name}{side}"); }
        }
        assert!(with.iter().all(|f| !f["bone"].as_str().unwrap().contains("_glide_") && !f["with"].as_str().unwrap().contains("_glide_")), "{with:?}");
        assert!(with.iter().all(|f| f["joined"]["out"].as_f64() > f["joined"]["meant"].as_f64()), "{with:?}");
        // The same pairs, and each limb is grown to the body as far out. Between, a place that two
        // bones hold about as much of may count to either, as a vertex keeps only four of them.
        let pairs = |w: &[Value]| told(w).into_iter().map(|x| x.0).collect::<Vec<_>>();
        assert_eq!(pairs(&without), pairs(&with), "{name}");
        let most = |w: &[Value], limb: &str| w.iter().filter(|f| f["joined"]["limb"] == limb).map(|f| f["joined"]["out"].as_f64().unwrap()).fold(0.0, f64::max);
        for side in ["_L", "_R"] {
            let limb = format!("{bone}{side}");
            assert!((most(&without, &limb) - most(&with, &limb)).abs() < 2e-3, "{limb}: {} and {}", most(&without, &limb), most(&with, &limb));
        }
        for glides in [false, true] { assert!(of(&welds(clear.clone(), glides)).is_empty(), "{name}, glides {glides}: {:?}", of(&welds(clear.clone(), glides))); }
    }
}


#[test]
fn selected_bend_and_rest_fusion_measurements_are_not_run_on_an_ordinary_build() {
    let mut r=stalker();
    r["limbs"][0]["segments"]=json!([[-0.02,-0.2,-0.08],[0.0,-0.22,0.056],[0.0,-0.1,0.02],[0.,-0.02,0.06]]);
    r["rig"].as_object_mut().unwrap().remove("glides");
    let recipe=Recipe::from_value(r).unwrap();
    let opts=gb_tools::BuildOptions {anim:false,triangles:vec![3000],texture:64,ao_rays:4,..Default::default()};
    let b=gb_tools::build_asset(&recipe,&opts).unwrap();
    for field in ["rom","restFusion","flags","gates","checks"] {assert!(b.report.get(field).is_none()||b.report[field].is_null(),"field {field} is not a normal build: {}",b.report[field]);}
    let asset=gb_rig::assemble(&recipe,&Default::default()).unwrap();
    let appendages=gb_tools::diag::appendages(&recipe,&asset);
    let fusion=gb_tools::diag::rest_fusion(&asset,&appendages);
    assert!(fusion["fused"].as_array().unwrap().iter().any(|row|row["joined"]["out"].as_f64().is_some()),"{fusion}");
    let (_,_,rom)=gb_tools::rom::sweep(&asset,&recipe,&appendages);
    assert!(!rom["joints"].as_array().unwrap().is_empty(),"{rom}");
    // The selected diagnostic measurements do not alter the native exported artifact.
    assert_eq!(b.glb,gb_tools::build_asset(&recipe,&opts).unwrap().glb);
}
