//! File validity, selected reader compatibility and actual exported visual
//! measurements, including external GLB controls.
#[path = "common/bodies.rs"]
mod bodies;
mod common;
use gb_core::Recipe;
use gb_gltf::{Animation, Channel, Document, Glb, Joint, Material, MeshData, Track};
use gb_render::scene::GlbAsset;
use gb_tools::validate::validate_file;
use serde_json::{json, Value};
use std::path::PathBuf;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("gb-check-glb-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn bytes(doc: &Value, bin: &[u8]) -> Vec<u8> {
    let mut json = serde_json::to_vec(doc).unwrap();
    while json.len() % 4 != 0 { json.push(b' '); }
    let mut bin = bin.to_vec();
    while bin.len() % 4 != 0 { bin.push(0); }
    let mut out = b"glTF".to_vec();
    for n in [2, 28 + json.len() + bin.len(), json.len()] { out.extend((n as u32).to_le_bytes()); }
    out.extend(b"JSON"); out.extend(&json);
    out.extend((bin.len() as u32).to_le_bytes()); out.extend(b"BIN\0"); out.extend(&bin);
    out
}

/// Add an accessor over new data and return its index.
fn accessor(doc: &mut Value, bin: &mut Vec<u8>, data: &[u8], mut desc: Value) -> usize {
    while bin.len() % 4 != 0 { bin.push(0); }
    let views = doc["bufferViews"].as_array_mut().unwrap();
    views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": data.len()}));
    desc["bufferView"] = json!(views.len() - 1);
    bin.extend(data);
    doc["buffers"][0]["byteLength"] = json!(bin.len());
    let all = doc["accessors"].as_array_mut().unwrap();
    all.push(desc);
    all.len() - 1
}

/// A flat square on one bone, as another tool would write it: nothing in the
/// file says which clips loop or stand on the ground. It sinks and stays down.
fn outside() -> (Value, Vec<u8>) {
    let track = |to: f32| Track { joint: 0, times: vec![0., 1.], channel: Channel::Translation(vec![[0.; 3], [0., to, 0.]]) };
    let doc = Document {
        scene_name: "outside".into(),
        joints: vec![Joint { name: "bone".into(), parent: None, rest: [0.; 3] }],
        meshes: vec![MeshData { name: "Slab".into(), positions: vec![0., 0., 0., 1., 0., 0., 0., 0., 1., 1., 0., 1.], normals: [0., 1., 0.].repeat(4),
            joints: vec![0; 16], weights: [1., 0., 0., 0.].repeat(4), indices: vec![0, 2, 1, 1, 2, 3], ..Default::default() }],
        material: Material::Clay { name: "plain".into(), roughness: 0.5 },
        animations: vec![Animation { name: "sink".into(), weights: None, extras: None, tracks: vec![track(-0.5)] }],
        scene_extras: None,
    }.to_glb().unwrap();
    let g = Glb::parse(&doc).unwrap();
    (g.json, g.bin)
}

fn run(name: &str, doc: &Value, bin: &[u8], expected: &[&str]) -> anyhow::Result<Value> {
    let path = dir(name).join("file.glb");
    std::fs::write(&path, bytes(doc, bin)).unwrap();
    validate_file(&path, &expected.iter().map(|s| s.to_string()).collect::<Vec<_>>())
}

fn low_at(g:&GlbAsset,clip:Option<&str>,t:f64)->f64 {
    g.scene(0,clip,t,false).unwrap().meshes.iter().flat_map(|m|m.positions.chunks_exact(3)).map(|p|p[1] as f64).fold(f64::INFINITY,f64::min)
}
fn ground_depth(g:&GlbAsset,clip:&str)->f64 {
    gb_tools::floor_measurements::measure(g,Some(clip)).unwrap()["clips"].as_array().unwrap().iter().filter_map(|c|c["thirdDepthM"].as_f64()).fold(0.,f64::max)
}

