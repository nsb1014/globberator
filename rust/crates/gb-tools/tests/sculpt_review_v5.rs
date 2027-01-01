//! Phase 5 review cases: empty selections, mirrored noise, removed protected
//! surface, a lifted contact, an envelope beside unrelated damage and a
//! seam-only failure in a run.
#[path = "common/bodies.rs"]
mod bodies;
mod common;

use common::*;
use gb_core::math::*;
use gb_core::Recipe;
use gb_rig::{assemble, AssembleOptions, Asset, SculptMode};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn rest(a: &Asset, i: usize) -> V3 { [a.positions[3 * i] as f64, a.positions[3 * i + 1] as f64 - a.ground, a.positions[3 * i + 2] as f64] }

fn write(dir: &Path, name: &str, r: &Value) -> PathBuf {
    let path = dir.join(format!("{name}.json"));
    write_json(&path, r);
    path
}

fn s(p: &Path) -> String { p.to_str().unwrap().to_string() }

fn measured_repair(recipe:&Recipe, voxel:Option<f64>, mode:SculptMode)->Value {
    let asset=assemble(recipe,&AssembleOptions {voxel,sculpt:mode,..Default::default()}).unwrap();
    gb_tools::sculpt::repair(recipe,&asset,voxel,None).unwrap().unwrap()
}

fn measured_build(value:&Value)->gb_tools::BuildResult {
    gb_tools::build_asset(&Recipe::from_value(value.clone()).unwrap(),&gb_tools::BuildOptions {
        anim:false, triangles:vec![40000,1600,700],..Default::default()
    }).unwrap()
}

/// Disjoint bounded masks intersect to nothing: a no-op in both modes.
#[test]
fn an_empty_selection_is_a_no_op_in_both_modes() {
    let tmp = scratch("v5-review-empty");
    let base = write(&tmp, "base", &slice_swimmer());
    let mut r = slice_swimmer();
    r["sculpt"] = json!({"ops": [{"id": "nothing", "op": "inflate", "frame": {"station": "mid"},
        "mask": {"intersect": [{"sphere": [-0.1, 0, 0], "radius": 0.02}, {"sphere": [0.1, 0, 0], "radius": 0.02}]}, "falloff": 0.01, "strength": 0.01}]});
    let path = write(&tmp, "empty", &r);
    let build = |p: &Path, out: &str, mode: &str| -> (PathBuf, Value) {
        let o = tmp.join(out);
        let v = cli(&["build",&s(p),"--out",&s(&o),"--no-anim","--voxel","0.01","--lods","4000,1600,700","--sculpt",mode]).unwrap();
        (o.join("swimmer.glb"),v)
    };
    let (want, _) = build(&base, "base", "bounded");
    for mode in ["bounded", "dense"] {
        let (got, summary)=build(&path,mode,mode);
        same_export_except_source(&want,&got);
        assert_eq!(summary["validation"]["errors"],0);
        let recipe=Recipe::load(&path).unwrap();
        let repair=measured_repair(&recipe,Some(0.01),if mode=="dense"{SculptMode::Dense}else{SculptMode::Bounded});
        assert_eq!(repair["faults"],json!([]),"{repair}");
        assert_eq!(repair["noEffectOps"][0]["code"],"sculpt.noEffect","{repair}");
    }
    eprintln!("evidence: disjoint intersected spheres (x -0.1 and +0.1, r 0.02, falloff 0.01, voxel 0.01) build the baseline GLB {} in bounded and dense mode, with sculpt.noEffect", &digest(&want)[..12]);
}

