//! An outside model joins a recipe: fused, kept, mirrored and jointed.
use gb_core::Recipe;
use gb_tools::import::{import, Options};
use gb_tools::{build_asset, BuildOptions};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn horn() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/horn.obj") }
fn options() -> Options<'static> { Options { uid: "horn", node: None, size: Some(0.35), keep: false } }
fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("globberator-import-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn recipe(mut part: Value) -> Recipe {
    let mut r = gb_tools::ops::new_recipe("imported", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.014);
    part["mount"] = json!({"bind": ["r1", "r1", 0], "theta": 25, "depth": 1});
    part["mirror"] = json!(true);
    r["parts"] = json!([part]);
    Recipe::from_value(r).unwrap()
}
fn build(part: Value) -> gb_tools::BuildResult {
    build_asset(&recipe(part), &BuildOptions { anim: false, dense: true, ..Default::default() }).unwrap()
}

#[test]
fn a_closed_model_fuses_and_both_sides_match() {
    let (shape, report) = import(&horn(), &options()).unwrap();
    assert_eq!((report["mode"].as_str(), report["openEdges"].as_u64()), (Some("fuse"), Some(0)));
    assert!((report["size"][2].as_f64().unwrap() - 0.35).abs() < 1e-6);
    let a = build(shape).asset;
    let top = |s: f32| a.positions.chunks_exact(3).filter(|p| p[0] * s > 0.02).map(|p| p[1]).fold(0f32, f32::max);
    let trunk = 0.15 * 2.0;
    assert!(top(1.) > trunk + 0.1, "the horn stands above the trunk: {}", top(1.));
    assert!((top(1.) - top(-1.)).abs() < 0.005, "{} {}", top(1.), top(-1.));
    assert!(a.layout.meshes.is_empty());
}

#[test]
fn a_kept_model_keeps_every_triangle_facing_out_on_both_sides() {
    let (shape, report) = import(&horn(), &Options { keep: true, ..options() }).unwrap();
    let a = build(shape).asset;
    assert_eq!(a.layout.meshes.len(), 2);
    for m in &a.layout.meshes {
        assert_eq!(m.indices.len() / 3, report["triangles"].as_u64().unwrap() as usize);
        let p = |i: u32| [0, 1, 2].map(|k| m.positions[3 * i as usize + k] as f64);
        let volume: f64 = m.indices.chunks_exact(3).map(|t| { let (a, b, c) = (p(t[0]), p(t[1]), p(t[2])); gb_core::math::dot(a, gb_core::math::cross(b, c)) }).sum();
        assert!(volume > 0.);
    }
}

#[test]
fn a_model_bends_along_a_chain_in_either_mode() {
    for keep in [false, true] {
        let (mut shape, _) = import(&horn(), &Options { keep, ..options() }).unwrap();
        shape["params"]["chain"] = json!([[0, 0, 0], [0, 0.2, -0.03], [0, 0.27, -0.2]]);
        let a = build(shape).asset;
        let used = |name: &str| {
            let b = a.bones.iter().position(|b| b.name == name).unwrap() as u16;
            a.skin_index.iter().zip(&a.skin_weight).filter(|(i, w)| **i == b && **w > 0.5).count()
        };
        for bone in ["horn_L", "horn_1_L", "horn_R", "horn_1_R"] { assert!(used(bone) > 10, "{bone} keep={keep}: {}", used(bone)); }
    }
}

#[test]
fn an_open_model_is_kept_and_refused_as_clay() {
    let text = std::fs::read_to_string(horn()).unwrap();
    let at = text.rfind("\nf ").unwrap();
    let file = dir("open").join("open.obj");
    std::fs::write(&file, &text[..at + 1]).unwrap();
    let (mut shape, report) = import(&file, &options()).unwrap();
    assert_eq!(report["mode"], "keep");
    assert!(report.get("next").is_none());
    build(shape.clone());
    shape["params"]["shapes"][0].as_object_mut().unwrap().remove("keep");
    let e = build_asset(&recipe(shape), &BuildOptions { anim: false, dense: true, ..Default::default() }).err().unwrap();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("prims.openMesh","/params/shapes/0/mesh"));
    assert!(d.received.as_ref().unwrap().as_u64().unwrap()>0);
    assert_eq!(d.allowed["const"],0);
}