#[test]
fn unused_vertices_do_not_create_pieces_but_real_loose_boxes_do() {
    let dir = common::scratch("pieces-unused-vertex");
    for native in [false,true] {
        for loose in [false,true] {
            let mut positions = vec![
                0.,0.,0., 1.,0.,0., 1.,1.,0., 0.,1.,0.,
                0.,0.,1., 1.,0.,1., 1.,1.,1., 0.,1.,1.,
            ];
            let box_indices = vec![0,2,1,0,3,2,4,5,6,4,6,7,0,1,5,0,5,4,
                3,7,6,3,6,2,0,4,7,0,7,3,1,2,6,1,6,5];
            let mut indices = box_indices.clone();
            if loose {
                for v in positions.clone().chunks_exact(3) {
                    positions.extend([v[0]+4.,v[1],v[2]]);
                }
                indices.extend(box_indices.iter().map(|i| i+8));
            } else {
                // A real vertex in the accessor, 4 m away, with no index
                // referring to it. All vertex attributes have equal counts.
                positions.extend([4.,0.,0.]);
            }
            let n = positions.len()/3;
            let doc = Document {
                scene_name: "pieces".into(),
                joints: vec![Joint { name: "root".into(), parent: None, rest: [0.;3] }],
                meshes: vec![MeshData { name:"box".into(), positions, indices,
                    normals:[0.,1.,0.].repeat(n), joints:vec![0;4*n], weights:[1.,0.,0.,0.].repeat(n), ..Default::default() }],
                material: Material::Clay { name:"plain".into(), roughness:0.5 },
                animations: vec![], scene_extras: native.then(||json!({"clayVoxelM":0.01})),
            }.to_glb().unwrap();
            let p = dir.join(format!("box-{native}-{loose}.glb"));
            std::fs::write(&p, doc).unwrap();
            let out = dir.join(format!("checked-{native}-{loose}"));
            let valid=validate_file(&p,&[]).unwrap();
            assert_eq!(valid["valid"],true,"{valid}");
            let reply=common::cli(&["render","--glb",p.to_str().unwrap(),"--show","pieces","--out",out.to_str().unwrap(),"--views","side","--size","128x128"]).unwrap();
            let row=&reply["show"]["measurement"];
            assert_eq!(row["components"],if loose{2}else{1},"{reply}");
            assert_eq!(row["measuredFaces"],if loose{24}else{12},"{row}");
            assert!(row["componentRows"].as_array().unwrap().iter().all(|r|r["triangles"]==12),"{row}");
            assert!(std::path::Path::new(reply["contactSheet"].as_str().unwrap()).is_file());

        }
    }
}

#[test]
fn exported_file_and_recipe_agree_on_explicit_contract_measurements() {
    let mut r=bodies::walker("walker");
    r["expectations"]=json!({"clips":["idle","walk"]});
    let recipe=Recipe::from_value(r).unwrap();
    let opts=gb_tools::BuildOptions{voxel:Some(0.016),texture:64,ao_rays:4,clips:Some(vec!["idle".into(),"walk".into()]),..Default::default()};
    let out=dir("recipe");
    let v=gb_tools::cmd::write_build(&recipe,&opts,&out,Some("walker"),true).unwrap();
    let report:Value=serde_json::from_slice(&std::fs::read(v["report"].as_str().unwrap()).unwrap()).unwrap();
    let path=PathBuf::from(v["glb"].as_str().unwrap());
    let file=validate_file(&path,&["idle".into(),"walk".into()]).unwrap();
    assert_eq!(file["validation"]["errors"],report["validation"]["errors"]);
    assert_eq!(file["valid"],true);
    assert_eq!(file["requiredClipsReadable"],true);
    let glb=GlbAsset::load(&std::fs::read(&path).unwrap()).unwrap();
    assert!(gb_tools::validate::socket_findings(&glb).is_empty());
    let with=gb_tools::behavior::declared_joint_motion(&glb,Some(&recipe),None);
    let without=gb_tools::behavior::declared_joint_motion(&glb,None,None);
    assert_eq!(with["clips"],without["clips"]);
    assert_eq!(with["sourceMatch"],true);
    let mut with=gb_tools::support_measurements::measure(&glb,Some(&recipe),None).unwrap();
    let without=gb_tools::support_measurements::measure(&glb,None,None).unwrap();
    for clip in with["clips"].as_object_mut().unwrap().values_mut() {
        for row in clip.as_object_mut().into_iter().flatten().filter_map(|(_,r)|r.as_object_mut()) {
            for k in ["legLengthM","slideOfLeg","sinkOfLeg"] { row.remove(k); }
        }
    }
    assert_eq!(with["clips"],without["clips"]);
    assert_eq!(with["supportClassification"],without["supportClassification"]);
    let mpu=report["metersPerUnit"].as_f64().unwrap();
    let voxel=glb.glb.json["scenes"][0]["extras"]["globberator"]["clayVoxelM"].as_f64().unwrap();
    assert!((voxel-0.016*mpu).abs()<1e-6,"{voxel}");
}

#[test]
fn file_validity_is_independent_of_ground_or_loop_intent() {
    let (mut doc,bin)=outside();
    let v=run("silent",&doc,&bin,&["sink"]).unwrap();
    assert_eq!(v["valid"],true,"{v}");
    assert_eq!(v["requiredClipsReadable"],true);
    let g=GlbAsset::load(&bytes(&doc,&bin)).unwrap();
    assert_eq!(low_at(&g,Some("sink"),0.),0.);
    assert_eq!(low_at(&g,Some("sink"),1.),-0.5);
    let v=run("missing",&doc,&bin,&["sink","walk"]).unwrap();
    assert_eq!(v["valid"],true);
    assert_eq!(v["requiredClipsReadable"],false);
    assert_eq!(v["missingRequiredClips"],json!(["walk"]));
    // Explicit loop/ground intent does not change file validity, and the
    // same actual pose still sinks half a metre.
    doc["animations"][0]["extras"]=json!({"globberator":{"loop":true,"grounded":true}});
    let v=run("promised",&doc,&bin,&["sink"]).unwrap();
    assert_eq!(v["valid"],true);assert_eq!(v["requiredClipsReadable"],true);
    let g=GlbAsset::load(&bytes(&doc,&bin)).unwrap();
    assert_eq!(ground_depth(&g,"sink"),0.5);
}

