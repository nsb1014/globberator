//! Tiny, synthetic FBX 7.4 test input shared by the reader, CLI and MCP tests.
//! No external model or image assets. Each picture below was generated from four
//! pixels; the PNG/JPEG encodings are fixed so byte preservation can be checked.
#![allow(dead_code)]

fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i+2], 16).unwrap()).collect()
}
pub const RGBA: [u8; 16] = [255,0,0,255, 0,255,0,137, 0,0,255,53, 255,255,0,199];
pub fn png() -> Vec<u8> {
    hex("89504e470d0a1a0a0000000d494844520000000200000002080600000072b60d240000001a4944415478da05c1010100000880204e35b265cd3210c9a229f73f040780722daf950000000049454e44ae426082")
}
pub fn other_png() -> Vec<u8> {
    hex("89504e470d0a1a0a0000000d494844520000000200000002080600000072b60d240000001449444154789c631491d3f8cfc0c0c0c0c400050013b4015d47c394680000000049454e44ae426082")
}
pub fn jpeg() -> Vec<u8> {
    hex(concat!(
        "ffd8ffe000104a46494600010100000100010000ffdb004300080606070605080707070909080a0c140d0c0b0b0c1912130f141d1a1f1e1d1a1c1c20242e2720222c231c1c2837292c30313434341f27393d38323c2e333432",
        "ffdb0043010909090c0b0c180d0d1832211c213232323232323232323232323232323232323232323232323232323232323232323232323232323232323232323232323232",
        "ffc00011080002000203012200021101031101ffc4001500010100000000000000000000000000000007ffc4001b10000203010101000000000000000000000102000304060511ffc4001501010100000000000000000000000000000607ffc4001c11000006030000000000000000000000000001020371b1043334ffda000c03010002110311003f00a172b8725bc8789659968777c143333560924d6bf49311125397d0e49d83cfed549d8fffd9"
    ))
}
pub fn tga() -> Vec<u8> {
    // 2x2, 32-bit truecolor BGRA, bottom-left origin, 8 alpha bits.
    vec![0,0,2,0,0,0,0,0,0,0,0,0,2,0,2,0,32,8,
         255,0,0,53, 0,255,255,199, 0,0,255,255, 0,255,0,137]
}

/// UV-mapped quad, one diffuse texture, an authored 1-second 30 FPS
/// translation clip and a light that must be reported as unsupported.
pub fn fbx(filename: &str, relative: &str) -> String {
    r#"; FBX 7.4.0 project file
FBXHeaderExtension: {
    FBXHeaderVersion: 1003
    FBXVersion: 7400
}
GlobalSettings: {
    Version: 1000
    Properties70: {
        P: "UpAxis", "int", "Integer", "",1
        P: "UpAxisSign", "int", "Integer", "",1
        P: "FrontAxis", "int", "Integer", "",2
        P: "FrontAxisSign", "int", "Integer", "",1
        P: "CoordAxis", "int", "Integer", "",0
        P: "CoordAxisSign", "int", "Integer", "",1
        P: "OriginalUpAxis", "int", "Integer", "",1
        P: "OriginalUpAxisSign", "int", "Integer", "",1
        P: "UnitScaleFactor", "double", "Number", "",100
        P: "OriginalUnitScaleFactor", "double", "Number", "",100
        P: "TimeMode", "enum", "", "",6
    }
}
Objects: {
    Geometry: 100, "Geometry::Quad", "Mesh" {
        Vertices: *12 { a: 0,0,0, 1,0,0, 1,1,0, 0,1,0 }
        PolygonVertexIndex: *4 { a: 0,1,2,-4 }
        LayerElementUV: 0 {
            Version: 101
            Name: "UVMap"
            MappingInformationType: "ByPolygonVertex"
            ReferenceInformationType: "Direct"
            UV: *8 { a: 0,0, 1,0, 1,1, 0,1 }
        }
        LayerElementMaterial: 0 {
            Version: 101
            Name: ""
            MappingInformationType: "AllSame"
            ReferenceInformationType: "IndexToDirect"
            Materials: *1 { a: 0 }
        }
        Layer: 0 {
            Version: 100
            LayerElement: {
                Type: "LayerElementUV"
                TypedIndex: 0
            }
            LayerElement: {
                Type: "LayerElementMaterial"
                TypedIndex: 0
            }
        }
    }
    Model: 200, "Model::TexturedQuad", "Mesh" {
        Version: 232
        Properties70: {
            P: "Lcl Translation", "Lcl Translation", "", "A",0,0,0
        }
    }
    Material: 300, "Material::HeroMat", "" {
        Version: 102
        ShadingModel: "phong"
        Properties70: {
            P: "DiffuseColor", "Color", "", "A",1,1,1
        }
    }
    Texture: 312, "Texture::DiffuseTex", "" {
        Type: "TextureVideoClip"
        Version: 202
        TextureName: "Texture::DiffuseTex"
        FileName: "@FILENAME@"
        RelativeFilename: "@RELATIVE@"
    }
    AnimationStack: 400, "AnimStack::Wave", "" {
        Properties70: {
            P: "LocalStart", "KTime", "Time", "",0
            P: "LocalStop", "KTime", "Time", "",46186158000
        }
    }
    AnimationLayer: 401, "AnimLayer::BaseLayer", "" {
    }
    AnimationCurveNode: 402, "AnimCurveNode::T", "" {
        Properties70: {
            P: "d|X", "Number", "", "A",0
            P: "d|Y", "Number", "", "A",0
            P: "d|Z", "Number", "", "A",0
        }
    }
    AnimationCurve: 403, "AnimCurve::TX", "" {
        Default: 0
        KeyVer: 4008
        KeyTime: *2 { a: 0,46186158000 }
        KeyValueFloat: *2 { a: 0,0.25 }
        KeyAttrFlags: *1 { a: 24836 }
        KeyAttrDataFloat: *4 { a: 0,0,0,0 }
        KeyAttrRefCount: *1 { a: 2 }
    }
    NodeAttribute: 500, "NodeAttribute::SunLight", "Light" {
        TypeFlags: "Light"
    }
    Model: 501, "Model::SunLight", "Light" {
        Version: 232
    }
}
Connections: {
    C: "OO",100,200
    C: "OO",200,0
    C: "OO",300,200
    C: "OP",312,300, "DiffuseColor"
    C: "OO",401,400
    C: "OO",402,401
    C: "OP",402,200, "Lcl Translation"
    C: "OP",403,402, "d|X"
    C: "OO",500,501
    C: "OO",501,0
}
"#.replace("@FILENAME@", filename).replace("@RELATIVE@", relative)
}
