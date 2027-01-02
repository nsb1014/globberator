//! Integration tests for `gb-fbx` using self-contained public ASCII FBX 7.4 fixtures.
//!
//! Covers:
//! 1. Skinned character with animation clip (verifying actual vertex positions through the clip)
//! 2. Blend shapes (morph targets) with animated weights
//! 3. Pivots, pre-rotation, units (cm -> m), and up-axis (Z-up -> Y-up) + metadata preservation
//! 4. Embedded PNG texture, missing external texture named, and unsupported elements named
//! 5. Broken / damaged / non-FBX files
//! 6. Resource limits (file bytes, allocator memory, vertices, bones, clip length, node depth)

use gb_fbx::{read_fbx_bytes, Limits};
use gb_gltf::{inspect_glb, Glb};

const FBX_TICK: i64 = 46_186_158_000;

/// Minimal valid 1x1 red PNG (67 bytes), base64-encoded for ASCII FBX Video Content.
const TINY_PNG_B64: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC";

fn header(up_axis: i32, unit_scale_cm: f64) -> String {
    format!(
        r#"; FBX 7.4.0 project file
FBXHeaderExtension:  {{
    FBXHeaderVersion: 1003
    FBXVersion: 7400
}}
GlobalSettings:  {{
    Version: 1000
    Properties70:  {{
        P: "UpAxis", "int", "Integer", "",{up_axis}
        P: "UpAxisSign", "int", "Integer", "",1
        P: "FrontAxis", "int", "Integer", "",2
        P: "FrontAxisSign", "int", "Integer", "",1
        P: "CoordAxis", "int", "Integer", "",0
        P: "CoordAxisSign", "int", "Integer", "",1
        P: "OriginalUpAxis", "int", "Integer", "",{up_axis}
        P: "OriginalUpAxisSign", "int", "Integer", "",1
        P: "UnitScaleFactor", "double", "Number", "",{unit_scale_cm}
        P: "OriginalUnitScaleFactor", "double", "Number", "",{unit_scale_cm}
        P: "TimeMode", "enum", "", "",6
    }}
}}
"#
    )
}

/// 2-bone skinned strip (Root at origin, Arm at y=1.0) with UVs and a 1-second clip
/// rotating Arm from 0 deg to 90 deg around Z.
fn skinned_clip_fbx() -> String {
    let mut s = header(1, 100.0); // +Y up, 100 cm = 1.0 m
    let t1 = FBX_TICK;
    s.push_str(&format!(
        r#"Objects:  {{
    Geometry: 100, "Geometry::BodyMesh", "Mesh" {{
        Vertices: *12 {{
            a: -0.1,0,0, 0.1,0,0, 0.1,2,0, -0.1,2,0
        }}
        PolygonVertexIndex: *4 {{
            a: 0,1,2,-4
        }}
        LayerElementNormal: 0 {{
            Version: 101
            Name: ""
            MappingInformationType: "ByVertice"
            ReferenceInformationType: "Direct"
            Normals: *12 {{
                a: 0,0,1, 0,0,1, 0,0,1, 0,0,1
            }}
        }}
        LayerElementUV: 0 {{
            Version: 101
            Name: "UVMap"
            MappingInformationType: "ByPolygonVertex"
            ReferenceInformationType: "Direct"
            UV: *8 {{
                a: 0,0, 1,0, 1,1, 0,1
            }}
        }}
        Layer: 0 {{
            Version: 100
            LayerElement:  {{
                Type: "LayerElementNormal"
                TypedIndex: 0
            }}
            LayerElement:  {{
                Type: "LayerElementUV"
                TypedIndex: 0
            }}
        }}
    }}
    Model: 200, "Model::Body", "Mesh" {{
        Version: 232
        Properties70:  {{
            P: "Lcl Translation", "Lcl Translation", "", "A",0,0,0
        }}
    }}
    NodeAttribute: 201, "NodeAttribute::Root", "LimbNode" {{
        TypeFlags: "Skeleton"
    }}
    Model: 210, "Model::Root", "LimbNode" {{
        Version: 232
        Properties70:  {{
            P: "Lcl Translation", "Lcl Translation", "", "A",0,0,0
        }}
    }}
    NodeAttribute: 202, "NodeAttribute::Arm", "LimbNode" {{
        TypeFlags: "Skeleton"
    }}
    Model: 220, "Model::Arm", "LimbNode" {{
        Version: 232
        Properties70:  {{
            P: "Lcl Translation", "Lcl Translation", "", "A",0,1,0
            P: "Lcl Rotation", "Lcl Rotation", "", "A",0,0,0
        }}
    }}
    Deformer: 300, "Deformer::Skin", "Skin" {{
        Version: 101
        Link_DeformAcuracy: 50
    }}
    Deformer: 301, "SubDeformer::ClusterRoot", "Cluster" {{
        Version: 100
        Indexes: *2 {{
            a: 0,1
        }}
        Weights: *2 {{
            a: 1,1
        }}
        Transform: *16 {{
            a: 1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,1
        }}
        TransformLink: *16 {{
            a: 1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,1
        }}
    }}
    Deformer: 302, "SubDeformer::ClusterArm", "Cluster" {{
        Version: 100
        Indexes: *2 {{
            a: 2,3
        }}
        Weights: *2 {{
            a: 1,1
        }}
        Transform: *16 {{
            a: 1,0,0,0, 0,1,0,0, 0,0,1,0, 0,-1,0,1
        }}
        TransformLink: *16 {{
            a: 1,0,0,0, 0,1,0,0, 0,0,1,0, 0,1,0,1
        }}
    }}
    AnimationStack: 400, "AnimStack::Wave", "" {{
        Properties70:  {{
            P: "LocalStart", "KTime", "Time", "",0
            P: "LocalStop", "KTime", "Time", "",{t1}
        }}
    }}
    AnimationLayer: 401, "AnimLayer::BaseLayer", "" {{
    }}
    AnimationCurveNode: 402, "AnimCurveNode::R", "" {{
        Properties70:  {{
            P: "d|X", "Number", "", "A",0
            P: "d|Y", "Number", "", "A",0
            P: "d|Z", "Number", "", "A",0
        }}
    }}
    AnimationCurve: 403, "AnimCurve::RZ", "" {{
        Default: 0
        KeyVer: 4008
        KeyTime: *2 {{
            a: 0,{t1}
        }}
        KeyValueFloat: *2 {{
            a: 0,90
        }}
        KeyAttrFlags: *1 {{
            a: 24836
        }}
        KeyAttrDataFloat: *4 {{
            a: 0,0,0,0
        }}
        KeyAttrRefCount: *1 {{
            a: 2
        }}
    }}
}}
Connections:  {{
    C: "OO",100,200
    C: "OO",200,0
    C: "OO",201,210
    C: "OO",210,0
    C: "OO",202,220
    C: "OO",220,210
    C: "OO",300,100
    C: "OO",301,300
    C: "OO",210,301
    C: "OO",302,300
    C: "OO",220,302
    C: "OO",401,400
    C: "OO",402,401
    C: "OP",402,220, "Lcl Rotation"
    C: "OP",403,402, "d|Z"
}}
"#
    ));
    s
}