#[test]
fn clips_that_cannot_be_played_are_named_and_never_pass_for_a_required_one() {
    let (mut doc, bin) = outside();
    let mut morph = doc["animations"][0].clone();
    morph["name"] = json!("smile");
    morph["channels"][0]["target"]["path"] = json!("weights");
    let twin = doc["animations"][0].clone();
    doc["animations"].as_array_mut().unwrap().extend([morph, twin]);
    for required in [false,true] {
        let expected=if required {&["smile"][..]}else{&[][..]};
        let v=run("morph",&doc,&bin,expected).unwrap();
        if required {
            let u=v["unplayableRequiredClips"].as_array().unwrap();
            assert_eq!(u.len(),1);
            assert_eq!(u[0]["clip"],"smile");
            assert_eq!(u[0]["diagnostic"]["code"],"glb.morphChannel");
            assert_eq!(u[0]["diagnostic"]["path"],"/animations/1/channels/0/target/path");
            assert_eq!(u[0]["diagnostic"]["received"]["targets"],0);
            assert_eq!(u[0]["diagnostic"]["allowed"]["targets"]["minimum"],1);
            assert_eq!(v["requiredClipsReadable"],false);
        } else {assert_eq!(v["unplayableRequiredClips"],json!([]));}
        let validation=&v["validation"];
        let validator=validation["validator"].as_str().unwrap();
        if validator.starts_with("Khronos glTF Validator ") {
            assert_eq!(validation["errors"],2,"{validation}");
            let messages=validation["messages"].as_array().unwrap();
            for code in ["ANIMATION_CHANNEL_TARGET_NODE_WEIGHTS_NO_MORPHS","ANIMATION_SAMPLER_OUTPUT_ACCESSOR_INVALID_FORMAT"] {
                assert!(messages.iter().any(|m|m.as_str().is_some_and(|m|m.starts_with(&format!("error {code} ")))),"{validation}");
            }
            assert_eq!(v["valid"],false);
            assert_eq!(v["readCompatibility"]["status"],"not assessed");
        } else {
            assert!(validator.starts_with("structural only "),"{validation}");
            assert_eq!(validation["errors"],0,"{validation}");
            assert_eq!(v["valid"],true);
            assert_eq!(v["requiredClipsReadable"],!required,"{v}");
        }
    }
    let duplicate=run("duplicate",&doc,&bin,&["sink"]).unwrap();
    let u=duplicate["unplayableRequiredClips"].as_array().unwrap();
    assert_eq!(u.len(),1);
    assert_eq!(u[0]["clip"],"sink");
    assert_eq!(u[0]["diagnostic"]["code"],"glb.ambiguousClip");
    assert_eq!(u[0]["diagnostic"]["path"],"/animations");
    assert_eq!(u[0]["diagnostic"]["received"],json!({"name":"sink","count":2}));
    assert_eq!(u[0]["diagnostic"]["allowed"]["count"]["const"],1);
    assert_eq!(duplicate["requiredClipsReadable"],false);

}

#[test]
fn unsupported_or_invalid_files_report_specific_reader_or_structure_evidence() {
    let (doc,bin)=outside();
    let edit=|f:&dyn Fn(&mut Value)| {let mut d=doc.clone();f(&mut d);run("refused",&d,&bin,&[]).unwrap()};
    let mesh=|d:&mut Value,k:&str,v:Value|d["meshes"][0]["primitives"][0][k]=v;
    for (codes,f) in [
        (&["glb.reviewExtension"][..],&(|d:&mut Value|d["extensionsRequired"]=json!(["KHR_draco_mesh_compression"])) as &dyn Fn(&mut Value)),
        (&["glb.primitiveMode"][..],&|d|mesh(d,"mode",json!(0))),
        (&["glb.pairedAttribute","glb.reviewInfluenceCount"][..],&|d|{let a=d["meshes"][0]["primitives"][0]["attributes"]["JOINTS_0"].clone();d["meshes"][0]["primitives"][0]["attributes"]["JOINTS_1"]=a;}),
        (&["glb.reference"][..],&|d|mesh(d,"indices",json!(999))),
        (&["glb.childIndex","glb.reference"][..],&|d|d["nodes"][0]["children"]=json!([999])),
        (&["glb.reviewNoMesh"][..],&|d|for n in d["nodes"].as_array_mut().unwrap(){n.as_object_mut().unwrap().remove("mesh");}),
    ] {
        let v=edit(f);
        assert!(v["valid"]==false||v["readCompatibility"]["status"]=="unsupported","{v}");
        let diagnostics=v["validation"]["diagnostics"].as_array().unwrap();
        let compatibility=&v["readCompatibility"]["diagnostic"];
        if !diagnostics.is_empty() || !compatibility.is_null() {
            assert!(diagnostics.iter().chain(std::iter::once(compatibility)).any(|d|d["code"].as_str().is_some_and(|code|codes.contains(&code))),"wanted {codes:?}: {v}");
        }else{
            // The optional external spec validator may reject an otherwise
            // readable input before native compatibility can be assessed.
            assert!(v["validation"]["errors"].as_u64().unwrap()>0);
            assert_eq!(v["readCompatibility"]["status"],"not assessed");
        }
    }
}

