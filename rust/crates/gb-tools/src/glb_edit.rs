//! Preserve-first external GLB inspection and targeted material factor editing.
use anyhow::{bail, ensure, Context, Result};
use gb_core::{asset_io, file_access as fs};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Instant;

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Resolve a path for same-file comparison without requiring the target to exist yet.
fn comparable_path(p: &Path) -> Result<PathBuf> {
    if let Ok(c) = fs::canonicalize(p) {
        return Ok(c);
    }
    let parent = p
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = p
        .file_name()
        .with_context(|| format!("{}: missing output filename", p.display()))?;
    let base = fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
    Ok(base.join(name))
}

pub fn parse_rgb(raw: &str) -> Result<[f64; 3]> {
    let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
    ensure!(
        parts.len() == 3,
        "--base-color expects R,G,B (3 comma-separated numbers in 0..=1), got {raw:?}"
    );
    let mut rgb = [0.0; 3];
    for (i, s) in parts.iter().enumerate() {
        let v: f64 = s
            .parse()
            .with_context(|| format!("--base-color[{i}] {s:?} is not a number"))?;
        ensure!(
            v.is_finite() && (0.0..=1.0).contains(&v),
            "--base-color[{i}]={v} must be finite in 0..=1"
        );
        rgb[i] = v;
    }
    Ok(rgb)
}

/// Read-only inspection of a GLB's materials, clips, summary counts, and unsupported features.
pub fn inspect(path: &Path) -> Result<Value> {
    let t0 = Instant::now();
    let bytes = asset_io::read(path, asset_io::GLB_BYTES)
        .with_context(|| format!("read {}", path.display()))?;
    let mut report = gb_gltf::inspect_glb(&bytes)
        .with_context(|| format!("inspect {}", path.display()))?;
    report["glb"] = json!(path.display().to_string());
    report["sha256"] = json!(sha256_hex(&bytes));
    report["seconds"] = json!(t0.elapsed().as_secs_f64());
    Ok(report)
}

/// Surgically edit one material's `baseColorFactor` RGB, preserving alpha, raw BIN bytes,
/// and all untouched materials/skins/weights/morphs/clips/UVs/images/extensions.
pub fn edit_base_color(src: &Path, material_index: usize, rgb: [f64; 3], out: &Path) -> Result<Value> {
    let t0 = Instant::now();
    let src_cmp = comparable_path(src)?;
    let out_cmp = comparable_path(out)?;
    if src_cmp == out_cmp {
        bail!(
            "--out {} points to the source GLB {}; choose a new output path so the source file stays untouched",
            out.display(),
            src.display()
        );
    }

    if fs::exists(out) {
        bail!(
            "--out {} already exists; choose a new output path so existing files and the source GLB stay untouched",
            out.display()
        );
    }

    let src_bytes = asset_io::read(src, asset_io::GLB_BYTES)
        .with_context(|| format!("read {}", src.display()))?;
    let src_sha = sha256_hex(&src_bytes);

    let edited = gb_gltf::edit_material_base_color(&src_bytes, material_index, rgb)
        .with_context(|| format!("edit {}", src.display()))?;

    asset_io::check_size(out, edited.bytes.len() as u64, asset_io::GLB_BYTES)?;
    if let Some(d) = out.parent() {
        if !d.as_os_str().is_empty() {
            fs::create_dir_all(d)?;
        }
    }
    fs::write_new(out, &edited.bytes).with_context(|| format!("write new {}", out.display()))?;

    let out_sha = sha256_hex(&edited.bytes);
    let noop_byte_exact = !edited.changed && src_sha == out_sha;

    Ok(json!({
        "source": src.display().to_string(),
        "sourceSha256": src_sha,
        "out": out.display().to_string(),
        "outSha256": out_sha,
        "changed": edited.changed,
        "noopByteExact": noop_byte_exact,
        "materialIndex": edited.material_index,
        "materialName": edited.material_name,
        "before": edited.before,
        "after": edited.after,
        "alphaPreserved": edited.before[3] == edited.after[3],
        "binBytesPreserved": edited.bin_bytes_preserved,
        "bytes": edited.bytes.len(),
        "seconds": t0.elapsed().as_secs_f64(),
    }))
}
