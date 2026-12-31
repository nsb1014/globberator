//! Preserve-first GLB inspection and targeted material baseColorFactor editing tests (#275).
use gb_gltf::{chunks, Glb};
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
                    "baseColorFactor": [0.8, 0.25, 0.15, 0.65],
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
            {"bufferView": v_ibm, "componentType": 5126, "count": 2, "type": "MAT4"}, // unused spare slot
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

    // Fixture A: synthetic multi-material rigged/textured/animated/morph GLB.
    let src_a = dir.join("banner.glb");
    let bytes_a = make_rigged_multimat_glb();
    std::fs::write(&src_a, &bytes_a).unwrap();

    // Fixture B: real exported Globberator quadruped GLB (textured, multi-LOD, 4 clips).
    let walker_val: Value = serde_json::from_str(include_str!("fixtures/bodies/walker.json")).unwrap();
    let recipe = gb_core::Recipe::from_value(walker_val).unwrap();
    let built = gb_tools::build_asset(&recipe, &gb_tools::BuildOptions {
        texture: 256,
        triangles: vec![4000, 1500],
        checks: gb_tools::checks::Plan::none(),
        ..Default::default()
    }).unwrap();
    let src_b = dir.join("walker.glb");
    std::fs::write(&src_b, &built.glb).unwrap();

    for (label, src, mat_idx, noop_rgb, new_rgb, expected_alpha) in [
        ("banner", &src_a, 0usize, [0.8, 0.25, 0.15], [0.1, 0.75, 0.9], 0.65),
        ("walker", &src_b, 0usize, [1.0, 1.0, 1.0], [0.25, 0.6, 0.95], 1.0),
    ] {
        let orig_bytes = std::fs::read(src).unwrap();
        let orig_sha = sha256(&orig_bytes);

        // 1. Inspect discovers materials, clips, and self-contained status.
        let info = gb_tools::glb_edit::inspect(src).unwrap();
        assert_eq!(info["selfContained"], true, "{label} inspect");
        assert!(info["materials"].as_array().unwrap().len() > mat_idx, "{label} materials");
        assert_eq!(info["materials"][mat_idx]["editableBaseColorFactor"], true);

        // 2. No-op edit is byte-for-byte identical.
        let noop_out = dir.join(format!("{label}_noop.glb"));
        let noop_rep = gb_tools::glb_edit::edit_base_color(src, mat_idx, noop_rgb, &noop_out).unwrap();
        assert_eq!(noop_rep["changed"], false, "{label} noop changed");
        assert_eq!(noop_rep["noopByteExact"], true, "{label} noop byte exact");
        assert_eq!(std::fs::read(&noop_out).unwrap(), orig_bytes, "{label} noop bytes differ");

        // 3. Real edit changes ONLY materials[mat_idx].pbrMetallicRoughness.baseColorFactor[0..3].
        let edited_out = dir.join(format!("{label}_edited.glb"));
        let edit_rep = gb_tools::glb_edit::edit_base_color(src, mat_idx, new_rgb, &edited_out).unwrap();
        assert_eq!(edit_rep["changed"], true, "{label} edit changed");
        assert_eq!(edit_rep["alphaPreserved"], true, "{label} alpha preserved");
        assert_eq!(edit_rep["after"][3].as_f64().unwrap(), expected_alpha, "{label} exact alpha");

        // Source file untouched.
        assert_eq!(sha256(&std::fs::read(src).unwrap()), orig_sha, "{label} source modified");

        // Raw BIN chunk bytes 100% identical.
        let edited_bytes = std::fs::read(&edited_out).unwrap();
        let c_orig = chunks(&orig_bytes).unwrap();
        let c_edit = chunks(&edited_bytes).unwrap();
        assert_eq!(c_orig.bin, c_edit.bin, "{label} raw BIN chunk changed");

        // Semantic JSON diff: patching only the targeted factor on orig JSON equals edited JSON.
        let mut expected_json = Glb::parse(&orig_bytes).unwrap().json;
        expected_json["materials"][mat_idx]["pbrMetallicRoughness"]["baseColorFactor"] =
            json!([new_rgb[0], new_rgb[1], new_rgb[2], expected_alpha]);
        let actual_json = Glb::parse(&edited_bytes).unwrap().json;
        assert_eq!(actual_json, expected_json, "{label} unexpected JSON diff outside targeted material");

        // 4. Independent GLB check passes on edited output.
        let chk = gb_tools::check_file::check(&edited_out, &[]).unwrap();
        assert_eq!(chk["pass"], true, "{label} check_file::check failed: {chk}");

        // 5. Actual before/after multi-angle render differs visibly.
        let r_before = dir.join(format!("{label}_render_before"));
        let r_after = dir.join(format!("{label}_render_after"));
        let ra = gb_tools::render::RenderArgs {
            views: vec!["side".into(), "front".into()],
            width: 240,
            height: 180,
            ..Default::default()
        };
        gb_tools::render::render_views(&gb_tools::render::Source::from_glb(src, 0).unwrap(), &r_before, &ra, "").unwrap();
        gb_tools::render::render_views(&gb_tools::render::Source::from_glb(&edited_out, 0).unwrap(), &r_after, &ra, "").unwrap();
        assert_ne!(
            std::fs::read(r_before.join("side.png")).unwrap(),
            std::fs::read(r_after.join("side.png")).unwrap(),
            "{label} rendered side.png did not reflect material edit"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rejects_unsupported_and_invalid_inputs_actionably() {
    let dir = temp_dir("reject");
    let base = make_rigged_multimat_glb();
    let base_path = dir.join("base.glb");
    std::fs::write(&base_path, &base).unwrap();

    // Same-file overwrite rejected; source untouched.
    let orig_sha = sha256(&base);
    let err = gb_tools::glb_edit::edit_base_color(&base_path, 0, [0.1, 0.2, 0.3], &base_path).unwrap_err();
    assert!(err.to_string().contains("source GLB"), "{err}");
    assert_eq!(sha256(&std::fs::read(&base_path).unwrap()), orig_sha);

    // Unrelated existing destination file rejected; both source and destination untouched.
    let existing = dir.join("existing.glb");
    std::fs::write(&existing, b"do-not-overwrite").unwrap();
    let err = gb_tools::glb_edit::edit_base_color(&base_path, 0, [0.1, 0.2, 0.3], &existing).unwrap_err();
    assert!(err.to_string().contains("already exists"), "{err}");
    assert_eq!(std::fs::read(&existing).unwrap(), b"do-not-overwrite");
    assert_eq!(sha256(&std::fs::read(&base_path).unwrap()), orig_sha);

    // Hardlink alias to source rejected; source untouched.
    let hardlink = dir.join("hardlink_alias.glb");
    if std::fs::hard_link(&base_path, &hardlink).is_ok() {
        let err = gb_tools::glb_edit::edit_base_color(&base_path, 0, [0.1, 0.2, 0.3], &hardlink).unwrap_err();
        assert!(err.to_string().contains("already exists"), "{err}");
        assert_eq!(sha256(&std::fs::read(&base_path).unwrap()), orig_sha);
        assert_eq!(sha256(&std::fs::read(&hardlink).unwrap()), orig_sha);
    }

    // Out-of-range material index rejected.
    let err = gb_gltf::edit_material_base_color(&base, 9, [0.1, 0.2, 0.3]).unwrap_err();
    assert!(err.to_string().contains("out of range"), "{err}");

    // Out-of-range / NaN RGB rejected.
    assert!(gb_gltf::edit_material_base_color(&base, 0, [1.2, 0.0, 0.0]).is_err());
    assert!(gb_gltf::edit_material_base_color(&base, 0, [f64::NAN, 0.0, 0.0]).is_err());

    // Invalid existing alpha (> 1.0) in source material rejected.
    let mut bad_alpha = Glb::parse(&base).unwrap().json;
    bad_alpha["materials"][0]["pbrMetallicRoughness"]["baseColorFactor"] = json!([0.5, 0.5, 0.5, 1.5]);
    let bad_alpha_bytes = pack_glb(&bad_alpha, chunks(&base).unwrap().bin.unwrap(), None);
    let err = gb_gltf::edit_material_base_color(&bad_alpha_bytes, 0, [0.2, 0.3, 0.4]).unwrap_err();
    assert!(err.to_string().contains("0..=1"), "{err}");

    // Specular-glossiness material rejected.
    let mut sg = Glb::parse(&base).unwrap().json;
    sg["materials"][0]["extensions"]["KHR_materials_pbrSpecularGlossiness"] = json!({"diffuseFactor": [1, 1, 1, 1]});
    let sg_bytes = pack_glb(&sg, chunks(&base).unwrap().bin.unwrap(), None);
    let err = gb_gltf::edit_material_base_color(&sg_bytes, 0, [0.2, 0.3, 0.4]).unwrap_err();
    assert!(err.to_string().contains("KHR_materials_pbrSpecularGlossiness"), "{err}");

    // External image URI rejected.
    let mut ext_img = Glb::parse(&base).unwrap().json;
    ext_img["images"][0] = json!({"uri": "albedo.png"});
    let ext_bytes = pack_glb(&ext_img, chunks(&base).unwrap().bin.unwrap(), None);
    let err = gb_gltf::edit_material_base_color(&ext_bytes, 0, [0.2, 0.3, 0.4]).unwrap_err();
    assert!(err.to_string().contains("URI"), "{err}");

    // Trailing chunk rejected (no silent data loss).
    let trailing_bytes = pack_glb(&Glb::parse(&base).unwrap().json, chunks(&base).unwrap().bin.unwrap(), Some(b"1234"));
    let err = gb_gltf::edit_material_base_color(&trailing_bytes, 0, [0.2, 0.3, 0.4]).unwrap_err();
    assert!(err.to_string().contains("trailing"), "{err}");

    // Required compressed extension AND unknown required extension both rejected.
    for req_ext in ["KHR_draco_mesh_compression", "VENDOR_required_shader"] {
        let mut req = Glb::parse(&base).unwrap().json;
        req["extensionsRequired"] = json!([req_ext]);
        let req_bytes = pack_glb(&req, chunks(&base).unwrap().bin.unwrap(), None);
        let err = gb_gltf::edit_material_base_color(&req_bytes, 0, [0.2, 0.3, 0.4]).unwrap_err();
        assert!(err.to_string().contains(req_ext), "{req_ext}: {err}");
    }

    // inspect distinguishes selfContained from geometryValid/editSupported.
    let mut bad_geom = Glb::parse(&base).unwrap().json;
    bad_geom["meshes"][0]["primitives"][0]["attributes"]["POSITION"] = json!(999);
    let bad_geom_bytes = pack_glb(&bad_geom, chunks(&base).unwrap().bin.unwrap(), None);
    let info = gb_gltf::inspect_glb(&bad_geom_bytes).unwrap();
    assert_eq!(info["selfContained"], true);
    assert_eq!(info["geometryValid"], false);
    assert_eq!(info["editSupported"], false);

    let _ = std::fs::remove_dir_all(&dir);
}
