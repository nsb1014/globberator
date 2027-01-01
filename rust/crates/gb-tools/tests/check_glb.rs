//! `check --glb`: the same answers as a recipe's own check where both can
//! judge, and honest ones for files from other tools.
#[path = "common/bodies.rs"]
mod bodies;
mod common;
use gb_core::Recipe;
use gb_gltf::{Animation, Channel, Document, Glb, Joint, Material, MeshData, Track};
use gb_render::scene::GlbAsset;
use gb_tools::check_file::check;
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
    check(&path, &expected.iter().map(|s| s.to_string()).collect::<Vec<_>>())
}

fn kinds(v: &Value) -> Vec<&str> { v["findings"].as_array().unwrap().iter().filter_map(|f| f["kind"].as_str()).collect() }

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
            let reply = common::cli(&["check","--glb",p.to_str().unwrap(),"--only","pieces","--out",out.to_str().unwrap()]).unwrap();
            let report = common::read_json(std::path::Path::new(reply["report"].as_str().unwrap()));
            assert_eq!(report["validation"]["errors"],0,"{report}");
            assert_eq!(report["requestedChecks"],json!(["pieces"]));
            let gate = report["gates"].as_array().unwrap().iter().find(|g|g["gate"]=="no detached or missing geometry").unwrap();
            let row = &gate["detail"]["lods"][0];
            assert_eq!(row["pieces"], if loose {2} else {1}, "{row}");
            assert_eq!(row["detachedPieces"], if loose {json!([8])} else {json!([])}, "{row}");
            assert_eq!(gate["pass"], !native || !loose, "{gate}");
            assert_eq!(reply["pass"], !native || !loose, "{reply}");
            assert_eq!(kinds(&report).contains(&"detachedPieces"), loose && !native, "{report}");
        }
    }
}

#[test]
fn an_exported_file_and_its_recipe_agree_on_every_shared_check() {
    let mut r = bodies::walker("walker");
    r["expectations"] = json!({"clips": ["idle", "walk"]});
    let recipe = Recipe::from_value(r).unwrap();
    // Coarser than the recipe says: the file must carry the voxel it was built with.
    let opts = gb_tools::BuildOptions { voxel: Some(0.016), texture: 64, ao_rays: 4, clips: Some(vec!["idle".into(), "walk".into()]), ..Default::default() };
    let out = dir("recipe");
    let v = gb_tools::cmd::write_build(&recipe, &opts, &out, Some("walker"), true, false).unwrap();
    let report: Value = serde_json::from_slice(&std::fs::read(v["report"].as_str().unwrap()).unwrap()).unwrap();
    let glb = PathBuf::from(v["glb"].as_str().unwrap());
    // Written the way the report is, so 6.0 and 6 compare equal.
    let file: Value = serde_json::from_str(&gb_tools::jsfmt::pretty(&check(&glb, &["idle".into(), "walk".into()]).unwrap())).unwrap();
    let mut shared = 0;
    for a in report["gates"]["gates"].as_array().unwrap() {
        let Some(b) = file["gates"].as_array().unwrap().iter().find(|b| b["gate"] == a["gate"]) else { continue };
        shared += 1;
        assert_eq!(a["pass"], b["pass"], "{}", a["gate"]);
        for (k, want) in a["detail"].as_object().unwrap() {
            // Only recipe-specific provenance comparison, part names and leg lengths.
            if matches!(k.as_str(), "missingParts" | "declaredDeformations" | "jointLimitSourceMatch") { continue; }
            let mut want = want.clone();
            for foot in want.as_object_mut().into_iter().flatten().flat_map(|(_, c)| c.as_object_mut().into_iter().flatten()) {
                if let Some(f) = foot.1.as_object_mut() { for k in ["legLengthM", "slideOfLeg", "sinkOfLeg"] { f.remove(k); } }
            }
            assert_eq!(want, b["detail"][k], "{} {k}", a["gate"]);
        }
    }
    assert_eq!(shared, 4);
    assert!((file["gates"][3]["detail"]["touchDistance"].as_f64().unwrap() - 0.048 * report["metersPerUnit"].as_f64().unwrap()).abs() < 1e-6);
    assert!(file["skipped"].as_array().unwrap().iter().any(|s| s["check"] == "deterministic build"));
}