/// Matrix nodes, stepped and curved keys and byte weights, as other exporters write them.
#[test]
fn the_reader_plays_what_other_exporters_write() {
    let (doc, bin) = outside();
    let height = |doc: &Value, bin: &[u8], clip: Option<&str>, t: f64| {
        let s = GlbAsset::load(&bytes(doc, bin)).unwrap().scene(0, clip, t, false).unwrap();
        s.meshes[0].positions[1] as f64
    };
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-6, "{a} is not {b}");
    near(height(&doc, &bin, Some("sink"), 0.5), -0.25);
    let mut step = doc.clone();
    step["animations"][0]["samplers"][0]["interpolation"] = json!("STEP");
    near(height(&step, &bin, Some("sink"), 0.99), 0.0);
    near(height(&step, &bin, Some("sink"), 1.0), -0.5);
    // Leaves level and arrives at speed 3: the cubic is worked out by hand.
    let (mut curve, mut more) = (doc.clone(), bin.clone());
    let keys: Vec<u8> = [[0f32; 3], [0.; 3], [0.; 3], [0., 3., 0.], [0., -0.5, 0.], [0.; 3]].iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
    let k = accessor(&mut curve, &mut more, &keys, json!({"componentType": 5126, "count": 6, "type": "VEC3"}));
    curve["animations"][0]["samplers"][0]["output"] = json!(k);
    curve["animations"][0]["samplers"][0]["interpolation"] = json!("CUBICSPLINE");
    near(height(&curve, &more, Some("sink"), 0.5), 0.5 * -0.5 + (0.125 - 0.25) * 3.0);
    near(height(&curve, &more, Some("sink"), 1.0), -0.5);
    // Weights as bytes, where 255 means 1.
    let (mut small, mut more) = (doc.clone(), bin.clone());
    let k = accessor(&mut small, &mut more, &[255u8, 0, 0, 0].repeat(4), json!({"componentType": 5121, "normalized": true, "count": 4, "type": "VEC4"}));
    small["meshes"][0]["primitives"][0]["attributes"]["WEIGHTS_0"] = json!(k);
    near(height(&small, &more, Some("sink"), 1.0), -0.5);
    // The bone placed by a matrix, one unit up.
    let mut placed = doc.clone();
    let bone = placed["nodes"].as_array().unwrap().iter().position(|n| n["name"] == "bone").unwrap();
    for k in ["translation", "rotation", "scale"] { placed["nodes"][bone].as_object_mut().unwrap().remove(k); }
    placed["nodes"][bone]["matrix"] = json!([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 1, 0, 1]);
    near(height(&placed, &bin, None, 0.0), 1.0);
}

/// Bytes for a list of points.
fn points(p: &[[f32; 3]]) -> Vec<u8> { p.iter().flatten().flat_map(|x| x.to_le_bytes()).collect() }

#[test]
fn an_invalid_file_fails_with_a_report() {
    let (mut doc, mut bin) = outside();
    let half: Vec<u8> = [0.5f32, 0., 0., 0.].repeat(4).iter().flat_map(|x| x.to_le_bytes()).collect();
    let k = accessor(&mut doc, &mut bin, &half, json!({"componentType": 5126, "count": 4, "type": "VEC4"}));
    doc["meshes"][0]["primitives"][0]["attributes"]["WEIGHTS_0"] = json!(k);
    let v = run("invalid", &doc, &bin, &["sink", "walk"]).unwrap();
    assert_eq!(v["valid"],false,"{v}");
    assert!(v["validation"]["errors"].as_u64().unwrap()>0);
    assert_eq!(v["readCompatibility"]["status"],"not assessed");
    assert_eq!(v["requiredClipsReadable"],false);
}

