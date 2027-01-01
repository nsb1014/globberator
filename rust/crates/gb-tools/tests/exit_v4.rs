//! Swapping the tip on
//! one pair leaves the neighbouring limbs unchanged. The swimmer slice's
//! claw pair, seated on the fin trees' authored sockets, swaps to another
//! hand tip; the barbels, plate, sail, fins and web keep their bones, their
//! swim keys, their exported surface on every LOD and their connections.
mod common;
use common::*;
use gb_core::math::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The surface check allows one voxel: the grid may shift with the claw's
/// bounds and each LOD redistributes its triangle budget. LOD0 is unreduced
/// (the swimmer meshes to about 21000 triangles) so that it shows meshing alone.
const LODS: &str = "40000,1600,700";
const NEIGHBOURS: [&str; 7] = ["body", "barbel_a", "barbel_b", "plate", "sail", "web_L", "web_R"];
/// The claws weld to these; they are compared away from the claw.
const HOSTS: [&str; 2] = ["fin_L", "fin_R"];

fn built(dir: &Path, name: &str, r: &Value) -> (PathBuf, Value) {
    let path = dir.join(format!("{name}.json"));
    write_json(&path, r);
    let out = dir.join(name);
    let recipe=gb_core::Recipe::load(&path).unwrap();
    let opts=gb_tools::BuildOptions { triangles:LODS.split(',').map(|n|n.parse().unwrap()).collect(), ..Default::default() };
    let built=gb_tools::build_asset(&recipe,&opts).unwrap();
    assert!(built.report["authoredContracts"]["violations"].as_array().is_none_or(|v|v.is_empty()),"{:?}",built.report["authoredContracts"]);
    assert_eq!(built.report["validation"]["errors"],0);
    let mut report=built.report.clone();
    // Explicitly measure implied as well as authored connections for this
    // comparison without enabling a scan on normal export.
    let views=gb_tools::pipeline::connection_views(&built.asset,&built.lods,opts.dense);
    let seat=report["voxel"].as_f64().unwrap()*report["metersPerUnit"].as_f64().unwrap();
    report["connections"]=gb_tools::connections::report(&built.asset,&recipe,&views,&built.clips,&report["membranes"],seat);
    std::fs::create_dir_all(&out).unwrap();
    let file=out.join("swimmer.glb");
    std::fs::write(&file,&built.glb).unwrap();
    (file,report)
}

/// Vertices of `region` on one LOD.
fn surface(s: &Skinned, lod: usize, region: &str) -> Vec<V3> {
    let m = &s.meshes[lod];
    (0..m.positions.len()).filter(|&v| m.regions[v] == region).map(|v| m.positions[v]).collect()
}

/// Triangles with a vertex in `region` on one LOD.
fn faces(s: &Skinned, lod: usize, region: &str) -> Vec<[V3; 3]> {
    let m = &s.meshes[lod];
    m.triangles.iter().filter(|t| t.iter().any(|&i| m.regions[i] == region)).map(|t| t.map(|i| m.positions[i])).collect()
}

/// Largest distance from a point of `a` to the surface `b`.
fn spread(a: &[V3], b: &[[V3; 3]]) -> f64 {
    a.iter().map(|p| b.iter().map(|t| point_triangle(*p, t[0], t[1], t[2])).fold(f64::INFINITY, f64::min)).fold(0.0, f64::max)
}

