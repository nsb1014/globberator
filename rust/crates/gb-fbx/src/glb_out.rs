//! Minimal self-contained glTF 2.0 binary (GLB) writer for imported FBX scenes.
//!
//! Supports arbitrary node hierarchies, multiple materials with embedded PNG/JPEG
//! textures, multi-primitive meshes, multiple skins with full 4x4 IBMs, morph
//! targets, and sampled TRS + morph-weight animation clips.
use anyhow::{ensure, Context, Result};
use serde_json::{json, Map, Value};
use std::io::{self, Write};

// Both chunk headers plus the GLB header.
const HEADER_BYTES: usize = 28;

/// Reserve before writing, without growing a Vec's requested capacity above
/// its byte ceiling. Callers still check the complete serialized document.
fn reserve(buf: &mut Vec<u8>, additional: usize, limit: usize) -> Result<()> {
    let need = buf.len().checked_add(additional).context("GLB byte length overflow")?;
    super::check_limit("max_output_bytes",need,limit)?;
    if need > buf.capacity() {
        let cap = need.max(buf.capacity().saturating_mul(2)).min(limit);
        buf.try_reserve_exact(cap - buf.len()).context("allocate bounded FBX GLB bytes")?;
    }
    Ok(())
}

pub(crate) struct GlbBuilder {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
    limit: usize,
}

impl GlbBuilder {
    pub(crate) fn new(limit: usize) -> Self {
        Self { bin: Vec::new(), views: Vec::new(), accessors: Vec::new(), limit }
    }

    /// Check the padded view size before appending either data or metadata.
    fn start_view(&mut self, len: usize, target: Option<u32>) -> Result<usize> {
        let pad = (4 - self.bin.len() % 4) % 4;
        let add = pad.checked_add(len).context("FBX buffer view length overflow")?;
        reserve(&mut self.bin, add, self.limit - HEADER_BYTES)?;
        self.bin.resize(self.bin.len() + pad, 0);
        let off = self.bin.len();
        let mut v = json!({"buffer": 0, "byteOffset": off, "byteLength": len});
        if let Some(t) = target {
            v["target"] = json!(t);
        }
        self.views.push(v);
        Ok(self.views.len() - 1)
    }

    pub(crate) fn view(&mut self, bytes: &[u8], target: Option<u32>) -> Result<usize> {
        let view = self.start_view(bytes.len(), target)?;
        self.bin.extend_from_slice(bytes);
        Ok(view)
    }

    pub(crate) fn accessor_f32(
        &mut self,
        data: &[f32],
        comps: usize,
        ty: &str,
        target: Option<u32>,
        minmax: bool,
    ) -> Result<usize> {
        ensure!(comps != 0 && data.len() % comps == 0, "invalid FBX accessor component count");
        ensure!(data.iter().all(|v| v.is_finite()), "FBX accessor contains a non-finite glTF number");
        let len = data.len().checked_mul(4).context("FBX accessor byte length overflow")?;
        let view = self.start_view(len, target)?;
        // Write directly into the already bounded BIN, not into a second
        // allocation the size of the accessor.
        for &v in data {
            self.bin.extend_from_slice(&v.to_le_bytes());
        }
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
        Ok(self.accessors.len() - 1)
    }

    pub(crate) fn accessor_u16(
        &mut self,
        data: &[u16],
        comps: usize,
        ty: &str,
        target: Option<u32>,
    ) -> Result<usize> {
        ensure!(comps != 0 && data.len() % comps == 0, "invalid FBX accessor component count");
        let len = data.len().checked_mul(2).context("FBX accessor byte length overflow")?;
        let view = self.start_view(len, target)?;
        for &v in data {
            self.bin.extend_from_slice(&v.to_le_bytes());
        }
        self.accessors.push(json!({
            "bufferView": view,
            "componentType": 5123,
            "count": data.len() / comps,
            "type": ty,
        }));
        Ok(self.accessors.len() - 1)
    }

    pub(crate) fn indices(&mut self, data: &[u32], vertex_count: usize) -> Result<usize> {
        ensure!(data.iter().all(|&i| (i as usize) < vertex_count), "FBX triangle index exceeds emitted vertices");
        let narrow = vertex_count <= 65535;
        let bytes = if narrow { 2 } else { 4 };
        let len = data.len().checked_mul(bytes).context("FBX index byte length overflow")?;
        let view = self.start_view(len, Some(34963))?;
        for &v in data {
            if narrow {
                // The checked vertex bound proves this conversion is exact.
                self.bin.extend_from_slice(&(v as u16).to_le_bytes());
            } else {
                self.bin.extend_from_slice(&v.to_le_bytes());
            }
        }
        self.accessors.push(json!({
            "bufferView": view,
            "componentType": if narrow { 5123 } else { 5125 },
            "count": data.len(),
            "type": "SCALAR",
        }));
        Ok(self.accessors.len() - 1)
    }

    pub(crate) fn finish(
        mut self,
        mut root: Map<String, Value>,
    ) -> Result<Vec<u8>> {
        let pad = (4 - self.bin.len() % 4) % 4;
        reserve(&mut self.bin, pad, self.limit - HEADER_BYTES)?;
        self.bin.resize(self.bin.len() + pad, 0);
        root.insert("asset".into(), json!({"version": "2.0", "generator": "globberator-fbx"}));
        root.insert("accessors".into(), Value::Array(self.accessors));
        root.insert("bufferViews".into(), Value::Array(self.views));
        root.insert("buffers".into(), json!([{"byteLength": self.bin.len()}]));
        pack(&Value::Object(root), &self.bin, self.limit)
    }
}

/// Serialize directly into the bounded output (including the chunk header),
/// rather than first allocating an unbounded JSON String and a second GLB.
struct Bounded<'a> {
    out: &'a mut Vec<u8>,
    limit: usize,
    failed: &'a mut Option<anyhow::Error>,
}
impl Write for Bounded<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if let Err(e)=reserve(self.out, bytes.len(), self.limit) {
            let error=io::Error::other(e.to_string());
            *self.failed=Some(e);
            return Err(error);
        }
        self.out.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}

fn pack(gltf: &Value, bin: &[u8], limit: usize) -> Result<Vec<u8>> {
    let json_limit = limit.checked_sub(bin.len()).and_then(|n| n.checked_sub(8))
        .ok_or_else(|| super::limit_error("max_output_bytes",json!(bin.len().saturating_add(8)),json!(limit)))?;
    let mut out = Vec::new();
    reserve(&mut out, 20, json_limit)?;
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&[0; 8]); // total length, JSON chunk length
    out.extend_from_slice(b"JSON");
    let mut failed=None;
    let result=serde_json::to_writer(Bounded { out: &mut out, limit: json_limit, failed:&mut failed }, gltf);
    if let Some(error)=failed {return Err(error);}
    result.context("serialize FBX GLB JSON")?;
    let pad = (4 - out.len() % 4) % 4;
    reserve(&mut out, pad, json_limit)?;
    out.resize(out.len() + pad, b' ');
    let json_len = u32::try_from(out.len() - 20).context("FBX JSON chunk exceeds u32")?;
    let bin_len = u32::try_from(bin.len()).context("FBX BIN chunk exceeds u32")?;
    let additional = bin.len().checked_add(8).context("FBX GLB length overflow")?;
    reserve(&mut out, additional, limit)?;
    out.extend_from_slice(&bin_len.to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(bin);
    let total = u32::try_from(out.len()).context("FBX GLB length exceeds u32")?;
    out[8..12].copy_from_slice(&total.to_le_bytes());
    out[12..16].copy_from_slice(&json_len.to_le_bytes());
    Ok(out)
}