/// A paired noise op samples in each side's op-local frame, so equal seeds
/// give mirrored patterns on a symmetric body.
#[test]
fn paired_noise_mirrors_its_pattern() {
    let mut r = gb_tools::ops::new_recipe("Blob", "blank").unwrap();
    let recipe_value = r.clone();
    r["sculpt"] = json!({"ops": [{"id": "grain", "op": "noise", "mirror": "pair", "mask": {"sphere": [0.15, 0.5, 0.0]}, "radius": 0.05,
        "falloff": 0.02, "strength": 0.006, "size": 0.04, "seed": 3}]});
    let recipe = Recipe::from_value(r).unwrap();
    let a = assemble(&recipe, &AssembleOptions::default()).unwrap();
    let base = assemble(&recipe, &AssembleOptions { sculpt: SculptMode::Off, ..Default::default() }).unwrap();
    // How far each moved right-side vertex's mirror lies from the left
    // surface, against the same measure on the unsculpted mesh.
    let off = |a: &Asset, pick: &dyn Fn(usize) -> bool| -> (f64, usize) {
        let tris: Vec<[V3; 3]> = a.indices.chunks(3).map(|t| [0, 1, 2].map(|k| rest(a, t[k] as usize))).filter(|t| t[0][0] < -0.05).collect();
        let mut d: Vec<f64> = (0..a.vertex_count()).filter(|&i| rest(a, i)[0] > 0.05 && pick(i)).map(|i| {
            let p = rest(a, i);
            tris.iter().map(|t| point_triangle([-p[0], p[1], p[2]], t[0], t[1], t[2])).fold(f64::INFINITY, f64::min)
        }).collect();
        d.sort_by(f64::total_cmp);
        (d.get(d.len() * 95 / 100).copied().unwrap_or(0.0), d.len())
    };
    let disp = gb_tools::sculpt::displacement(&a, &base);
    let deepest = disp.iter().cloned().fold(0.0, f64::max);
    let (sym, count) = off(&a, &|i| disp[i] > 0.0005);
    let (floor, _) = off(&base, &|i| rest(&base, i)[1] > 0.3);
    // The same op with a different seed on each side: what an unmirrored
    // pattern looks like on this measure.
    let mut r = recipe_value.clone();
    r["sculpt"]["ops"] = json!([
        {"id": "a", "op": "noise", "mask": {"sphere": [0.15, 0.5, 0.0]}, "radius": 0.05, "falloff": 0.02, "strength": 0.006, "size": 0.04, "seed": 3},
        {"id": "b", "op": "noise", "mask": {"sphere": [-0.15, 0.5, 0.0]}, "radius": 0.05, "falloff": 0.02, "strength": 0.006, "size": 0.04, "seed": 4}]);
    let other = assemble(&Recipe::from_value(r).unwrap(), &AssembleOptions::default()).unwrap();
    let od = gb_tools::sculpt::displacement(&other, &base);
    let (unmirrored, _) = off(&other, &|i| od[i] > 0.0005);
    assert!(count > 50, "the noise moved {count} vertices on the right");
    assert!(sym < 0.25 * unmirrored, "paired: {sym:.5} off the mirror; different seeds: {unmirrored:.5}");
    assert!(sym < 0.25 * deepest, "paired: {sym:.5} off the mirror against pattern depth {deepest:.5}");
    eprintln!("evidence: paired noise moved {count} right vertices by up to {deepest:.4}; 95th-percentile distance of their mirrors from the left surface {sym:.1e} (unsculpted mesh {floor:.1e}; different seeds per side {unmirrored:.1e})");
}

/// Protected surface that is removed is caught even when what replaces it
/// lies outside the zone.
#[test]
fn removed_protected_surface_is_reported() {
    let mut r = slice_swimmer();
    r["sculpt"] = json!({"protect": [{"membrane": "web"}], "ops": [{"id": "ridge", "op": "inflate", "frame": {"station": "mid"},
        "mask": {"curve": [[0.132, 0.102, -0.1], [0.132, 0.102, 0.1]]}, "radius": 0.008, "falloff": 0.016, "strength": 0.012}]});
    let recipe = Recipe::from_value(r).unwrap();
    let mut a = assemble(&recipe, &AssembleOptions::default()).unwrap();
    let base = a.unsculpted.take().unwrap();
    let clean = gb_tools::sculpt::compare(&recipe, &a, &base, None);
    assert_eq!(clean["faults"], json!([]), "{clean}");
    // Push every vertex in the protected zone into the clay, out of the zone.
    let zones = a.layout.sculpt[0].op.protect.clone();
    let mut pushed = 0;
    for i in 0..a.vertex_count() {
        let p = rest(&a, i);
        if !zones.iter().any(|(m, _)| m.distance(p) <= 0.0) { continue; }
        let n = [a.normals[3 * i] as f64, a.normals[3 * i + 1] as f64, a.normals[3 * i + 2] as f64];
        // Far enough into the clay to leave the zone.
        let Some(q) = (1..40).map(|k| sub(p, scale(n, 0.01 * k as f64))).find(|q| zones.iter().all(|(m, _)| m.distance(*q) > 0.0)) else { continue };
        for k in 0..3 { a.positions[3 * i + k] = (q[k] + if k == 1 { a.ground } else { 0.0 }) as f32; }
        pushed += 1;
    }
    assert!(pushed > 20, "{pushed}");
    let report = gb_tools::sculpt::compare(&recipe, &a, &base, None);
    let f = report["faults"].as_array().unwrap().iter().find(|f| f["code"] == "sculpt.protectedMoved").unwrap_or_else(|| panic!("{}", report["faults"]));
    assert_eq!(f["path"], "/sculpt/ops/0");
    eprintln!("evidence: {pushed} protected vertices pushed into the clay, out of the zone: sculpt.protectedMoved with bounds {}", f["bounds"]);
}

