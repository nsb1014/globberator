//! On the swimmer
//! slice: ridge, groove and smooth edits with the web protected; a mirrored
//! face with two recessed orbits and a one-sided scar; the bounded stack
//! against the dense rebuild, its masks and transition bands; disabling
//! every edit restores the baseline; a change of tessellation keeps each
//! edit on its region; and a deliberate seam fault names the operation
//! responsible and the bounds it moved.
//!
//! LOD0's budget is above the swimmer's dense mesh (about 21000 triangles),
//! so LOD0 is the meshing output itself: a vertex an edit did not reach
//! keeps its exact position.
mod common;
use common::*;
use gb_core::math::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

const LODS: &str = "40000,1600,700";
const VOXEL: f64 = 0.016;
/// The transition band beyond each op's falloff (`gb_tools::sculpt::BAND_VOXELS`).
const BAND: f64 = 3.0 * VOXEL;
/// Movement below this is the mesh smoothing's ripple, not an edit
/// (`gb_tools::sculpt::TOLERANCE_VOXELS`).
const TOL: f64 = 0.05 * VOXEL;

fn ops(protect: bool) -> Value {
    let mut s = json!({"ops": [
        {"id": "ridge", "op": "inflate", "frame": {"station": "mid"}, "mask": {"curve": [[0.132, 0.102, -0.1], [0.132, 0.102, 0.1]]},
            "radius": 0.008, "falloff": 0.016, "strength": 0.012},
        {"id": "groove", "op": "deflate", "frame": {"station": "mid"}, "mask": {"curve": [[0.1, -0.141, -0.1], [0.1, -0.141, 0.1]]},
            "radius": 0.006, "falloff": 0.016, "strength": 0.01},
        {"id": "finsmooth", "op": "smooth", "mirror": "pair", "frame": {"joint": "fin_mid"}, "mask": {"sphere": [0, 0, 0]},
            "radius": 0.035, "falloff": 0.016, "strength": 1, "iterations": 6},
        {"id": "orbit", "op": "deflate", "mirror": "pair", "frame": {"station": "r1"}, "mask": {"sphere": [0.088, 0.074, 0.1]},
            "radius": 0.018, "falloff": 0.016, "strength": 0.014},
        {"id": "scar", "op": "inflate", "frame": {"station": "r1", "side": "L"},
            "mask": {"curve": [[0.135, -0.066, 0.0], [0.128, -0.062, 0.05], [0.11, -0.054, 0.09]]}, "radius": 0.004, "falloff": 0.012, "strength": 0.006}
    ]});
    if protect { s["protect"] = json!([{"membrane": "web"}]); }
    s
}

fn sculpted(protect: bool) -> Value {
    let mut r = slice_swimmer();
    r["sculpt"] = ops(protect);
    r
}

fn write(dir: &Path, name: &str, r: &Value) -> PathBuf {
    let path = dir.join(format!("{name}.json"));
    write_json(&path, r);
    path
}

/// Generate without clips. The test can explicitly measure a sculpt without
/// imposing that extra measurement on ordinary build. Raw test GLBs allow
/// checking the exact geometry and authored measurements.
fn built(dir: &Path, name: &str, r: &Value, extra: &[&str], measure_repair: bool) -> (PathBuf, Value, Value) {
    write(dir,name,r);
    let recipe=gb_core::Recipe::from_value(r.clone()).unwrap();
    let mut argv=vec!["--no-anim".to_owned(),"--lods".to_owned(),LODS.to_owned()];
    argv.extend(extra.iter().map(|s|s.to_string()));
    let opts=gb_tools::cmd::build_options(&gb_tools::cmd::Args::parse(&argv)).unwrap();
    let built=gb_tools::build_asset(&recipe,&opts).unwrap();
    let mut report=built.report.clone();
    assert_eq!(report["validation"]["errors"],0);
    if measure_repair && !report["sculpt"]["repair"].is_object() {
        let original=gb_rig::assemble(&recipe,&gb_rig::AssembleOptions{
            voxel:opts.voxel,smoothing:opts.smoothing,sculpt:opts.sculpt,..Default::default()
        }).unwrap();
        let repair=gb_tools::sculpt::repair(&recipe,&original,opts.voxel,opts.smoothing).unwrap().unwrap();
        gb_tools::sculpt::annotate_connections(&mut report["connections"],&repair);
        report["sculpt"]["repair"]=repair;
    }
    let out=dir.join(name);
    std::fs::create_dir_all(&out).unwrap();
    let glb=out.join("swimmer.glb");
    std::fs::write(&glb,&built.glb).unwrap();
    (glb,report,built.report)
}

/// LOD0 in rest space: positions without the ground shift, regions, triangles.
struct Rest { p: Vec<V3>, region: Vec<String>, tris: Vec<[usize; 3]> }

fn rest(glb: &Path, report: &Value) -> Rest {
    let s = glb_skinned(glb);
    let m = &s.meshes[0];
    let (mpu, g) = (report["metersPerUnit"].as_f64().unwrap(), report["groundShift"].as_f64().unwrap());
    Rest { p: m.positions.iter().map(|q| [q[0] / mpu, q[1] / mpu - g, q[2] / mpu]).collect(), region: m.regions.clone(), tris: m.triangles.clone() }
}