/// Mesh with a BlendShape ("Smile") moving vertex 2 by +0.5 in Y and an animation clip
/// driving DeformPercent from 0 to 100 over 1 second.
fn blend_shape_fbx() -> String {
    let mut s = header(1, 100.0);
    let t1 = FBX_TICK;
    s.push_str(&format!(
        r#"Objects:  {{
    Geometry: 100, "Geometry::FaceMesh", "Mesh" {{
        Vertices: *9 {{
            a: 0,0,0, 1,0,0, 0,1,0
        }}
        PolygonVertexIndex: *3 {{
            a: 0,1,-3
        }}
        LayerElementNormal: 0 {{
            Version: 101
            Name: ""
            MappingInformationType: "ByVertice"
            ReferenceInformationType: "Direct"
            Normals: *9 {{
                a: 0,0,1, 0,0,1, 0,0,1
            }}
        }}
        Layer: 0 {{
            Version: 100
            LayerElement:  {{
                Type: "LayerElementNormal"
                TypedIndex: 0
            }}
        }}
    }}
    Model: 200, "Model::Face", "Mesh" {{
        Version: 232
    }}
    Deformer: 300, "Deformer::BlendDef", "BlendShape" {{
        Version: 100
    }}
    Deformer: 301, "SubDeformer::Smile", "BlendShapeChannel" {{
        Version: 100
        DeformPercent: 0
        FullWeights: *1 {{
            a: 100
        }}
    }}
    Geometry: 302, "Geometry::SmileShape", "Shape" {{
        Version: 100
        Indexes: *1 {{
            a: 2
        }}
        Vertices: *3 {{
            a: 0,0.5,0
        }}
        Normals: *3 {{
            a: 0,0,0
        }}
    }}
    AnimationStack: 400, "AnimStack::Blink", "" {{
        Properties70:  {{
            P: "LocalStart", "KTime", "Time", "",0
            P: "LocalStop", "KTime", "Time", "",{t1}
        }}
    }}
    AnimationLayer: 401, "AnimLayer::BaseLayer", "" {{
    }}
    AnimationCurveNode: 402, "AnimCurveNode::DeformPercent", "" {{
        Properties70:  {{
            P: "d|DeformPercent", "Number", "", "A",0
        }}
    }}
    AnimationCurve: 403, "AnimCurve::DP", "" {{
        Default: 0
        KeyVer: 4008
        KeyTime: *2 {{
            a: 0,{t1}
        }}
        KeyValueFloat: *2 {{
            a: 0,100
        }}
        KeyAttrFlags: *1 {{
            a: 24836
        }}
        KeyAttrDataFloat: *4 {{
            a: 0,0,0,0
        }}
        KeyAttrRefCount: *1 {{
            a: 2
        }}
    }}
}}
Connections:  {{
    C: "OO",100,200
    C: "OO",200,0
    C: "OO",300,100
    C: "OO",301,300
    C: "OO",302,301
    C: "OO",401,400
    C: "OO",402,401
    C: "OP",402,301, "DeformPercent"
    C: "OP",403,402, "d|DeformPercent"
}}
"#
    ));
    s
}

/// Z-up, centimetre-unit (UnitScaleFactor=1.0) FBX with PreRotation and RotationPivot.
fn pivot_prerot_zup_cm_fbx() -> String {
    let mut s = header(2, 1.0); // +Z up, 1 cm = 0.01 m
    s.push_str(
        r#"Objects:  {
    Geometry: 100, "Geometry::UnitTri", "Mesh" {
        Vertices: *9 {
            a: 0,0,0, 100,0,0, 0,0,100
        }
        PolygonVertexIndex: *3 {
            a: 0,1,-3
        }
    }
    Model: 200, "Model::PivotNode", "Mesh" {
        Version: 232
        Properties70:  {
            P: "PreRotation", "Vector3D", "Vector", "",90,0,0
            P: "RotationPivot", "Vector3D", "Vector", "",10,0,0
            P: "Lcl Translation", "Lcl Translation", "", "A",0,0,0
        }
    }
}
Connections:  {
    C: "OO",100,200
    C: "OO",200,0
}
"#,
    );
    s
}

/// Scene with embedded PNG texture, missing external texture, Light, and Camera.
fn textures_and_unsupported_fbx() -> String {
    let mut s = header(1, 100.0);
    s.push_str(&format!(
        r#"Objects:  {{
    Geometry: 100, "Geometry::Quad", "Mesh" {{
        Vertices: *12 {{
            a: 0,0,0, 1,0,0, 1,1,0, 0,1,0
        }}
        PolygonVertexIndex: *4 {{
            a: 0,1,2,-4
        }}
        LayerElementUV: 0 {{
            Version: 101
            Name: "UVMap"
            MappingInformationType: "ByPolygonVertex"
            ReferenceInformationType: "Direct"
            UV: *8 {{
                a: 0,0, 1,0, 1,1, 0,1
            }}
        }}
        LayerElementMaterial: 0 {{
            Version: 101
            Name: ""
            MappingInformationType: "AllSame"
            ReferenceInformationType: "IndexToDirect"
            Materials: *1 {{
                a: 0
            }}
        }}
        Layer: 0 {{
            Version: 100
            LayerElement:  {{
                Type: "LayerElementUV"
                TypedIndex: 0
            }}
            LayerElement:  {{
                Type: "LayerElementMaterial"
                TypedIndex: 0
            }}
        }}
    }}
    Model: 200, "Model::TexturedQuad", "Mesh" {{
        Version: 232
    }}
    Material: 300, "Material::HeroMat", "" {{
        Version: 102
        ShadingModel: "phong"
        Properties70:  {{
            P: "DiffuseColor", "Color", "", "A",1,1,1
        }}
    }}
    Video: 310, "Video::EmbeddedRed", "Clip" {{
        Type: "Clip"
        FileName: "embedded_red.png"
        RelativeFilename: "embedded_red.png"
        Content: "{TINY_PNG_B64}"
    }}
    Texture: 311, "Texture::AlbedoTex", "" {{
        Type: "TextureVideoClip"
        Version: 202
        TextureName: "Texture::AlbedoTex"
        FileName: "embedded_red.png"
        RelativeFilename: "embedded_red.png"
    }}
    Texture: 312, "Texture::MissingNormalTex", "" {{
        Type: "TextureVideoClip"
        Version: 202
        TextureName: "Texture::MissingNormalTex"
        FileName: "textures/missing_normal.png"
        RelativeFilename: "textures/missing_normal.png"
    }}
    NodeAttribute: 500, "NodeAttribute::SunLight", "Light" {{
        TypeFlags: "Light"
    }}
    Model: 501, "Model::SunLight", "Light" {{
        Version: 232
    }}
    NodeAttribute: 510, "NodeAttribute::MainCam", "Camera" {{
        TypeFlags: "Camera"
    }}
    Model: 511, "Model::MainCam", "Camera" {{
        Version: 232
    }}
}}
Connections:  {{
    C: "OO",100,200
    C: "OO",200,0
    C: "OO",300,200
    C: "OO",310,311
    C: "OP",311,300, "DiffuseColor"
    C: "OP",312,300, "NormalMap"
    C: "OO",500,501
    C: "OO",501,0
    C: "OO",510,511
    C: "OO",511,0
}}
"#
    ));
    s
}

