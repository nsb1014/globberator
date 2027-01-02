//! Swept shapes in a real build, read back from the exported file: a mirrored
//! pair, a hollow coil, a tube bent by a chain, and named mistakes.
use gb_core::{math::*, Recipe};
use gb_gltf::Glb;
use serde_json::{json, Value};

fn build(part: Value) -> anyhow::Result<Glb> {
    let mut r = gb_tools::ops::new_recipe("sweeps", "blank").unwrap();
    r["parts"] = json!([part]);
    // These controls read bind mesh, skin weights and volume only.
    // Do not add an unrelated stock animation to a static export.
    let b = gb_tools::build_asset(&Recipe::from_value(r)?, &gb_tools::BuildOptions { texture: 256, ao_rays: 4, ..Default::default() })?;
    Glb::parse(&b.glb)
}

/// Each vertex of the finest mesh, with the names and weights of its bones.
fn skin(g: &Glb) -> Vec<([f64; 3], Vec<(String, f64)>)> {
    let node = g.json["nodes"].as_array().unwrap().iter().find(|n| n.get("mesh").is_some()).unwrap();
    let a = &g.json["meshes"][node["mesh"].as_u64().unwrap() as usize]["primitives"][0]["attributes"];
    let read = |k: &str| g.read(a[k].as_u64().unwrap() as usize).unwrap().0;
    let names: Vec<&str> = g.json["skins"][0]["joints"].as_array().unwrap().iter().map(|j| g.json["nodes"][j.as_u64().unwrap() as usize]["name"].as_str().unwrap()).collect();
    let (p, j, w) = (read("POSITION"), read("JOINTS_0"), read("WEIGHTS_0"));
    p.chunks_exact(3).zip(j.chunks_exact(4).zip(w.chunks_exact(4))).map(|(p, (j, w))|
        ([p[0], p[1], p[2]], (0..4).filter(|&k| w[k] > 0.0).map(|k| (names[j[k] as usize].to_string(), w[k])).collect())).collect()
}

fn horn(hollow: bool) -> Value {
    let coil = |turns: f64, r: f64| json!({"type": "sweep", "coil": {"turns": turns, "radius": 0.2, "shrink": 0.6, "rise": 0.2}, "r": r});
    let mut shapes = vec![coil(1.5, 0.07)];
    if hollow {
        let mut c = coil(0.4, 0.045);
        c["subtract"] = json!(true);
        shapes.push(c);
        shapes.push(json!({"type": "cone", "subtract": true, "a": [0, 0, 0], "b": [0, 0, -0.2], "r": [0.045, 0.045]}));
    }
    json!({"uid": "horn", "part": "prims", "mirror": true, "surface": "independent", "mount": {"bind": ["r0", "r1", 0.5], "theta": 0, "depth": 1},
        "params": {"joint": true, "offset": [0.3, 0, 0], "blend": 0.005, "shapes": shapes}})
}

#[test]
fn coils_mirror_and_hollow_out() {
    let of = |hollow: bool, bone: &str| -> Vec<[f64; 3]> { skin(&build(horn(hollow)).unwrap()).into_iter().filter(|(_, w)| w.iter().any(|(b, w)| b == bone && *w > 0.99)).map(|v| v.0).collect() };
    let size = |p: &[[f64; 3]]| -> [f64; 6] { std::array::from_fn(|k| { let v = p.iter().map(|q| if k % 3 == 0 { q[0].abs() } else { q[k % 3] }); if k < 3 { v.fold(f64::INFINITY, f64::min) } else { v.fold(f64::NEG_INFINITY, f64::max) } }) };
    let (l, r) = (size(&of(false, "horn_L")), size(&of(false, "horn_R")));
    for k in 0..6 { assert!(l[k].is_finite() && (l[k] - r[k]).abs() < 0.02, "{l:?} {r:?}"); }
    // Two hollows, each a tube of radius 0.045 for the first 0.4 of a turn, leave the outside where it was.
    let volume = |hollow: bool| {
        let g = build(horn(hollow)).unwrap();
        let p = skin(&g);
        let node = g.json["nodes"].as_array().unwrap().iter().find(|n| n.get("mesh").is_some()).unwrap();
        let i = g.read(g.json["meshes"][node["mesh"].as_u64().unwrap() as usize]["primitives"][0]["indices"].as_u64().unwrap() as usize).unwrap().0;
        i.chunks_exact(3).map(|t| { let [a, b, c] = [0, 1, 2].map(|k| p[t[k] as usize].0); dot(a, cross(b, c)) / 6.0 }).sum::<f64>()
    };
    let gone = volume(false) - volume(true);
    // Its length is that of the coil's line, whose size falls by 0.6 a turn.
    let line = (0..400).map(|k| 0.6f64.powf(k as f64 / 1000.0) * 0.2 * std::f64::consts::TAU / 1000.0).sum::<f64>();
    let want = 2.0 * line * std::f64::consts::PI * 0.045f64.powi(2) * 0.6f64.powf(0.4);
    assert!(gone > 0.7 * want && gone < 1.6 * want, "{gone} of about {want}");
    let open = size(&of(true, "horn_L"));
    for k in 3..6 { assert!((open[k] - l[k]).abs() < 0.02, "{open:?} {l:?}"); }
}

#[test]
fn a_sweep_bends_smoothly_with_its_chain() {
    let g = build(json!({"uid": "tail", "part": "prims", "mount": {"bind": ["r0", "r1", 0.5], "theta": 0, "depth": 0.5},
        "params": {"chain": [[0,0,0],[0.4,0,0],[0.8,0,0]], "shapes": [{"type": "sweep", "path": [[0,0,0],[0.4,0,0],[0.8,0,0]], "r": [0.08, 0.03]}]}})).unwrap();
    let v = skin(&g);
    let on = |w: &[(String, f64)], b: &str| w.iter().find(|x| x.0 == b).map_or(0.0, |x| x.1);
    let shared = v.iter().filter(|(_, w)| on(w, "tail") > 0.25 && on(w, "tail_1") > 0.25).count();
    let far = v.iter().filter(|(_, w)| on(w, "tail_1") > 0.9).count();
    assert!(shared > 8 && far > 8, "{shared} shared, {far} on the outer bone");
}

#[test]
fn mistakes_name_the_part_and_shape() {
    for (shape, say) in [
        (json!({"type": "sweep", "r": 0.1}), "part horn shape 0: a sweep needs either path or coil"),
        (json!({"type": "cone", "a": [0,0,0], "b": [0,1,0], "r": [0.1,0.1], "coil": {}}), "part horn shape 0: only a sweep has coil"),
    ] {
        let mut h = horn(false);
        h["params"]["shapes"] = json!([shape]);
        let e=build(h).err().unwrap();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();let (code,path)=if say.ends_with("path or coil"){("sweep.input","/params/shapes/0")}else{("prims.sweepOnlyField","/params/shapes/0/coil")};assert_eq!((d.code,d.path.as_str(),d.id.as_str()),(code,path,"horn"));if say.ends_with("path or coil") {assert_eq!(d.received.as_ref(),Some(&json!({"path":false,"coil":false})));assert_eq!(d.allowed["oneOf"].as_array().unwrap().len(),2);}else{assert_eq!(d.received.as_ref(),Some(&json!({})));assert_eq!(d.allowed["requiresType"],"sweep");}
    }
}