fn key(p: V3) -> [i64; 3] { p.map(|x| (x * 1e5).round() as i64) }

/// Vertices of `a` that `b` does not have, by position.
fn moved(a: &Rest, b: &Rest) -> Vec<usize> {
    let have: HashSet<[i64; 3]> = b.p.iter().map(|&q| key(q)).collect();
    (0..a.p.len()).filter(|&i| !have.contains(&key(a.p[i]))).collect()
}

/// Distance from `p` to the surface of `s`, over triangles within `reach`.
fn to_surface(s: &Rest, p: V3, reach: f64) -> f64 {
    s.tris.iter().filter(|t| t.iter().any(|&k| len(sub(s.p[k], p)) < reach))
        .map(|t| point_triangle(p, s.p[t[0]], s.p[t[1]], s.p[t[2]])).fold(reach, f64::min)
}

fn segment(p: V3, a: V3, b: V3) -> f64 {
    let ab = sub(b, a);
    let t = (dot(sub(p, a), ab) / dot(ab, ab)).clamp(0.0, 1.0);
    len(sub(p, add(a, scale(ab, t))))
}

/// An op's frame from `sculpt list`: origin and axes as the op uses them.
struct Frame { o: V3, axes: [V3; 3] }
impl Frame {
    fn point(&self, q: V3) -> V3 { add(self.o, add(add(scale(self.axes[0], q[0]), scale(self.axes[1], q[1])), scale(self.axes[2], q[2]))) }
    fn local(&self, p: V3) -> V3 { let d = sub(p, self.o); [dot(d, self.axes[0]), dot(d, self.axes[1]), dot(d, self.axes[2])] }
}

fn frames(recipe: &Path) -> (BTreeMap<String, Frame>, BTreeMap<String, [V3; 2]>) {
    let list = cli(&["sculpt", "list", recipe.to_str().unwrap()]).unwrap();
    let v3 = |v: &Value| -> V3 { [v[0].as_f64().unwrap(), v[1].as_f64().unwrap(), v[2].as_f64().unwrap()] };
    let mut f = BTreeMap::new();
    let mut b = BTreeMap::new();
    for e in list["ops"].as_array().unwrap() {
        let name = e["name"].as_str().unwrap().to_string();
        f.insert(name.clone(), Frame { o: v3(&e["frame"]), axes: [v3(&e["axes"][0]), v3(&e["axes"][1]), v3(&e["axes"][2])] });
        b.insert(name, [v3(&e["bounds"][0]), v3(&e["bounds"][1])]);
    }
    (f, b)
}

fn in_box(p: V3, b: &[V3; 2], pad: f64) -> bool { (0..3).all(|k| p[k] >= b[0][k] - pad && p[k] <= b[1][k] + pad) }

fn repair_regions(report: &Value) -> BTreeMap<String, BTreeSet<String>> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (region, row) in report["sculpt"]["repair"]["regions"].as_object().unwrap() {
        for o in row["ops"].as_array().unwrap() { out.entry(o["name"].as_str().unwrap().into()).or_default().insert(region.clone()); }
    }
    out
}