#[test]
fn skinned_character_with_clip_matches_animated_vertices() {
    let fbx = skinned_clip_fbx();
    let res = read_fbx_bytes(fbx.as_bytes(), &Limits::default()).expect("read skinned FBX");

    // Emitted GLB must parse cleanly and pass inspect_glb.
    let glb = Glb::parse(&res.glb).expect("parse emitted GLB");
    let insp = inspect_glb(&res.glb).expect("inspect emitted GLB");
    assert_eq!(insp["selfContained"], true);
    assert_eq!(insp["geometryValid"], true);

    assert_eq!(res.report["summary"]["bones"], 2);
    assert_eq!(res.report["summary"]["skins"], 1);
    assert_eq!(res.report["summary"]["clips"], 1);

    let clip = &res.report["clips"][0];
    assert_eq!(clip["name"], "Wave");
    assert_eq!(clip["sampleRateHz"], 30.0);
    let max_err = clip["maxVertexErrorM"].as_f64().unwrap();
    assert!(max_err < 0.01, "expected small midpoint vertex error, got {max_err}");

    // Verify UV flip (FBX V=1 -> glTF V=0).
    let prim = &glb.json["meshes"][0]["primitives"][0];
    let uv_acc = prim["attributes"]["TEXCOORD_0"].as_u64().unwrap() as usize;
    let (uvs, w) = glb.read(uv_acc).unwrap();
    assert_eq!(w, 2);
    assert!(uvs.iter().any(|&v| (v - 0.0).abs() < 1e-5));
    assert!(uvs.iter().any(|&v| (v - 1.0).abs() < 1e-5));

    // Verify exported animation channel actually rotates Arm to ~90 deg around Z at t=1.0.
    let anim = &glb.json["animations"][0];
    assert_eq!(anim["name"], "Wave");
    let rot_ch = anim["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["target"]["path"] == "rotation")
        .expect("rotation channel");
    let samp_idx = rot_ch["sampler"].as_u64().unwrap() as usize;
    let out_acc = anim["samplers"][samp_idx]["output"].as_u64().unwrap() as usize;
    let (quats, qw) = glb.read(out_acc).unwrap();
    assert_eq!(qw, 4);
    let last_q = &quats[quats.len() - 4..];
    // 90 deg around Z -> [0, 0, sin(45°), cos(45°)] = [0, 0, 0.7071, 0.7071]
    assert!(
        (last_q[2].abs() - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-3
            && (last_q[3].abs() - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-3,
        "expected 90-deg Z quaternion at end of clip, got {last_q:?}"
    );

    // Independently evaluate exported GLB skinning at t=1.0 on top vertex (0.1, 2.0, 0.0):
    // Arm pivot is at (0, 1, 0); rotating +90 deg around Z maps local (0.1, 1.0, 0) -> (-1.0, 0.1, 0),
    // so world position must be (-1.0, 1.1, 0.0).
    let pos_acc = prim["attributes"]["POSITION"].as_u64().unwrap() as usize;
    let j_acc = prim["attributes"]["JOINTS_0"].as_u64().unwrap() as usize;
    let w_acc = prim["attributes"]["WEIGHTS_0"].as_u64().unwrap() as usize;
    let ibm_acc = glb.json["skins"][0]["inverseBindMatrices"].as_u64().unwrap() as usize;
    let (positions, _) = glb.read(pos_acc).unwrap();
    let (joints, _) = glb.read(j_acc).unwrap();
    let (weights, _) = glb.read(w_acc).unwrap();
    let (ibms, _) = glb.read(ibm_acc).unwrap();
    let arm_joint_idx = glb.json["skins"][0]["joints"]
        .as_array()
        .unwrap()
        .iter()
        .position(|v| {
            let ni = v.as_u64().unwrap() as usize;
            glb.json["nodes"][ni]["name"] == "Arm"
        })
        .expect("Arm joint in skin");
    let v_idx = positions
        .chunks_exact(3)
        .position(|p| (p[0] - 0.1).abs() < 1e-4 && (p[1] - 2.0).abs() < 1e-4)
        .expect("top-right vertex (0.1, 2.0, 0.0)");
    assert_eq!(joints[v_idx * 4] as usize, arm_joint_idx);
    assert!((weights[v_idx * 4] - 1.0).abs() < 1e-5);
    let ibm = &ibms[arm_joint_idx * 16..arm_joint_idx * 16 + 16];
    let p0 = [positions[v_idx * 3], positions[v_idx * 3 + 1], positions[v_idx * 3 + 2]];
    let local = [
        ibm[0] * p0[0] + ibm[4] * p0[1] + ibm[8] * p0[2] + ibm[12],
        ibm[1] * p0[0] + ibm[5] * p0[1] + ibm[9] * p0[2] + ibm[13],
        ibm[2] * p0[0] + ibm[6] * p0[1] + ibm[10] * p0[2] + ibm[14],
    ];
    let [qx, qy, qz, qw] = [last_q[0], last_q[1], last_q[2], last_q[3]];
    let rot_local = [
        (1.0 - 2.0 * (qy * qy + qz * qz)) * local[0] + 2.0 * (qx * qy - qz * qw) * local[1] + 2.0 * (qx * qz + qy * qw) * local[2],
        2.0 * (qx * qy + qz * qw) * local[0] + (1.0 - 2.0 * (qx * qx + qz * qz)) * local[1] + 2.0 * (qy * qz - qx * qw) * local[2],
        2.0 * (qx * qz - qy * qw) * local[0] + 2.0 * (qy * qz + qx * qw) * local[1] + (1.0 - 2.0 * (qx * qx + qy * qy)) * local[2],
    ];
    let arm_node = glb.json["skins"][0]["joints"][arm_joint_idx].as_u64().unwrap() as usize;
    let arm_t = glb.json["nodes"][arm_node]["translation"].as_array().unwrap();
    let world = [
        rot_local[0] + arm_t[0].as_f64().unwrap(),
        rot_local[1] + arm_t[1].as_f64().unwrap(),
        rot_local[2] + arm_t[2].as_f64().unwrap(),
    ];
    assert!(
        (world[0] - (-1.0)).abs() < 1e-3 && (world[1] - 1.1).abs() < 1e-3 && world[2].abs() < 1e-3,
        "expected skinned vertex at (-1.0, 1.1, 0.0), got {world:?}"
    );
}

#[test]
fn blend_shapes_and_animated_weights_are_preserved() {
    let fbx = blend_shape_fbx();
    let res = read_fbx_bytes(fbx.as_bytes(), &Limits::default()).expect("read blend shape FBX");
    let glb = Glb::parse(&res.glb).expect("parse emitted GLB");

    assert_eq!(res.report["summary"]["morphTargets"], 1);
    let mesh = &glb.json["meshes"][0];
    assert_eq!(mesh["extras"]["targetNames"], serde_json::json!(["Smile"]));
    let pos_acc = mesh["primitives"][0]["targets"][0]["POSITION"].as_u64().unwrap() as usize;
    let (deltas, w) = glb.read(pos_acc).unwrap();
    assert_eq!(w, 3);
    // Vertex 2 should have +0.5 Y offset.
    let max_dy = deltas.chunks_exact(3).map(|d| d[1]).fold(0.0f64, f64::max);
    assert!((max_dy - 0.5).abs() < 1e-4, "expected +0.5 Y morph delta, got {max_dy}");

    // Verify animated weights channel goes from 0.0 to 1.0.
    let anim = &glb.json["animations"][0];
    let w_ch = anim["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["target"]["path"] == "weights")
        .expect("weights animation channel");
    let samp_idx = w_ch["sampler"].as_u64().unwrap() as usize;
    let out_acc = anim["samplers"][samp_idx]["output"].as_u64().unwrap() as usize;
    let (vals, _) = glb.read(out_acc).unwrap();
    assert!(vals.first().copied().unwrap().abs() < 1e-4);
    assert!((vals.last().copied().unwrap() - 1.0).abs() < 1e-4);
}

#[test]
fn pivots_prerotation_units_and_up_axis_normalize_and_preserve_metadata() {
    let fbx = pivot_prerot_zup_cm_fbx();
    let res = read_fbx_bytes(fbx.as_bytes(), &Limits::default()).expect("read Z-up cm FBX");
    let glb = Glb::parse(&res.glb).expect("parse emitted GLB");

    assert_eq!(res.report["source"]["originalAxisUp"], "+Z");
    assert!((res.report["source"]["originalUnitMeters"].as_f64().unwrap() - 0.01).abs() < 1e-6);
    assert_eq!(res.report["source"]["normalizedAxes"], "right_handed_y_up");
    assert_eq!(res.report["source"]["normalizedUnitMeters"], 1.0);

    // Original PreRotation and RotationPivot must be preserved in report.nodeMetadata.
    let meta = res.report["nodeMetadata"].as_array().unwrap();
    let node_meta = meta
        .iter()
        .find(|m| m["node"] == "PivotNode")
        .expect("PivotNode metadata preserved");
    assert_eq!(node_meta["preRotationDeg"], serde_json::json!([90.0, 0.0, 0.0]));
    assert_eq!(node_meta["rotationPivot"], serde_json::json!([10.0, 0.0, 0.0]));

    // 100 cm vertex must normalize to ~1.0 m span in the exported GLB.
    let pos_acc = glb.json["meshes"][0]["primitives"][0]["attributes"]["POSITION"]
        .as_u64()
        .unwrap() as usize;
    let (pos, _) = glb.read(pos_acc).unwrap();
    let max_coord = pos.iter().map(|v| v.abs()).fold(0.0f64, f64::max);
    assert!(
        (max_coord - 1.0).abs() < 1e-3,
        "expected 100cm normalized to 1.0m, got max_coord={max_coord}"
    );
}

#[test]
fn embedded_textures_come_through_and_missing_or_unsupported_are_named() {
    let fbx = textures_and_unsupported_fbx();
    let res = read_fbx_bytes(fbx.as_bytes(), &Limits::default()).expect("read textured FBX");
    let glb = Glb::parse(&res.glb).expect("parse emitted GLB");

    assert_eq!(res.report["summary"]["embeddedTextures"], 1);
    assert_eq!(res.report["summary"]["missingTextures"], 1);
    assert_eq!(glb.json["images"][0]["mimeType"], "image/png");
    let bv = glb.json["images"][0]["bufferView"].as_u64().unwrap() as usize;
    let png_bytes = glb.view_bytes(bv).unwrap();
    assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

    // Missing external texture is explicitly named.
    let missing = res.report["missingTextures"].as_array().unwrap();
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0]["texture"], "MissingNormalTex");
    assert_eq!(missing[0]["relativeFilename"], "textures/missing_normal.png");

    // Lights and cameras are explicitly named in report.unsupported (never dropped silently).
    let unsup = res.report["unsupported"].as_array().unwrap();
    assert!(unsup.iter().any(|u| u["kind"] == "light" && u["name"] == "SunLight"));
    assert!(unsup.iter().any(|u| u["kind"] == "camera" && u["name"] == "MainCam"));
    assert!(unsup.iter().any(|u| u["kind"] == "missingTexture"));
}

#[test]
fn broken_and_non_fbx_files_are_rejected() {
    let limits = Limits::default();
    assert!(read_fbx_bytes(b"", &limits).is_err());
    assert!(read_fbx_bytes(b"not an fbx file at all", &limits).is_err());
    // Truncated binary FBX header
    let truncated = b"Kaydara FBX Binary  \x00\x1a\x00\xe8\x1c\x00\x00";
    assert!(read_fbx_bytes(truncated, &limits).is_err());
    // OBJ text masquerading as FBX must be refused because FileFormat::Fbx is enforced
    let obj = b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
    assert!(read_fbx_bytes(obj, &limits).is_err());
}

#[test]
fn resource_limits_are_enforced() {
    let fbx = skinned_clip_fbx();
    let bytes = fbx.as_bytes();

    // 1. File byte limit
    let mut lim = Limits::default();
    lim.max_file_bytes = 64;
    let err = read_fbx_bytes(bytes, &lim).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(||panic!("{err:#}"));
    assert_eq!((d.code,d.path.as_str()),("fbx.resourceLimit","/limits/max_file_bytes"));
    assert_eq!(d.received,Some(serde_json::json!(bytes.len())));
    assert_eq!(d.allowed["maximum"],serde_json::json!(64));

    // 2. Allocator memory limit (enforced inside ufbx)
    let mut lim = Limits::default();
    lim.max_memory_bytes = 1024;
    assert!(read_fbx_bytes(bytes, &lim).is_err());

    // 3. Vertex limit
    let mut lim = Limits::default();
    lim.max_vertices = 2;
    let err = read_fbx_bytes(bytes, &lim).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(||panic!("{err:#}"));
    assert_eq!((d.code,d.path.as_str()),("fbx.resourceLimit","/limits/max_vertices"));
    assert_eq!(d.received,Some(serde_json::json!(4)));
    assert_eq!(d.allowed["maximum"],serde_json::json!(2));

    // 4. Bone limit
    let mut lim = Limits::default();
    lim.max_bones = 1;
    let err = read_fbx_bytes(bytes, &lim).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(||panic!("{err:#}"));
    assert_eq!((d.code,d.path.as_str()),("fbx.resourceLimit","/limits/max_bones"));
    assert_eq!(d.received,Some(serde_json::json!(2)));
    assert_eq!(d.allowed["maximum"],serde_json::json!(1));

    // 5. Clip length limit
    let mut lim = Limits::default();
    lim.max_clip_seconds = 0.5;
    let err = read_fbx_bytes(bytes, &lim).unwrap_err();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(||panic!("{err:#}"));
    assert_eq!((d.code,d.path.as_str()),("fbx.resourceLimit","/limits/max_clip_seconds"));
    assert_eq!(d.received,Some(serde_json::json!(1.0)));
    assert_eq!(d.allowed["maximum"],serde_json::json!(0.5));

    // 6. Node depth limit
    let mut lim = Limits::default();
    lim.max_node_depth = 1;
    assert!(read_fbx_bytes(bytes, &lim).is_err());
}

/// Modify only a single intended location in a public synthetic fixture.
fn replace_one(s: &mut String, old: &str, new: &str) {
    assert_eq!(s.matches(old).count(), 1, "fixture anchor {old:?}");
    *s = s.replacen(old, new, 1);
}

fn time_mode_24(s: &mut String) {
    replace_one(s, r#"P: "TimeMode", "enum", "", "",6"#,
        r#"P: "TimeMode", "enum", "", "",11"#);
}

fn add_t_pose(s: &mut String, start: i64, stop: i64) {
    let objects = format!(r#"
    AnimationStack: 410, "AnimStack::T-Pose", "" {{
        Properties70: {{
            P: "LocalStart", "KTime", "Time", "",{start}
            P: "LocalStop", "KTime", "Time", "",{stop}
        }}
    }}
    AnimationLayer: 411, "AnimLayer::Still", "" {{}}
    AnimationCurveNode: 412, "AnimCurveNode::R", "" {{
        Properties70: {{
            P: "d|X", "Number", "", "A",0
            P: "d|Y", "Number", "", "A",0
            P: "d|Z", "Number", "", "A",0
        }}
    }}
    AnimationCurve: 413, "AnimCurve::RZ", "" {{
        Default: 0
        KeyVer: 4008
        KeyTime: *2 {{ a: {start},{stop} }}
        KeyValueFloat: *2 {{ a: 0,0 }}
        KeyAttrFlags: *1 {{ a: 24836 }}
        KeyAttrDataFloat: *4 {{ a: 0,0,0,0 }}
        KeyAttrRefCount: *1 {{ a: 2 }}
    }}
}}
Connections:  {{
    C: "OO",411,410
    C: "OO",412,411
    C: "OP",412,220, "Lcl Rotation"
    C: "OP",413,412, "d|Z""#);
    replace_one(s, "}\nConnections:  {", &objects);
}

fn wrapped_24fps_fbx() -> String {
    let mut s = skinned_clip_fbx();
    time_mode_24(&mut s);
    let step = FBX_TICK / 24;
    let start = 5 * step; // deliberately not t=0, and not on a 30 fps clock
    let stop = start + FBX_TICK;
    replace_one(&mut s, r#"P: "LocalStart", "KTime", "Time", "",0"#,
        &format!(r#"P: "LocalStart", "KTime", "Time", "",{start}"#));
    replace_one(&mut s, &format!(r#"P: "LocalStop", "KTime", "Time", "",{FBX_TICK}"#),
        &format!(r#"P: "LocalStop", "KTime", "Time", "",{stop}"#));
    replace_one(&mut s, &format!("KeyTime: *2 {{\n            a: 0,{FBX_TICK}"),
        &format!("KeyTime: *3 {{\n            a: {start},{},{stop}", start + step));
    replace_one(&mut s, "KeyValueFloat: *2 {\n            a: 0,90",
        "KeyValueFloat: *3 {\n            a: 0,360,360");
    replace_one(&mut s, "KeyAttrRefCount: *1 {\n            a: 2",
        "KeyAttrRefCount: *1 {\n            a: 3");
    add_t_pose(&mut s, start, stop);
    s
}

fn animation<'a>(g: &'a Glb, name: &str) -> &'a serde_json::Value {
    g.json["animations"].as_array().unwrap().iter()
        .find(|a| a["name"] == name).unwrap_or_else(|| panic!("missing GLB clip {name}"))
}

fn clip_report<'a>(r: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
    r["clips"].as_array().unwrap().iter()
        .find(|a| a["name"] == name).unwrap_or_else(|| panic!("missing reported clip {name}"))
}

fn accessor(g: &Glb, index: &serde_json::Value) -> (Vec<f64>, usize) {
    g.read(index.as_u64().unwrap() as usize).unwrap()
}

/// The actual emitted f32 time accessor, not a clock inferred from the report.
fn native_clock(g: &Glb, a: &serde_json::Value, fps: f64, frames: usize) {
    assert!(!a["samplers"].as_array().unwrap().is_empty());
    for sampler in a["samplers"].as_array().unwrap() {
        let (times, n) = accessor(g, &sampler["input"]);
        assert_eq!(n, 1);
        assert_eq!(times.len(), frames, "{}", a["name"]);
        for (k, t) in times.iter().enumerate() {
            assert_eq!(*t, (k as f64 / fps) as f32 as f64, "native key {k}");
        }
    }
}

/// Independent read-back of base TRS and the serialized channel key, used
/// only on these tiny synthetic fixtures. No ufbx or reader error routine.
fn glb_key(g: &Glb, a: &serde_json::Value, node: usize, path: &str, frame: usize) -> Vec<f64> {
    if let Some(ch) = a["channels"].as_array().unwrap().iter().find(|ch|
        ch["target"]["node"].as_u64() == Some(node as u64) && ch["target"]["path"] == path)
    {
        let samp = &a["samplers"][ch["sampler"].as_u64().unwrap() as usize];
        let (values, n) = accessor(g, &samp["output"]);
        return values[frame*n..(frame+1)*n].to_vec();
    }
    g.json["nodes"][node][path].as_array().unwrap().iter()
        .map(|v| v.as_f64().unwrap()).collect()
}

fn near(a: &[f64], b: &[f64], tol: f64) {
    assert_eq!(a.len(), b.len());
    assert!(a.iter().zip(b).all(|(x,y)| (x-y).abs() <= tol), "{a:?} vs {b:?}");
}

/// Pose a point through the actual serialized TRS chain. The fixture's
/// joint parentage, weights and inverse binds are all read from the GLB.
fn node_world(g: &Glb, a: &serde_json::Value, mut node: usize, frame: usize, mut p: [f64;3]) -> [f64;3] {
    let nodes = g.json["nodes"].as_array().unwrap();
    loop {
        let s = glb_key(g,a,node,"scale",frame);
        let r = glb_key(g,a,node,"rotation",frame);
        let t = glb_key(g,a,node,"translation",frame);
        let [x,y,z,w] = [r[0],r[1],r[2],r[3]];
        let [px,py,pz] = [p[0]*s[0],p[1]*s[1],p[2]*s[2]];
        p = [
            t[0]+(1.-2.*(y*y+z*z))*px+2.*(x*y-z*w)*py+2.*(x*z+y*w)*pz,
            t[1]+2.*(x*y+z*w)*px+(1.-2.*(x*x+z*z))*py+2.*(y*z-x*w)*pz,
            t[2]+2.*(x*z-y*w)*px+2.*(y*z+x*w)*py+(1.-2.*(x*x+y*y))*pz,
        ];
        let Some(parent) = nodes.iter().position(|n| n["children"].as_array().is_some_and(|cs|
            cs.iter().any(|c| c.as_u64()==Some(node as u64)))) else { return p; };
        node = parent;
    }
}

fn still_skinned_vertices(g: &Glb, a: &serde_json::Value, frames: usize) {
    let prim = &g.json["meshes"][0]["primitives"][0];
    let attr = &prim["attributes"];
    let (positions, p_n) = accessor(g,&attr["POSITION"]);
    let (joints, j_n) = accessor(g,&attr["JOINTS_0"]);
    let (weights, w_n) = accessor(g,&attr["WEIGHTS_0"]);
    let skin = &g.json["skins"][0];
    let (ibms, m_n) = accessor(g,&skin["inverseBindMatrices"]);
    assert_eq!((p_n,j_n,w_n,m_n),(3,4,4,16));
    let map = skin["joints"].as_array().unwrap();
    for frame in 0..frames {
        for (i, p) in positions.chunks_exact(3).enumerate() {
            let mut world = [0.;3];
            for k in 0..4 {
                let weight = weights[4*i+k];
                if weight == 0. { continue; }
                let j = joints[4*i+k] as usize;
                let m = &ibms[16*j..16*j+16];
                let local = std::array::from_fn(|r| m[r]*p[0]+m[4+r]*p[1]+m[8+r]*p[2]+m[12+r]);
                let q = node_world(g,a,map[j].as_u64().unwrap() as usize,frame,local);
                for r in 0..3 { world[r] += q[r]*weight; }
            }
            near(&world,p,1e-5);
        }
    }
}

#[test]
fn native_24fps_wrap_stays_still_and_constant_t_pose_is_delivered() {
    let text = wrapped_24fps_fbx();
    let res = read_fbx_bytes(text.as_bytes(), &Limits::default()).unwrap();
    let g = Glb::parse(&res.glb).unwrap();
    assert_eq!(res.report["summary"]["sourceClips"], 2);
    assert_eq!(res.report["summary"]["clips"], 2);
    assert_eq!(g.json["animations"].as_array().unwrap().len(), 2);
    for name in ["Wave","T-Pose"] {
        let report = clip_report(&res.report,name);
        assert_eq!(report["sampleRateHz"],24.0);
        assert_eq!(report["frames"],25);
        assert_eq!(report["delivered"],true);
        near(&[report["sourceTimeBegin"].as_f64().unwrap(),report["sourceTimeEnd"].as_f64().unwrap(),
              report["durationSeconds"].as_f64().unwrap()], &[5./24.,29./24.,1.],1e-10);
        let a = animation(&g,name);
        native_clock(&g,a,24.,25);
        if name == "T-Pose" {
            let channels = a["channels"].as_array().unwrap();
            assert_eq!(channels.len(),1,"constant stack must have a playable channel");
            assert_eq!(report["channels"],1);
            let ch = &channels[0];
            assert_eq!(ch["target"]["path"],"translation");
            let sampler = &a["samplers"][ch["sampler"].as_u64().unwrap() as usize];
            let (vals,n) = accessor(&g,&sampler["output"]);
            assert_eq!(n,3);
            assert_eq!(vals.len(),75);
            for v in vals.chunks_exact(n) { near(v,&vals[..n],0.); }
        }
        // The 360° change occupies one source frame. Every *exported*
        // native pose must remain the rest pose, not take a spurious spin.
        still_skinned_vertices(&g,a,25);
        assert!(report["maxVertexErrorM"].as_f64().unwrap() < 1e-5,"{report}");
    }
}

/// A one-frame clip with a translated triangle. FBX has exact f64 authored
/// values here, deliberately not representable as f32 GLB channel values.
/// An animation-only FBX has the same authored clock but no measurable points.
fn frame_translation_fbx(mesh: bool) -> String {
    let mut s = header(1,100.);
    time_mode_24(&mut s);
    let step = FBX_TICK / 24;
    let start = 9 * step;
    let stop = start + step;
    let geometry = if mesh { r#"
    Geometry: 100, "Geometry::Triangle", "Mesh" {
        Vertices: *9 { a: 0,0,0, 1,0,0, 0,1,0 }
        PolygonVertexIndex: *3 { a: 0,1,-3 }
    }"# } else { "" };
    let ty = if mesh { "Mesh" } else { "Null" };
    let geo_conn = if mesh { r#"C: "OO",100,200"# } else { "" };
    s.push_str(&format!(r#"
Objects: {{
    {geometry}
    Model: 200, "Model::Moving", "{ty}" {{
        Version: 232
        Properties70: {{
            P: "Lcl Translation", "Lcl Translation", "", "A",0,0,0
        }}
    }}
    AnimationStack: 400, "AnimStack::Frame", "" {{
        Properties70: {{
            P: "LocalStart", "KTime", "Time", "",{start}
            P: "LocalStop", "KTime", "Time", "",{stop}
        }}
    }}
    AnimationLayer: 401, "AnimLayer::Base", "" {{}}
    AnimationCurveNode: 402, "AnimCurveNode::T", "" {{
        Properties70: {{
            P: "d|X", "Number", "", "A",0
            P: "d|Y", "Number", "", "A",0
            P: "d|Z", "Number", "", "A",0
        }}
    }}
    AnimationCurve: 403, "AnimCurve::TX", "" {{
        Default: 0
        KeyVer: 4008
        KeyTime: *2 {{ a: {start},{stop} }}
        KeyValueFloat: *2 {{ a: 100000.003125,100000.01171875 }}
        KeyAttrFlags: *1 {{ a: 24836 }}
        KeyAttrDataFloat: *4 {{ a: 0,0,0,0 }}
        KeyAttrRefCount: *1 {{ a: 2 }}
    }}
}}
Connections: {{
    {geo_conn}
    C: "OO",200,0
    C: "OO",401,400
    C: "OO",402,401
    C: "OP",402,200, "Lcl Translation"
    C: "OP",403,402, "d|X"
}}
"#));
    s
}

#[test]
fn whole_frame_error_matches_emitted_f32_vertices_and_is_null_without_probes() {
    let text = frame_translation_fbx(true);
    let res = read_fbx_bytes(text.as_bytes(), &Limits::default()).unwrap();
    let g = Glb::parse(&res.glb).unwrap();
    let a = animation(&g,"Frame");
    let report = clip_report(&res.report,"Frame");
    native_clock(&g,a,24.,2);
    assert_eq!(report["frames"],2);
    assert_eq!(report["sampleRateHz"],24.0);
    near(&[report["sourceTimeBegin"].as_f64().unwrap()],&[9./24.],1e-10);
    assert_eq!(report["durationSeconds"],serde_json::json!((1./24.) as f32 as f64));
    assert!(res.report["vertexErrorSampling"].as_str().unwrap().contains("whole frames"));
    let node = g.json["nodes"].as_array().unwrap().iter().position(|n|n["name"]=="Moving").unwrap();
    let (pos,n) = accessor(&g,&g.json["meshes"][0]["primitives"][0]["attributes"]["POSITION"]);
    assert_eq!((pos.len(),n),(9,3));
    let mut actual: Vec<_> = pos.chunks_exact(3).map(|p| [p[0] as i32,p[1] as i32,p[2] as i32]).collect();
    assert!(pos.iter().all(|x| x.fract()==0.));
    actual.sort();
    assert_eq!(actual,vec![[0,0,0],[0,1,0],[1,0,0]]);
    let mut max: f64 = 0.;
    for (frame,x) in [100000.003125,100000.01171875].into_iter().enumerate() {
        for p in pos.chunks_exact(3) {
            // Actual output positions are f32 accessor data and animation
            // values. The analytical FBX whole-frame position is f64.
            let world = node_world(&g,a,node,frame,[p[0],p[1],p[2]]);
            let want = [p[0]+x,p[1],p[2]];
            let error = world.iter().zip(want).map(|(a,b)|(a-b).powi(2)).sum::<f64>().sqrt();
            max = max.max(error);
        }
    }
    assert!(max > 0.001,"fixture must distinguish real f32 error from zero");
    near(&[report["maxVertexErrorM"].as_f64().unwrap()],&[max],1e-7);
    assert_eq!(report["vertexErrorFrames"],2);
    assert_eq!(report["vertexErrorSamples"],6);

    let no_mesh = frame_translation_fbx(false);
    let res = read_fbx_bytes(no_mesh.as_bytes(), &Limits::default()).unwrap();
    let g = Glb::parse(&res.glb).unwrap();
    native_clock(&g,animation(&g,"Frame"),24.,2);
    let row = clip_report(&res.report,"Frame");
    assert_eq!(row["delivered"],true);
    assert_eq!(row["maxVertexErrorM"],serde_json::Value::Null);
    assert_eq!(row["vertexErrorFrames"],0);
    assert_eq!(row["vertexErrorSamples"],0);
}

/// Two authored triangles with two equal-position *distinct* control pairs.
/// Vary one exported attribute at just the second copy of the first corner.
/// Every other value is the same; the second shared corner must still merge.
fn dedup_fbx(change: &str) -> String {
    let mut s = skinned_clip_fbx();
    replace_one(&mut s,"Vertices: *12 {\n            a: -0.1,0,0, 0.1,0,0, 0.1,2,0, -0.1,2,0",
        "Vertices: *18 {\n            a: -0.1,0,0, 0.1,0,0, 0.1,2,0, -0.1,0,0, 0.1,2,0, -0.1,2,0");
    replace_one(&mut s,"PolygonVertexIndex: *4 {\n            a: 0,1,2,-4",
        "PolygonVertexIndex: *6 {\n            a: 0,1,-3,3,4,-6");
    let normal = if change=="normal" { "0,1,0" } else { "0,0,1" };
    replace_one(&mut s,"Normals: *12 {\n                a: 0,0,1, 0,0,1, 0,0,1, 0,0,1",
        &format!("Normals: *18 {{\n                a: 0,0,1, 0,0,1, 0,0,1, {normal}, 0,0,1, 0,0,1"));
    let u = if change=="uv" { 0.25 } else { 0. };
    replace_one(&mut s,"UV: *8 {\n                a: 0,0, 1,0, 1,1, 0,1",
        &format!("UV: *12 {{\n                a: 0,0, 1,0, 1,1, {u},0, 1,1, 0,1"));
    let color = match change { "color"=>"0.25,0.5,1,1", "alpha"=>"1,0.5,0.25,0.5", _=>"1,0.5,0.25,1" };
    let tangent = if change=="tangent" { "0,1,0" } else { "1,0,0" };
    let binormal = match change { "tangent"=>"-1,0,0", "handedness"=>"0,-1,0", _=>"0,1,0" };
    let m = if change=="material" { 1 } else { 0 };
    let layers = format!(r#"        LayerElementColor: 0 {{
            Version: 101
            Name: "Paint"
            MappingInformationType: "ByVertice"
            ReferenceInformationType: "Direct"
            Colors: *24 {{ a: 1,0.5,0.25,1, 1,0.5,0.25,1, 1,0.5,0.25,1, {color}, 1,0.5,0.25,1, 1,0.5,0.25,1 }}
        }}
        LayerElementTangent: 0 {{
            Version: 101
            Name: "UVMap"
            MappingInformationType: "ByPolygonVertex"
            ReferenceInformationType: "Direct"
            Tangents: *18 {{ a: 1,0,0, 1,0,0, 1,0,0, {tangent}, 1,0,0, 1,0,0 }}
            TangentsW: *6 {{ a: 1,1,1,1,1,1 }}
        }}
        LayerElementBinormal: 0 {{
            Version: 101
            Name: "UVMap"
            MappingInformationType: "ByPolygonVertex"
            ReferenceInformationType: "Direct"
            Binormals: *18 {{ a: 0,1,0, 0,1,0, 0,1,0, {binormal}, 0,1,0, 0,1,0 }}
            BinormalsW: *6 {{ a: 1,1,1,1,1,1 }}
        }}
        LayerElementMaterial: 0 {{
            Version: 101
            Name: ""
            MappingInformationType: "ByPolygon"
            ReferenceInformationType: "IndexToDirect"
            Materials: *2 {{ a: 0,{m} }}
        }}
        Layer: 0 {{
            Version: 100
            LayerElement: {{
                Type: "LayerElementColor"
                TypedIndex: 0
            }}
            LayerElement: {{
                Type: "LayerElementTangent"
                TypedIndex: 0
            }}
            LayerElement: {{
                Type: "LayerElementBinormal"
                TypedIndex: 0
            }}
            LayerElement: {{
                Type: "LayerElementMaterial"
                TypedIndex: 0
            }}"#);
    replace_one(&mut s,"        Layer: 0 {\n            Version: 100",&layers);
    let (root_indices,root_weights,root_n) = match change {
        "joint" => ("0,1","1,1",2),
        "weight" => ("0,1,3","1,1,0.5",3),
        "unweighted" => ("1","1",1),
        _ => ("0,1,3","1,1,1",3),
    };
    let (arm_indices,arm_weights,arm_n) = match change {
        "joint" => ("2,3,4,5","1,1,1,1",4),
        "weight" => ("2,3,4,5","1,0.5,1,1",4),
        _ => ("2,4,5","1,1,1",3),
    };
    for (old_idx,idx,w,n) in [("0,1",root_indices,root_weights,root_n),("2,3",arm_indices,arm_weights,arm_n)] {
        replace_one(&mut s,&format!("Indexes: *2 {{\n            a: {old_idx}\n        }}\n        Weights: *2 {{\n            a: 1,1"),
            &format!("Indexes: *{n} {{\n            a: {idx}\n        }}\n        Weights: *{n} {{\n            a: {w}"));
    }
    let dp = if change=="morph_position" { 0.25 } else { 0.125 };
    let dn = if change=="morph_normal" { 0.2 } else { 0.05 };
    let extra = format!(r#"
    Material: 310, "Material::First", "" {{
        Version: 102
        ShadingModel: "phong"
    }}
    Material: 311, "Material::Second", "" {{
        Version: 102
        ShadingModel: "phong"
    }}
    Deformer: 320, "Deformer::Blend", "BlendShape" {{ Version: 100 }}
    Deformer: 321, "SubDeformer::Lift", "BlendShapeChannel" {{
        Version: 100
        DeformPercent: 0
        FullWeights: *1 {{ a: 100 }}
    }}
    Geometry: 322, "Geometry::LiftShape", "Shape" {{
        Version: 100
        Indexes: *4 {{ a: 0,2,3,4 }}
        Vertices: *12 {{ a: 0,0.125,0, 0,0.5,0, 0,{dp},0, 0,0.5,0 }}
        Normals: *12 {{ a: 0,0.05,0, 0,0.2,0, 0,{dn},0, 0,0.2,0 }}
    }}
}}
Connections:  {{
    C: "OO",310,200
    C: "OO",311,200
    C: "OO",320,100
    C: "OO",321,320
    C: "OO",322,321"#);
    replace_one(&mut s,"}\nConnections:  {",&extra);
    s
}

fn point_label(p: &[f64]) -> usize {
    [[-0.1,0.,0.],[0.1,0.,0.],[0.1,2.,0.],[-0.1,2.,0.]].iter()
        .position(|v| v.iter().zip(p).all(|(a,b)|(a-b).abs()<1e-5))
        .unwrap_or_else(|| panic!("unexpected exported point {p:?}"))
}

/// Read every attribute by actual triangle index: a vertex count alone
/// cannot tell whether an unwanted merge altered a corner's attributes.
fn check_dedup_export(g: &Glb, report: &serde_json::Value, change: &str) {
    let mesh = &g.json["meshes"][0];
    assert_eq!(g.json["meshes"].as_array().unwrap().len(),1);
    assert_eq!(g.json["skins"].as_array().unwrap().len(),1);
    assert_eq!(mesh["extras"]["targetNames"],serde_json::json!(["Lift"]));
    let prims = mesh["primitives"].as_array().unwrap();
    assert_eq!(prims.len(),if change=="material" {2} else {1},"{change}");
    let skin = &g.json["skins"][0];
    let names: Vec<&str> = skin["joints"].as_array().unwrap().iter().map(|j|
        g.json["nodes"][j.as_u64().unwrap() as usize]["name"].as_str().unwrap()).collect();
    let mut vertices = 0;
    let mut faces = Vec::new();
    for prim in prims {
        assert_eq!(prim["mode"],4);
        let attrs = &prim["attributes"];
        let (pos,n) = accessor(g,&attrs["POSITION"]);
        assert_eq!(n,3);
        let count = pos.len()/3;
        vertices += count;
        let rows = |name: &str, width: usize| {
            let (v,n) = accessor(g,&attrs[name]);
            assert_eq!(n,width,"{change} {name}");
            assert_eq!(v.len(),count*width,"{change} {name}");
            v
        };
        let normals=rows("NORMAL",3);
        let uv=rows("TEXCOORD_0",2);
        let colors=rows("COLOR_0",4);
        let tangents=rows("TANGENT",4);
        let joints=rows("JOINTS_0",4);
        let weights=rows("WEIGHTS_0",4);
        let (dp,np)=accessor(g,&prim["targets"][0]["POSITION"]);
        let (dn,nn)=accessor(g,&prim["targets"][0]["NORMAL"]);
        assert_eq!((dp.len(),np,dn.len(),nn),(3*count,3,3*count,3),"{change}");
        let (indices,w)=accessor(g,&prim["indices"]);
        assert_eq!(w,1);
        assert!(indices.iter().all(|i| *i>=0. && i.fract()==0. && (*i as usize)<count));
        assert_eq!(indices.len()%3,0);
        let material = g.json["materials"][prim["material"].as_u64().unwrap() as usize]["name"].as_str().unwrap();
        for tri in indices.chunks_exact(3) {
            let labels = tri.iter().map(|v|point_label(&pos[3*(*v as usize)..3*(*v as usize)+3])).collect::<Vec<_>>();
            let mut sorted=labels.clone(); sorted.sort_unstable();
            let second = sorted == vec![0,2,3];
            assert!(second || sorted==vec![0,1,2],"{change}: wrong face {labels:?}");
            assert_eq!(material,if change=="material" && second {"Second"} else {"First"});
            faces.push(second);
            for (&v,&label) in tri.iter().zip(&labels) {
                let i=v as usize;
                let variant=second && label==0;
                let split=|kind| variant && change==kind;
                let normal=if split("normal"){[0.,1.,0.]}else{[0.,0.,1.]};
                near(&normals[3*i..3*i+3],&normal,1e-5);
                let tex=match label {0=>[if split("uv"){0.25}else{0.},1.],1=>[1.,1.],2=>[1.,0.],_=>[0.,0.]};
                near(&uv[2*i..2*i+2],&tex,1e-5);
                near(&colors[4*i..4*i+4],&if split("color"){[0.25,0.5,1.,1.]}else if split("alpha"){[1.,0.5,0.25,0.5]}else{[1.,0.5,0.25,1.]},1e-5);
                near(&tangents[4*i..4*i+3],&if split("tangent"){[0.,1.,0.]}else{[1.,0.,0.]},1e-5);
                assert_eq!(tangents[4*i+3],if split("handedness"){-1.}else{1.});
                let mut on = (0..4).filter(|k|weights[4*i+k]>0.).map(|k|
                    (names[joints[4*i+k] as usize],weights[4*i+k])).collect::<Vec<_>>();
                on.sort_by_key(|row|row.0);
                let mut expected = if split("weight"){vec![("Root",0.5),("Arm",0.5)]}
                    else if label==0 && change=="unweighted"{vec![(names[0],1.)]}
                    else if split("joint")||label>=2{vec![("Arm",1.)]}else{vec![("Root",1.)]};
                expected.sort_by_key(|row|row.0);
                assert_eq!(on,expected,"{change} {labels:?} vertex {i}");
                let dy = if label==0{if split("morph_position"){0.25}else{0.125}}else if label==2{0.5}else{0.};
                let ny = if label==0{if split("morph_normal"){0.2}else{0.05}}else if label==2{0.2}else{0.};
                near(&dp[3*i..3*i+3],&[0.,dy,0.],1e-5);
                near(&dn[3*i..3*i+3],&[0.,ny,0.],1e-5);
            }
        }
    }
    // The two faces survive, and all fully identical entries share storage.
    faces.sort(); assert_eq!(faces,vec![false,true]);
    let want=match change {"same"|"unweighted"=>4,"material"=>6,_=>5};
    assert_eq!(vertices,want,"{change}: dedup must compare all emitted attributes");
    assert_eq!(report["summary"]["vertices"],vertices);
    assert_eq!(report["summary"]["vertexCorners"],6);
    assert_eq!(report["summary"]["triangles"],2);
    if change=="unweighted" {
        assert_eq!(report["summary"]["unweightedVertices"],1);
        assert_eq!(report["summary"]["unweightedControlPoints"],2);
        assert_eq!(report["summary"]["unweightedVertexCorners"],2);
    } else {
        assert_eq!(report["summary"]["unweightedVertices"],0);
    }
}

#[test]
fn exact_triangle_dedup_respects_every_corner_value_and_reports_unweighted() {
    for change in ["same","uv","normal","color","alpha","tangent","handedness","joint","weight","morph_position","morph_normal","material","unweighted"] {
        let fbx=dedup_fbx(change);
        let res=read_fbx_bytes(fbx.as_bytes(),&Limits::default()).unwrap_or_else(|e|panic!("{change}: {e:#}"));
        let g=Glb::parse(&res.glb).unwrap();
        // A deliberately unweighted control is preserved by the documented
        // first-joint fallback, not dropped. No topology/material is lost.
        check_dedup_export(&g,&res.report,change);
        assert_eq!(inspect_glb(&res.glb).unwrap()["geometryValid"],true,"{change}");
    }
}

#[test]
fn small_caps_refuse_expanded_geometry_morphs_animation_and_output() {
    let quad=skinned_clip_fbx();
    let refuse=|text: &str, limits: Limits, field: &str| {
        let err=read_fbx_bytes(text.as_bytes(),&limits).unwrap_err();
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(||panic!("{field}: {err:#}"));
        assert!(matches!(d.code,"fbx.resourceLimit"|"fbx.invalidLimit"),"{d:?}");
        assert_eq!(d.path,format!("/limits/{field}"));
        assert!(d.received.as_ref().unwrap().as_f64().unwrap()>d.allowed["maximum"].as_f64().unwrap());
    };
    // 4 original control points, 6 triangle corners even after dedup.
    refuse(&quad,Limits{max_expanded_vertices:5,..Default::default()},"max_expanded_vertices");
    let one=read_fbx_bytes(quad.as_bytes(),&Limits{max_expanded_vertices:6,..Default::default()}).unwrap();
    assert_eq!(one.report["summary"]["vertexCorners"],6);

    // A second instance of the same source quad counts before any vertex
    // sharing. No large malicious allocation is needed to test this.
    let mut two=textures_and_unsupported_fbx();
    replace_one(&mut two,"}\nConnections:  {",r#"
    Model: 201, "Model::Copy", "Mesh" { Version: 232 }
}
Connections:  {
    C: "OO",100,201
    C: "OO",201,0
    C: "OO",300,201"#);
    refuse(&two,Limits{max_expanded_vertices:6,..Default::default()},"max_expanded_vertices");

    // A triangle with one morph target needs 3 expanded vertices for it.
    let morph=blend_shape_fbx();
    refuse(&morph,Limits{max_morph_vertices:2,..Default::default()},"max_morph_vertices");
    // 31 native frame samples x 3 nodes, then an additional static stack.
    let mut two_clips=quad.clone();
    add_t_pose(&mut two_clips,0,FBX_TICK);
    let lim=Limits{max_animation_samples:93,..Default::default()};
    assert!(read_fbx_bytes(quad.as_bytes(),&lim).is_ok());
    refuse(&two_clips,lim,"max_animation_samples");
    // Morph animation values also consume the work cap.
    refuse(&morph,Limits{max_animation_samples:31,..Default::default()},"max_animation_samples");
    // Role of sample cap is to refuse a file rate, never silently resample.
    refuse(&quad,Limits{max_sample_rate_hz:24.,..Default::default()},"max_sample_rate_hz");
    // The limit covers the actual serialized GLB, not input byte length or
    // only the BIN buffers. A tiny cap exercises its refusal safely.
    refuse(&quad,Limits{max_output_bytes:256,..Default::default()},"max_output_bytes");
    refuse(&quad,Limits{max_output_bytes:one.glb.len()-1,..Default::default()},"max_output_bytes");
    // Callers cannot raise the output limit past the native reader's hard cap.
    refuse(&quad,Limits{max_output_bytes:gb_core::asset_io::GLB_BYTES as usize+1,..Default::default()},"max_output_bytes");
}


#[path = "common/texture_fixture.rs"]
mod texture_fixture;

struct TextureProject(std::path::PathBuf);
impl Drop for TextureProject { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
impl TextureProject {
    fn new(tag: &str, name: &str, picture: &[u8]) -> Self {
        let p = std::env::temp_dir().join(format!("gb-fbx-textures-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(p.join("textures/a/b")).unwrap();
        std::fs::write(p.join("textures/a/b").join(name), picture).unwrap();
        std::fs::write(p.join("source.fbx"), texture_fixture::fbx(name, name)).unwrap();
        Self(p)
    }
    fn read(&self, limits: &Limits) -> anyhow::Result<gb_fbx::FbxReadResult> {
        gb_fbx::read_fbx_file_with_textures(&self.0.join("source.fbx"), limits, Some(&self.0.join("textures")))
    }
}

#[test]
fn resolved_tga_preserves_asymmetric_pixels_and_alpha_in_emitted_png() {
    let p = TextureProject::new("pixels", "paint.tga", &texture_fixture::tga());
    let result = p.read(&Limits::default()).unwrap();
    assert_eq!(result.report["summary"]["resolvedExternalTextures"], 1);
    assert_eq!(result.report["summary"]["missingTextures"], 0);
    let g = Glb::parse(&result.glb).unwrap();
    let mat = g.json["materials"].as_array().unwrap().iter().find(|m| m["name"] == "HeroMat").unwrap();
    let tex = mat["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64().unwrap() as usize;
    let img = g.json["textures"][tex]["source"].as_u64().unwrap() as usize;
    let image = &g.json["images"][img];
    assert_eq!(image["mimeType"], "image/png");
    let bytes = g.view_bytes(image["bufferView"].as_u64().unwrap() as usize).unwrap();
    let mut png = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
    let mut pixels = vec![0; png.output_buffer_size()];
    let info = png.next_frame(&mut pixels).unwrap();
    assert_eq!((info.width, info.height), (2, 2));
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    assert_eq!(&pixels[..info.buffer_size()], &texture_fixture::RGBA);
}

#[test]
fn picture_and_directory_caps_refuse_tiny_inputs_before_oversized_work() {
    use gb_fbx::TextureLimits;
    let png = texture_fixture::png();
    let p = TextureProject::new("caps", "paint.png", &png);
    assert!(p.read(&Limits::default()).is_ok());
    // Each limit is crossed by ordinary tiny data, not a giant allocation.
    for (name, texture_limits) in [
        ("max_file_bytes", TextureLimits { max_file_bytes: (png.len() - 1) as _, ..Default::default() }),
        ("max_axis", TextureLimits { max_axis: 1, ..Default::default() }),
        ("max_pixels", TextureLimits { max_pixels: 3, ..Default::default() }),
        ("max_decoded_bytes", TextureLimits { max_decoded_bytes: 15, ..Default::default() }),
        ("max_total_bytes", TextureLimits { max_total_bytes: (png.len() - 1) as _, ..Default::default() }),
        ("max_dir_entries", TextureLimits { max_dir_entries: 2, ..Default::default() }),
        ("max_dir_depth", TextureLimits { max_dir_depth: 1, ..Default::default() }),
    ] {
        let limits = Limits { texture_limits, ..Default::default() };
        let err = p.read(&limits).expect_err(name);
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(||panic!("{name}: {err:#}"));
        let received=d.received.as_ref().unwrap();
        match name {
            "max_file_bytes"|"max_total_bytes" => {
                assert_eq!((d.code,d.path.as_str()),("fbx.textureEncodedLimit","--textures"));
                assert_eq!(received["bytes"],png.len());
                assert_eq!(d.allowed["bytes"]["maximum"],png.len()-1);
            }
            "max_axis" => {
                assert_eq!((d.code,d.path.as_str()),("fbx.textureDimensions","/texture_limits/max_axis"));
                assert_eq!(*received,serde_json::json!([2,2]));
                assert_eq!(d.allowed["items"]["maximum"],1);
            }
            _ => {
                assert_eq!(d.code,"fbx.textureLimit");
                assert_eq!(d.path,format!("/texture_limits/{name}"));
                let maximum=match name {"max_pixels"=>3,"max_decoded_bytes"=>15,"max_dir_entries"=>2,"max_dir_depth"=>1,_=>panic!("{name}")};
                assert_eq!(d.allowed["maximum"],maximum);
                assert!(received.as_u64().unwrap()>maximum as u64);
            }
        }
    }
    std::fs::write(p.0.join("textures/paint.PNG"), &png).unwrap();
    let limits = Limits { texture_limits: TextureLimits { max_candidates: 1, ..Default::default() }, ..Default::default() };
    let err=p.read(&limits).expect_err("max_candidates");
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap_or_else(||panic!("{err:#}"));
    assert_eq!((d.code,d.path.as_str()),("fbx.textureLimit","/texture_limits/max_candidates"));
    assert_eq!(d.received,Some(serde_json::json!(2)));
    assert_eq!(d.allowed["maximum"],1);
}
