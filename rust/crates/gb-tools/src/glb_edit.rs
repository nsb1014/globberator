//! Preserve-first external GLB inspection and targeted material factor editing.
use anyhow::{bail, ensure, Context, Result};
use gb_core::{asset_io, file_access as fs};
use gb_gltf::MaterialPatch;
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

pub fn parse_rgb(raw: &str, flag: &str) -> Result<[f64; 3]> {
    let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
    ensure!(
        parts.len() == 3,
        "--{flag} expects R,G,B (3 comma-separated sRGB numbers in 0..=1), got {raw:?}"
    );
    let mut rgb = [0.0; 3];
    for (i, s) in parts.iter().enumerate() {
        let v: f64 = s
            .parse()
            .with_context(|| format!("--{flag}[{i}] {s:?} is not a number"))?;
        ensure!(
            v.is_finite() && (0.0..=1.0).contains(&v),
            "--{flag}[{i}]={v} must be finite in 0..=1"
        );
        rgb[i] = v;
    }
    Ok(rgb)
}

pub fn parse_unit(raw: &str, flag: &str) -> Result<f64> {
    let v: f64 = raw
        .parse()
        .with_context(|| format!("--{flag} {raw:?} is not a number"))?;
    ensure!(
        v.is_finite() && (0.0..=1.0).contains(&v),
        "--{flag}={v} must be finite in 0..=1"
    );
    Ok(v)
}

fn parse_rgb_json(v: &Value, loc: &str) -> Result<[f64; 3]> {
    let a = v
        .as_array()
        .filter(|a| a.len() == 3)
        .with_context(|| format!("{loc} must be [R, G, B] in 0..=1"))?;
    let mut out = [0.0; 3];
    for (i, x) in a.iter().enumerate() {
        let n = x
            .as_f64()
            .filter(|n| n.is_finite() && (0.0..=1.0).contains(n))
            .with_context(|| format!("{loc}[{i}]={x} must be finite in 0..=1"))?;
        out[i] = n;
    }
    Ok(out)
}

fn parse_unit_json(v: &Value, loc: &str) -> Result<f64> {
    v.as_f64()
        .filter(|n| n.is_finite() && (0.0..=1.0).contains(n))
        .with_context(|| format!("{loc}={v} must be finite in 0..=1"))
}

/// Parse a batch edit spec JSON: either `[ { "material": 0, ... }, ... ]` or `{ "edits": [ ... ] }`.
pub fn parse_spec(raw: &Value) -> Result<Vec<MaterialPatch>> {
    let list = if let Some(a) = raw.as_array() {
        a
    } else if let Some(a) = raw.get("edits").and_then(Value::as_array) {
        a
    } else {
        bail!("--spec JSON must be an array of material edits or {{\"edits\": [...]}}");
    };
    ensure!(!list.is_empty(), "--spec edits list must not be empty");
    let mut patches = Vec::with_capacity(list.len());
    for (i, item) in list.iter().enumerate() {
        let obj = item
            .as_object()
            .with_context(|| format!("edits[{i}] must be a JSON object"))?;
        for k in obj.keys() {
            if !matches!(k.as_str(), "material" | "baseColor" | "metallic" | "roughness" | "emissive") {
                bail!("edits[{i}] has unknown key {k:?}; allowed keys: material, baseColor, metallic, roughness, emissive");
            }
        }
        let material = obj
            .get("material")
            .and_then(Value::as_u64)
            .and_then(|u| usize::try_from(u).ok())
            .with_context(|| format!("edits[{i}].material must be a nonnegative integer index"))?;
        let base_color_srgb = obj
            .get("baseColor")
            .map(|v| parse_rgb_json(v, &format!("edits[{i}].baseColor")))
            .transpose()?;
        let metallic = obj
            .get("metallic")
            .map(|v| parse_unit_json(v, &format!("edits[{i}].metallic")))
            .transpose()?;
        let roughness = obj
            .get("roughness")
            .map(|v| parse_unit_json(v, &format!("edits[{i}].roughness")))
            .transpose()?;
        let emissive_srgb = obj
            .get("emissive")
            .map(|v| parse_rgb_json(v, &format!("edits[{i}].emissive")))
            .transpose()?;
        patches.push(MaterialPatch {
            material,
            base_color_srgb,
            metallic,
            roughness,
            emissive_srgb,
        });
    }
    Ok(patches)
}

/// Read-only inspection of a GLB's materials, clips, summary counts, and read/edit status.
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

/// Surgically apply one or more material factor patches, preserving every byte after the JSON
/// chunk verbatim and refusing to overwrite any existing destination.
pub fn edit(src: &Path, patches: &[MaterialPatch], out: &Path) -> Result<Value> {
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

    let edited = gb_gltf::edit_materials(&src_bytes, patches)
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
        "bytesAfterJsonPreserved": edited.bytes_after_json_preserved,
        "edits": edited.edits,
        "warnings": edited.warnings,
        "unreadable": edited.unreadable,
        "bytes": edited.bytes.len(),
        "seconds": t0.elapsed().as_secs_f64(),
    }))
}