#[test]
fn ridge_groove_and_smooth_stay_in_their_masks_with_the_web_protected() {
    let tmp = scratch("v5-sculpt-protect");
    let (base_glb, base_report, _) = built(&tmp, "base", &slice_swimmer(), &[], false);
    let (glb, report, contract)=built(&tmp,"sculpted",&sculpted(true),&[],true);
    assert!(contract["authoredContracts"]["violations"].as_array().is_none_or(Vec::is_empty));
    let repair = &report["sculpt"]["repair"];
    assert_eq!(repair["faults"], json!([]));
    assert_eq!(repair["noEffectOps"], json!([]));
    // The skeleton is the unsculpted build's: every joint, centred pivots included.
    let (wa, wb) = (glb_world_at(&base_glb, None, 0.0), glb_world_at(&glb, None, 0.0));
    assert_eq!(wa.keys().collect::<Vec<_>>(), wb.keys().collect::<Vec<_>>());
    let worst = wa.iter().map(|(n, p)| len(sub(p.0, wb[n].0))).fold(0.0, f64::max);
    assert!(worst < 1e-9, "a joint moved by {worst:.2e}");
    assert_eq!(base_report["pivots"], report["pivots"]);
    assert_eq!(repair["maxLeak"].as_f64(), Some(0.0));
    // Each edit moved its own region only, by about its strength.
    let regions = repair_regions(&report);
    let want: [(&str, &[&str], f64); 4] = [("ridge", &["body"], 0.012), ("groove", &["body"], 0.01), ("finsmooth_L", &["fin_L"], 0.0), ("finsmooth_R", &["fin_R"], 0.0)];
    for (name, on, strength) in want {
        let row = repair["ops"].as_array().unwrap().iter().find(|o| o["name"] == name).unwrap();
        let d = row["maxDisplacement"].as_f64().unwrap();
        assert!(row["movedVertices"].as_u64().unwrap() > 10 && d > 0.001, "{name}: {row}");
        if strength > 0.0 { assert!(d >= 0.45 * strength && d <= 1.05 * strength, "{name} moved {d} for {strength}"); }
        assert_eq!(regions[name], on.iter().map(|s| s.to_string()).collect::<BTreeSet<_>>(), "{name}");
        eprintln!("evidence: {name} moved {} vertices of {on:?} by up to {d:.4}", row["movedVertices"]);
    }
    // The web is untouched: its sheet, and its seating on the fins.
    let (a, b) = (rest(&glb, &report), rest(&base_glb, &base_report));
    for web in ["web_L", "web_R"] {
        let mut x: Vec<[i64; 3]> = (0..a.p.len()).filter(|&i| a.region[i] == web).map(|i| key(a.p[i])).collect();
        let mut y: Vec<[i64; 3]> = (0..b.p.len()).filter(|&i| b.region[i] == web).map(|i| key(b.p[i])).collect();
        x.sort(); y.sort();
        assert!(!x.is_empty() && x == y, "{web} changed");
    }
    let gaps = |r: &Value| -> Vec<Value> { r["membranes"].as_array().unwrap().iter().map(|m| m["maxRootGap"].clone()).collect() };
    assert_eq!(gaps(&report), gaps(&base_report));
    // Protection does the work: near the web's rails no fin vertex moved;
    // without it, the same smoothing moves them.
    let (unprotected_glb, unprotected_report, _) = built(&tmp, "unprotected", &sculpted(false), &[], false);
    let c = rest(&unprotected_glb, &unprotected_report);
    let rails: Vec<V3> = (0..b.p.len()).filter(|&i| b.region[i].starts_with("web_")).map(|i| b.p[i]).collect();
    let near_web = |s: &Rest, i: usize| s.region[i].starts_with("fin_") && rails.iter().any(|q| len(sub(s.p[i], *q)) < 0.012);
    let shifted = |s: &Rest| -> (usize, f64) {
        let d: Vec<f64> = moved(s, &b).into_iter().filter(|&i| near_web(s, i)).map(|i| to_surface(&b, s.p[i], 0.05)).collect();
        (d.iter().filter(|&&x| x > TOL).count(), d.iter().cloned().fold(0.0, f64::max))
    };
    let (kept, keep_max) = shifted(&a);
    let (lost, lost_max) = shifted(&c);
    eprintln!("evidence: fin vertices within 0.012 of the web that moved more than the tolerance: protected {kept} (max {keep_max:.5}), unprotected {lost} (max {lost_max:.5})");
    assert_eq!(kept, 0, "protected fin vertices beside the web moved by up to {keep_max}");
    assert!(lost > 5 && lost_max > 0.001, "without protection the smoothing reaches the web's root: {lost} {lost_max}");
    // Repeatable: the same stack added with `apply` builds the same bytes.
    let plain = write(&tmp, "plain", &slice_swimmer());
    let stack = ops(true);
    let mut edits: Vec<Value> = stack["ops"].as_array().unwrap().iter().map(|o| json!({"op": "sculptAdd", "item": o})).collect();
    edits.insert(0, json!({"op": "set", "path": "sculpt.protect", "value": stack["protect"]}));
    let edits_path = write(&tmp, "edits", &json!(edits));
    let applied = tmp.join("applied.json");
    cli(&["apply", plain.to_str().unwrap(), edits_path.to_str().unwrap(), "--out", applied.to_str().unwrap()]).unwrap();
    let (again, _, _) = built(&tmp, "applied", &read_json(&applied), &[], false);
    assert_eq!(digest(&again), digest(&glb), "the applied stack builds the same GLB");
}

