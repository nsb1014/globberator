//! `surface: separate`: a thing the creature could be without, read back from
//! the exported file.
#[allow(dead_code)]
mod common;
use gb_core::Recipe;
use gb_gltf::Glb;
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

/// A worm in a hollow shell bigger than itself, with a stalk growing on the
/// shell. It crawls out and leaves both behind.
fn worm() -> Value {
    let mut r = gb_tools::ops::new_recipe("worm", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.02);
    r["spine"] = json!([{"id": "tail", "y": 0.3, "z": -0.4, "w": 0.06, "h": 0.06}, {"id": "mid", "y": 0.3, "z": 0, "w": 0.08, "h": 0.08}, {"id": "front", "y": 0.3, "z": 0.4, "w": 0.07, "h": 0.07}]);
    r["rig"]["spine"] = json!([{"name": "pelvis", "station": "tail"}, {"name": "chest", "station": "mid"}]);
    r["parts"] = json!([
        {"uid": "shell", "part": "prims", "surface": "separate", "mount": {"bind": ["tail", "mid", 0], "theta": 90, "depth": 0}, "params": {"shapes": [
            {"type": "ellipsoid", "center": [0, 0, 0], "radii": [0.3, 0.29, 0.3]}, {"type": "ellipsoid", "subtract": true, "center": [0, 0, 0.02], "radii": [0.24, 0.23, 0.24]},
            {"type": "cone", "subtract": true, "a": [0, 0, 0.1], "b": [0, 0, 0.5], "r": [0.17, 0.17]}]}},
        {"uid": "stalk", "part": "prims", "on": "shell", "params": {"shapes": [{"type": "cone", "a": [0, 0.25, 0], "b": [0, 0.5, 0], "r": [0.04, 0.03]}]}}]);
    // Only the body travels forward and the shell counters that motion
    // to stay in the scene. Their orientations and other axes remain fixed.
    common::intent(&mut r,"pelvis",json!({"translation":[[0,0],[0,0],[0,1.5]]}));
    common::intent(&mut r,"shell",json!({"translation":[[0,0],[0,0],[-1.5,0]]}));
    r["motion"] = json!({"include": ["leave"], "clips": {"leave": {"length": 1,
        "tracks": {"bone:pelvis.translation": [[0, 0, 0, 0], [1, 0, 0, 1.5]]}, "ops": [{"id": "stay", "op": "hold", "bone": "shell", "to": "scene"}]}}});
    r
}

fn build(r: &Value) -> anyhow::Result<gb_tools::pipeline::BuildResult> {
    gb_tools::build_asset(&Recipe::from_value(r.clone())?, &gb_tools::BuildOptions { texture: 256, ao_rays: 4, ..Default::default() })
}

fn pieces(r: &Value, name: &str) -> Vec<u64> {
    let dir = common::scratch(&format!("objects-{name}"));
    let b=build(r).unwrap();
    assert_eq!(b.report["validation"]["errors"],0);
    let args=gb_tools::render::RenderArgs {views:vec![],width:240,height:160,..Default::default()};
    let show=gb_tools::show::ShowArgs {mode:"pieces".into(),time:None,between:None};
    let counts=(0..b.lods.len()).map(|lod|{
        let src=gb_tools::render::Source::from_bytes(&b.glb,lod).unwrap();
        let out=gb_tools::show::render_views(&src,&dir,&args,&format!("lod{lod}_"),&show).unwrap();
        assert!(std::path::Path::new(out["contactSheet"].as_str().unwrap()).is_file());
        assert_eq!(out["show"]["lod"],json!(lod));
        out["show"]["measurement"]["components"].as_u64().unwrap()
    }).collect();
    std::fs::remove_dir_all(dir).unwrap();
    counts
}