#[test]
fn an_exported_creature_comes_back_as_geometry() {
    let (shape, _) = import(&horn(), &options()).unwrap();
    let built = build(shape);
    let file = dir("glb").join("creature.glb");
    std::fs::write(&file, &built.glb).unwrap();
    let (_, report) = import(&file, &Options { size: None, ..options() }).unwrap();
    // The exported skin stands at rest, so its size is the build's own.
    let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for p in built.asset.positions.chunks_exact(3) { for k in 0..3 { lo[k] = lo[k].min(p[k]); hi[k] = hi[k].max(p[k]); } }
    for k in 0..3 { assert!((report["size"][k].as_f64().unwrap() - (hi[k] - lo[k]) as f64).abs() < 1e-3, "{k}: {}", report["size"]); }
    assert!(report["leftBehind"].as_array().unwrap().iter().any(|x| x == "rig and skin weights"));
}

#[test]
fn thin_pieces_are_flagged_only_when_fused() {
    let warned = |size: f64, keep: bool| !import(&horn(), &Options { size: Some(size), keep, ..options() }).unwrap().1["warnings"].as_array().unwrap().is_empty();
    assert!(!warned(0.35, false) && warned(0.03, false) && !warned(0.03, true));
}

/// A hand-written GLB: a glTF document and its binary chunk.
fn pack(mut doc: Value, bin: &[u8]) -> Vec<u8> {
    doc["asset"]["version"] = json!("2.0");
    if doc.get("buffers").is_none() { doc["buffers"] = json!([{"byteLength": bin.len()}]); }
    let mut js = serde_json::to_vec(&doc).unwrap();
    while js.len() % 4 != 0 { js.push(b' '); }
    let mut out = b"glTF".to_vec();
    for n in [2, 28 + js.len() + bin.len(), js.len()] { out.extend((n as u32).to_le_bytes()); }
    out.extend(b"JSON"); out.extend(js); out.extend((bin.len() as u32).to_le_bytes()); out.extend(b"BIN\0"); out.extend(bin);
    out
}
const BOX: [[f32; 3]; 8] = [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.], [0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]];
const FACES: [u16; 36] = [0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 3, 7, 6, 3, 6, 2, 0, 4, 7, 0, 7, 3, 1, 2, 6, 1, 6, 5];
/// A unit box at accessor 0 (positions) and 1 (indices), one mesh.
fn boxed(nodes: Value) -> (Value, Vec<u8>) {
    let mut bin: Vec<u8> = BOX.iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
    bin.extend(FACES.iter().flat_map(|x| x.to_le_bytes()));
    let roots: Vec<usize> = (0..nodes.as_array().unwrap().len()).filter(|i| !nodes.as_array().unwrap().iter().any(|n| n["children"].as_array().is_some_and(|c| c.contains(&json!(i))))).collect();
    (json!({"scene": 0, "scenes": [{"nodes": roots}], "nodes": nodes, "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 8, "type": "VEC3"}, {"bufferView": 1, "componentType": 5123, "count": 36, "type": "SCALAR"}],
        "bufferViews": [{"buffer": 0, "byteLength": 96}, {"buffer": 0, "byteOffset": 96, "byteLength": 72}]}), bin)
}
fn read(name: &str, bytes: &[u8]) -> anyhow::Result<(Value, Value)> {
    let file = dir(name).join(if bytes.starts_with(b"glTF") { "m.glb" } else { "m.obj" });
    std::fs::write(&file, bytes)?;
    import(&file, &Options { size: None, ..options() })
}
fn mesh(shape: &Value) -> gb_parts::mesh_shape::MeshShape { gb_parts::mesh_shape::MeshShape::from_json(&shape["params"]["shapes"][0]["mesh"]).unwrap() }
fn volume(shape: &Value) -> f64 {
    let m = mesh(shape);
    m.tris.iter().map(|t| { let [a, b, c] = t.map(|i| m.verts[i as usize]); gb_core::math::dot(a, gb_core::math::cross(b, c)) / 6. }).sum()
}
fn size(report: &Value) -> [f64; 3] { std::array::from_fn(|k| report["size"][k].as_f64().unwrap()) }