#[test]
fn a_shape_set_by_morph_weights_is_the_shape_checked() {
    let (mut doc, mut bin) = outside();
    let k = accessor(&mut doc, &mut bin, &points(&[[0., -0.25, 0.]; 4]), json!({"componentType": 5126, "count": 4, "type": "VEC3", "min": [0, -0.25, 0], "max": [0, -0.25, 0]}));
    doc["meshes"][0]["primitives"][0]["targets"] = json!([{"POSITION": k}]);
    // Holds still on the ground, so only the morph can take it below.
    for s in doc["animations"][0]["channels"].as_array_mut().unwrap() { s["target"]["path"] = json!("scale"); }
    let ones = accessor(&mut doc, &mut bin, &points(&[[1.; 3]; 2]), json!({"componentType": 5126, "count": 2, "type": "VEC3"}));
    doc["animations"][0]["samplers"][0]["output"] = json!(ones);
    doc["animations"][0]["extras"] = json!({"globberator": {"loop": true, "grounded": true}});
    let low = |d: &Value| GlbAsset::load(&bytes(d, &bin)).unwrap().scene(0, None, 0.0, false).unwrap().meshes[0].positions[1];
    assert_eq!(low(&doc),0.);
    assert_eq!(ground_depth(&GlbAsset::load(&bytes(&doc,&bin)).unwrap(),"sink"),0.);
    assert_eq!(run("morph-off",&doc,&bin,&[]).unwrap()["valid"],true);
    let mut set = doc.clone();
    set["meshes"][0]["weights"] = json!([1.0]);
    assert_eq!(low(&set),-0.25);
    assert_eq!(ground_depth(&GlbAsset::load(&bytes(&set,&bin)).unwrap(),"sink"),0.25);
    assert_eq!(run("morph-on",&set,&bin,&[]).unwrap()["valid"],true);
    // The node's own weights win over the mesh's.
    let node = set["nodes"].as_array().unwrap().iter().position(|n| n.get("mesh").is_some()).unwrap();
    set["nodes"][node]["weights"] = json!([0.0]);
    assert_eq!(low(&set),0.);
    assert_eq!(ground_depth(&GlbAsset::load(&bytes(&set,&bin)).unwrap(),"sink"),0.);
    assert_eq!(run("morph-node",&set,&bin,&[]).unwrap()["valid"],true);
}

/// The still square with two shapes, `up` by 0.4 and `down` by 0.25, played by
/// `keys` rows of two weights at the times 0, 1, 2, ...
fn shaped(how: &str, rows: &[[f32; 2]]) -> (Value, Vec<u8>) {
    let (mut doc, mut bin) = outside();
    let f32s = |v: &[f32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let targets: Vec<Value> = [0.4f32, -0.25].iter().map(|y| {
        json!({"POSITION": accessor(&mut doc, &mut bin, &points(&[[0., *y, 0.]; 4]), json!({"componentType": 5126, "count": 4, "type": "VEC3", "min": [0, y, 0], "max": [0, y, 0]}))})
    }).collect();
    doc["meshes"][0]["primitives"][0]["targets"] = json!(targets);
    doc["meshes"][0]["extras"] = json!({"targetNames": ["up", "down"]});
    let count = if how == "CUBICSPLINE" { rows.len() / 3 } else { rows.len() };
    let times: Vec<f32> = (0..count).map(|i| i as f32).collect();
    let input = accessor(&mut doc, &mut bin, &f32s(&times), json!({"componentType": 5126, "count": count, "type": "SCALAR", "min": [0], "max": [count - 1]}));
    let output = accessor(&mut doc, &mut bin, &f32s(&rows.concat()), json!({"componentType": 5126, "count": rows.len() * 2, "type": "SCALAR"}));
    let node = doc["nodes"].as_array().unwrap().iter().position(|n| n.get("mesh").is_some()).unwrap();
    doc["animations"][0] = json!({"name": "swell", "samplers": [{"input": input, "output": output, "interpolation": how}],
        "channels": [{"sampler": 0, "target": {"node": node, "path": "weights"}}], "extras": {"globberator": {"loop": true, "grounded": true}}});
    (doc, bin)
}

#[test]
fn shape_only_motion_exposes_actual_endpoint_and_floor_differences() {
    let (mut doc,bin)=shaped("LINEAR",&[[0.,0.],[1.,0.]]);
    let g=GlbAsset::load(&bytes(&doc,&bin)).unwrap();
    assert_eq!(doc["meshes"][0]["extras"]["targetNames"],json!(["up","down"]));
    assert!((low_at(&g,Some("swell"),1.)-low_at(&g,Some("swell"),0.)-0.4).abs()<1e-6);
    assert_eq!(run("snaps",&doc,&bin,&["swell"]).unwrap()["requiredClipsReadable"],true);
    doc["animations"][0]["extras"]["globberator"]["loop"]=json!(false);
    assert_eq!(run("once",&doc,&bin,&["swell"]).unwrap()["requiredClipsReadable"],true);
    let (doc,bin)=shaped("LINEAR",&[[0.,0.],[1.,0.],[0.,0.]]);
    let g=GlbAsset::load(&bytes(&doc,&bin)).unwrap();
    assert_eq!(low_at(&g,Some("swell"),0.),low_at(&g,Some("swell"),2.));
    assert_eq!(run("closes",&doc,&bin,&["swell"]).unwrap()["requiredClipsReadable"],true);
    let (doc,bin)=shaped("LINEAR",&[[0.,0.],[0.,1.],[0.,0.]]);
    let g=GlbAsset::load(&bytes(&doc,&bin)).unwrap();
    assert_eq!(low_at(&g,Some("swell"),0.),low_at(&g,Some("swell"),2.));
    assert_eq!(ground_depth(&g,"swell"),0.25);
}

#[test]
fn several_shapes_play_between_their_keys_as_the_file_says() {
    let height = |(doc, bin): &(Value, Vec<u8>), t: f64| GlbAsset::load(&bytes(doc, bin)).unwrap().scene(0, Some("swell"), t, false).unwrap().meshes[0].positions[1] as f64;
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-6, "{a} is not {b}");
    let line = shaped("LINEAR", &[[0., 1.], [1., 0.]]);
    near(height(&line, 0.25), 0.25 * 0.4 - 0.75 * 0.25);
    let step = shaped("STEP", &[[0., 1.], [1., 0.]]);
    near(height(&step, 0.75), -0.25);
    near(height(&step, 1.0), 0.4);
    // In-tangents, values and out-tangents for each key: `up` arrives at speed 2.
    let curve = shaped("CUBICSPLINE", &[[0., 0.], [0., 1.], [0., 0.], [2., 0.], [1., 0.], [0., 0.]]);
    near(height(&curve, 0.5), (0.5 + (0.125 - 0.25) * 2.0) * 0.4 - 0.5 * 0.25);
}

