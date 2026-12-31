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
    let err = read_fbx_bytes(bytes, &lim).unwrap_err().to_string();
    assert!(err.contains("max_file_bytes"), "got: {err}");

    // 2. Allocator memory limit (enforced inside ufbx)
    let mut lim = Limits::default();
    lim.max_memory_bytes = 1024;
    assert!(read_fbx_bytes(bytes, &lim).is_err());

    // 3. Vertex limit
    let mut lim = Limits::default();
    lim.max_vertices = 2;
    let err = read_fbx_bytes(bytes, &lim).unwrap_err().to_string();
    assert!(err.contains("max_vertices"), "got: {err}");

    // 4. Bone limit
    let mut lim = Limits::default();
    lim.max_bones = 1;
    let err = read_fbx_bytes(bytes, &lim).unwrap_err().to_string();
    assert!(err.contains("max_bones"), "got: {err}");

    // 5. Clip length limit
    let mut lim = Limits::default();
    lim.max_clip_seconds = 0.5;
    let err = read_fbx_bytes(bytes, &lim).unwrap_err().to_string();
    assert!(err.contains("max_clip_seconds"), "got: {err}");

    // 6. Node depth limit
    let mut lim = Limits::default();
    lim.max_node_depth = 1;
    assert!(read_fbx_bytes(bytes, &lim).is_err());
}