#[test]
fn the_bounded_stack_matches_the_dense_rebuild_and_disabled_edits_restore_the_baseline() {
    let tmp = scratch("v5-sculpt-dense");
    let recipe = sculpted(true);
    let (glb, report, _) = built(&tmp, "bounded", &recipe, &[], false);
    let (dense, dense_report, _) = built(&tmp, "dense", &recipe, &["--sculpt", "dense"], false);
    assert_eq!(digest(&glb), digest(&dense), "bounded and dense builds differ");
    let visited = |r: &Value| -> u64 { r["sculpt"]["applied"].as_array().unwrap().iter().map(|a| a["visited"].as_u64().unwrap()).sum() };
    let (vb, vd) = (visited(&report), visited(&dense_report));
    eprintln!("evidence: bounded and dense GLBs identical ({}); cells visited {vb} against {vd}; {:.1} ms against {:.1} ms",
        &digest(&glb)[..12], report["sculpt"]["ms"].as_f64().unwrap(), dense_report["sculpt"]["ms"].as_f64().unwrap());
    assert!(vd > 50 * vb);

    // Every moved vertex lies within its op's box and band, measured on the
    // dense reference surface; past the band nothing moves.
    let (base_glb, base_report, _) = built(&tmp, "base", &slice_swimmer(), &[], false);
    let (a, b) = (rest(&dense, &dense_report), rest(&base_glb, &base_report));
    let path = write(&tmp, "list", &recipe);
    let (frame, boxes) = frames(&path);
    let ids = moved(&a, &b);
    assert!(ids.len() > 100);
    let beyond: Vec<(V3, f64)> = ids.iter().map(|&i| a.p[i]).filter(|p| !boxes.values().any(|b| in_box(*p, b, BAND))).map(|p| (p, to_surface(&b, p, 0.05))).collect();
    let ripple = beyond.iter().map(|x| x.1).fold(0.0, f64::max);
    eprintln!("evidence: {} vertices moved; {} beyond every op's box and band, by at most {ripple:.2e} (tolerance {TOL})", ids.len(), beyond.len());
    assert!(ripple <= TOL, "moved beyond every op's box and band: {:?}", beyond.iter().filter(|x| x.1 > TOL).take(3).collect::<Vec<_>>());
    // The ridge's profile: full height on its curve, easing over the falloff,
    // a trace in the band, nothing beyond.
    let f = &frame["ridge"];
    let (c0, c1) = (f.point([0.132, 0.102, -0.1]), f.point([0.132, 0.102, 0.1]));
    let (r, fall) = (0.008, 0.016);
    let mut bins = [(0usize, 0f64, 0f64); 4];
    for (i, p) in a.p.iter().enumerate() {
        if a.region[i] != "body" { continue; }
        let d = segment(*p, c0, c1);
        if d > r + fall + BAND + 0.03 { continue; }
        // Ends of the curve are rounded; keep to its middle.
        let t = dot(sub(*p, c0), sub(c1, c0)) / dot(sub(c1, c0), sub(c1, c0));
        if !(0.2..=0.8).contains(&t) { continue; }
        let bin = if d <= r + 0.5 * VOXEL { 0 } else if d <= r + fall { 1 } else if d <= r + fall + BAND { 2 } else { 3 };
        let disp = to_surface(&b, *p, 0.05);
        bins[bin].0 += 1;
        bins[bin].1 += disp;
        bins[bin].2 = bins[bin].2.max(disp);
    }
    let mean = |k: usize| bins[k].1 / bins[k].0.max(1) as f64;
    eprintln!("evidence: ridge displacement mean/max by zone: core {:.4}/{:.4} ({}), falloff {:.4}/{:.4} ({}), band {:.4}/{:.4} ({}), beyond {:.4}/{:.4} ({})",
        mean(0), bins[0].2, bins[0].0, mean(1), bins[1].2, bins[1].0, mean(2), bins[2].2, bins[2].0, mean(3), bins[3].2, bins[3].0);
    assert!(bins.iter().all(|b| b.0 > 0), "{bins:?}");
    assert!(mean(0) > 0.6 * 0.012 && mean(0) > mean(1) && mean(1) > mean(2), "{bins:?}");
    // The band: meshing reads the cells a voxel away, so its first voxel
    // carries a trace; it stays below the falloff's peak and averages little.
    assert!(bins[2].2 < bins[1].2 && mean(2) < 0.05 * 0.012, "band {bins:?}");
    assert!(bins[3].2 <= TOL, "beyond the band {bins:?}");

    // Disabling every op, or building with the stack off, gives the baseline.
    let src = write(&tmp, "src", &recipe);
    let toggles: Vec<Value> = ["ridge", "groove", "finsmooth", "orbit", "scar"].iter().map(|id| json!({"op": "sculptToggle", "id": id, "enabled": false})).collect();
    let edits = write(&tmp, "toggles", &json!(toggles));
    let off = tmp.join("off.json");
    let changed = cli(&["apply", src.to_str().unwrap(), edits.to_str().unwrap(), "--out", off.to_str().unwrap()]).unwrap();
    assert_eq!(changed["changes"].as_array().map(|c| c.len()), Some(5), "{changed}");
    let (disabled, disabled_report, _) = built(&tmp, "disabled", &read_json(&off), &[], false);
    same_export_except_source(&disabled,&base_glb);
    assert!(disabled_report["sculpt"]["applied"].as_array().unwrap().is_empty());
    let (stack_off, _, _) = built(&tmp, "stack_off", &recipe, &["--sculpt", "off"], false);
    same_export_except_source(&stack_off,&base_glb);
    eprintln!("evidence: all five ops disabled, and --sculpt off, rebuild the baseline GLB {}", &digest(&base_glb)[..12]);
}

