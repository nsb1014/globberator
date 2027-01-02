//! Preserve-first GLB inspection and targeted material factor editing tests (#275).
use gb_gltf::{chunks, edit_materials, inspect_glb, linear_to_srgb, srgb_to_linear, Glb, MaterialPatch};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gb-glb-edit-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn after_json(bytes: &[u8]) -> &[u8] {
    let c = chunks(bytes).unwrap();
    &bytes[20 + c.json.len()..]
}

fn solid_png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().unwrap();
        let pixels: Vec<u8> = std::iter::repeat_n(rgba, (w * h) as usize).flatten().collect();
        writer.write_image_data(&pixels).unwrap();
    }
    out
}

fn pack_glb(doc: &Value, bin: &[u8], trailing: Option<&[u8]>) -> Vec<u8> {
    let mut js = serde_json::to_vec(doc).unwrap();
    while js.len() % 4 != 0 {
        js.push(b' ');
    }
    let mut b = bin.to_vec();
    while b.len() % 4 != 0 {
        b.push(0);
    }
    let extra = trailing.map_or(0, |t| 8 + t.len());
    let total = 12 + 8 + js.len() + 8 + b.len() + extra;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(js.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&js);
    out.extend_from_slice(&(b.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&b);
    if let Some(t) = trailing {
        out.extend_from_slice(&(t.len() as u32).to_le_bytes());
        out.extend_from_slice(b"XTRA");
        out.extend_from_slice(t);
    }
    out
}

/// Synthetic Fixture A: 2-material rigged/textured/animated/morph-target GLB
/// with non-1.0 alpha and unknown optional extensions.
fn make_rigged_multimat_glb() -> Vec<u8> {
    let pos: [f32; 24] = [
        -0.2, 0.0, -0.2, 0.2, 0.0, -0.2, 0.2, 0.0, 0.2, -0.2, 0.0, 0.2,
        -0.2, 0.8, -0.2, 0.2, 0.8, -0.2, 0.2, 0.8, 0.2, -0.2, 0.8, 0.2,
    ];
    let nrm: [f32; 24] = [
        -0.577, -0.577, -0.577, 0.577, -0.577, -0.577, 0.577, -0.577, 0.577, -0.577, -0.577, 0.577,
        -0.577, 0.577, -0.577, 0.577, 0.577, -0.577, 0.577, 0.577, 0.577, -0.577, 0.577, 0.577,
    ];
    let uvs: [f32; 16] = [0., 0., 1., 0., 1., 1., 0., 1., 0., 0., 1., 0., 1., 1., 0., 1.];
    let joints: [u16; 32] = [
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0,
    ];
    let weights: [f32; 32] = [
        1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.,
        1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.,
    ];
    let idx0: [u16; 18] = [0, 1, 2, 0, 2, 3, 0, 4, 5, 0, 5, 1, 1, 5, 6, 1, 6, 2];
    let idx1: [u16; 18] = [4, 6, 5, 4, 7, 6, 2, 6, 7, 2, 7, 3, 3, 7, 4, 3, 4, 0];
    let morph_pos: [f32; 24] = [
        0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0.,
        0., 0.15, 0., 0., 0.15, 0., 0., 0.15, 0., 0., 0.15, 0.,
    ];
    let ibm: [f32; 32] = [
        1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
        1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., -0.4, 0., 1.,
    ];
    let times: [f32; 3] = [0.0, 0.5, 1.0];
    let rots: [f32; 12] = [
        0., 0., 0., 1.,
        0., 0., 0.24740396, 0.9689124,
        0., 0., 0., 1.,
    ];
    let mw: [f32; 3] = [0.0, 1.0, 0.0];
    let img = solid_png(8, 8, [220, 220, 220, 255]);

    let mut bin = Vec::new();
    let mut views = Vec::new();
    let mut push_view = |bytes: &[u8], target: Option<u32>| -> usize {
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let off = bin.len();
        bin.extend_from_slice(bytes);
        let mut v = json!({"buffer": 0, "byteOffset": off, "byteLength": bytes.len()});
        if let Some(t) = target {
            v["target"] = json!(t);
        }
        views.push(v);
        views.len() - 1
    };

    let f32s = |s: &[f32]| -> Vec<u8> { s.iter().flat_map(|x| x.to_le_bytes()).collect() };
    let u16s = |s: &[u16]| -> Vec<u8> { s.iter().flat_map(|x| x.to_le_bytes()).collect() };

    let v_pos = push_view(&f32s(&pos), Some(34962));
    let v_nrm = push_view(&f32s(&nrm), Some(34962));
    let v_uv = push_view(&f32s(&uvs), Some(34962));
    let v_jnt = push_view(&u16s(&joints), Some(34962));
    let v_wgt = push_view(&f32s(&weights), Some(34962));
    let v_i0 = push_view(&u16s(&idx0), Some(34963));
    let v_i1 = push_view(&u16s(&idx1), Some(34963));
    let v_mp = push_view(&f32s(&morph_pos), Some(34962));
    let v_ibm = push_view(&f32s(&ibm), None);
    let v_tim = push_view(&f32s(&times), None);
    let v_rot = push_view(&f32s(&rots), None);
    let v_mw = push_view(&f32s(&mw), None);
    let v_img = push_view(&img, None);

    let doc = json!({
        "asset": {"version": "2.0", "generator": "synthetic-fixture"},
        "extensionsUsed": ["VENDOR_scene_meta", "VENDOR_custom_coat", "VENDOR_untouched_ext"],
        "extensions": {"VENDOR_scene_meta": {"tag": "preserve-me", "version": 7}},
        "scene": 0,
        "scenes": [{"nodes": [0, 1]}],
        "nodes": [
            {"name": "BannerMesh", "mesh": 0, "skin": 0},
            {"name": "RootBone", "translation": [0, 0, 0], "children": [2]},
            {"name": "TopBone", "translation": [0, 0.4, 0]}
        ],
        "skins": [{"joints": [1, 2], "inverseBindMatrices": 9}],
        "meshes": [{
            "name": "Banner",
            "primitives": [
                {
                    "attributes": {"POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2, "JOINTS_0": 3, "WEIGHTS_0": 4},
                    "indices": 5,
                    "material": 0,
                    "targets": [{"POSITION": 7}]
                },
                {
                    "attributes": {"POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2, "JOINTS_0": 3, "WEIGHTS_0": 4},
                    "indices": 6,
                    "material": 1,
                    "targets": [{"POSITION": 7}]
                }
            ],
            "weights": [0.0]
        }],
        "materials": [
            {
                "name": "ClothTrim",
                "pbrMetallicRoughness": {
                    "baseColorTexture": {"index": 0},
                    "baseColorFactor": [0.6, 0.1, 0.05, 0.65],
                    "metallicFactor": 0.1,
                    "roughnessFactor": 0.7
                },
                "alphaMode": "BLEND",
                "doubleSided": true,
                "extensions": {"VENDOR_custom_coat": {"sheen": 0.42}}
            },
            {
                "name": "UntouchedSteel",
                "pbrMetallicRoughness": {
                    "baseColorFactor": [0.5, 0.52, 0.55, 1.0],
                    "metallicFactor": 0.9,
                    "roughnessFactor": 0.2
                },
                "extensions": {"VENDOR_untouched_ext": {"keep": true}}
            }
        ],
        "textures": [{"source": 0}],
        "images": [{"bufferView": v_img, "mimeType": "image/png"}],
        "animations": [{
            "name": "sway",
            "samplers": [
                {"input": 10, "output": 11, "interpolation": "LINEAR"},
                {"input": 10, "output": 12, "interpolation": "LINEAR"}
            ],
            "channels": [
                {"sampler": 0, "target": {"node": 2, "path": "rotation"}},
                {"sampler": 1, "target": {"node": 0, "path": "weights"}}
            ]
        }],
        "accessors": [
            {"bufferView": v_pos, "componentType": 5126, "count": 8, "type": "VEC3", "min": [-0.2, 0.0, -0.2], "max": [0.2, 0.8, 0.2]},
            {"bufferView": v_nrm, "componentType": 5126, "count": 8, "type": "VEC3"},
            {"bufferView": v_uv,  "componentType": 5126, "count": 8, "type": "VEC2"},
            {"bufferView": v_jnt, "componentType": 5123, "count": 8, "type": "VEC4"},
            {"bufferView": v_wgt, "componentType": 5126, "count": 8, "type": "VEC4"},
            {"bufferView": v_i0,  "componentType": 5123, "count": idx0.len(), "type": "SCALAR"},
            {"bufferView": v_i1,  "componentType": 5123, "count": idx1.len(), "type": "SCALAR"},
            {"bufferView": v_mp,  "componentType": 5126, "count": 8, "type": "VEC3", "min": [0.0, 0.0, 0.0], "max": [0.0, 0.15, 0.0]},
            {"bufferView": v_ibm, "componentType": 5126, "count": 2, "type": "MAT4"},
            {"bufferView": v_ibm, "componentType": 5126, "count": 2, "type": "MAT4"},
            {"bufferView": v_tim, "componentType": 5126, "count": 3, "type": "SCALAR", "min": [0.0], "max": [1.0]},
            {"bufferView": v_rot, "componentType": 5126, "count": 3, "type": "VEC4"},
            {"bufferView": v_mw,  "componentType": 5126, "count": 3, "type": "SCALAR"}
        ],
        "bufferViews": views,
        "buffers": [{"byteLength": bin.len()}]
    });
    pack_glb(&doc, &bin, None)
}

#[test]
fn preserve_first_edit_on_two_unlike_rigged_glbs() {
    let dir = temp_dir("two-unlike");

    let src_a = dir.join("banner.glb");
    std::fs::write(&src_a, make_rigged_multimat_glb()).unwrap();

    let walker_val: Value = serde_json::from_str(include_str!("fixtures/bodies/walker.json")).unwrap();
    let recipe = gb_core::Recipe::from_value(walker_val).unwrap();
    let built = gb_tools::build_asset(&recipe, &gb_tools::BuildOptions {
        texture: 256,
        triangles: vec![4000, 1500],
        ..Default::default()
    }).unwrap();
    let src_b = dir.join("walker.glb");
    std::fs::write(&src_b, &built.glb).unwrap();

    for (label, src, mat_idx, new_srgb, expected_alpha) in [
        ("banner", &src_a, 0usize, [0.2, 0.8, 0.9], 0.65),
        ("walker", &src_b, 0usize, [0.35, 0.7, 0.95], 1.0),
    ] {
        let orig_bytes = std::fs::read(src).unwrap();
        let orig_sha = sha256(&orig_bytes);

        let info = gb_tools::glb_edit::inspect(src).unwrap();
        assert_eq!(info["selfContained"], true, "{label}");
        assert_eq!(info["geometryValid"], true, "{label}");
        assert_eq!(info["materials"][mat_idx]["editable"], true, "{label}");

        // Round-tripping the reported sRGB color back must be a byte-exact no-op.
        let reported_srgb: [f64; 3] = std::array::from_fn(|k| info["materials"][mat_idx]["baseColorSrgb"][k].as_f64().unwrap());
        let noop_out = dir.join(format!("{label}_noop.glb"));
        let noop_rep = gb_tools::glb_edit::edit(
            src,
            &[MaterialPatch { material: mat_idx, base_color_srgb: Some(reported_srgb), metallic: None, roughness: None, emissive_srgb: None }],
            &noop_out,
        ).unwrap();
        assert_eq!(noop_rep["changed"], false, "{label} noop changed");
        assert_eq!(noop_rep["noopByteExact"], true, "{label} noop byte exact");
        assert_eq!(std::fs::read(&noop_out).unwrap(), orig_bytes, "{label} noop bytes differ");

        // Real edit updates only baseColorFactor[0..3] with converted linear sRGB, preserving alpha & tint note.
        let edited_out = dir.join(format!("{label}_edited.glb"));
        let edit_rep = gb_tools::glb_edit::edit(
            src,
            &[MaterialPatch { material: mat_idx, base_color_srgb: Some(new_srgb), metallic: None, roughness: None, emissive_srgb: None }],
            &edited_out,
        ).unwrap();
        assert_eq!(edit_rep["changed"], true, "{label} edit changed");
        assert_eq!(edit_rep["edits"][0]["baseColor"]["alphaPreserved"], true, "{label} alpha");
        assert!(edit_rep["edits"][0]["tintNote"].as_str().unwrap().contains("tints"), "{label} tintNote");
        assert_eq!(sha256(&std::fs::read(src).unwrap()), orig_sha, "{label} source modified");

        // Every byte after JSON is 100% identical.
        let edited_bytes = std::fs::read(&edited_out).unwrap();
        assert_eq!(after_json(&orig_bytes), after_json(&edited_bytes), "{label} bytes after JSON changed");

        // Semantic JSON diff limited strictly to targeted baseColorFactor.
        let mut expected_json = Glb::parse(&orig_bytes).unwrap().json;
        expected_json["materials"][mat_idx]["pbrMetallicRoughness"]["baseColorFactor"] = json!([
            srgb_to_linear(new_srgb[0]),
            srgb_to_linear(new_srgb[1]),
            srgb_to_linear(new_srgb[2]),
            expected_alpha
        ]);
        assert_eq!(Glb::parse(&edited_bytes).unwrap().json, expected_json, "{label} unexpected JSON diff");

        // Independent file integrity and renders visibly change.
        let chk = gb_tools::validate::validate_file(&edited_out, &[]).unwrap();
        assert_eq!(chk["valid"], true, "{label} invalid file: {chk}");

        let r_before = dir.join(format!("{label}_before"));
        let r_after = dir.join(format!("{label}_after"));
        let ra = gb_tools::render::RenderArgs { views: vec!["side".into(), "front".into()], width: 240, height: 180, ..Default::default() };
        gb_tools::render::render_views(&gb_tools::render::Source::from_glb(src, 0).unwrap(), &r_before, &ra, "").unwrap();
        gb_tools::render::render_views(&gb_tools::render::Source::from_glb(&edited_out, 0).unwrap(), &r_after, &ra, "").unwrap();
        assert_ne!(
            std::fs::read(r_before.join("side.png")).unwrap(),
            std::fs::read(r_after.join("side.png")).unwrap(),
            "{label} rendered side.png did not change"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn compressed_mesh_and_trailing_chunk_preserve_every_byte_after_json() {
    let base = make_rigged_multimat_glb();
    let bin = chunks(&base).unwrap().bin.unwrap();

    // 1. Compressed mesh (KHR_draco_mesh_compression required on mesh, not on edited material).
    let mut draco = Glb::parse(&base).unwrap().json;
    draco["extensionsRequired"] = json!(["KHR_draco_mesh_compression"]);
    draco["extensionsUsed"].as_array_mut().unwrap().push(json!("KHR_draco_mesh_compression"));
    draco["meshes"][0]["primitives"][0]["extensions"] = json!({"KHR_draco_mesh_compression": {"bufferView": 0, "attributes": {"POSITION": 0}}});
    let draco_bytes = pack_glb(&draco, bin, None);

    let rep = edit_materials(
        &draco_bytes,
        &[MaterialPatch { material: 0, base_color_srgb: Some([0.3, 0.6, 0.9]), metallic: None, roughness: None, emissive_srgb: None }],
    ).unwrap();
    assert!(rep.changed);
    assert_eq!(after_json(&draco_bytes), after_json(&rep.bytes));
    assert!(rep.unreadable.iter().any(|s| s.contains("KHR_draco_mesh_compression")), "{:?}", rep.unreadable);

    // 2. Trailing extra chunk after BIN: every byte after JSON (BIN + XTRA chunk) is identical.
    let trailing_payload = b"OPAQUE_EXTRA_PAYLOAD_123";
    let trailing_bytes = pack_glb(&Glb::parse(&base).unwrap().json, bin, Some(trailing_payload));
    let rep2 = edit_materials(
        &trailing_bytes,
        &[MaterialPatch { material: 1, base_color_srgb: Some([0.1, 0.9, 0.4]), metallic: None, roughness: None, emissive_srgb: None }],
    ).unwrap();
    assert!(rep2.changed);
    assert_eq!(after_json(&trailing_bytes), after_json(&rep2.bytes));
    assert!(rep2.bytes.ends_with(trailing_payload));
    assert!(rep2.unreadable.iter().any(|s| s.contains("trailing")), "{:?}", rep2.unreadable);
}

#[test]
fn specular_glossiness_and_dual_model_materials_edit_cleanly() {
    let dir = temp_dir("specgloss");
    let base = make_rigged_multimat_glb();
    let bin = chunks(&base).unwrap().bin.unwrap();
    let mut doc = Glb::parse(&base).unwrap().json;

    // Material 0: specular-glossiness ONLY (with alpha 0.8 and diffuseTexture).
    doc["extensionsUsed"].as_array_mut().unwrap().push(json!("KHR_materials_pbrSpecularGlossiness"));
    doc["materials"][0] = json!({
        "name": "SpecGlossOnly",
        "extensions": {
            "KHR_materials_pbrSpecularGlossiness": {
                "diffuseFactor": [0.9, 0.2, 0.2, 0.8],
                "diffuseTexture": {"index": 0},
                "specularFactor": [0.2, 0.2, 0.2],
                "glossinessFactor": 0.6
            }
        }
    });
    // Material 1: BOTH pbrMetallicRoughness and KHR_materials_pbrSpecularGlossiness.
    doc["materials"][1]["extensions"]["KHR_materials_pbrSpecularGlossiness"] = json!({
        "diffuseFactor": [0.5, 0.52, 0.55, 0.9],
        "specularFactor": [0.3, 0.3, 0.3],
        "glossinessFactor": 0.5
    });

    let sg_bytes = pack_glb(&doc, bin, None);
    let src = dir.join("specgloss.glb");
    std::fs::write(&src, &sg_bytes).unwrap();

    // Edit both materials in a single batch call via MaterialPatch slice.
    let edited_path = dir.join("specgloss_edited.glb");
    let rep = gb_tools::glb_edit::edit(
        &src,
        &[
            MaterialPatch { material: 0, base_color_srgb: Some([0.2, 0.85, 0.3]), metallic: None, roughness: None, emissive_srgb: None },
            MaterialPatch { material: 1, base_color_srgb: Some([0.1, 0.4, 0.95]), metallic: Some(0.85), roughness: Some(0.25), emissive_srgb: Some([0.2, 0.6, 0.8]) },
        ],
        &edited_path,
    ).unwrap();
    assert_eq!(rep["changed"], true);
    assert_eq!(rep["edits"][0]["diffuseColor"]["alphaPreserved"], true);
    assert_eq!(rep["edits"][1]["updatedBothModels"], true);
    assert!(rep["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap().contains("updated both")));

    let out_bytes = std::fs::read(&edited_path).unwrap();
    assert_eq!(after_json(&sg_bytes), after_json(&out_bytes));
    let out_json = Glb::parse(&out_bytes).unwrap().json;
    // Material 0: diffuseFactor updated, alpha 0.8 preserved, no pbrMetallicRoughness invented.
    assert!(out_json["materials"][0].get("pbrMetallicRoughness").is_none());
    assert!((out_json["materials"][0]["extensions"]["KHR_materials_pbrSpecularGlossiness"]["diffuseFactor"][3].as_f64().unwrap() - 0.8).abs() < 1e-12);
    // Material 1: BOTH baseColorFactor and diffuseFactor updated, plus metallic/roughness/emissive.
    let expected_lin = srgb_to_linear(0.95);
    assert!((out_json["materials"][1]["pbrMetallicRoughness"]["baseColorFactor"][2].as_f64().unwrap() - expected_lin).abs() < 1e-12);
    assert!((out_json["materials"][1]["extensions"]["KHR_materials_pbrSpecularGlossiness"]["diffuseFactor"][2].as_f64().unwrap() - expected_lin).abs() < 1e-12);
    assert_eq!(out_json["materials"][1]["pbrMetallicRoughness"]["metallicFactor"], json!(0.85));
    assert_eq!(out_json["materials"][1]["pbrMetallicRoughness"]["roughnessFactor"], json!(0.25));
    assert!((out_json["materials"][1]["emissiveFactor"][1].as_f64().unwrap() - srgb_to_linear(0.6)).abs() < 1e-12);

    // Spec-gloss-only material refuses --metallic cleanly.
    let err = edit_materials(
        &sg_bytes,
        &[MaterialPatch { material: 0, base_color_srgb: None, metallic: Some(0.5), roughness: None, emissive_srgb: None }],
    ).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("glb.materialModel","--metallic"));
    assert_eq!(d.received.as_ref().unwrap()["metallic"],0.5);
    assert_eq!(d.allowed["required"],json!(["pbrMetallicRoughness"]));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn recipe_srgb_and_glb_edit_produce_identical_linear_color() {
    let srgb = [0.55, 0.32, 0.18];
    for c in srgb {
        assert!((srgb_to_linear(c) - gb_rig::asset::srgb_to_linear(c)).abs() < 1e-12);
        assert!((linear_to_srgb(srgb_to_linear(c)) - c).abs() < 1e-12);
    }

    let base = make_rigged_multimat_glb();
    let rep = edit_materials(
        &base,
        &[MaterialPatch { material: 1, base_color_srgb: Some(srgb), metallic: None, roughness: None, emissive_srgb: None }],
    ).unwrap();
    let out_json = Glb::parse(&rep.bytes).unwrap().json;
    let factor = out_json["materials"][1]["pbrMetallicRoughness"]["baseColorFactor"].as_array().unwrap();
    for k in 0..3 {
        assert!(
            (factor[k].as_f64().unwrap() - gb_rig::asset::srgb_to_linear(srgb[k])).abs() < 1e-12,
            "channel {k} mismatch"
        );
    }
}

#[test]
fn empty_edit_specs_are_refused_without_output() {
    let dir=temp_dir("empty-edits");
    let src=dir.join("source.glb");
    let base=make_rigged_multimat_glb();
    std::fs::write(&src,&base).unwrap();
    for (label,raw,path) in [("array",json!([]),""),("wrapped",json!({"edits":[]}),"/edits")] {
        let spec=dir.join(format!("{label}.json"));
        let out=dir.join(format!("{label}.glb"));
        std::fs::write(&spec,raw.to_string()).unwrap();
        let argv=["glb","edit",src.to_str().unwrap(),"--spec",spec.to_str().unwrap(),"--out",out.to_str().unwrap()].map(String::from);
        let err=gb_tools::cmd::dispatch(&argv).unwrap_err();
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("glb.emptyEdits",path));
        assert_eq!(d.received,Some(json!([])));
        assert_eq!(d.allowed["minItems"],1);
        assert!(!out.exists());
        assert_eq!(std::fs::read(&src).unwrap(),base);
    }
    let _=std::fs::remove_dir_all(&dir);
}

#[test]
fn rejects_overwrites_unknown_material_required_ext_and_invalid_inputs() {
    let dir = temp_dir("reject");
    let base = make_rigged_multimat_glb();
    let bin = chunks(&base).unwrap().bin.unwrap();
    let base_path = dir.join("base.glb");
    std::fs::write(&base_path, &base).unwrap();
    let orig_sha = sha256(&base);

    let patch0 = [MaterialPatch { material: 0, base_color_srgb: Some([0.1, 0.2, 0.3]), metallic: None, roughness: None, emissive_srgb: None }];

    // Same-file overwrite rejected; source untouched.
    let err = gb_tools::glb_edit::edit(&base_path, &patch0, &base_path).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("glb.editSourceAlias","--out"));
    assert_eq!(d.received,Some(json!(base_path)));
    assert_eq!(d.allowed["not"]["const"],json!(base_path));
    assert_eq!(sha256(&std::fs::read(&base_path).unwrap()), orig_sha);

    // Unrelated existing destination rejected; both untouched.
    let existing = dir.join("existing.glb");
    std::fs::write(&existing, b"do-not-overwrite").unwrap();
    let err = gb_tools::glb_edit::edit(&base_path, &patch0, &existing).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("glb.editOutputExists","--out"));
    assert_eq!(d.received,Some(json!(existing)));
    assert_eq!(d.allowed["mustExist"],false);
    assert_eq!(std::fs::read(&existing).unwrap(), b"do-not-overwrite");
    assert_eq!(sha256(&std::fs::read(&base_path).unwrap()), orig_sha);

    // Hardlink alias rejected; source untouched.
    let hardlink = dir.join("hardlink_alias.glb");
    if std::fs::hard_link(&base_path, &hardlink).is_ok() {
        let err = gb_tools::glb_edit::edit(&base_path, &patch0, &hardlink).unwrap_err();
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("glb.editOutputExists","--out"));
    assert_eq!(d.received,Some(json!(hardlink)));
    assert_eq!(d.allowed["mustExist"],false);
        assert_eq!(sha256(&std::fs::read(&base_path).unwrap()), orig_sha);
    }

    // Known required extension on targeted material (KHR_materials_unlit) is ALLOWED.
    let mut unlit = Glb::parse(&base).unwrap().json;
    unlit["extensionsRequired"] = json!(["KHR_materials_unlit"]);
    unlit["materials"][0]["extensions"]["KHR_materials_unlit"] = json!({});
    let unlit_bytes = pack_glb(&unlit, bin, None);
    assert!(edit_materials(&unlit_bytes, &patch0).is_ok());

    // Unknown required extension ON targeted material is REFUSED and named.
    let mut unk_mat = Glb::parse(&base).unwrap().json;
    unk_mat["extensionsRequired"] = json!(["VENDOR_required_shader"]);
    unk_mat["materials"][0]["extensions"]["VENDOR_required_shader"] = json!({"mode": 1});
    let unk_bytes = pack_glb(&unk_mat, bin, None);
    let err = edit_materials(&unk_bytes, &patch0).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("glb.materialRequiredExtension","/materials/0/extensions"));
    assert_eq!(d.received,Some(json!(["VENDOR_required_shader"])));
    assert!(!d.allowed["items"]["enum"].as_array().unwrap().contains(&json!("VENDOR_required_shader")));
    // Meanwhile editing material 1 (which does NOT have VENDOR_required_shader) still succeeds!
    let patch1 = [MaterialPatch { material: 1, base_color_srgb: Some([0.1, 0.2, 0.3]), metallic: None, roughness: None, emissive_srgb: None }];
    assert!(edit_materials(&unk_bytes, &patch1).is_ok());

    // Invalid existing alpha (> 1.0) rejected.
    let mut bad_alpha = Glb::parse(&base).unwrap().json;
    bad_alpha["materials"][0]["pbrMetallicRoughness"]["baseColorFactor"] = json!([0.5, 0.5, 0.5, 1.5]);
    let bad_alpha_bytes = pack_glb(&bad_alpha, bin, None);
    let err = edit_materials(&bad_alpha_bytes, &patch0).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("glb.materialFactor","/materials/0/pbrMetallicRoughness/baseColorFactor/3"));
    assert_eq!(d.received,Some(json!(1.5)));
    assert_eq!(d.allowed["maximum"],1);

    // Out-of-range material index & RGB rejected.
    assert!(edit_materials(&base, &[MaterialPatch { material: 9, base_color_srgb: Some([0.1, 0.2, 0.3]), metallic: None, roughness: None, emissive_srgb: None }]).is_err());
    assert!(edit_materials(&base, &[MaterialPatch { material: 0, base_color_srgb: Some([1.2, 0.0, 0.0]), metallic: None, roughness: None, emissive_srgb: None }]).is_err());
    assert!(edit_materials(&base, &[MaterialPatch { material: 0, base_color_srgb: Some([f64::NAN, 0.0, 0.0]), metallic: None, roughness: None, emissive_srgb: None }]).is_err());

    // inspect separates selfContained from geometryValid.
    let mut bad_geom = Glb::parse(&base).unwrap().json;
    bad_geom["meshes"][0]["primitives"][0]["attributes"]["POSITION"] = json!(999);
    let bad_geom_bytes = pack_glb(&bad_geom, bin, None);
    let info = inspect_glb(&bad_geom_bytes).unwrap();
    assert_eq!(info["selfContained"], true);
    assert_eq!(info["geometryValid"], false);

    // Texture-multiply notes for metallicRoughnessTexture & emissiveTexture + previewNote + help --spec fields.
    let mut tex_mat = Glb::parse(&base).unwrap().json;
    tex_mat["materials"][0]["pbrMetallicRoughness"]["metallicRoughnessTexture"] = json!({"index": 0});
    tex_mat["materials"][0]["emissiveTexture"] = json!({"index": 0});
    let tex_bytes = pack_glb(&tex_mat, bin, None);
    let tex_info = inspect_glb(&tex_bytes).unwrap();
    assert_eq!(tex_info["materials"][0]["hasMetallicRoughnessTexture"], true);
    assert_eq!(tex_info["materials"][0]["hasEmissiveTexture"], true);

    let rep = edit_materials(
        &tex_bytes,
        &[MaterialPatch { material: 0, base_color_srgb: None, metallic: Some(0.9), roughness: Some(0.2), emissive_srgb: Some([0.4, 0.7, 0.9]) }],
    ).unwrap();
    assert!(rep.edits[0]["metallicTintNote"].as_str().unwrap().contains("metallicRoughnessTexture"));
    assert!(rep.edits[0]["roughnessTintNote"].as_str().unwrap().contains("metallicRoughnessTexture"));
    assert!(rep.edits[0]["emissiveTintNote"].as_str().unwrap().contains("emissiveTexture"));
    assert!(rep.edits[0]["previewNote"].as_str().unwrap().contains("render --glb does not shade"));
    assert!(rep.warnings.iter().any(|w| w.contains("render --glb does not shade")));

    let help_txt = gb_tools::actions::help(&["glb", "edit"]).unwrap();
    assert!(help_txt.contains("\"material\"") && help_txt.contains("\"baseColor\"") && help_txt.contains("\"emissive\"") && !help_txt.contains("\"material\":0"), "{help_txt}");

    let _ = std::fs::remove_dir_all(&dir);
}


#[path = "../../gb-fbx/tests/common/texture_fixture.rs"]
mod fbx_material_fixture;

fn fbx_change(text: &str, old: &str, new: &str) -> String {
    assert_eq!(text.matches(old).count(), 1, "fixture anchor {old:?}");
    text.replacen(old, new, 1)
}
fn black_fbx_material(name: &str) -> String {
    fbx_change(&fbx_material_fixture::fbx(name, name),
        r#"P: "DiffuseColor", "Color", "", "A",1,1,1"#,
        r#"P: "DiffuseColor", "Color", "", "A",0,0,0"#)
}
fn convert_material_fixture(dir: &std::path::Path, text: &str, textures: bool) -> gb_fbx::FbxReadResult {
    let source = dir.join("source.fbx");
    std::fs::write(&source, text).unwrap();
    gb_fbx::read_fbx_file_with_textures(&source, &gb_fbx::Limits::default(),
        if textures { Some(dir) } else { None }).unwrap()
}
fn hero_material(g: &Glb) -> (usize, &Value) {
    g.json["materials"].as_array().unwrap().iter().enumerate()
        .find(|(_, m)| m["name"] == "HeroMat").unwrap()
}
fn factor(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(|n| n.as_f64().unwrap()).collect()
}
fn emitted_picture<'a>(g: &'a Glb, tex: &Value) -> &'a [u8] {
    let t = tex["index"].as_u64().unwrap() as usize;
    let i = g.json["textures"][t]["source"].as_u64().unwrap() as usize;
    let image = &g.json["images"][i];
    assert_eq!(image["mimeType"], "image/png");
    g.view_bytes(image["bufferView"].as_u64().unwrap() as usize).unwrap()
}

#[test]
fn fbx_black_diffuse_with_picture_is_white_factor_and_renders_in_color() {
    let dir = temp_dir("fbx-black");
    let picture = solid_png(2, 2, [230, 20, 10, 255]);
    std::fs::write(dir.join("paint.png"), &picture).unwrap();
    let text = black_fbx_material("paint.png");
    let result = convert_material_fixture(&dir, &text, true);
    let g = Glb::parse(&result.glb).unwrap();
    let (mi, mat) = hero_material(&g);
    let pbr = &mat["pbrMetallicRoughness"];
    assert_eq!(factor(&pbr["baseColorFactor"]), [1., 1., 1., 1.]);
    assert_eq!(emitted_picture(&g, &pbr["baseColorTexture"]), picture.as_slice());

    // Render the actual converted GLB, using the center and face normal of
    // its rendered quad for a deterministic camera. The negative control is
    // the same output with ONLY the old erroneous black color factor.
    let fixed = dir.join("converted.glb");
    let black = dir.join("old-black-factor.glb");
    std::fs::write(&fixed, &result.glb).unwrap();
    let mut doc = g.json.clone();
    doc["materials"][mi]["pbrMetallicRoughness"]["baseColorFactor"] = json!([0., 0., 0., 1.]);
    std::fs::write(&black, pack_glb(&doc, chunks(&result.glb).unwrap().bin.unwrap(), None)).unwrap();
    let src = gb_tools::render::Source::from_glb(&fixed, 0).unwrap();
    let bad = gb_tools::render::Source::from_glb(&black, 0).unwrap();
    let scene = src.scene(None, 0., None).unwrap();
    let mesh = &scene.meshes[0];
    let vertex = |i: u32| -> [f64;3] {
        let k = i as usize * 3;
        [mesh.positions[k] as f64, mesh.positions[k+1] as f64, mesh.positions[k+2] as f64]
    };
    let a = vertex(mesh.indices[0]);
    let b = vertex(mesh.indices[1]);
    let c = vertex(mesh.indices[2]);
    let n = gb_core::norm(gb_core::cross(gb_core::sub(b,a), gb_core::sub(c,a)));
    let (lo, hi) = scene.bounds();
    let center = gb_core::scale(gb_core::add(lo, hi), 0.5);
    let cam = gb_render::Camera { eye: gb_core::add(center, gb_core::scale(n, 2.5)),
        target: center, fov_deg: 30., near: 0.01, far: 10. };
    let ra = gb_tools::render::RenderArgs { width: 128, height: 128, ..Default::default() };
    let rendered = gb_tools::render::render_at(&src, &cam, None, 0., &ra).unwrap();
    let control = gb_tools::render::render_at(&bad, &cam, None, 0., &ra).unwrap();
    let red = |p: [u8;3]| p[0] > 90 && i16::from(p[0])-i16::from(p[1]) > 40
        && i16::from(p[0])-i16::from(p[2]) > 40;
    let mut colored = 0;
    let mut black_colored = 0;
    for y in 48..80 { for x in 48..80 {
        colored += red(rendered.get(x,y)) as usize;
        black_colored += red(control.get(x,y)) as usize;
    }}
    assert!(colored >= 512 && black_colored == 0,
        "interior red pixels {colored}, old black factor {black_colored}; center {:?} vs {:?}",
        rendered.get(64,64), control.get(64,64));
    assert!(red(rendered.get(64,64)) && !red(control.get(64,64)));

    // Black was a texture placeholder only, not a request to lighten an
    // explicitly black material that has no texture connection.
    let missing = convert_material_fixture(&dir, &text, false);
    let missing_glb = Glb::parse(&missing.glb).unwrap();
    assert_eq!(factor(&hero_material(&missing_glb).1["pbrMetallicRoughness"]["baseColorFactor"]),
        [0.8, 0.8, 0.8, 1.]);
    assert_eq!(missing.report["summary"]["missingTextures"], 1);
    let untextured = fbx_change(&text, r#"    C: "OP",312,300, "DiffuseColor""#, "");
    let untextured = convert_material_fixture(&dir, &untextured, true);
    let black_glb = Glb::parse(&untextured.glb).unwrap();
    assert_eq!(factor(&hero_material(&black_glb).1["pbrMetallicRoughness"]["baseColorFactor"]),
        [0., 0., 0., 1.]);

    // Do not replace the separately authored scalar alpha with white's alpha.
    let scalar = fbx_change(&text, r#"P: "DiffuseColor", "Color", "", "A",0,0,0"#,
        "P: \"DiffuseColor\", \"Color\", \"\", \"A\",0,0,0\n            P: \"TransparencyFactor\", \"Number\", \"\", \"A\",0.25");
    let scalar = convert_material_fixture(&dir, &scalar, true);
    let sg = Glb::parse(&scalar.glb).unwrap();
    let sm = hero_material(&sg).1;
    assert_eq!(factor(&sm["pbrMetallicRoughness"]["baseColorFactor"]), [1., 1., 1., 0.75]);
    assert_eq!(sm["alphaMode"], "BLEND");
    let _ = std::fs::remove_dir_all(dir);
}

// A separate FBX texture object references the same file. This models the
// common diffuse + transparent-color wiring, rather than a scalar opacity.
fn fbx_transparent_picture(base: &str, transparency: &str) -> String {
    let text = black_fbx_material(base);
    let stack = r#"    AnimationStack: 400, "AnimStack::Wave", "" {"#;
    let text = fbx_change(&text, stack, &format!(r#"    Texture: 313, "Texture::TransparencyTex", "" {{
        Type: "TextureVideoClip"
        Version: 202
        TextureName: "Texture::TransparencyTex"
        FileName: "{transparency}"
        RelativeFilename: "{transparency}"
    }}
{stack}"#));
    let diffuse = r#"    C: "OP",312,300, "DiffuseColor""#;
    fbx_change(&text, diffuse, &format!("{diffuse}\n    C: \"OP\",313,300, \"TransparentColor\""))
}
fn opacity_unsupported(report: &Value) -> bool {
    report["unsupported"].as_array().unwrap().iter().any(|r| {
        let slot = r["slot"].as_str().unwrap_or("").to_ascii_lowercase();
        r["kind"] == "materialTextureSlot" && r["material"] == "HeroMat"
            && (slot.contains("opacity") || slot.contains("transparen"))
    })
}

#[test]
fn fbx_shared_diffuse_and_transparency_picture_retains_cutout_alpha() {
    let dir = temp_dir("fbx-alpha");
    let mut tga = fbx_material_fixture::tga();
    tga[21] = 0; // bottom-left alpha, not a scalar material transparency
    std::fs::write(dir.join("paint.tga"), &tga).unwrap();
    let text = fbx_transparent_picture("paint.tga", "paint.tga");
    let result = convert_material_fixture(&dir, &text, true);
    let g = Glb::parse(&result.glb).unwrap();
    let m = hero_material(&g).1;
    let pbr = &m["pbrMetallicRoughness"];
    assert_eq!(factor(&pbr["baseColorFactor"]), [1., 1., 1., 1.]);
    assert_eq!(m["alphaMode"], "BLEND");
    let (w,h,pixels) = gb_render::Image::load_png(emitted_picture(&g, &pbr["baseColorTexture"])).unwrap();
    assert_eq!((w,h), (2,2));
    assert_eq!(pixels.chunks_exact(4).map(|p| p[3]).collect::<Vec<_>>(), [255,137,0,199]);
    assert!(!opacity_unsupported(&result.report), "{}", result.report);
    // ufbx also maps this Phong TransparentColor connection to transmission.
    // It is the same handled cutout picture, not a lost transmission image.
    let transmission_unsupported = |report: &Value| report["unsupported"].as_array().unwrap().iter().any(|r|
        r["kind"] == "materialTextureSlot" && r["material"] == "HeroMat" && r["slot"] == "transmission");
    assert!(!transmission_unsupported(&result.report), "{}", result.report);

    // A separate source cannot silently be treated as the alpha in the base.
    std::fs::write(dir.join("other.png"), solid_png(2,2,[255,255,255,0])).unwrap();
    let different = convert_material_fixture(&dir, &fbx_transparent_picture("paint.tga", "other.png"), true);
    let gd = Glb::parse(&different.glb).unwrap();
    assert_ne!(hero_material(&gd).1["alphaMode"], "BLEND");
    assert!(opacity_unsupported(&different.report), "{}", different.report);
    assert!(transmission_unsupported(&different.report), "{}", different.report);

    // No alpha channel in the JPEG: two connections do not create cutouts.
    std::fs::write(dir.join("paint.jpg"), fbx_material_fixture::jpeg()).unwrap();
    let jpeg = convert_material_fixture(&dir, &fbx_transparent_picture("paint.jpg", "paint.jpg"), true);
    let gj = Glb::parse(&jpeg.glb).unwrap();
    assert_ne!(hero_material(&gj).1["alphaMode"], "BLEND");
    assert!(transmission_unsupported(&jpeg.report), "{}", jpeg.report);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn fbx_emissive_picture_without_stored_color_has_nonzero_emitted_sample() {
    let dir = temp_dir("fbx-emission");
    let pixels = solid_png(2,2,[20,200,60,255]);
    std::fs::write(dir.join("light.png"), &pixels).unwrap();
    let text = fbx_change(&black_fbx_material("light.png"),
        r#"C: "OP",312,300, "DiffuseColor""#, r#"C: "OP",312,300, "EmissiveColor""#);
    let result = convert_material_fixture(&dir, &text, true);
    let g = Glb::parse(&result.glb).unwrap();
    let m = hero_material(&g).1;
    assert_eq!(factor(&m["emissiveFactor"]), [1.,1.,1.]);
    let actual = emitted_picture(&g, &m["emissiveTexture"]);
    assert_eq!(actual, pixels.as_slice());
    let (w,h,rgba) = gb_render::Image::load_png(actual).unwrap();
    assert_eq!((w,h), (2,2));
    assert_eq!(&rgba[..4], &[20,200,60,255]);
    // The native preview explicitly does not draw emissive lighting. Verify
    // the actual GLB's emissive texel times its factor independently instead.
    let e = factor(&m["emissiveFactor"]);
    let green = gb_render::image::srgb_to_lin(rgba[1]) as f64 * e[1];
    assert!(green > 0.5, "emissive factor must not zero the emitted picture");

    let strength = fbx_change(&text, r#"P: "DiffuseColor", "Color", "", "A",0,0,0"#,
        "P: \"DiffuseColor\", \"Color\", \"\", \"A\",0,0,0\n            P: \"EmissiveFactor\", \"Number\", \"\", \"A\",0.4");
    let powered = convert_material_fixture(&dir, &strength, true);
    let gp = Glb::parse(&powered.glb).unwrap();
    let f = factor(&hero_material(&gp).1["emissiveFactor"]);
    assert!(f.iter().all(|v| (v-0.4).abs() < 1e-6), "{f:?}");
    let _ = std::fs::remove_dir_all(dir);
}
