use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{io::Write, path::Path};

pub fn b64(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let v = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(v >> (18 - 6 * i) & 63) as usize] as char)
            } else {
                out.push('=')
            }
        }
    }
    out
}

const SLOT: &str = r#"<script id="asset" type="application/octet-stream"></script>"#;

fn check_glb(bytes: &[u8]) -> Result<()> {
    let doc:Value=serde_json::from_slice(gb_gltf::chunks(bytes)?.json)?;
    ensure!(
        doc["meshes"].as_array().is_some_and(|m| !m.is_empty()),
        "GLB contains no meshes"
    );
    for kind in ["images", "buffers"] {
        for item in doc[kind].as_array().into_iter().flatten() {
            if let Some(uri) = item["uri"].as_str() {
                ensure!(
                    uri.starts_with("data:"),
                    "embed external resources in the GLB first"
                );
            }
        }
    }
    Ok(())
}

/// The folder holding `viewer.html` (env GLOBBERATOR_HOME, the exe's ancestors, or the source tree).
fn home() -> std::path::PathBuf {
    if let Ok(d) = std::env::var("GLOBBERATOR_HOME") { return std::path::PathBuf::from(d); }
    if let Ok(exe) = std::env::current_exe() {
        for a in exe.ancestors() { if a.join("viewer.html").is_file() { return a.to_path_buf(); } }
    }
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn write(input: &Path, output: &Path) -> Result<Value> {
    ensure!(
        output
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("html")),
        "output must end in .html"
    );
    let bytes = gb_core::asset_io::read(input, gb_core::asset_io::GLB_BYTES).with_context(|| format!("read {}", input.display()))?;
    check_glb(&bytes).map_err(|e|anyhow::anyhow!("{}: {e:#}",input.display()))?;
    let path = home().join("viewer.html");
    // The installed viewer template is a launch/runtime resource, not an asset path.
    let template = std::fs::read_to_string(&path).with_context(|| {
        format!(
            "missing {}. Restore viewer.html from the release or run npm run viewer --prefix rust/tools",
            path.display()
        )
    })?;
    let (before, after) = template
        .split_once(SLOT)
        .context("invalid viewer template")?;
    if let Some(dir) = output.parent().filter(|p| !p.as_os_str().is_empty()) {
        gb_core::file_access::create_dir_all(dir)?;
    }
    let pending = gb_core::file_access::Output::new_file(output)
        .with_context(|| format!("choose a fresh HTML path: {}", output.display()))?;
    let mut file = pending.create()?;
    file.write_all(before.as_bytes())?;
    file.write_all(SLOT.trim_end_matches("</script>").as_bytes())?;
    for chunk in bytes.chunks(3 * 16384) {
        file.write_all(b64(chunk).as_bytes())?;
    }
    file.write_all(b"</script>")?;
    file.write_all(after.as_bytes())?;
    let size = file.metadata()?.len();
    drop(file);
    pending.finish().with_context(|| format!("choose a fresh HTML path: {}", output.display()))?;
    Ok(json!({"viewer": output, "glb": input, "bytes": size}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_truncated_or_external_models() {
        assert!(check_glb(b"glTF").is_err());
        let mut bytes = b"glTF\x02\0\0\0\0\0\0\0\0\0\0\0JSON".to_vec();
        bytes.extend(br#"{"meshes":[{}],"images":[{"uri":"outside.png"}]}"#);
        let len = bytes.len() as u32;
        bytes[8..12].copy_from_slice(&len.to_le_bytes());
        bytes[12..16].copy_from_slice(&(len - 20).to_le_bytes());
        assert!(check_glb(&bytes)
            .unwrap_err()
            .to_string()
            .contains("embed external"));
    }
    #[test]
    fn tolerates_stray_bytes_after_an_embedded_bin() {
        let mut bytes=b"glTF\x02\0\0\0\0\0\0\0\0\0\0\0JSON".to_vec();
        let mut json=br#"{"meshes":[{}]}"#.to_vec();
        while json.len()%4!=0 {json.push(b' ');}
        bytes[12..16].copy_from_slice(&(json.len() as u32).to_le_bytes());
        bytes.extend(json);bytes.extend(4u32.to_le_bytes());bytes.extend(b"BIN\0");bytes.extend([0;4]);
        let size=bytes.len() as u32;bytes[8..12].copy_from_slice(&size.to_le_bytes());
        assert!(check_glb(&bytes).is_ok());
        for n in [2,4] {
            let mut stray=bytes.clone();stray.resize(bytes.len()+n,0);
            let size=stray.len() as u32;stray[8..12].copy_from_slice(&size.to_le_bytes());
            assert!(check_glb(&stray).is_ok());assert!(gb_gltf::chunks(&stray).unwrap().trailing);
        }
    }

}