#[test]
fn a_mirrored_face_takes_paired_orbits_and_a_one_sided_scar() {
    let tmp = scratch("v5-sculpt-face");
    let recipe = sculpted(true);
    let (glb, report, _) = built(&tmp, "face", &recipe, &[], false);
    let (base_glb, base_report, _) = built(&tmp, "base", &slice_swimmer(), &[], false);
    let (a, b) = (rest(&glb, &report), rest(&base_glb, &base_report));
    let path = write(&tmp, "list", &recipe);
    let (frame, _) = frames(&path);
    let (fl, fr) = (&frame["orbit_L"], &frame["orbit_R"]);
    // The right copy is the left reflected in the head station's frame.
    assert!(len(sub(fl.o, fr.o)) < 1e-9 && len(add(fl.axes[0], fr.axes[0])) < 1e-9 && len(sub(fl.axes[1], fr.axes[1])) < 1e-9);
    let centre = [0.088, 0.074, 0.1];
    let (cl, cr) = (fl.point(centre), fr.point(centre));
    let reach = 0.018 + 0.016 + BAND;
    let ids = moved(&a, &b);
    let near = |c: V3| -> Vec<usize> { ids.iter().copied().filter(|&i| len(sub(a.p[i], c)) <= reach).collect() };
    let (l, r) = (near(cl), near(cr));
    assert!(l.len() > 10 && r.len() > 10, "{} {}", l.len(), r.len());
    // Recessed: each moved orbit vertex lies nearer the head's axis than
    // the unsculpted surface beside it.
    for (side, set, f) in [("L", &l, fl), ("R", &r, fr)] {
        let radial = |p: V3| { let q = f.local(p); (q[0] * q[0] + q[1] * q[1]).sqrt() };
        let mut deeper = 0;
        let mut depth = 0f64;
        for &i in set.iter() {
            let q = f.local(a.p[i]);
            let around = b.p.iter().filter(|p| { let s = f.local(**p); (s[2] - q[2]).abs() < VOXEL && (s[1].atan2(s[0]) - q[1].atan2(q[0])).abs() < 0.12 })
                .map(|p| radial(*p)).fold(0.0, f64::max);
            if radial(a.p[i]) < around - 0.1 * VOXEL { deeper += 1; }
            depth = depth.max(to_surface(&b, a.p[i], 0.05));
        }
        eprintln!("evidence: orbit_{side}: {} vertices moved, {deeper} recessed below the unsculpted surface, deepest {depth:.4}", set.len());
        assert!(deeper as f64 >= 0.8 * set.len() as f64, "orbit_{side}: {deeper} of {}", set.len());
    }
    // Mirrored: the left orbit's moved vertices, reflected in the frame, lie
    // on the right orbit's, and their depths agree.
    let mirror = |p: V3| { let q = fl.local(p); fl.point([-q[0], q[1], q[2]]) };
    let hausdorff = |x: &[V3], y: &[V3]| -> f64 { x.iter().map(|p| y.iter().map(|q| len(sub(*p, *q))).fold(f64::INFINITY, f64::min)).fold(0.0, f64::max) };
    let (pl, pr): (Vec<V3>, Vec<V3>) = (l.iter().map(|&i| mirror(a.p[i])).collect(), r.iter().map(|&i| a.p[i]).collect());
    let core = |set: &[usize], c: V3| -> Vec<V3> { set.iter().map(|&i| a.p[i]).filter(|p| len(sub(*p, c)) <= 0.018).collect() };
    let h = hausdorff(&core(&l, cl).iter().map(|p| mirror(*p)).collect::<Vec<_>>(), &pr).max(hausdorff(&core(&r, cr), &pl));
    let depth = |set: &[usize]| set.iter().map(|&i| to_surface(&b, a.p[i], 0.05)).fold(0.0, f64::max);
    let (dl, dr) = (depth(&l), depth(&r));
    eprintln!("evidence: orbit mirror: core vertices within {h:.4} of the reflected other side; depths {dl:.4} / {dr:.4}");
    assert!(h <= VOXEL, "orbits are not mirror images: {h}");
    assert!((dl - dr).abs() <= 0.25 * VOXEL, "orbit depths {dl} {dr}");
    // The scar is on the left only: its moved vertices are on +lateral, and
    // where its mirror image would be nothing moved.
    let fs = &frame["scar"];
    let curve = [[0.135, -0.066, 0.0], [0.128, -0.062, 0.05], [0.11, -0.054, 0.09]];
    let pts: Vec<V3> = curve.iter().map(|q| fs.point(*q)).collect();
    let mirrored: Vec<V3> = curve.iter().map(|q| fs.point([-q[0], q[1], q[2]])).collect();
    let dist = |p: V3, c: &[V3]| c.windows(2).map(|w| segment(p, w[0], w[1])).fold(f64::INFINITY, f64::min);
    let scar: Vec<usize> = ids.iter().copied().filter(|&i| dist(a.p[i], &pts) <= 0.004 + 0.012 + BAND && dist(a.p[i], &pts) < dist(a.p[i], &[cl, cl])).collect();
    assert!(scar.len() > 5);
    assert!(scar.iter().all(|&i| fs.local(a.p[i])[0] > 0.0), "the scar moved the right side");
    // Away from the right orbit's own reach.
    let other: Vec<usize> = ids.iter().copied().filter(|&i| dist(a.p[i], &mirrored) <= 0.004 + 0.012 + BAND && len(sub(a.p[i], cr)) > reach)
        .filter(|&i| to_surface(&b, a.p[i], 0.05) > TOL).collect();
    eprintln!("evidence: scar moved {} vertices, all on +lateral; {} moved within its reach mirrored to the right", scar.len(), other.len());
    assert!(other.is_empty(), "something moved where the scar's mirror image would be: {}", other.len());
}