/// One contact lifted while another holds the ground: the ground shift does
/// not move, the contact is named.
#[test]
fn a_lifted_contact_is_named_while_another_holds_the_ground() {
    let r0 = bodies::walker("Hound");
    let base = assemble(&Recipe::from_value(r0.clone()).unwrap(), &AssembleOptions { sculpt: SculptMode::Off, ..Default::default() }).unwrap();
    let names: Vec<String> = base.contacts.iter().map(|c| c.0.clone()).collect();
    assert!(names.len() >= 2, "{names:?}");
    // The front-left contact, in rest space.
    let (name, p) = base.contacts.iter().find(|c| c.0.contains("front") && c.0.ends_with("_L")).or(base.contacts.first()).cloned().unwrap();
    let at = [p[0], p[1] - base.ground, p[2]];
    let mut r = r0;
    r["sculpt"] = json!({"ops": [{"id": "lift", "op": "deflate", "mask": {"sphere": at}, "radius": 0.03, "falloff": 0.01, "strength": 0.012}]});
    let recipe = Recipe::from_value(r).unwrap();
    let a = assemble(&recipe, &AssembleOptions::default()).unwrap();
    let report = gb_tools::sculpt::repair(&recipe, &a, None, None).unwrap().unwrap();
    assert!((a.ground - base.ground).abs() < 1e-9, "another contact holds the ground: {} vs {}", a.ground, base.ground);
    let faults: Vec<&Value> = report["faults"].as_array().unwrap().iter().filter(|f| f["code"] == "sculpt.contactChanged").collect();
    assert!(!faults.is_empty(), "{}", report["faults"]);
    assert!(faults.iter().any(|f| f["contact"] == name.as_str()), "{faults:?}");
    assert!(faults.iter().all(|f| f["contact"].is_string()), "only named contacts, no ground shift: {faults:?}");
    let f = faults.iter().find(|f| f["contact"] == name.as_str()).unwrap();
    eprintln!("evidence: deflating {name}'s sole lifts it from height {} to {} while the ground shift stays {:.5}: sculpt.contactChanged names {name} ({} of {} contacts reported)",
        f["height"][0], f["height"][1], a.ground, faults.len(), names.len());
}

/// An envelope's merge is allowed; an unrelated cut in the same stack is not.
#[test]
fn an_envelope_does_not_excuse_other_damage() {
    let tmp = scratch("v5-review-envelope");
    let mut r = slice_swimmer();
    let shapes: Vec<Value> = [-0.09, 0.0, 0.09].iter().map(|z| json!({"type": "ellipsoid", "center": [0, 0, z], "radii": [0.03, 0.035, 0.03]})).collect();
    r["parts"].as_array_mut().unwrap().push(json!({"uid": "crest", "part": "prims", "mount": {"bind": ["r0", "mid", 0.3], "theta": 90, "depth": 0.95},
        "params": {"chain": [[0, 0, 0], [0, 0.1, 0]], "shapes": shapes}}));
    let envelope = json!({"id": "skin", "op": "envelope", "group": ["crest"], "strength": 0.018, "falloff": 0.016, "iterations": 2});
    let pinch = json!({"id": "pinch", "op": "deflate", "mask": {"sphere": [0.37, 0.45, -0.13]}, "radius": 0.035, "falloff": 0.01, "strength": 0.05});
    r["sculpt"] = json!({"ops": [envelope]});
    write(&tmp,"alone",&r);
    let alone=measured_repair(&Recipe::from_value(r.clone()).unwrap(),None,SculptMode::Bounded);
    assert_eq!(alone["faults"],json!([]),"{alone}");
    assert!(measured_build(&r).report["authoredContracts"]["violations"].as_array().is_none_or(Vec::is_empty));
    r["sculpt"]["ops"].as_array_mut().unwrap().push(pinch);
    write(&tmp,"both",&r);
    let both=measured_repair(&Recipe::from_value(r.clone()).unwrap(),None,SculptMode::Bounded);
    let topo: Vec<&Value> = both["faults"].as_array().unwrap().iter().filter(|f| f["code"] == "sculpt.topologyChanged").collect();
    assert_eq!(topo.len(), 1, "{topo:?}");
    assert_eq!((&topo[0]["op"], &topo[0]["path"]), (&json!("pinch"), &json!("/sculpt/ops/1")), "{}", topo[0]);
    eprintln!("evidence: envelope alone has no measured faults; envelope + pinch changes topology at /sculpt/ops/1 (pieces {})", topo[0]["pieces"]);
}