#[test]
fn node_transforms_nest_and_a_mirrored_node_still_faces_out() {
    let h = std::f64::consts::FRAC_1_SQRT_2;
    // Scaled 2 x 3 x 0.5, then turned a quarter about Z inside a parent twice the size.
    let (doc, bin) = boxed(json!([{"scale": [2, 2, 2], "translation": [5, 0, 0], "children": [1]}, {"mesh": 0, "rotation": [0, 0, h, h], "scale": [2, 3, 0.5]}]));
    let (shape, report) = read("nested", &pack(doc, &bin)).unwrap();
    for (got, want) in size(&report).iter().zip([6., 4., 1.]) { assert!((got - want).abs() < 1e-4, "{report}"); }
    assert!((volume(&shape) - 24.).abs() < 1e-3, "{}", volume(&shape));
    let (doc, bin) = boxed(json!([{"mesh": 0, "scale": [-1, 1, 1]}]));
    assert!((volume(&read("mirrored", &pack(doc, &bin)).unwrap().0) - 1.).abs() < 1e-6);
}

#[test]
fn sparse_positions_are_applied_with_and_without_a_base() {
    // Lift the box's top corners (2, 3, 6, 7) to y = 4.
    let over = |doc: &mut Value, bin: &mut Vec<u8>, ids: &[u16], to: &[[f32; 3]]| {
        let at = bin.len();
        bin.extend(ids.iter().flat_map(|x| x.to_le_bytes()));
        while bin.len() % 4 != 0 { bin.push(0); }
        let values = bin.len();
        bin.extend(to.iter().flatten().flat_map(|x| x.to_le_bytes()));
        doc["bufferViews"].as_array_mut().unwrap().extend([json!({"buffer": 0, "byteOffset": at, "byteLength": 2 * ids.len()}), json!({"buffer": 0, "byteOffset": values, "byteLength": 12 * to.len()})]);
        doc["accessors"][0]["sparse"] = json!({"count": ids.len(), "indices": {"bufferView": 2, "componentType": 5123}, "values": {"bufferView": 3}});
    };
    let (mut doc, mut bin) = boxed(json!([{"mesh": 0}]));
    let tall: Vec<[f32; 3]> = [2, 3, 6, 7].iter().map(|&i: &usize| [BOX[i][0], 4., BOX[i][2]]).collect();
    over(&mut doc, &mut bin, &[2, 3, 6, 7], &tall);
    let (shape, report) = read("sparse-base", &pack(doc.clone(), &bin)).unwrap();
    assert_eq!(size(&report), [1., 4., 1.]);
    assert!((volume(&shape) - 4.).abs() < 1e-6);
    // No base view: every corner but the origin comes from the overrides.
    let (mut bare, mut bin2) = boxed(json!([{"mesh": 0}]));
    over(&mut bare, &mut bin2, &[1, 2, 3, 4, 5, 6, 7], &BOX[1..]);
    bare["accessors"][0].as_object_mut().unwrap().remove("bufferView");
    assert!((volume(&read("sparse-bare", &pack(bare, &bin2)).unwrap().0) - 1.).abs() < 1e-6);
    // An override outside the accessor is an error, not a panic.
    doc["accessors"][0]["count"] = json!(7);
    let e=read("sparse-bad", &pack(doc,&bin)).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("glb.sparseIndex","/accessors/0/sparse/indices"));
    assert_eq!(d.received,Some(json!(7)));
    assert_eq!(d.allowed["exclusiveMaximum"],7);
}