#[test]
fn a_tessellation_change_keeps_each_edit_on_its_region() {
    let tmp = scratch("v5-sculpt-voxel");
    let recipe = sculpted(true);
    let (_, coarse, _) = built(&tmp, "coarse", &recipe, &[], false);
    let (_, fine, _) = built(&tmp, "fine", &recipe, &["--voxel", "0.012"], false);
    assert_eq!(coarse["voxel"], json!(VOXEL));
    assert_eq!(fine["voxel"], json!(0.012));
    let (rc, rf) = (repair_regions(&coarse), repair_regions(&fine));
    assert_eq!(rc, rf, "an edit changed region with the tessellation");
    assert_eq!(fine["sculpt"]["repair"]["faults"], json!([]));
    let rows = |r: &Value| -> BTreeMap<String, Value> { r["sculpt"]["repair"]["ops"].as_array().unwrap().iter().map(|o| (o["name"].as_str().unwrap().to_string(), o.clone())).collect() };
    let (oc, of) = (rows(&coarse), rows(&fine));
    for (name, a) in &oc {
        let b = &of[name];
        let centre = |o: &Value| -> V3 { [0, 1, 2].map(|k| 0.5 * (o["bounds"]["min"][k].as_f64().unwrap() + o["bounds"]["max"][k].as_f64().unwrap())) };
        let shift = len(sub(centre(a), centre(b)));
        let (da, db) = (a["maxDisplacement"].as_f64().unwrap(), b["maxDisplacement"].as_f64().unwrap());
        eprintln!("evidence: {name} on {:?} at voxel 0.016 and 0.012: centre shift {shift:.4}, depth {da:.4} / {db:.4}", rc[name]);
        assert!(shift <= VOXEL, "{name} moved {shift} with the tessellation");
    }
}

#[test]
fn a_seam_fault_names_the_operation_and_the_bounds_it_moved() {
    let tmp = scratch("v5-sculpt-seam");
    let mut r = slice_swimmer();
    r["sculpt"] = json!({"ops": [{"id": "pinch", "op": "deflate", "mask": {"sphere": [0.37, 0.45, -0.13]}, "radius": 0.035, "falloff": 0.01, "strength": 0.05}]});
    let (_, report, contract)=built(&tmp,"pinched",&r,&[],true);
    let violations=contract["authoredContracts"]["violations"].as_array().unwrap();
    assert!(violations.iter().any(|v|v["code"]=="connection.declared" && v.to_string().contains("barbel_b")),"{violations:?}");
    // The weld: barbel_b's surface is cut off from the body on every LOD,
    // and the fault names the op that moved it.
    let conn = report["connections"]["connections"].as_array().unwrap().iter().find(|c| c["name"] == "barbel_b").unwrap();
    let faults = conn["faults"].as_array().unwrap();
    assert_eq!(faults.len(), 3, "{conn}");
    for f in faults {
        assert_eq!((f["code"].as_str(), &f["sculpt"]), (Some("attachment.detachedPiece"), &json!(["pinch"])), "{f}");
    }
    assert_eq!(conn["path"], "/limbs/1/connect");
    assert_eq!(conn["sculpt"]["ops"], json!([{"name": "pinch", "path": "/sculpt/ops/0"}]));
    let moved = conn["sculpt"]["moved"].as_array().unwrap();
    let own = moved.iter().find(|m| m["region"] == "barbel_b").expect("barbel_b's moved bounds");
    // The bounds hold the cut.
    let b = &own["bounds"];
    assert!((0..3).all(|k| b["min"][k].as_f64().unwrap() <= [0.37, 0.45, -0.13][k] + 0.01 && b["max"][k].as_f64().unwrap() >= [0.37, 0.45, -0.13][k] - 0.01), "{b}");
    // The explicitly requested sculpt measurement attributes the additional
    // component to the operation; the authored weld is a separate requirement.
    let topo=report["sculpt"]["repair"]["faults"].as_array().unwrap().iter().find(|f|f["code"]=="sculpt.topologyChanged").expect("topology observation");
    assert_eq!((&topo["op"], &topo["path"], &topo["pieces"]), (&json!("pinch"), &json!("/sculpt/ops/0"), &json!([7, 8])), "{topo}");
    assert!(topo.get("suggest").is_none());
    assert!(!violations.iter().any(|v|v.to_string().contains("sculpt.topologyChanged")), "topology observations do not themselves block publication");
    eprintln!("evidence: pinch at barbel_b's root violates its declared weld: {} on LOD0-2 ({} loose vertices on LOD0) naming pinch, moved bounds {}; sculpt observation {} pieces {}",
        faults[0]["code"], faults[0]["value"], b, topo["code"], topo["pieces"]);
    // A gentler pinch keeps the weld.
    let pinched = r.clone();
    r["sculpt"]["ops"][0]["strength"] = json!(0.01);
    let (_, gentle_report, gentle)=built(&tmp,"gentle",&r,&[],true);
    assert!(gentle["authoredContracts"]["violations"].as_array().is_none_or(Vec::is_empty));
    assert_eq!(gentle_report["sculpt"]["repair"]["faults"],json!([]));

    // The missed weld is measured on the saved export, not a gate on
    // publishing. Either version remains available until explicitly rejected.
    let live=write(&tmp,"live",&slice_swimmer());
    let s=live.to_str().unwrap();
    let project=tmp.to_str().unwrap();
    let keep=|r:&Value| {write(&tmp,"live",r);cli(&["keep",s,"--no-anim","--lods","8000","--project",project])};
    let start=keep(&slice_swimmer()).unwrap();
    assert_eq!(start["artifactReady"],true,"{start}");
    let text=std::fs::read(&live).unwrap();
    let previous_bytes=std::fs::read(start["files"]["glb"].as_str().unwrap()).unwrap();
    let bad=keep(&pinched).unwrap();
    assert_eq!(bad["artifactStatus"],"ready","{bad}");
    assert_eq!(bad["artifactReady"],true,"{bad}");
    let observed=read_json(Path::new(bad["files"]["report"].as_str().unwrap()));
    assert!(observed["authoredContracts"]["violations"].as_array().unwrap().iter()
        .any(|v|v["code"]=="connection.declared"&&v.to_string().contains("barbel_b")));
    let out=tmp.join("out");
    let delivered=cli(&["kept",s,"--id","0002","--deliver",out.to_str().unwrap(),"--no-video"]).unwrap();
    assert_eq!(std::fs::read(delivered["files"]["glb"].as_str().unwrap()).unwrap(),
        std::fs::read(bad["files"]["glb"].as_str().unwrap()).unwrap());
    cli(&["kept",s,"--id","0002","--reject"]).unwrap();
    let denied=tmp.join("rejected");
    assert!(cli(&["kept",s,"--id","0002","--deliver",denied.to_str().unwrap(),"--no-video"]).is_err());
    assert!(!denied.exists());
    let previous=cli(&["kept",s,"--id","0001"]).unwrap();
    assert_eq!(previous["artifactReady"],true,"{previous}");
    assert_eq!(std::fs::read(previous["files"]["glb"].as_str().unwrap()).unwrap(),previous_bytes);
    cli(&["kept",s,"--id","0001","--restore"]).unwrap();
    assert_eq!(std::fs::read(&live).unwrap(),text,"its own bytes come back");
    assert_eq!(keep(&r).unwrap()["artifactReady"],true);
}