/// A sculpt can preserve its own mask/topology measurements while missing
/// the plate's declared connection. The exported observation stays visible.
#[test]
fn a_seam_only_miss_is_visible_in_the_saved_artifact() {
    let tmp = scratch("v5-review-seam");
    let start = slice_swimmer();
    let lay = gb_rig::layout(&Recipe::from_value(start.clone()).unwrap()).unwrap();
    let plate = lay.regions.iter().position(|x| x == "plate").unwrap() as u32;
    let prims: Vec<&gb_clay::Prim> = lay.primitives.iter().zip(&lay.prim_region).filter(|(_, &r)| r == plate).map(|(p, _)| p).collect();
    let c = [0, 1, 2].map(|k| prims.iter().map(|p| 0.5 * (p.bounds.min[k] + p.bounds.max[k])).sum::<f64>() / prims.len() as f64);
    let mut r = start.clone();
    r["sculpt"] = json!({"ops": [{"id": "hollow", "op": "deflate", "target": "body", "mask": {"sphere": c}, "radius": 0.07, "falloff": 0.016, "strength": 0.04}]});
    let bad = write(&tmp, "hollow", &r);
    let repair=measured_repair(&Recipe::from_value(r.clone()).unwrap(),None,SculptMode::Bounded);
    assert_eq!(repair["faults"],json!([]),"the stack itself: {repair}");
    let built=measured_build(&r);
    let v=built.report["authoredContracts"]["violations"].as_array().unwrap();
    assert!(v.iter().any(|g|g["code"]=="connection.declared" && g.to_string().contains("plate")),"{v:?}");
    let out=tmp.join("observed");
    let exported=cli(&["build",&s(&bad),"--out",&s(&out),"--no-anim","--lods","40000,1600,700"]).unwrap();
    let report=read_json(Path::new(exported["report"].as_str().unwrap()));
    assert!(report["authoredContracts"]["violations"].as_array().unwrap().iter()
        .any(|g|g["code"]=="connection.declared"&&g.to_string().contains("plate")));
    // The miss remains a measurable property of its own artifact, never
    // an approval verdict or an edit to the previous saved bytes.
    let live=write(&tmp,"live",&start);
    let keep=|r:&Value| {write(&tmp,"live",r);cli(&["keep",&s(&live),"--no-anim","--lods","40000,1600,700","--project",&s(&tmp)])};
    let first=keep(&start).unwrap();
    assert_eq!(first["artifactReady"],true,"{first}");
    let before=std::fs::read(first["files"]["glb"].as_str().unwrap()).unwrap();
    let next=keep(&r).unwrap();
    assert_eq!(next["artifactReady"],true,"{next}");
    let saved=read_json(Path::new(next["files"]["report"].as_str().unwrap()));
    assert!(saved["authoredContracts"]["violations"].as_array().unwrap().iter()
        .any(|g|g["code"]=="connection.declared"&&g.to_string().contains("plate")));
    let prior=cli(&["kept",&s(&live),"--id","0001"]).unwrap();
    assert_eq!(prior["artifactReady"],true,"{prior}");
    assert_eq!(prior["id"],first["id"]);
    assert_eq!(std::fs::read(prior["files"]["glb"].as_str().unwrap()).unwrap(),before);
}
