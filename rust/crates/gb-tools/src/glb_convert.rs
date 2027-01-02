//! Bidirectional native FBX/GLB conversion; codecs own format parsing and limits.
use anyhow::{ensure, Context, Result};
use gb_core::{asset_io, file_access};
use serde_json::{json, Value};
use std::{collections::{BTreeMap, BTreeSet}, io::Write, path::Path};

/// The report on disk stays complete. Return just decisions and counts to the
/// agent that asked for this conversion, with the artifact paths to inspect.
fn compact(report: &Value, glb: &Path, saved: &Path) -> Value {
    let clips: Vec<_> = report["clips"].as_array().into_iter().flatten()
        .filter(|c| c["delivered"] == true)
        .map(|c| json!({"name":c["name"],"durationSeconds":c["durationSeconds"].as_f64().map(|s| gb_core::math::round_dp(s, 3))})).collect();
    let missing: Vec<_> = report["missingTextures"].as_array().into_iter().flatten()
        .filter(|m| m["reason"] != "notExported").map(|m| {
        // An embedded path is source data, not an authorized local path.
        // Keep it in the complete report; show only its basename here.
        let named = m["basename"].as_str().filter(|s| !s.is_empty())
            .or_else(|| m["relativeFilename"].as_str().filter(|s| !s.is_empty()))
            .or_else(|| m["filename"].as_str());
        let basename = named.and_then(|s| s.rsplit(['/', '\\']).find(|p| !p.is_empty()));
        let mut row = json!({"texture":m["texture"],"basename":basename});
        for key in ["material", "slot", "reason", "candidates", "fix"] {
            if let Some(value) = m.get(key) { row[key] = value.clone(); }
        }
        row
    }).collect();
    let mut kinds = BTreeMap::<&str, usize>::new();
    let mut slots = BTreeSet::<(&str, &str)>::new();
    for row in report["unsupported"].as_array().into_iter().flatten() {
        let kind = row["kind"].as_str().unwrap_or("other");
        *kinds.entry(kind).or_default() += 1;
        if kind == "materialTextureSlot" {
            if let (Some(material), Some(slot)) = (row["material"].as_str(), row["slot"].as_str()) {
                slots.insert((material, slot));
            }
        }
    }
    let unsupported: Vec<_> = kinds.into_iter().map(|(kind, count)| {
        let mut row = json!({"kind":kind,"count":count});
        if kind == "materialTextureSlot" {
            row["slots"] = json!(slots.iter().map(|(material,slot)| json!({"material":material,"slot":slot})).collect::<Vec<_>>());
        }
        row
    }).collect();
    // Omit empty counts only in the printed answer, not the evidence file.
    let summary: serde_json::Map<_,_> = report["summary"].as_object().into_iter().flatten()
        .filter(|(_, v)| v.as_f64() != Some(0.0))
        .map(|(k,v)| (k.clone(),v.clone())).collect();
    json!({"glb":glb.display().to_string(),"report":saved.display().to_string(),
        "summary":summary,"clips":clips,"missingTextures":missing,"unsupported":unsupported})
}

pub(crate) fn convert(input: &Path, out: &Path, textures: Option<&Path>) -> Result<Value> {
    if input.extension().is_some_and(|x| x.eq_ignore_ascii_case("glb")) {
        ensure!(textures.is_none(), "--textures is only supported for FBX to GLB conversion");
        return write_fbx(input, out);
    }
    ensure!(input.extension().is_some_and(|x| x.eq_ignore_ascii_case("fbx")), "source needs a .fbx or .glb filename");
    read_fbx(input, out, textures)
}

fn read_fbx(input: &Path, out: &Path, textures: Option<&Path>) -> Result<Value> {
    ensure!(out.extension().is_some_and(|x| x.eq_ignore_ascii_case("glb")), "--out needs a .glb filename");
    let saved = out.with_extension("report.json");
    file_access::path(input, false)?;
    if let Some(dir) = textures {
        file_access::path(dir, false)?;
        ensure!(file_access::metadata(dir)?.is_dir(), "--textures must name a directory: {}", dir.display());
    }
    // Reserve private stages for both new paths before opening or converting
    // the asset. The file guard checks the destination and its parent; no
    // overwrite, including a pre-existing sidecar or symlink.
    let glb_output = file_access::Output::new_file(out)?;
    let report_output = file_access::Output::new_file(&saved)?;
    let mut result = gb_fbx::read_fbx_file_with_textures(input, &gb_fbx::Limits::default(), textures)?;
    result.report["input"] = json!(input.display().to_string());
    result.report["glb"] = json!(out.display().to_string());
    let printed = compact(&result.report, out, &saved);
    let mut detail = serde_json::to_vec_pretty(&result.report)?;
    detail.push(b'\n');
    asset_io::check_size(out, result.glb.len() as u64, asset_io::GLB_BYTES)?;
    asset_io::check_size(&saved, detail.len() as u64, asset_io::DATA_BYTES)?;
    // Fill both private files completely before publishing either. Publish
    // the evidence first, so a report failure can't leave an orphan GLB.
    {
        let mut glb = glb_output.create()?;
        glb.write_all(&result.glb).context("write staged converted GLB")?;
        let mut report = report_output.create()?;
        report.write_all(&detail).context("write staged FBX conversion report")?;
    }
    report_output.finish()?;
    glb_output.finish().with_context(|| format!("could not publish converted GLB; the completed conversion report remains at {}", saved.display()))?;
    Ok(printed)
}