/// Pieces of one region's triangles on each LOD, welded by position (the
/// export splits vertices at UV seams).
fn region_pieces(glb: &Path, region: &str) -> Vec<usize> {
    glb_skinned(glb).meshes.iter().map(|m| {
        let mut id: HashMap<[i64; 3], usize> = HashMap::new();
        let mut parent: Vec<usize> = vec![];
        fn find(p: &mut [usize], mut x: usize) -> usize { while p[x] != x { p[x] = p[p[x]]; x = p[x]; } x }
        for t in m.triangles.iter().filter(|t| t.iter().all(|&v| m.regions[v] == region)) {
            let k: Vec<usize> = t.iter().map(|&v| *id.entry(key(m.positions[v])).or_insert_with(|| { parent.push(parent.len()); parent.len() - 1 })).collect();
            for &x in &k[1..] { let (a, b) = (find(&mut parent, x), find(&mut parent, k[0])); parent[a] = b; }
        }
        (0..parent.len()).filter(|&x| find(&mut parent, x) == x).count()
    }).collect()
}

/// The Phase 4 deferral: a soft outer envelope round a named group.
#[test]
fn an_envelope_joins_a_group_into_one_continuous_surface() {
    let tmp = scratch("v5-sculpt-envelope");
    // Three bumps along the back with gaps between them.
    let mut r = slice_swimmer();
    let shapes: Vec<Value> = [-0.09, 0.0, 0.09].iter().map(|z| json!({"type": "ellipsoid", "center": [0, 0, z], "radii": [0.03, 0.035, 0.03]})).collect();
    r["parts"].as_array_mut().unwrap().push(json!({"uid": "crest", "part": "prims", "mount": {"bind": ["r0", "mid", 0.3], "theta": 90, "depth": 0.95},
        "params": {"chain": [[0, 0, 0], [0, 0.1, 0]], "shapes": shapes}}));
    let (base_glb, _, _) = built(&tmp, "bumps", &r, &[], false);
    r["sculpt"] = json!({"ops": [{"id": "skin", "op": "envelope", "group": ["crest"], "strength": 0.018, "falloff": 0.016, "iterations": 2}]});
    let (glb, report, contract) = built(&tmp, "enveloped", &r, &[], true);
    let before = region_pieces(&base_glb, "crest");
    let after = region_pieces(&glb, "crest");
    assert_eq!(before[..2], [3, 3], "the bumps start apart: {before:?}");
    // One continuous surface, and the region is listed on every LOD.
    assert_eq!(after, vec![1, 1, 1], "{after:?}");
    assert!(contract["authoredContracts"]["violations"].as_array().is_none_or(Vec::is_empty));
    let repair=&report["sculpt"]["repair"];
    assert_eq!(repair["faults"],json!([]),"{repair}");
    assert_eq!(repair["regions"].as_object().unwrap().keys().collect::<Vec<_>>(), ["body", "crest"]);
    // Every joint transform is kept.
    let (a, b) = (glb_world_at(&base_glb, None, 0.0), glb_world_at(&glb, None, 0.0));
    assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>());
    let worst = a.iter().map(|(n, p)| len(sub(p.0, b[n].0)).max((0..3).map(|i| len(sub(p.1[i], b[n].1[i]))).fold(0.0, f64::max))).fold(0.0, f64::max);
    assert!(worst < 1e-9, "a joint moved by {worst:.2e}");
    eprintln!("evidence: envelope round crest: crest pieces per LOD {before:?} -> {after:?}; {} joints unchanged (max {worst:.1e}); repair moved {} vertices, max {}, regions {:?}; declared requirements satisfied",
        a.len(), repair["movedVertices"], repair["maxDisplacement"], repair["regions"].as_object().unwrap().keys().collect::<Vec<_>>());
}