#[test]
fn data_the_loader_cannot_reach_is_refused() {
    let (doc, bin) = boxed(json!([{"mesh": 0}]));
    let refused = |edit: &dyn Fn(&mut Value)| { let mut d = doc.clone(); edit(&mut d); read("refused",&pack(d,&bin)).unwrap_err() };
    for (edit,idx) in [(&(|d:&mut Value| { d["buffers"] = json!([{"byteLength":168},{"byteLength":96,"uri":"more.bin"}]); d["bufferViews"][0]["buffer"]=json!(1); }) as &dyn Fn(&mut Value),1),
        (&|d:&mut Value| d["buffers"]=json!([{"byteLength":168,"uri":"model.bin"}]),0)] {
        let e=refused(edit);
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("glb.externalBuffer","/bufferViews/0/buffer"));
        assert_eq!(d.received,Some(json!(idx)));
        assert_eq!(d.allowed["embedded"],true);
    }
    for x in ["KHR_draco_mesh_compression","KHR_mesh_quantization","VENDOR_new_geometry"] {
        let e=refused(&|d|d["extensionsRequired"]=json!([x]));
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("glb.importRequiredExtension","/extensionsRequired/0"));
        assert_eq!(d.received,Some(json!(x)));
    }
    let e=refused(&|d|d["nodes"][0]["extensions"]=json!({"EXT_mesh_gpu_instancing":{}}));
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("glb.importInstancing","/nodes/0/extensions/EXT_mesh_gpu_instancing"));
    assert_eq!(d.allowed["mustExist"],false);
    let mut looks = doc.clone();
    looks["extensionsRequired"] = json!(["KHR_materials_unlit"]);
    read("looks", &pack(looks, &bin)).unwrap();
}

#[test]
fn only_a_coarser_copy_of_the_same_piece_is_left_out() {
    let names = |nodes: &[&str]| {
        let (doc, bin) = boxed(json!(nodes.iter().enumerate().map(|(i, n)| json!({"name": n, "mesh": 0, "translation": [3 * i, 0, 0]})).collect::<Vec<_>>()));
        let r = read("lods", &pack(doc, &bin)).unwrap().1;
        let mut got: Vec<String> = r["meshes"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().into()).collect();
        got.sort();
        let mut out: Vec<String> = r["excluded"].as_array().unwrap().iter().map(|x| x["node"].as_str().unwrap().into()).collect();
        out.sort();
        (got.join(" "), out.join(" "))
    };
    let is = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(names(&["body_LOD0", "horn_LOD1"]), is("body_LOD0 horn_LOD1", ""));
    assert_eq!(names(&["body_LOD0", "body_LOD1", "horn_LOD1", "horn_LOD2"]), is("body_LOD0 horn_LOD1", "body_LOD1 horn_LOD2"));
    assert_eq!(names(&["horn", "horn_LOD1", "melodic"]), is("horn melodic", "horn_LOD1"));
    assert_eq!(names(&["horn_LOD0.001", "horn_LOD1.001", "horn_LOD1"]), is("horn_LOD0.001 horn_LOD1", "horn_LOD1.001"));
    assert_eq!(names(&["lod0", "lod1"]), is("lod0", "lod1"));
}

