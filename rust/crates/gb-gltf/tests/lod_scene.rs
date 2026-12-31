//! A standard scene traversal draws only the highest detail per object. The
//! alternate export must not touch animation indices, skin or binary data.
use gb_gltf::{Animation, Channel, Document, Glb, Joint, Material, MeshData, Target, Track};
use serde_json::{json, Value};

fn mesh(name: &str, object: Option<(&str, usize)>, span: f32) -> MeshData {
    MeshData {
        name: name.into(), object: object.map(|(n, l)| (n.into(), l)),
        positions: vec![0., 0., 0., span, 0., 0., 0., 1., 0.],
        normals: [0., 0., 1.].repeat(3), uvs: Some(vec![0., 0., 1., 0., 0., 1.]),
        tangents: Some([1., 0., 0., 1.].repeat(3)), joints: vec![0; 12],
        weights: [1., 0., 0., 0.].repeat(3), indices: vec![0, 1, 2],
        regions: Some(vec![0, 0, 1]),
        targets: vec![Target { name: "fold".into(), positions: [0., 0.1, 0.].repeat(3), normals: vec![0.; 9] }],
        ..Default::default()
    }
}

fn doc(meshes: Vec<MeshData>) -> Document {
    // Tiny embedded PNG (real image bytes); this test checks exact preservation.
    let png = vec![137,80,78,71,13,10,26,10,0,0,0,13,73,72,68,82,0,0,0,1,0,0,0,1,8,6,0,0,0,31,21,196,137,0,0,0,13,73,68,65,84,120,156,99,104,104,248,255,31,0,6,130,2,255,179,190,81,51,0,0,0,0,73,69,78,68,174,66,96,130];
    Document {
        scene_name: "creature".into(), joints: vec![
            Joint { name: "root".into(), parent: None, rest: [0.; 3] },
            Joint { name: "joint".into(), parent: Some(0), rest: [0., 1., 0.] }],
        meshes,
        material: Material::Textured { name: "coat".into(), base_color: ("color".into(), png.clone()),
            normal: ("normal".into(), png.clone()), orm: ("orm".into(), png) },
        animations: vec![Animation { name: "move".into(), extras: Some(json!({"loop":true})),
            tracks: vec![Track { joint: 1, times: vec![0., 1.],
                channel: Channel::Translation(vec![[0., 1., 0.], [0., 1.2, 0.]]) }],
            weights: Some((vec![0., 1.], vec![0., 1.])) }],
        scene_extras: Some(json!({"format":"globberator.asset", "regions":["body","prop"]})),
    }
}

fn visible(j: &Value) -> Vec<String> {
    let mut todo: Vec<usize> = j["scenes"][j["scene"].as_u64().unwrap() as usize]["nodes"]
        .as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as usize).collect();
    let mut seen = std::collections::BTreeSet::new();
    let mut meshes = vec![];
    while let Some(i) = todo.pop() {
        assert!(seen.insert(i), "node {i} appears twice");
        let n = &j["nodes"][i];
        if n.get("mesh").is_some() { meshes.push(n["name"].as_str().unwrap().to_owned()); }
        todo.extend(n["children"].as_array().into_iter().flatten().map(|n| n.as_u64().unwrap() as usize));
    }
    for joint in j["skins"][0]["joints"].as_array().unwrap() { assert!(seen.contains(&(joint.as_u64().unwrap() as usize))); }
    meshes.sort();
    meshes
}

#[test]
fn body_and_separate_objects_have_their_own_optional_alternates() {
    // Interleaved separate object records (as objects::split emits), an
    // object with no middle tier and a single visible object.
    let d = doc(vec![
        mesh("creature_LOD0", None, 2.), mesh("creature_LOD1", None, 1.5), mesh("creature_LOD2", None, 1.),
        mesh("shell_LOD0", Some(("shell", 0)), 2.), mesh("saddle_LOD0", Some(("saddle", 0)), 1.),
        mesh("shell_LOD1", Some(("shell", 1)), 1.5), mesh("shell_LOD2", Some(("shell", 2)), 1.),
        mesh("saddle_LOD2", Some(("saddle", 2)), 0.5), mesh("tag_LOD0", Some(("tag", 0)), 0.1),
    ]);
    let old = Glb::parse(&d.to_glb().unwrap()).unwrap();
    let new = Glb::parse(&d.to_glb_with_lods().unwrap()).unwrap();
    assert_eq!(new.json["scenes"][0]["nodes"], json!([0, 2, 5, 6, 10]));
    assert_eq!(visible(&new.json), ["creature_LOD0","saddle_LOD0","shell_LOD0","tag_LOD0"]);
    assert_eq!(new.json["extensionsUsed"], json!(["MSFT_lod"]));
    assert!(new.json.get("extensionsRequired").is_none());
    for (high, ids) in [(2, vec![3,4]), (5, vec![7,8]), (6, vec![9])] {
        assert_eq!(new.json["nodes"][high]["extensions"]["MSFT_lod"]["ids"], json!(ids));
    }
    assert_eq!(new.bin, old.bin);
    let mut only_graph = new.json;
    only_graph["scenes"][0]["nodes"] = old.json["scenes"][0]["nodes"].clone();
    only_graph.as_object_mut().unwrap().remove("extensionsUsed");
    for high in [2,5,6] { only_graph["nodes"][high].as_object_mut().unwrap().remove("extensions"); }
    assert_eq!(only_graph, old.json, "every non-graph value including morph channels must be identical");
}

#[test]
fn a_single_detail_level_is_unchanged_and_generic_documents_are_not_grouped() {
    let one = doc(vec![mesh("creature_LOD0", None, 2.), mesh("shell_LOD0", Some(("shell",0)), 1.)]);
    assert_eq!(one.to_glb().unwrap(), one.to_glb_with_lods().unwrap());
    let generic = doc(vec![mesh("one", None, 2.), mesh("two", None, 1.)]);
    let g = Glb::parse(&generic.to_glb().unwrap()).unwrap();
    assert_eq!(visible(&g.json), ["one","two"]);
    assert!(g.json.get("extensionsUsed").is_none());
}

#[test]
fn material_edit_retains_alternate_links_and_every_binary_byte() {
    use gb_gltf::{edit_materials, MaterialPatch};
    let d = doc(vec![mesh("creature_LOD0", None, 2.), mesh("creature_LOD1", None, 1.)]);
    let bytes = d.to_glb_with_lods().unwrap();
    let before = Glb::parse(&bytes).unwrap();
    let edited = edit_materials(&bytes, &[MaterialPatch {
        material: 0, base_color_srgb: None, metallic: None, roughness: Some(0.4), emissive_srgb: None,
    }]).unwrap();
    assert!(edited.changed);
    let mut after = Glb::parse(&edited.bytes).unwrap();
    assert_eq!(after.bin, before.bin);
    assert_eq!(after.json["materials"][0]["pbrMetallicRoughness"]["roughnessFactor"], json!(0.4));
    after.json["materials"] = before.json["materials"].clone();
    assert_eq!(after.json, before.json);
}