fn compact_written(report: &Value, out: &Path, saved: &Path) -> Value {
    let summary: serde_json::Map<_,_> = ["format", "bytes", "nodes", "vertices",
        "triangleCorners", "morphTargets", "materials", "textures", "embeddedImages", "skinJoints"]
        .into_iter().filter_map(|k|report.get(k).map(|v|(k.to_owned(),v.clone()))).collect();
    let mut kinds = BTreeMap::<&str,usize>::new();
    for row in report["limitations"].as_array().into_iter().flatten() {
        *kinds.entry(row.as_str().unwrap_or("other")).or_default() += 1;
    }
    let examples: Vec<_> = kinds.iter().take(16).map(|(reason,count)|json!({"reason":reason,"count":count})).collect();
    let measurement = &report["motionMeasurement"];
    let motion = if let Some(rows)=measurement.as_array() {
        let max=rows.iter().filter_map(|r|r["max_sampled_vertex_error_m"].as_f64()).reduce(f64::max);
        let measured=rows.iter().filter(|r|r["max_sampled_vertex_error_m"].as_f64().is_some()).count();
        let counts=|key:&str|rows.iter().filter_map(|r|r[key].as_u64()).fold(0u64,u64::saturating_add);
        json!({"maxSampledVertexErrorM":max,"measuredClips":measured,
            "unmeasuredClips":rows.len()-measured,"timeSamples":counts("time_samples"),
            "vertexTimeSamples":counts("vertex_time_samples")})
    } else {
        measurement.clone()
    };
    json!({"fbx":out.display().to_string(), "report":saved.display().to_string(),
        "summary":summary, "frameRate":report["frameRate"],
        "clips":report["clips"], "motionMeasurement":motion,
        "limitations":examples, "limitationCount":kinds.values().sum::<usize>(),
        "omittedLimitationKinds":kinds.len().saturating_sub(examples.len())})
}

fn write_fbx(input: &Path, out: &Path) -> Result<Value> {
    ensure!(out.extension().is_some_and(|x|x.eq_ignore_ascii_case("fbx")), "--out needs a .fbx filename");
    let saved = out.with_extension("report.json");
    file_access::path(input, false)?;
    let fbx_output = file_access::Output::new_file(out)?;
    let report_output = file_access::Output::new_file(&saved)?;
    let limits = gb_fbx::Limits::default();
    let bytes = asset_io::read(input, limits.max_file_bytes.min(asset_io::GLB_BYTES as usize) as u64)
        .with_context(||format!("read GLB {}",input.display()))?;
    let mut result = gb_fbx::write_fbx_bytes_auto(&bytes, &limits)?;
    drop(bytes);
    result.report["input"] = json!(input.display().to_string());
    result.report["fbx"] = json!(out.display().to_string());
    let printed = compact_written(&result.report,out,&saved);
    let mut detail = serde_json::to_vec_pretty(&result.report)?;
    detail.push(b'\n');
    asset_io::check_size(out,result.fbx.len() as u64,limits.max_output_bytes.min(asset_io::GLB_BYTES as usize) as u64)?;
    asset_io::check_size(&saved,detail.len() as u64,asset_io::DATA_BYTES)?;
    // Match the import route's write ordering and file access guarantees.
    {
        let mut fbx = fbx_output.create()?;
        fbx.write_all(&result.fbx).context("write staged converted FBX")?;
        let mut report = report_output.create()?;
        report.write_all(&detail).context("write staged GLB conversion report")?;
    }
    report_output.finish()?;
    fbx_output.finish().with_context(||format!("could not publish converted FBX; the completed conversion report remains at {}",saved.display()))?;
    Ok(printed)
}