#[test]
fn explicit_native_alternates_import_like_legacy_mesh_roots() {
    use gb_gltf::{Document, Glb, Joint, Material, MeshData};
    let make = |name: &str, span: f32| MeshData {
        name: name.into(), positions: BOX.iter().flat_map(|p| [span*p[0], p[1], p[2]]).collect(),
        normals: [0., 1., 0.].repeat(8), joints: vec![1,0,0,0].repeat(8),
        weights: [1.,0.,0.,0.].repeat(8), indices: FACES.iter().map(|i| *i as u32).collect(),
        ..Default::default()
    };
    let d = Document {
        scene_name: "body".into(),
        joints: vec![Joint { name: "root".into(), parent: None, rest: [2.,0.,0.] },
            Joint { name: "child".into(), parent: Some(0), rest: [2.,1.,0.] }],
        meshes: vec![make("body_LOD0", 2.), make("body_LOD1", 1.)],
        material: Material::Clay { name:"coat".into(), roughness:0.5 },
        animations: vec![], scene_extras: None,
    };
    let legacy = Glb::parse(&d.to_glb().unwrap()).unwrap();
    let new = Glb::parse(&d.to_glb_with_lods().unwrap()).unwrap();
    assert_eq!(new.json["scenes"][0]["nodes"], json!([0,2]));
    let path = dir("native-alternates").join("native.glb");
    let do_import = |doc: &Value, bin: &[u8], node: Option<&str>| {
        std::fs::write(&path, pack(doc.clone(), bin)).unwrap();
        import(&path, &Options { node, size: None, ..options() })
    };
    for node in [None, Some("body_LOD1")] {
        let old = do_import(&legacy.json, &legacy.bin, node).unwrap();
        let got = do_import(&new.json, &new.bin, node).unwrap();
        assert_eq!(got, old, "selected {node:?} must retain exact rest skin and excluded report");
        assert_eq!(size(&got.1), if node.is_some() { [1.,1.,1.] } else { [2.,1.,1.] });
    }
    let mut extra = new.json.clone();
    extra["nodes"].as_array_mut().unwrap().push(json!({"mesh":0, "skin":0, "name":"unrelated"}));
    assert!(do_import(&extra, &new.bin, Some("unrelated")).is_err());
    assert_eq!(do_import(&extra, &new.bin, None).unwrap(), do_import(&new.json, &new.bin, None).unwrap());
    // Foreign files still follow their declared default scene; this is not a
    // general off-scene import facility.
    extra["asset"]["generator"] = json!("foreign");
    assert!(do_import(&extra, &new.bin, Some("body_LOD1")).is_err());
    // Malformed native alternate references are not silently instantiated.
    for ids in [json!([3,3]), json!([2]), json!([999]), json!([1]), json!([3,4])] {
        let mut bad = new.json.clone();
        bad["nodes"][2]["extensions"]["MSFT_lod"]["ids"] = ids;
        let error = do_import(&bad, &new.bin, None).unwrap_err();
        let d=error.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert!(matches!(d.code,"glb.lodDuplicate"|"glb.lodIndex"|"glb.lodAlternativeRoot"|"glb.lodAlternativeDetail"));
        assert!(d.path.starts_with("/nodes/2/extensions/MSFT_lod/ids/"));
        let k=d.path.rsplit('/').next().unwrap().parse::<usize>().unwrap();
        let got=d.received.as_ref().unwrap();
        assert_eq!(if got.is_object(){&got["node"]}else{got},&bad["nodes"][2]["extensions"]["MSFT_lod"]["ids"][k]);
    }
    let mut attached = new.json.clone();
    attached["nodes"][0]["children"].as_array_mut().unwrap().push(json!(3));
    let e=do_import(&attached,&new.bin,None).unwrap_err();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("glb.lodAlternativeRoot","/nodes/2/extensions/MSFT_lod/ids/0"));
    assert_eq!(d.received,Some(json!(3)));
    assert_eq!(d.allowed["meshRoot"],true);
}