#[test]
fn a_file_that_promises_nothing_gets_findings_and_one_that_does_is_held_to_it() {
    let (mut doc, bin) = outside();
    let v = run("silent", &doc, &bin, &["sink"]).unwrap();
    assert_eq!(v["pass"], true, "{v:#}");
    assert_eq!(v["undeclaredClips"], json!(["sink"]));
    assert!(kinds(&v).contains(&"loop closure") && kinds(&v).contains(&"skin stays above the floor"), "{v:#}");
    // A clip that was asked for and is not there is a failure either way.
    let v = run("missing", &doc, &bin, &["sink", "walk"]).unwrap();
    assert_eq!((&v["pass"], &v["gates"][1]["detail"]["missing"]), (&json!(false), &json!(["walk"])));
    // The same motion under a promise to loop and stay on the ground.
    doc["animations"][0]["extras"] = json!({"globberator": {"loop": true, "grounded": true}});
    let v = run("promised", &doc, &bin, &[]).unwrap();
    assert_eq!((&v["pass"], &v["gates"][1]["pass"], &v["gates"][2]["pass"]), (&json!(false), &json!(false), &json!(false)));
}

#[test]
fn clips_that_cannot_be_played_are_named_and_never_pass_for_a_required_one() {
    let (mut doc, bin) = outside();
    let mut morph = doc["animations"][0].clone();
    morph["name"] = json!("smile");
    morph["channels"][0]["target"]["path"] = json!("weights");
    let twin = doc["animations"][0].clone();
    doc["animations"].as_array_mut().unwrap().extend([morph, twin]);
    for required in [false, true] {
        let expected = if required { &["smile"][..] } else { &[][..] };
        let v = run("morph", &doc, &bin, expected).unwrap();
        assert_eq!(v["unplayedClips"], json!([{"clip": "smile", "why": "it moves morph targets its mesh does not have"}]));
        assert!(kinds(&v).contains(&"clipName"), "the repeated name goes unmentioned");
        let validation = &v["validation"];
        let validator = validation["validator"].as_str().unwrap();
        if validator.starts_with("Khronos glTF Validator ") {
            // This deliberately malformed morph channel has two glTF errors,
            // so strict validation blocks even an optional, unplayed clip.
            assert_eq!(validation["errors"], 2, "{validation}");
            let messages = validation["messages"].as_array().unwrap();
            for code in ["ANIMATION_CHANNEL_TARGET_NODE_WEIGHTS_NO_MORPHS",
                         "ANIMATION_SAMPLER_OUTPUT_ACCESSOR_INVALID_FORMAT"] {
                assert!(messages.iter().any(|m| m.as_str().is_some_and(|m| m.starts_with(&format!("error {code} ")))), "{validation}");
            }
            assert_eq!(v["pass"], false);
            let gates = v["gates"].as_array().unwrap();
            assert_eq!(gates.len(), 1, "{v}");
            assert_eq!((&gates[0]["gate"], &gates[0]["pass"]), (&json!("valid GLB"), &json!(false)));
            assert!(v["skipped"][0]["why"].as_str().unwrap().contains("not valid"), "{v}");
        } else {
            // The Rust-only fallback can read the file but cannot play the
            // malformed channel. Optional unplayed clips are findings alone.
            assert!(validator.starts_with("structural only "), "{validation}");
            assert_eq!(validation["errors"], 0, "{validation}");
            assert_eq!(v["pass"], !required, "{v}");
            let gates = v["gates"].as_array().unwrap();
            assert_eq!((&gates[0]["gate"], &gates[0]["pass"]), (&json!("valid GLB"), &json!(true)));
            let clips = gates.iter().find(|g| g["gate"] == "clips exist and loop endpoints match").unwrap();
            assert_eq!(clips["pass"], !required, "{v}");
            if required { assert_eq!(clips["detail"]["unplayable"], json!(["smile"])); }
            else { assert!(clips["detail"]["unplayable"].is_null(), "{v}"); }
        }
    }
}