#[test]
fn a_rigid_moving_part_exposes_its_endpoint_displacement() {
    let (mut doc, bin) = outside();
    let nodes = doc["nodes"].as_array_mut().unwrap();
    let node = nodes.iter().position(|n| n.get("mesh").is_some()).unwrap();
    nodes[node].as_object_mut().unwrap().remove("skin");
    let a = doc["meshes"][0]["primitives"][0]["attributes"].as_object_mut().unwrap();
    a.remove("JOINTS_0"); a.remove("WEIGHTS_0");
    doc["animations"][0]["channels"][0]["target"]["node"] = json!(node);
    doc["animations"][0]["extras"] = json!({"globberator": {"loop": true, "grounded": false}});
    let g=GlbAsset::load(&bytes(&doc,&bin)).unwrap();
    let pos=|name:&str,t:f64|g.joint_positions(Some("sink"),t).unwrap().into_iter().find(|(n,_)|n==name).unwrap().1;
    assert!((pos("Slab",1.)[1]-pos("Slab",0.)[1]+0.5).abs()<1e-6);
    assert_eq!(run("rigid",&doc,&bin,&["sink"]).unwrap()["requiredClipsReadable"],true);
    // Naming the travelling node root still produces the same actual motion.
    doc["nodes"][node]["name"]=json!("root");
    let travel=GlbAsset::load(&bytes(&doc,&bin)).unwrap();
    assert_eq!(low_at(&travel,Some("sink"),1.),-0.5);
    assert_eq!(run("travel",&doc,&bin,&["sink"]).unwrap()["requiredClipsReadable"],true);
}

#[test]
fn a_clip_keeps_its_partly_declared_intent_without_a_quality_verdict() {
    let (mut doc,bin)=outside();
    for says in ["loop","grounded"] {
        for value in [true,false] {
            doc["animations"][0]["extras"]=json!({"globberator":{says:value}});
            let v=run("half",&doc,&bin,&["sink"]).unwrap();
            assert_eq!(v["valid"],true,"{v}");
            assert_eq!(v["requiredClipsReadable"],true);
            let g=GlbAsset::load(&bytes(&doc,&bin)).unwrap();
            let other=if says=="loop"{"grounded"}else{"loop"};
            let meta=&g.glb.json["animations"][0]["extras"]["globberator"];
            assert_eq!(meta[says],value);assert!(meta.get(other).is_none());
            assert_eq!(low_at(&g,Some("sink"),1.),-0.5);
        }
    }
}

#[test]
fn an_unused_unsupported_clip_does_not_block_rest_or_another_clip() {
    let (mut doc,bin)=outside();
    let mut blink=doc["animations"][0].clone();
    blink["name"]=json!("blink");
    // This asset has no morph targets. The clip is unsupported; its rest
    // geometry and separately authored translation remain perfectly readable.
    blink["channels"][0]["target"]["path"]=json!("weights");
    doc["animations"].as_array_mut().unwrap().push(blink);
    let glb=GlbAsset::load(&bytes(&doc,&bin)).unwrap().with_source(std::path::Path::new("mixture.glb"));
    let valid=glb.scene(0,Some("sink"),0.5,false).unwrap().meshes[0].positions.clone();
    assert!(glb.scene(0,None,0.,false).is_ok());
    let error=glb.scene(0,Some("blink"),0.5,false).err().unwrap();
    let d=error.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert!(matches!(d.code,"glb.noMorphTargets"|"glb.index"|"glb.reference"));
    assert!(d.path.starts_with("/animations/1/channels/0"));
    assert_eq!(glb.scene(0,Some("sink"),0.5,false).unwrap().meshes[0].positions,valid);
}

