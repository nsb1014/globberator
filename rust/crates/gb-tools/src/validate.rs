//! GLB validation: a structural check in Rust, plus the Khronos validator
//! when Node and tools/node_modules are available.
use gb_gltf::Glb;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Structural checks every GLB we write must pass.
pub fn structural(bytes: &[u8]) -> Vec<String> {
    let mut issues = vec![];
    let glb = match Glb::parse(bytes) { Ok(g) => g, Err(e) => return vec![e.to_string()] };
    let acc = glb.json["accessors"].as_array().map(|a| a.len()).unwrap_or(0);
    for i in 0..acc {
        match glb.read(i) {
            Ok((values, components)) => {
                if let Some(k) = values.iter().position(|v| !v.is_finite()) {
                    issues.push(format!("accessor {i}: nonfinite value at element {}, component {}", k / components, k % components));
                }
            }
            Err(e) => issues.push(format!("accessor {i}: {e}")),
        }
    }
    for (mi, m) in glb.json["meshes"].as_array().into_iter().flatten().enumerate() {
        for p in m["primitives"].as_array().into_iter().flatten() {
            let n = p["attributes"]["POSITION"].as_u64().map(|a| glb.json["accessors"][a as usize]["count"].as_u64().unwrap_or(0)).unwrap_or(0);
            if let Some(ia) = p["indices"].as_u64() {
                if let Ok((idx, _)) = glb.read(ia as usize) {
                    if idx.iter().any(|&i| i as u64 >= n) { issues.push(format!("mesh {mi}: index out of range")); }
                    if idx.len() % 3 != 0 { issues.push(format!("mesh {mi}: index count not a multiple of 3")); }
                }
            }
            if let Some(wa) = p["attributes"]["WEIGHTS_0"].as_u64() {
                if let Ok((w, _)) = glb.read(wa as usize) {
                    if let Some(k) = w.iter().position(|v| *v < 0.0) {
                        issues.push(format!("mesh {mi}: negative skin weight at vertex {}, influence {}", k / 4, k % 4));
                    }
                    if w.chunks(4).any(|c| (c.iter().sum::<f64>() - 1.0).abs() > 2e-3) { issues.push(format!("mesh {mi}: weights not normalised")); }
                }
            }
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use gb_gltf::{Document, Joint, Material, MeshData};

    fn triangle() -> Document {
        Document {
            scene_name: "validator fixture".into(),
            joints: vec![Joint { name: "root".into(), parent: None, rest: [0.0; 3] }],
            meshes: vec![MeshData {
                name: "Triangle".into(),
                positions: vec![0., 0., 0., 1., 0., 0., 0., 1., 0.],
                normals: [0., 0., 1.].repeat(3),
                joints: vec![0; 12],
                weights: [1., 0., 0., 0.].repeat(3),
                indices: vec![0, 1, 2],
                ..Default::default()
            }],
            material: Material::Clay { name: "Clay".into(), roughness: 0.85 },
            animations: vec![],
            scene_extras: None,
        }
    }

    #[test]
    fn rejects_nonfinite_components_and_negative_normalised_weights() {
        let mut doc = triangle();
        assert!(structural(&doc.to_glb().unwrap()).is_empty());
        doc.meshes[0].normals[5] = f32::NAN;
        doc.meshes[0].weights[4..8].copy_from_slice(&[-0.25, 1.25, 0., 0.]);
        let issues = structural(&doc.to_glb().unwrap());
        assert!(issues.iter().any(|e| e.contains("nonfinite value at element 1, component 2")), "{issues:?}");
        assert!(issues.iter().any(|e| e.contains("negative skin weight at vertex 1, influence 0")), "{issues:?}");
        assert!(!issues.iter().any(|e| e.contains("not normalised")), "{issues:?}");
    }
}

fn tools_dir() -> Option<PathBuf> {
    let mut cands = vec![];
    if let Ok(d) = std::env::var("GLOBBERATOR_TOOLS") { cands.push(PathBuf::from(d)); }
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors() { cands.push(anc.join("tools")); }
    }
    cands.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools"));
    cands.into_iter().find(|d| d.join("node_modules/gltf-validator").exists())
}

/// Khronos validator on a written file (None when unavailable).
pub fn khronos(path: &Path) -> Option<Value> {
    let dir = tools_dir()?;
    gb_core::file_access::path(path, false).ok()?;
    let out = std::process::Command::new("node").arg(dir.join("validate.mjs")).arg(path).output().ok()?;
    if !out.status.success() { return Some(json!({"validator": "Khronos validator failed", "errors": 1, "warnings": 0, "messages": [String::from_utf8_lossy(&out.stderr).to_string()]})); }
    serde_json::from_slice(&out.stdout).ok()
}

/// Validate bytes: structural always, Khronos if available.
pub fn validate_bytes(bytes: &[u8], name: &str) -> Value {
    let issues = structural(bytes);
    // Unique per call: concurrent builds in one process (parallel tests, the
    // MCP server) may share a recipe name.
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temp = gb_core::file_access::temp_dir();
    if gb_core::file_access::scoped() { let _ = gb_core::file_access::create_dir_all(&temp); }
    let tmp = temp.join(format!("gbv-{}-{n}-{name}", std::process::id()));
    let kh = gb_core::file_access::write(&tmp, bytes).ok().and_then(|_| khronos(&tmp));
    let _ = gb_core::file_access::remove_file(&tmp);
    match kh {
        Some(mut v) => {
            if !issues.is_empty() {
                v["errors"] = json!(v["errors"].as_u64().unwrap_or(0) + issues.len() as u64);
                let msgs = v["messages"].as_array_mut().unwrap();
                for i in issues { msgs.push(json!(format!("error STRUCTURE: {i}"))); }
            }
            v
        }
        None => json!({"validator": "structural only (Khronos validator unavailable: npm ci --prefix rust/tools)", "errors": issues.len(), "warnings": 0, "infos": 0, "messages": issues}),
    }
}