#[test]
fn files_the_checks_would_misread_are_refused() {
    let (doc, bin) = outside();
    let edit = |f: &dyn Fn(&mut Value)| { let mut d = doc.clone(); f(&mut d); run("refused", &d, &bin, &[]).err().map(|e| e.to_string()).unwrap_or_default() };
    let mesh = |d: &mut Value, k: &str, v: Value| d["meshes"][0]["primitives"][0][k] = v;
    for (want, f) in [
        ("KHR_draco", &(|d: &mut Value| d["extensionsRequired"] = json!(["KHR_draco_mesh_compression"])) as &dyn Fn(&mut Value)),
        ("points, lines", &|d| mesh(d, "mode", json!(0))),
        ("four bone weights", &|d| { let a = d["meshes"][0]["primitives"][0]["attributes"]["JOINTS_0"].clone(); d["meshes"][0]["primitives"][0]["attributes"]["JOINTS_1"] = a; }),
        ("does not have", &|d| mesh(d, "indices", json!(999))),
        ("does not have", &|d| d["nodes"][0]["children"] = json!([999])),
        ("no mesh", &|d| for n in d["nodes"].as_array_mut().unwrap() { n.as_object_mut().unwrap().remove("mesh"); }),
    ] {
        let e = edit(f);
        assert!(e.contains(want), "wanted {want:?}, got {e:?}");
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
    assert_eq!((&v["pass"], v["gates"].as_array().unwrap().len()), (&json!(false), 1), "{v:#}");
    assert!(v["validation"]["errors"].as_u64().unwrap() > 0);
    assert!(v["skipped"][0]["why"].as_str().unwrap().contains("not valid"));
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
    assert_eq!((low(&doc), &run("morph-off", &doc, &bin, &[]).unwrap()["pass"]), (0.0, &json!(true)));
    let mut set = doc.clone();
    set["meshes"][0]["weights"] = json!([1.0]);
    assert_eq!((low(&set), &run("morph-on", &set, &bin, &[]).unwrap()["gates"][2]["pass"]), (-0.25, &json!(false)));
    // The node's own weights win over the mesh's.
    let node = set["nodes"].as_array().unwrap().iter().position(|n| n.get("mesh").is_some()).unwrap();
    set["nodes"][node]["weights"] = json!([0.0]);
    assert_eq!((low(&set), &run("morph-node", &set, &bin, &[]).unwrap()["pass"]), (0.0, &json!(true)));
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
fn a_clip_of_shapes_alone_has_to_close_its_loop_and_stay_off_the_floor() {
    let (mut doc, bin) = shaped("LINEAR", &[[0., 0.], [1., 0.]]);
    let v = run("snaps", &doc, &bin, &[]).unwrap();
    let clip = &v["gates"][1]["detail"]["clips"]["swell"];
    assert_eq!((&v["gates"][1]["pass"], &clip["shapeGap"], &clip["shapeGapShape"], &clip["loopGap"]), (&json!(false), &json!(0.4), &json!("up"), &json!(0.0)), "{v:#}");
    // Played once, it may end in another shape.
    doc["animations"][0]["extras"]["globberator"]["loop"] = json!(false);
    assert_eq!(run("once", &doc, &bin, &[]).unwrap()["pass"], true);
    let (doc, bin) = shaped("LINEAR", &[[0., 0.], [1., 0.], [0., 0.]]);
    let v = run("closes", &doc, &bin, &[]).unwrap();
    assert_eq!((&v["pass"], v["unplayedClips"].as_array().map_or(0, Vec::len)), (&json!(true), 0), "{v:#}");
    // It closes, and goes under the floor on the way.
    let (doc, bin) = shaped("LINEAR", &[[0., 0.], [0., 1.], [0., 0.]]);
    let v = run("sinks", &doc, &bin, &[]).unwrap();
    assert_eq!((&v["gates"][1]["pass"], &v["gates"][2]["pass"]), (&json!(true), &json!(false)), "{v:#}");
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
fn a_rigid_moving_part_has_to_close_its_loop() {
    let (mut doc, bin) = outside();
    let nodes = doc["nodes"].as_array_mut().unwrap();
    let node = nodes.iter().position(|n| n.get("mesh").is_some()).unwrap();
    nodes[node].as_object_mut().unwrap().remove("skin");
    let a = doc["meshes"][0]["primitives"][0]["attributes"].as_object_mut().unwrap();
    a.remove("JOINTS_0"); a.remove("WEIGHTS_0");
    doc["animations"][0]["channels"][0]["target"]["node"] = json!(node);
    doc["animations"][0]["extras"] = json!({"globberator": {"loop": true, "grounded": false}});
    let v = run("rigid", &doc, &bin, &[]).unwrap();
    let clip = &v["gates"][1]["detail"]["clips"]["sink"];
    assert_eq!((&v["pass"], &clip["loopGapBone"], &clip["loopGap"]), (&json!(false), &json!("Slab"), &json!(0.5)), "{v:#}");
    // Moving the root is travel only for what hangs from it.
    doc["nodes"][node]["name"] = json!("root");
    assert_eq!(run("travel", &doc, &bin, &[]).unwrap()["pass"], true);
}

#[test]
fn a_clip_is_held_only_to_the_half_it_declares() {
    let (mut doc, bin) = outside();
    for (says, gate, finding) in [("loop", 1, "skin stays above the floor"), ("grounded", 2, "loop closure")] {
        doc["animations"][0]["extras"] = json!({"globberator": {says: true}});
        let v = run("half-true", &doc, &bin, &[]).unwrap();
        assert_eq!(v["gates"][gate]["pass"], false, "{says}: {v:#}");
        assert_eq!(v["gates"][3 - gate]["pass"], true, "{says}: {v:#}");
        assert!(kinds(&v).contains(&finding), "{says}: {v:#}");
        let other = if says == "loop" { "grounded" } else { "loop" };
        assert_eq!(v["partlyDeclaredClips"], json!([{"clip": "sink", "unsaid": other}]));
        // A one-shot or floating clip passes, and what it leaves unsaid is still shown.
        doc["animations"][0]["extras"] = json!({"globberator": {says: false}});
        let v = run("half-false", &doc, &bin, &[]).unwrap();
        assert_eq!(v["pass"], true, "{says}: {v:#}");
        assert!(kinds(&v).contains(&finding), "{says}: {v:#}");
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
    let error=glb.scene(0,Some("blink"),0.5,false).err().unwrap().to_string();
    assert!(error.contains("mixture.glb") && error.contains("blink"),"{error}");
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
        let got=check(&b,&[]).unwrap_or_else(|e|panic!("{label}: {e:#}"));let want=check(&a,&[]).unwrap();
        assert_eq!(got["unplayedClips"],want["unplayedClips"],"{label}");
        assert_eq!(got["clips"],want["clips"],"{label}");
    }
}

#[test]
fn hierarchy_errors_describe_the_actual_problem() {
    let (mut doc,bin)=outside();
    let n=doc["nodes"].as_array().unwrap().iter().position(|n|n["name"]=="bone").unwrap();
    doc["nodes"][n]["children"]=json!([n]);
    let checked=run("cycle",&doc,&bin,&[]).unwrap();
    assert_eq!(checked["pass"],false);
    assert!(checked.to_string().contains("nodes: hierarchy contains a cycle")&&!checked.to_string().contains("appear twice"),"{checked:#}");
    let (mut doc,bin)=outside();
    doc["nodes"][0]["rotation"]=json!([0.,0.,0.]);
    let folder=dir("node-diagnostic");let path=folder.join("file.glb");
    std::fs::write(&path,bytes(&doc,&bin)).unwrap();
    let o=gb_tools::import::Options{uid:"slab",node:None,size:None,keep:true};
    let err=format!("{:#}",gb_tools::import::import(&path,&o).unwrap_err());
    assert!(err.contains("node 0 rotation")&&!err.contains("appear twice"),"{err}");
    let checked=check(&path,&[]).unwrap();
    assert!(checked.to_string().contains("node 0 rotation")&&!checked.to_string().contains("appear twice"),"{checked:#}");
    let (mut doc,bin)=outside();
    let nodes=doc["nodes"].as_array_mut().unwrap();let child=nodes.len()-1;
    // Two separate parents refer to a leaf, not a cycle.
    nodes.push(json!({"children":[child]}));nodes.push(json!({"children":[child]}));
    std::fs::write(&path,bytes(&doc,&bin)).unwrap();
    let err=format!("{:#}",gb_tools::import::import(&path,&o).unwrap_err());
    assert!(err.contains("invalid hierarchy (a node may appear twice)"),"{err}");
    let checked=check(&path,&[]).unwrap();
    assert!(checked.to_string().contains("invalid hierarchy (a node may appear twice)"),"{checked:#}");
}