/// Files from other exporters can have readable geometry even with imperfect
/// container metadata or texture features the native renderer does not use.
#[test]
fn readable_exporter_quirks_keep_the_same_geometry_and_playback() {
    use gb_tools::{import, render};
    let (doc,bin)=outside();
    let pos=doc["meshes"][0]["primitives"][0]["attributes"]["POSITION"].as_u64().unwrap() as usize;
    let view=doc["accessors"][pos]["bufferView"].as_u64().unwrap() as usize;
    let mut cases:Vec<(&str,Vec<u8>,Vec<u8>)>=vec![];
    let clean=bytes(&doc,&bin);
    for (label,n) in [("trailing-two",2),("trailing-four",4)] {
        let mut b=clean.clone(); b.resize(b.len()+n,0);
        let size=b.len() as u32; b[8..12].copy_from_slice(&size.to_le_bytes());
        cases.push((label,clean.clone(),b));
    }
    let mut j=doc.clone();j["buffers"][0].as_object_mut().unwrap().remove("byteLength");
    cases.push(("missing-buffer-length",clean.clone(),bytes(&j,&bin)));
    j["buffers"][0]["byteLength"]=json!(bin.len()+4);
    cases.push(("long-buffer-length",clean.clone(),bytes(&j,&bin)));
    j["buffers"][0]["byteLength"]=json!(bin.len()-1);
    cases.push(("short-buffer-length",clean.clone(),bytes(&j,&bin)));
    let mut j=doc.clone();j["bufferViews"][view].as_object_mut().unwrap().remove("buffer");
    cases.push(("missing-view-buffer",clean.clone(),bytes(&j,&bin)));
    let mut j=doc.clone();j["bufferViews"][view]["byteLength"]=json!(j["bufferViews"][view]["byteLength"].as_u64().unwrap()-1);
    cases.push(("short-view",clean.clone(),bytes(&j,&bin)));
    let mut j=doc.clone();j["bufferViews"][view].as_object_mut().unwrap().remove("byteLength");
    cases.push(("missing-view-length",clean.clone(),bytes(&j,&bin)));
    let mut j=doc.clone(); let leaf=j["nodes"].as_array_mut().unwrap().iter_mut().find(|n|n.get("children").is_none()).unwrap();
    leaf["children"]=Value::Null;
    cases.push(("null-children",clean.clone(),bytes(&j,&bin)));
    let mut j=doc.clone();j["accessors"][pos]["normalized"]=json!(true);
    cases.push(("float-normalized",clean.clone(),bytes(&j,&bin)));
    let mut b=bin.clone();
    let ji=doc["meshes"][0]["primitives"][0]["attributes"]["JOINTS_0"].as_u64().unwrap() as usize;
    let ja=&doc["accessors"][ji]; let jv=&doc["bufferViews"][ja["bufferView"].as_u64().unwrap() as usize];
    let width=match ja["componentType"].as_u64().unwrap(){5121=>1,5123=>2,_=>panic!("test joint format")};
    let offset=jv["byteOffset"].as_u64().unwrap_or(0) as usize+ja["byteOffset"].as_u64().unwrap_or(0) as usize;
    b[offset+width]=1; // the second slot has weight zero
    cases.push(("unused-joint-slot",clean.clone(),bytes(&doc,&b)));
    let mut j=doc.clone(); let mut b=bin.clone();
    let f=|vals: &[f32]| vals.iter().flat_map(|v|v.to_le_bytes()).collect::<Vec<_>>();
    let ti=accessor(&mut j,&mut b,&f(&[0.,0.,1.]),json!({"componentType":5126,"count":3,"type":"SCALAR","min":[0.],"max":[1.]}));
    let oi=accessor(&mut j,&mut b,&f(&[0.,0.,0.,0.,0.,0.,0.,-0.5,0.]),json!({"componentType":5126,"count":3,"type":"VEC3"}));
    j["animations"][0]["samplers"][0]["input"]=json!(ti);j["animations"][0]["samplers"][0]["output"]=json!(oi);
    cases.push(("duplicate-clock",clean.clone(),bytes(&j,&b)));
    let mut j=doc.clone();j["images"]=json!([{"uri":"color.png"}]);j["textures"]=json!([{"source":0}]);
    j["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"]=json!({"index":0});
    cases.push(("external-color",clean.clone(),bytes(&j,&bin)));
    j["images"]=json!([{"uri":"color.webp"}]);j["extensionsUsed"]=json!(["EXT_texture_webp"]);
    j["textures"]=json!([{"extensions":{"EXT_texture_webp":{"source":0}}}]);
    cases.push(("webp-only",clean.clone(),bytes(&j,&bin)));
    // With a real base map, an external normal map is still left out.
    let mut j=doc.clone();let mut b=bin.clone();
    let png=gb_render::image::Image::new(2,2,[180,150,120]).png();
    let vs=j["bufferViews"].as_array_mut().unwrap();let vi=vs.len();
    vs.push(json!({"buffer":0,"byteOffset":b.len(),"byteLength":png.len()}));b.extend(png);
    j["buffers"][0]["byteLength"]=json!(b.len());j["images"]=json!([{"bufferView":vi,"mimeType":"image/png"}]);
    j["textures"]=json!([{"source":0}]);j["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"]=json!({"index":0});
    let base=bytes(&j,&b);j["images"].as_array_mut().unwrap().push(json!({"uri":"normal.png"}));
    j["textures"].as_array_mut().unwrap().push(json!({"source":1}));j["materials"][0]["normalTexture"]=json!({"index":1});
    cases.push(("external-normal",base,bytes(&j,&b)));
    let folder=dir("readable-quirks");
    for (label,clean,quirk) in cases {
        let a=folder.join(label).join("clean");let b=folder.join(label).join("quirk");
        for d in [&a,&b]{std::fs::create_dir_all(d).unwrap();}
        let a=a.join("file.glb");let b=b.join("file.glb");
        std::fs::write(&a,&clean).unwrap();std::fs::write(&b,&quirk).unwrap();
        let actual=render::Source::from_glb(&b,0).unwrap_or_else(|e|panic!("{label}: {e:#}"));let expected=render::Source::from_glb(&a,0).unwrap();
        let args=render::RenderArgs{width:128,height:128,..Default::default()};
        for t in [0.,0.5,1.] {
            let got=actual.scene(Some("sink"),t,None).unwrap_or_else(|e|panic!("{label}: {e:#}"));let want=expected.scene(Some("sink"),t,None).unwrap();
            assert_eq!(got.meshes[0].positions,want.meshes[0].positions,"{label} at {t}");
            let got=render::render_one(&actual,"top",Some("sink"),t,&args).unwrap();let want=render::render_one(&expected,"top",Some("sink"),t,&args).unwrap();
            assert_eq!(got.px,want.px,"{label} at {t}");
        }
        let o=import::Options{uid:"slab",node:None,size:None,keep:true};
        assert_eq!(import::import(&b,&o).unwrap_or_else(|e|panic!("{label}: {e:#}")).0,import::import(&a,&o).unwrap().0,"{label}");
        let got=validate_file(&b,&[]).unwrap_or_else(|e|panic!("{label}: {e:#}"));
        assert!(got["validation"]["errors"].is_number(),"{label}: {got}");
        assert!(got.get("pass").is_none(),"{got}");
        assert_eq!(actual.duration("sink").unwrap(),expected.duration("sink").unwrap(),"{label}");
    }
}