#[test]
fn concave_faces_keep_their_outline() {
    // Prisms one deep, drawn as single faces: an L from its worst corner, and a comb.
    let prism = |outline: &[[f64; 2]], start: usize| {
        let n = outline.len();
        let mut t = String::new();
        for z in [0., 1.] { for p in outline { t += &format!("v {} {} {z}\n", p[0], p[1]); } }
        let ring = |back: bool| (0..n).map(|i| (i + start) % n).map(|i| if back { n - i } else { n + i + 1 }.to_string()).collect::<Vec<_>>().join(" ");
        t += &format!("f {}\nf {}\n", ring(false), ring(true));
        for i in 0..n { let j = (i + 1) % n; t += &format!("f {} {} {} {}\n", i + 1, j + 1, n + j + 1, n + i + 1); }
        t
    };
    let l = [[0., 0.], [3., 0.], [3., 1.], [1., 1.], [1., 3.], [0., 3.]];
    let comb = [[0., 0.], [5., 0.], [5., 3.], [4., 3.], [4., 1.], [3., 1.], [3., 3.], [2., 3.], [2., 1.], [1., 1.], [1., 3.], [0., 3.]];
    for (outline, area) in [(&l[..], 5.), (&comb[..], 11.)] {
        for start in 0..outline.len() {
            let (shape, report) = read("concave", prism(outline, start).as_bytes()).unwrap();
            assert_eq!(report["openEdges"], 0);
            assert!((volume(&shape) - area).abs() < 1e-5, "start {start}: {}", volume(&shape));
            // Every cap triangle stays inside: their unsigned areas add up to the outline's.
            let m = mesh(&shape);
            let cap: f64 = m.tris.iter().map(|t| t.map(|i| m.verts[i as usize])).filter(|t| t.iter().all(|p| p[2] > 0.49)).map(|[a, b, c]| 0.5 * ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs()).sum();
            assert!((cap - area).abs() < 1e-5, "start {start}: cap {cap}");
        }
    }
    // Outlines that cross themselves, lopsided and with loops that cancel out.
    for (corners, face) in [("0 0 0/1 1 0/1 0 0/0 2 0/-1 1 0", "f 1 2 3 4 5"), ("0 0 0/1 1 0/1 0 0/0 1 0", "f 1 2 3 4"), ("0 0 0/1 1 0/2 0 0/2 1 0/1 0 0/0 1 0", "f 1 2 3 4 5 6")] {
        let n = corners.split('/').count();
        let text = corners.split('/').map(|c| format!("v {c}\n")).collect::<String>() + face + "\n";
        let e=read("bow",text.as_bytes()).unwrap_err();
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("obj.crossedFace",format!("/lines/{}",n+1).as_str()));
        assert_eq!(d.allowed["simplePolygon"],true,"{face}");
    }
}

#[test]
fn a_damaged_file_is_an_error_and_never_a_panic() {
    let (doc, bin) = boxed(json!([{"mesh": 0}]));
    let whole = pack(doc.clone(), &bin);
    let fails = |bytes: &[u8]| read("damaged", bytes).expect_err("a damaged file imported");
    // Cut anywhere: as it lies on disk, and with the length header made to agree.
    for end in (4..whole.len()).step_by(3).chain([whole.len() - 1]) {
        fails(&whole[..end]);
        let mut agrees = whole[..end].to_vec();
        if end >= 12 { agrees[8..12].copy_from_slice(&(end as u32).to_le_bytes()); }
        fails(&agrees);
    }
    let mut cut = whole[..whole.len() - 8].to_vec();
    let n = cut.len() as u32;
    cut[8..12].copy_from_slice(&n.to_le_bytes());
    let e=fails(&cut);
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!(d.code,"glb.byteRange");
    let mut long = whole.clone();
    long[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
    let e=fails(&long);
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!(d.code,"glb.byteRange");
    assert_eq!(d.received.as_ref().unwrap()["length"],u32::MAX);
    // Descriptions that would otherwise loop over nothing.
    for (at, field, value) in [("accessors", "type", json!("VEC9")), ("bufferViews", "byteStride", json!(0))] {
        let mut d = doc.clone();
        d[at][0][field] = value;
        d["accessors"][0]["count"] = json!(u64::MAX);
        fails(&pack(d, &bin));
    }
}