#[test]
fn swapping_a_tip_on_one_pair_leaves_neighbouring_limbs_unchanged() {
    let tmp = scratch("v4-exit-swap");
    let base = slice_swimmer();
    let src = tmp.join("src.json");
    write_json(&src, &base);
    let rev = cli(&["rig", "resolve", src.to_str().unwrap()]).unwrap()["revision"].as_str().unwrap().to_string();
    let tip = tmp.join("mitten.json");
    write_json(&tip, &mitten(0.07));
    let swap = cli(&["rig", "resolve", src.to_str().unwrap(), "--limb", "claw", "--tip", tip.to_str().unwrap(), "--revision", &rev]).unwrap();
    assert_eq!(swap["applicable"], true, "{}", swap["diagnostics"]);
    let swapped = swap["candidate"].clone();
    let claw = swapped["parts"].as_array().unwrap().iter().find(|p| p["uid"] == "claw").unwrap();
    assert_eq!((claw["part"].as_str(), &claw["mount"], &claw["connect"]), (Some("prims"), &json!({"socket": "claw"}), &json!({"mode": "weld"})));

    let (a, ra) = built(&tmp, "before", &base);
    let (b, rb) = built(&tmp, "after", &swapped);

    // Bones: every bone outside the claw keeps its rest, and its swim keys.
    let (ba, bb) = (glb_bind_positions(&a), glb_bind_positions(&b));
    let kept: Vec<&String> = ba.keys().filter(|n| !n.starts_with("claw")).collect();
    for n in &kept {
        let d = len(sub(ba[*n], bb[*n]));
        assert!(d < 1e-9, "{n} moved {d}");
    }
    assert_ne!(ba.keys().filter(|n| n.starts_with("claw")).collect::<Vec<_>>(), bb.keys().filter(|n| n.starts_with("claw")).collect::<Vec<_>>(),
        "the swap replaced the claw's bones");
    for t in glb_clip_times(&a, "swim").into_iter().step_by(5) {
        let (pa, pb) = (glb_world_at(&a, Some("swim"), t), glb_world_at(&b, Some("swim"), t));
        for n in &kept {
            let d = len(sub(pa[*n].0, pb[*n].0));
            assert!(d < 1e-6, "{n} at swim {t}: {d}");
        }
    }

    // Surface. LOD0's budget is above the dense mesh, so LOD0 is the meshing
    // output itself, and it keeps every neighbour exactly: meshing does not
    // change outside the claw and its host. Reduction is a global budget: a
    // different claw changes where the last collapses land anywhere on the
    // body, so a reduced LOD redistributes its triangle
    // budget, so there a neighbour may move by up to one voxel, or by what
    // simplification already moves it in either build (how far its LOD0
    // vertices lie from the reduced surface), whichever is larger. The host fins change where
    // the claw welds on; beyond three voxels of either claw they keep the
    // same bound.
    let voxel = 0.016 * ra["metersPerUnit"].as_f64().unwrap_or(1.0);
    let (sa, sb) = (glb_skinned(&a), glb_skinned(&b));
    assert_eq!(sa.meshes.len(), 3);
    let claws = |lod: usize| -> Vec<V3> { ["claw_L", "claw_R"].iter().flat_map(|c| surface(&sa, lod, c).into_iter().chain(surface(&sb, lod, c))).collect() };
    for lod in 0..3 {
        let near = claws(lod);
        for region in NEIGHBOURS.iter().chain(&HOSTS) {
            let host = HOSTS.contains(region);
            let keep = |pts: Vec<V3>| -> Vec<V3> { if !host { return pts; } pts.into_iter().filter(|p| near.iter().all(|q| len(sub(*p, *q)) > 3.0 * voxel)).collect() };
            let (x, y) = (keep(surface(&sa, lod, region)), keep(surface(&sb, lod, region)));
            assert!(x.len() >= 3 && y.len() >= 3, "{region} LOD{lod}");
            let d = spread(&x, &faces(&sb, lod, region)).max(spread(&y, &faces(&sa, lod, region)));
            if lod == 0 && !host {
                assert!(d < 1e-6, "{region} LOD0 moved {d:.6}");
                eprintln!("evidence: exit LOD0 {region} moved {d:.1e}");
                continue;
            }
            let own = spread(&keep(surface(&sa, 0, region)), &faces(&sa, lod, region))
                + spread(&keep(surface(&sb, 0, region)), &faces(&sb, lod, region));
            let allowed = voxel.max(own);
            eprintln!("evidence: exit LOD{lod} {region} moved {d:.5}, allowed {allowed:.5} (simplification {own:.5})");
            assert!(d <= allowed, "{region} LOD{lod} moved {d:.4}; allowed {allowed:.4}");
        }
    }

    // Skin: on LOD0 every neighbour vertex keeps its weights, by bone name.
    let weights = |s: &Skinned, region: &str| -> Vec<(Vec<i64>, Vec<(String, i64)>)> {
        let m = &s.meshes[0];
        let mut out: Vec<_> = (0..m.positions.len()).filter(|&v| m.regions[v] == region).map(|v| {
            let mut w: Vec<(String, i64)> = (0..4).filter(|&k| m.weights[v][k] > 0.0)
                .map(|k| (s.joints[m.joints[v][k]].clone(), (m.weights[v][k] * 1e5).round() as i64)).collect();
            w.sort();
            (m.positions[v].iter().map(|x| (x * 1e6).round() as i64).collect(), w)
        }).collect();
        out.sort();
        out
    };
    for region in NEIGHBOURS { assert_eq!(weights(&sa, region), weights(&sb, region), "{region} LOD0 weights"); }

    // Connections: the neighbours' rows hold as before; the claw still welds.
    let rows = |r: &Value| -> BTreeMap<String, Value> { r["connections"]["connections"].as_array().unwrap().iter()
        .map(|c| (format!("{}:{}", c["name"].as_str().unwrap(), c["path"].as_str().unwrap()), c["pass"].clone())).collect() };
    let (ca, cb) = (rows(&ra), rows(&rb));
    assert_eq!(ca, cb);
    assert!(cb.values().all(|p| p == true), "{cb:?}");
}