#[test]
fn hierarchy_errors_describe_the_actual_problem() {
    let (mut doc,bin)=outside();
    let n=doc["nodes"].as_array().unwrap().iter().position(|n|n["name"]=="bone").unwrap();
    doc["nodes"][n]["children"]=json!([n]);
    let checked=run("cycle",&doc,&bin,&[]).unwrap();
    assert_eq!(checked["valid"],false);
    let diagnostics=checked["validation"]["diagnostics"].as_array().unwrap();
    let d=diagnostics.iter().find(|d|d["code"]=="glb.hierarchyCycle").unwrap();
    assert_eq!(d["path"],"/nodes");
    assert!(d["received"]["ordered"].as_u64().unwrap()<d["received"]["nodes"].as_u64().unwrap());
    assert!(!diagnostics.iter().any(|d|d["code"]=="glb.multipleParents"));
    let (mut doc,bin)=outside();
    doc["nodes"][0]["rotation"]=json!([0.,0.,0.]);
    let folder=dir("node-diagnostic");let path=folder.join("file.glb");
    std::fs::write(&path,bytes(&doc,&bin)).unwrap();
    let o=gb_tools::import::Options{uid:"slab",node:None,size:None,keep:true};
    let err=gb_tools::import::import(&path,&o).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("glb.nodeTransform","/nodes/0/rotation"));
    assert_eq!(d.received,Some(json!([0.,0.,0.])));
    assert_eq!(d.allowed["minItems"],4);
    let checked=validate_file(&path,&[]).unwrap();
    let diagnostics=checked["validation"]["diagnostics"].as_array().unwrap();
    assert!(diagnostics.iter().any(|d|d["code"]=="glb.nodeTransform"&&d["path"]=="/nodes/0/rotation"));
    assert!(!diagnostics.iter().any(|d|d["code"]=="glb.multipleParents"));
    let (mut doc,bin)=outside();
    let nodes=doc["nodes"].as_array_mut().unwrap();let child=nodes.len()-1;
    // Two separate parents refer to a leaf, not a cycle.
    nodes.push(json!({"children":[child]}));nodes.push(json!({"children":[child]}));
    std::fs::write(&path,bytes(&doc,&bin)).unwrap();
    let err=gb_tools::import::import(&path,&o).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!(d.code,"glb.multipleParents");
    assert_eq!(d.received,Some(json!(child)));
    assert_eq!(d.allowed["maximumParentCount"],1);
    let checked=validate_file(&path,&[]).unwrap();
    let diagnostics=checked["validation"]["diagnostics"].as_array().unwrap();
    assert!(diagnostics.iter().any(|d|d["code"]=="glb.multipleParents"&&d["received"]==child));
    assert!(!diagnostics.iter().any(|d|d["code"]=="glb.hierarchyCycle"));
}