#[test]
fn sculpt_faults_fail_at_their_pointer() {
    let tmp = scratch("v5-sculpt-faults");
    let cases: Vec<(Value, &str, &str)> = vec![
        (json!({"ops": [{"id": "a", "op": "melt", "mask": {"sphere": [0, 0, 0]}}]}), "sculpt.unknownOp", "/sculpt/ops/0/op"),
        (json!({"ops": [{"id": "a", "op": "inflate", "stage": "mesh", "mask": {"sphere": [0, 0, 0]}}]}), "sculpt.unsupportedStage", "/sculpt/ops/0/stage"),
        (json!({"ops": [{"id": "a", "op": "inflate", "mask": {"plane": [0, 0.6, 0]}}]}), "sculpt.unboundedMask", "/sculpt/ops/0/mask"),
        (json!({"ops": [{"id": "a", "op": "inflate", "mask": {"sphere": [0, 0, 0]}}, {"id": "a", "op": "smooth", "mask": {"sphere": [0, 0, 0]}}]}), "sculpt.duplicateId", "/sculpt/ops/1/id"),
        (json!({"protect": [{"membrane": "sail"}], "ops": []}), "sculpt.unknownMembrane", "/sculpt/protect/0/membrane"),
        (json!({"ops": [{"id": "a", "op": "inflate", "mask": {"sphere": [0, 0, 0], "capsule": [[0, 0, 0], [1, 0, 0]]}}]}), "sculpt.invalidMask", "/sculpt/ops/0/mask"),
        (json!({"ops": [{"id": "a", "op": "inflate", "frame": {"surface": "body"}, "mask": {"sphere": [0, 0, 0]}}]}), "sculpt.invalidFrame", "/sculpt/ops/0/frame/surface"),
        (json!({"ops": [{"id": "a", "op": "inflate", "mask": {"region": "tail"}}]}), "sculpt.unknownRegion", "/sculpt/ops/0/mask/region"),
        (json!({"ops": [{"id": "a", "op": "inflate", "mask": {"sphere": [0, 0, 0]}, "strenght": 1}]}), "recipe.unknownField", "/sculpt/ops/0/strenght"),
        (json!({"ops": [{"id": "a", "op": "envelope"}]}), "sculpt.invalidGroup", "/sculpt/ops/0/group"),
        (json!({"ops": [{"id": "a", "op": "inflate", "group": ["sail"], "mask": {"sphere": [0, 0, 0]}}]}), "recipe.invalidField", "/sculpt/ops/0/group"),
        (json!({"ops": [{"id": "a", "op": "envelope", "group": ["tail"]}]}), "sculpt.unknownRegion", "/sculpt/ops/0/group/0"),
    ];
    for (i, (sculpt, code, pointer)) in cases.into_iter().enumerate() {
        let mut r = slice_swimmer();
        r["sculpt"] = sculpt;
        let path = write(&tmp, &format!("case{i}"), &r);
        let err = cli(&["build", path.to_str().unwrap(), "--out", tmp.join(format!("out{i}")).to_str().unwrap(), "--no-anim"]).unwrap_err();
        let d = err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(|| panic!("case {i}: {err:#}"));
        assert_eq!((d.code, d.path.as_str()), (code, pointer), "case {i}: {err:#}");
        assert!(!tmp.join(format!("out{i}")).join("swimmer.glb").exists());
    }
    // An unknown op id in an edit names the stack's ids.
    let src = write(&tmp, "src", &sculpted(true));
    let edits = write(&tmp, "edits", &json!([{"op": "sculptToggle", "id": "brow"}]));
    let err = cli(&["apply", src.to_str().unwrap(), edits.to_str().unwrap(), "--out", tmp.join("x.json").to_str().unwrap()]).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("sculpt.unknownId","/sculpt/ops"));assert_eq!(d.received.as_ref(),Some(&json!("brow")));assert_eq!(d.allowed["enum"],json!(["ridge","groove","finsmooth","orbit","scar"]));
    // An op buried in the clay moves nothing: a warning, not a failure.
    let mut r = slice_swimmer();
    r["sculpt"] = json!({"ops": [{"id": "buried", "op": "inflate", "frame": {"station": "mid"}, "mask": {"sphere": [0, 0, 0]}, "radius": 0.02, "strength": 0.01}]});
    let (_,report,contract)=built(&tmp,"buried",&r,&[],true);
    assert!(contract["authoredContracts"]["violations"].as_array().is_none_or(Vec::is_empty));
    let repair=&report["sculpt"]["repair"];
    assert_eq!(repair["faults"],json!([]));
    assert_eq!(repair["noEffectOps"][0]["code"],"sculpt.noEffect","{repair}");
    assert_eq!(repair["noEffectOps"][0]["path"],"/sculpt/ops/0");
}