#[test]
fn an_object_is_exported_as_its_own_mesh_and_can_be_left_behind() {
    let b = build(&worm()).unwrap();
    let file = Glb::parse(&b.glb).unwrap();
    let meshes: Vec<&Value> = file.json["nodes"].as_array().unwrap().iter().filter(|n| n.get("mesh").is_some()).collect();
    assert_eq!(meshes.iter().map(|n| n["name"].as_str().unwrap()).collect::<Vec<_>>(), ["worm_LOD0", "worm_LOD1", "worm_LOD2", "shell_LOD0", "shell_LOD1", "shell_LOD2"]);
    assert_eq!(file.json["scenes"][0]["extras"]["globberator"]["objects"], json!([{"name": "shell", "bone": "shell"}]));
    // A standard viewer follows only the scene roots. Each native object
    // advertises just its own alternate node indices on its finest mesh.
    let nodes = file.json["nodes"].as_array().unwrap();
    let index = |name: &str| nodes.iter().position(|n| n["name"] == name).unwrap();
    let root = file.json["skins"][0]["skeleton"].as_u64().unwrap() as usize;
    assert_eq!(file.json["scenes"][0]["nodes"], json!([root, index("worm_LOD0"), index("shell_LOD0")]));
    assert_eq!(file.json["extensionsUsed"], json!(["MSFT_lod"]));
    assert!(file.json.get("extensionsRequired").is_none());
    for piece in ["worm", "shell"] {
        let high = index(&format!("{piece}_LOD0"));
        let ids = [index(&format!("{piece}_LOD1")), index(&format!("{piece}_LOD2"))];
        assert_eq!(nodes[high]["extensions"]["MSFT_lod"]["ids"], json!(ids));
        assert!(nodes.iter().all(|n| !n["children"].as_array().is_some_and(|c| ids.iter().any(|i| c.contains(&json!(i))))));
    }
    // The object's mesh follows its bone alone, and no other mesh does.
    let bone = file.json["skins"][0]["joints"].as_array().unwrap().iter().position(|j| file.json["nodes"][j.as_u64().unwrap() as usize]["name"] == "shell").unwrap();
    for n in &meshes {
        let a = &file.json["meshes"][n["mesh"].as_u64().unwrap() as usize]["primitives"][0]["attributes"];
        let read = |k: &str| file.read(a[k].as_u64().unwrap() as usize).unwrap().0;
        let (j, w) = (read("JOINTS_0"), read("WEIGHTS_0"));
        let object = n["name"].as_str().unwrap().starts_with("shell");
        assert!(j.chunks_exact(4).zip(w.chunks_exact(4)).all(|(j, w)| {
            let on: f64 = (0..4).filter(|&k| j[k] as usize == bone).map(|k| w[k]).sum();
            if object { on > 0.999 } else { on == 0.0 }
        }), "{}", n["name"]);
    }
    // Read back, each detail level is whole again.
    let g = GlbAsset::load(&b.glb).unwrap();
    assert_eq!(g.mesh_nodes().len(), 3);
    // A geometric review of each gathered level uses the same posed skin
    // and object primitives as the normal exported scene.
    for lod in 0..3 {for t in [0.,0.5,1.] {
        let a=g.scene(lod,Some("leave"),t,false).unwrap();
        let b=g.geometry_scene(lod,Some("leave"),t).unwrap();
        assert_eq!(a.joints,b.joints);assert_eq!(a.meshes.len(),b.meshes.len());
        for (x,y) in a.meshes.iter().zip(&b.meshes) {
            assert_eq!(x.positions,y.positions);assert_eq!(x.normals,y.normals);assert_eq!(x.indices,y.indices);
        }
    }}
    let at = |t: f64| { let s = g.scene(0, Some("leave"), t, false).unwrap(); assert_eq!(s.meshes.len(), 2); s };
    let (from, to) = (at(0.0), at(1.0));
    let moved = |k: usize| from.meshes[k].positions.iter().zip(&to.meshes[k].positions).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
    assert!(moved(0) > 1.0 && moved(1) < 1e-4, "{} {}", moved(0), moved(1));
    // The stalk is on the shell, so it is part of that object.
    let top = |k: usize| from.meshes[k].positions.chunks_exact(3).map(|p| p[1]).fold(f32::MIN, f32::max);
    assert!(top(1) > top(0) + 0.3);
}

