//! Preserve-first external GLB inspection and targeted material factor editing.
use anyhow::{Context, Result};
use gb_core::{asset_io, file_access as fs, diagnostic::Diagnostic};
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

fn factor_error(path:&str,received:Value)->Diagnostic {
    Diagnostic::error("glb.materialFactor","material",path,"Material factor outside supported range",Some(received),json!({"type":"number","minimum":0,"maximum":1}))
}
pub fn parse_rgb(raw:&str,flag:&str)->Result<[f64;3]> {
    let parts:Vec<&str>=raw.split(',').map(str::trim).collect();
    let path=format!("--{flag}");
    if parts.len()!=3{return Err(Diagnostic::error("glb.materialRgb","material",&path,"Color requires three comma-separated sRGB components",Some(json!(raw)),json!({"minItems":3,"maxItems":3,"items":{"type":"number","minimum":0,"maximum":1}})).into());}
    let mut rgb=[0.;3];
    for (i,s) in parts.iter().enumerate(){
        let v=s.parse::<f64>().map_err(|_|factor_error(&path,json!({"component":i,"value":s})))?;
        if !(v.is_finite()&&(0.0..=1.0).contains(&v)){
            return Err(factor_error(&path,json!({"component":i,"value":crate::actions::numeric_token(s)})).into());
        }
        rgb[i]=v;
    }
    Ok(rgb)
}
pub fn parse_unit(raw:&str,flag:&str)->Result<f64> {
    let path=format!("--{flag}");
    let v=raw.parse::<f64>().map_err(|_|factor_error(&path,json!(raw)))?;
    if !(v.is_finite()&&(0.0..=1.0).contains(&v)){return Err(factor_error(&path,crate::actions::numeric_token(raw)).into());}
    Ok(v)
}
fn parse_rgb_json(v:&Value,loc:&str)->Result<[f64;3]> {
    let a=v.as_array().filter(|a|a.len()==3).ok_or_else(||Diagnostic::error("glb.materialRgb","material",loc,"Color requires three sRGB components",Some(v.clone()),json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":0,"maximum":1}})))?;
    let mut out=[0.;3];
    for (i,x) in a.iter().enumerate(){
        out[i]=x.as_f64().filter(|n|n.is_finite()&&(0.0..=1.0).contains(n)).ok_or_else(||factor_error(&format!("{loc}/{i}"),x.clone()))?;
    }
    Ok(out)
}
fn parse_unit_json(v:&Value,loc:&str)->Result<f64>{
    v.as_f64().filter(|n|n.is_finite()&&(0.0..=1.0).contains(n)).ok_or_else(||factor_error(loc,v.clone()).into())
}

/// Parse a batch edit spec JSON: either `[ { "material": 0, ... }, ... ]` or `{ "edits": [ ... ] }`.
pub fn parse_spec(raw: &Value) -> Result<Vec<MaterialPatch>> {
    let (list,prefix)=if let Some(a)=raw.as_array(){(a,"")}
    else if let Some(a)=raw.get("edits").and_then(Value::as_array){(a,"/edits")}
    else{return Err(Diagnostic::error("glb.editSpec","edits","--spec","Material edit spec must be an array or an object containing edits array",
        Some(json!({"type":if raw.is_object(){"object"}else if raw.is_string(){"string"}else if raw.is_number(){"number"}else{"other"}})),json!({"anyOf":[{"type":"array"},{"required":["edits"],"properties":{"edits":{"type":"array"}}}]})).into());};
    if list.is_empty(){return Err(Diagnostic::error("glb.emptyEdits","edits",prefix,"Material edit list must not be empty",Some(json!(list)),json!({"minItems":1})).into());}
    let mut patches = Vec::with_capacity(list.len());
    for (i, item) in list.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(||Diagnostic::error("glb.editObject","edit",format!("{prefix}/{i}"),"Material edit must be an object",Some(item.clone()),json!({"type":"object"})))?;
        for k in obj.keys() {
            if !matches!(k.as_str(), "material" | "baseColor" | "metallic" | "roughness" | "emissive") {
                return Err(Diagnostic::error("glb.editKey","edit",format!("{prefix}/{i}/{}",gb_core::diagnostic::pointer(k)),"Unknown material edit field",Some(json!(k)),json!({"enum":["material","baseColor","metallic","roughness","emissive"]})).into());
            }
        }
        let material = obj
            .get("material")
            .and_then(Value::as_u64)
            .and_then(|u| usize::try_from(u).ok())
            .ok_or_else(||Diagnostic::error("glb.materialIndex","material",format!("{prefix}/{i}/material"),"Material index must be a nonnegative integer",obj.get("material").cloned(),json!({"type":"integer","minimum":0,"maximum":usize::MAX,"required":true})))?;
        let base_color_srgb = obj
            .get("baseColor")
            .map(|v| parse_rgb_json(v, &format!("{prefix}/{i}/baseColor")))
            .transpose()?;
        let metallic = obj
            .get("metallic")
            .map(|v| parse_unit_json(v, &format!("{prefix}/{i}/metallic")))
            .transpose()?;
        let roughness = obj
            .get("roughness")
            .map(|v| parse_unit_json(v, &format!("{prefix}/{i}/roughness")))
            .transpose()?;
        let emissive_srgb = obj
            .get("emissive")
            .map(|v| parse_rgb_json(v, &format!("{prefix}/{i}/emissive")))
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
        return Err(Diagnostic::error("glb.editSourceAlias","output","--out","Output aliases the source GLB",
            Some(json!(out)),json!({"not":{"const":src}})).into());
    }
    if fs::exists(out) {
        return Err(Diagnostic::error("glb.editOutputExists","output","--out","Output path already exists",
            Some(json!(out)),json!({"mustExist":false})).into());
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
