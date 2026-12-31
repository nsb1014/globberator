//! Minimal self-contained glTF 2.0 binary (GLB) writer for imported FBX scenes.
//!
//! Supports arbitrary node hierarchies, multiple materials with embedded PNG/JPEG
//! textures, multi-primitive meshes, multiple skins with full 4x4 IBMs, morph
//! targets, and sampled TRS + morph-weight animation clips.
use serde_json::{json, Map, Value};

pub(crate) struct GlbBuilder {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl GlbBuilder {
    pub(crate) fn new() -> Self {
        Self { bin: Vec::new(), views: Vec::new(), accessors: Vec::new() }
    }

    fn align(&mut self) {
        while self.bin.len() % 4 != 0 {
            self.bin.push(0);
        }
    }

    pub(crate) fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        self.align();
        let off = self.bin.len();
        self.bin.extend_from_slice(bytes);
        let mut v = json!({"buffer": 0, "byteOffset": off, "byteLength": bytes.len()});
        if let Some(t) = target {
            v["target"] = json!(t);
        }
        self.views.push(v);
        self.views.len() - 1
    }

    pub(crate) fn accessor_f32(
        &mut self,
        data: &[f32],
        comps: usize,
        ty: &str,
        target: Option<u32>,
        minmax: bool,
    ) -> usize {
        let mut bytes = Vec::with_capacity(data.len() * 4);
        for &v in data {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        let view = self.view(&bytes, target);
        let count = data.len() / comps;
        let mut a = json!({
            "bufferView": view,
            "componentType": 5126,
            "count": count,
            "type": ty,
        });
        if minmax && count > 0 {
            let mut lo = vec![f32::INFINITY; comps];
            let mut hi = vec![f32::NEG_INFINITY; comps];
            for c in data.chunks_exact(comps) {
                for k in 0..comps {
                    lo[k] = lo[k].min(c[k]);
                    hi[k] = hi[k].max(c[k]);
                }
            }
            a["min"] = json!(lo);
            a["max"] = json!(hi);
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }

    pub(crate) fn accessor_u16(
        &mut self,
        data: &[u16],
        comps: usize,
        ty: &str,
        target: Option<u32>,
    ) -> usize {
        let mut bytes = Vec::with_capacity(data.len() * 2);
        for &v in data {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        let view = self.view(&bytes, target);
        self.accessors.push(json!({
            "bufferView": view,
            "componentType": 5123,
            "count": data.len() / comps,
            "type": ty,
        }));
        self.accessors.len() - 1
    }

    pub(crate) fn indices(&mut self, data: &[u32], vertex_count: usize) -> usize {
        if vertex_count <= 65535 {
            let d: Vec<u16> = data.iter().map(|&i| i as u16).collect();
            self.accessor_u16(&d, 1, "SCALAR", Some(34963))
        } else {
            let mut bytes = Vec::with_capacity(data.len() * 4);
            for &v in data {
                bytes.extend_from_slice(&v.to_le_bytes());
            }
            let view = self.view(&bytes, Some(34963));
            self.accessors.push(json!({
                "bufferView": view,
                "componentType": 5125,
                "count": data.len(),
                "type": "SCALAR",
            }));
            self.accessors.len() - 1
        }
    }

    pub(crate) fn finish(
        mut self,
        mut root: Map<String, Value>,
    ) -> Vec<u8> {
        self.align();
        root.insert("asset".into(), json!({"version": "2.0", "generator": "globberator-fbx"}));
        root.insert("accessors".into(), json!(self.accessors));
        root.insert("bufferViews".into(), json!(self.views));
        root.insert("buffers".into(), json!([{"byteLength": self.bin.len()}]));
        pack(&Value::Object(root), &self.bin)
    }
}

fn pack(gltf: &Value, bin: &[u8]) -> Vec<u8> {
    let mut js = serde_json::to_vec(gltf).expect("serialize glTF JSON");
    while js.len() % 4 != 0 {
        js.push(b' ');
    }
    let total = 12 + 8 + js.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(js.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&js);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(bin);
    out
}