#[test]
fn an_object_may_stand_apart_but_must_hold_together() {
    let mut r = worm();
    // Off to one side, touching nothing.
    r["parts"][0]["offset"] = json!([1.0, 0, 0]);
    let apart=pieces(&r,"apart");
    assert!(apart.iter().all(|&n|n==2),"the worm and its shell: {apart:?}");
    let mut fused = r.clone();
    fused["parts"][0]["surface"] = json!("independent");
    fused["parts"][0]["params"]["joint"] = json!(true);
    let plain=pieces(&fused,"plain");
    assert!(plain.iter().all(|&n|n==2),"still two pieces when neither is an object: {plain:?}");
    r["parts"][0]["params"]["shapes"].as_array_mut().unwrap().push(json!({"type": "ellipsoid", "center": [0.8, 0, 0], "radii": [0.1, 0.1, 0.1]}));
    let loose=pieces(&r,"loose");
    assert!(loose.iter().all(|&n|n==3),"{loose:?}");
}

#[test]
fn an_object_needs_a_bone() {
    let mut r = worm();
    r["parts"] = json!([{"uid": "ball", "part": "blob", "surface": "separate", "mount": {"bind": ["tail", "mid", 0], "theta": 90}, "params": {"radii": [0.1, 0.1, 0.1]}}]);
    // This intentionally missing-bone fixture no longer has a shell.
    r["rig"]["constraints"].as_object_mut().unwrap().remove("shell");
    let e=build(&r).err().unwrap();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"rig.separateObjectBone");assert_eq!(d.path,"/parts/0/surface");assert_eq!(d.id,"ball");
}

/// Triangles of every mesh in a file: the creature's levels first, then the objects'.
fn triangles(file: &Glb) -> Vec<(String, usize)> {
    file.json["nodes"].as_array().unwrap().iter().filter(|n| n.get("mesh").is_some()).map(|n| {
        let i = file.json["meshes"][n["mesh"].as_u64().unwrap() as usize]["primitives"][0]["indices"].as_u64().unwrap();
        (n["name"].as_str().unwrap().to_string(), file.read(i as usize).unwrap().0.len() / 3)
    }).collect()
}

/// Objects and the triangles in each level, checked to add up with the creature's.
fn objects(b: &gb_tools::pipeline::BuildResult) -> Value {
    let (file, report) = (Glb::parse(&b.glb).unwrap(), &b.report);
    let t = triangles(&file);
    for (lod, l) in report["game"]["lods"].as_array().unwrap().iter().enumerate() {
        let all: usize = t.iter().filter(|(n, _)| n.ends_with(&format!("_LOD{lod}"))).map(|x| x.1).sum();
        assert_eq!(all as u64, l["triangles"].as_u64().unwrap(), "{t:?}");
    }
    for o in report["objects"].as_array().unwrap() {
        for (lod, n) in o["triangles"].as_array().unwrap().iter().enumerate() {
            let name = format!("{}_LOD{lod}", o["name"].as_str().unwrap());
            assert!(n.as_u64().unwrap() > 0 && t.iter().any(|x| x.0 == name && x.1 as u64 == n.as_u64().unwrap()), "{name} {t:?}");
        }
    }
    report["objects"].clone()
}

#[test]
fn an_object_stays_apart_where_it_touches_or_shares_weights() {
    assert!(objects(&build(&worm()).unwrap())[0].get("alsoMovedBy").is_none());
    // A plate on the worm and a separate one in the very same place: every vertex coincides.
    let mut r = worm();
    let plate = |uid: &str, surface: &str| json!({"uid": uid, "part": "prims", "surface": surface, "mount": {"bind": ["mid", "front", 0.5], "theta": 90, "depth": 1},
        "params": {"joint": true, "shapes": [{"type": "plate", "length": 0.2, "width": 0.1}]}});
    let shell = r["parts"][0].clone();
    r["parts"] = json!([plate("fixed", "independent"), plate("tag", "separate"), shell]);
    let o = objects(&build(&r).unwrap());
    assert_eq!(o.as_array().unwrap().len(), 2, "{o}");
    // Skin painted over to the worm keeps the shell a mesh of its own, and is told.
    let mut r = worm();
    r["skin"] = json!({"paint": [{"op": "transfer", "bone": "shell", "to": "chest", "value": 0.3}]});
    let o = objects(&build(&r).unwrap());
    assert!(o[0]["alsoMovedBy"]["bones"] == json!(["chest"]) && (o[0]["alsoMovedBy"]["share"].as_f64().unwrap() - 0.3).abs() < 0.02, "{o}");
    // The actual named bone and its measured share above replace the former warning.
}

#[test]
fn the_creature_and_its_objects_must_each_hold_together() {
    let baseline=pieces(&worm(),"whole");
    assert!(baseline.iter().all(|&n|n>=2),"{baseline:?}");
    // A bit of shell that sits on the worm, far from the shell.
    let mut r = worm();
    r["parts"][0]["params"]["shapes"].as_array_mut().unwrap().push(json!({"type": "ellipsoid", "center": [0, 0.05, 0.8], "radii": [0.08, 0.08, 0.08]}));
    let seated=pieces(&r,"seated");
    assert!(seated.iter().zip(&baseline).any(|(a,b)|a>b), "seated {seated:?}, base {baseline:?}");
    // A bit of worm that only the shell joins to the rest.
    let mut r = worm();
    r["parts"].as_array_mut().unwrap().push(json!({"uid": "bit", "part": "prims", "surface": "independent", "mount": {"bind": ["tail", "mid", 0], "theta": 90, "depth": 0},
        "params": {"joint": true, "shapes": [{"type": "ellipsoid", "center": [0, -0.27, 0], "radii": [0.05, 0.06, 0.05]}]}}));
    let bridged=pieces(&r,"bridged");
    assert!(bridged.iter().zip(&baseline).any(|(a,b)|a>b),"bridged {bridged:?}, base {baseline:?}");
}

fn rewritten(glb: &[u8], change: impl Fn(&mut Value)) -> Vec<u8> {
    let mut g = Glb::parse(glb).unwrap();
    change(&mut g.json);
    let mut j = g.json.to_string().into_bytes();
    while j.len() % 4 != 0 { j.push(b' '); }
    let mut out = b"glTF".to_vec();
    for n in [2, (28 + j.len() + g.bin.len()) as u32, j.len() as u32] { out.extend(n.to_le_bytes()); }
    out.extend(b"JSON");
    out.extend(&j);
    out.extend((g.bin.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(&g.bin);
    out
}

#[test]
fn an_edited_object_is_read_as_a_viewer_would_or_refused() {
    let glb = build(&worm()).unwrap().glb;
    let node = |j: &Value, name: &str| j["nodes"].as_array().unwrap().iter().position(|n| n["name"] == name).unwrap();
    let load = |change: &dyn Fn(&mut Value)| GlbAsset::load(&rewritten(&glb, change));
    let seen = |g: &GlbAsset| g.scene(0, Some("leave"), 0.5, false).unwrap().meshes.iter().map(|m| m.positions.clone()).collect::<Vec<_>>();
    let plain = seen(&load(&|_| {}).unwrap());
    // The format has viewers ignore a skinned mesh's own place.
    let moved = load(&|j| { let k = node(j, "shell_LOD0"); j["nodes"][k]["translation"] = json!([5, 0, 0]); }).unwrap();
    assert_eq!(seen(&moved), plain);
    for (name, key, value, say) in [("shell_LOD1", "extras", json!({"globberator": {"object": "shell", "lod": 9}}), "no detail level 9"), ("shell_LOD0", "skin", Value::Null, "skeleton"),
        ("shell_LOD2", "extras", json!({"globberator": {"object": 3, "lod": 2}}), "no name")] {
        let e=load(&|j|{let k=node(j,name);j["nodes"][k][key]=value.clone();}).err().unwrap();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();let (code,path)=match say{"no detail level 9"=>("glb.objectLod","/extras/globberator/lod"),"skeleton"=>("glb.objectSkin","/skin"),_=>("glb.objectName","/extras/globberator/object")}; assert_eq!(d.code,code);assert!(d.path.ends_with(path));assert_eq!(d.id,name);assert!(d.received.is_some());
    }
    // Without the mark it is a mesh like any other.
    let bare = load(&|j| for n in j["nodes"].as_array_mut().unwrap() { if let Some(o) = n.as_object_mut() { o.remove("extras"); } }).unwrap();
    assert_eq!(bare.mesh_nodes().len(), 6);
}
