//! Preserve-first GLB inspection and targeted material factor editing.
//!
//! Operates directly on the parsed GLB JSON and raw BIN chunk bytes so that
//! untouched materials, skins, weights, morphs, animations, UVs, samplers,
//! images, and unknown optional extensions survive byte-for-byte.
use crate::{chunks, Glb};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Map, Value};

/// Result of a targeted `baseColorFactor` RGB edit on a self-contained GLB.
#[derive(Debug, Clone)]
pub struct MaterialEdit {
    pub bytes: Vec<u8>,
    pub changed: bool,
    pub material_index: usize,
    pub material_name: Option<String>,
    pub before: [f64; 4],
    pub after: [f64; 4],
    pub bin_bytes_preserved: usize,
}

fn arr<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn strings(v: &Value, key: &str) -> Vec<String> {
    arr(v, key).iter().filter_map(Value::as_str).map(String::from).collect()
}

fn base_color_factor(mat: &Value, idx: usize) -> Result<[f64; 4]> {
    let Some(pbr) = mat.get("pbrMetallicRoughness") else {
        return Ok([1.0, 1.0, 1.0, 1.0]);
    };
    ensure!(pbr.is_object(), "material {idx}: pbrMetallicRoughness must be a JSON object");
    let Some(factor) = pbr.get("baseColorFactor") else {
        return Ok([1.0, 1.0, 1.0, 1.0]);
    };
    let vals = factor
        .as_array()
        .filter(|a| a.len() == 4)
        .with_context(|| format!("material {idx}: pbrMetallicRoughness.baseColorFactor must be a 4-element array"))?;
    let mut out = [1.0; 4];
    for (k, v) in vals.iter().enumerate() {
        let x = v
            .as_f64()
            .filter(|x| x.is_finite())
            .with_context(|| format!("material {idx}: baseColorFactor[{k}] must be a finite number"))?;
        out[k] = x;
    }
    Ok(out)
}

/// Collect container-level unsupported features that prevent safe self-contained editing.
fn container_issues(doc: &Value, trailing: bool) -> Vec<String> {
    let mut issues = Vec::new();
    if !doc.is_object() {
        issues.push("GLB JSON root is not an object".into());
        return issues;
    }
    if doc["asset"]["version"].as_str() != Some("2.0") {
        issues.push(format!(
            "unsupported glTF asset.version {:?}; expected \"2.0\"",
            doc["asset"]["version"]
        ));
    }
    if trailing {
        issues.push("GLB contains trailing chunks after BIN that would be lost on repack".into());
    }
    for (i, buf) in arr(doc, "buffers").iter().enumerate() {
        if buf.get("uri").is_some() {
            issues.push(format!("buffer {i} uses an external/data URI; export a self-contained .glb"));
        } else if i > 0 {
            issues.push(format!("buffer {i} is outside the embedded BIN chunk; export one embedded buffer"));
        }
    }
    for (i, img) in arr(doc, "images").iter().enumerate() {
        if img.get("uri").is_some() {
            issues.push(format!("image {i} uses an external/data URI; embed all images in the .glb"));
        }
    }
    for ext in strings(doc, "extensionsRequired") {
        if matches!(ext.as_str(), "KHR_draco_mesh_compression" | "EXT_meshopt_compression") {
            issues.push(format!("required compressed extension {ext} is unsupported"));
        }
    }
    issues
}

fn material_block_reason(mat: &Value, idx: usize) -> Option<String> {
    if !mat.is_object() {
        return Some(format!("material {idx} is not a JSON object"));
    }
    if mat
        .get("extensions")
        .and_then(|e| e.get("KHR_materials_pbrSpecularGlossiness"))
        .is_some()
    {
        return Some(
            "uses KHR_materials_pbrSpecularGlossiness where pbrMetallicRoughness.baseColorFactor is ignored; convert to metallic-roughness PBR first"
                .into(),
        );
    }
    if let Err(e) = base_color_factor(mat, idx) {
        return Some(e.to_string());
    }
    None
}

/// Inspect a GLB for material indices, names, factors, clips, and explicit unsupported features.
pub fn inspect_glb(bytes: &[u8]) -> Result<Value> {
    let c = chunks(bytes)?;
    let trailing = c.trailing;
    let bin_bytes = c.bin.map_or(0, <[u8]>::len);
    let glb = Glb::from_chunks(c)?;
    let doc = &glb.json;

    let mut unsupported = container_issues(doc, trailing);
    if let Err(e) = glb.playback_geometry() {
        unsupported.push(format!("geometry/skin validation: {e}"));
    }

    let materials: Vec<Value> = arr(doc, "materials")
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let pbr = m.get("pbrMetallicRoughness");
            let factor = base_color_factor(m, i).ok();
            let exts: Vec<String> = m
                .get("extensions")
                .and_then(Value::as_object)
                .map(|o| o.keys().cloned().collect())
                .unwrap_or_default();
            let blocked = material_block_reason(m, i);
            json!({
                "index": i,
                "name": m.get("name").and_then(Value::as_str),
                "baseColorFactor": factor,
                "alpha": factor.map(|f| f[3]),
                "hasBaseColorTexture": pbr.and_then(|p| p.get("baseColorTexture")).is_some(),
                "metallicFactor": pbr.and_then(|p| p.get("metallicFactor")).and_then(Value::as_f64).unwrap_or(1.0),
                "roughnessFactor": pbr.and_then(|p| p.get("roughnessFactor")).and_then(Value::as_f64).unwrap_or(1.0),
                "alphaMode": m.get("alphaMode").and_then(Value::as_str).unwrap_or("OPAQUE"),
                "doubleSided": m.get("doubleSided").and_then(Value::as_bool).unwrap_or(false),
                "extensions": exts,
                "editableBaseColorFactor": unsupported.is_empty() && blocked.is_none(),
                "editBlockedReason": blocked,
            })
        })
        .collect();

    let clips: Vec<Value> = arr(doc, "animations")
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let playable = glb.playback_clip(a).err().map(|e| e.to_string());
            json!({
                "index": i,
                "name": a.get("name").and_then(Value::as_str),
                "channels": arr(a, "channels").len(),
                "samplers": arr(a, "samplers").len(),
                "unsupported": playable,
            })
        })
        .collect();

    let morph_targets: usize = arr(doc, "meshes")
        .iter()
        .flat_map(|m| arr(m, "primitives"))
        .map(|p| arr(p, "targets").len())
        .sum();

    Ok(json!({
        "selfContained": unsupported.is_empty(),
        "unsupported": unsupported,
        "bytes": bytes.len(),
        "binBytes": bin_bytes,
        "extensionsUsed": strings(doc, "extensionsUsed"),
        "extensionsRequired": strings(doc, "extensionsRequired"),
        "summary": {
            "nodes": arr(doc, "nodes").len(),
            "meshes": arr(doc, "meshes").len(),
            "skins": arr(doc, "skins").len(),
            "materials": materials.len(),
            "textures": arr(doc, "textures").len(),
            "images": arr(doc, "images").len(),
            "animations": clips.len(),
            "morphTargets": morph_targets,
        },
        "materials": materials,
        "clips": clips,
    }))
}

fn pack_preserving_bin(gltf: &Value, bin: Option<&[u8]>) -> Result<Vec<u8>> {
    let mut js = serde_json::to_vec(gltf).context("serialize GLB JSON chunk")?;
    while js.len() % 4 != 0 {
        js.push(b' ');
    }
    let bin_section = match bin {
        Some(b) => {
            ensure!(b.len() % 4 == 0, "source BIN chunk length {} is not 4-byte aligned", b.len());
            8usize.checked_add(b.len()).context("BIN chunk size overflow")?
        }
        None => 0,
    };
    let total = 12usize
        .checked_add(8)
        .and_then(|n| n.checked_add(js.len()))
        .and_then(|n| n.checked_add(bin_section))
        .context("GLB total byte size overflow")?;
    let total_u32 = u32::try_from(total).context("GLB exceeds 4 GiB header limit")?;
    let js_u32 = u32::try_from(js.len()).context("GLB JSON chunk exceeds 4 GiB limit")?;

    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&total_u32.to_le_bytes());
    out.extend_from_slice(&js_u32.to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&js);
    if let Some(b) = bin {
        let bin_u32 = u32::try_from(b.len()).context("GLB BIN chunk exceeds 4 GiB limit")?;
        out.extend_from_slice(&bin_u32.to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(b);
    }
    Ok(out)
}

/// Surgically edit `materials[material_index].pbrMetallicRoughness.baseColorFactor[0..3]`.
/// Preserves alpha, raw BIN bytes, and all untouched JSON/extensions.
/// Returns byte-exact input bytes when RGB is unchanged.
pub fn edit_material_base_color(bytes: &[u8], material_index: usize, rgb: [f64; 3]) -> Result<MaterialEdit> {
    for (k, &v) in rgb.iter().enumerate() {
        ensure!(
            v.is_finite() && (0.0..=1.0).contains(&v),
            "baseColorFactor[{k}]={v} is out of range; each RGB component must be finite in 0..=1"
        );
    }

    let c = chunks(bytes)?;
    let trailing = c.trailing;
    let raw_bin = c.bin;
    let mut glb = Glb::from_chunks(c)?;

    let issues = container_issues(&glb.json, trailing);
    if !issues.is_empty() {
        bail!("cannot safely edit GLB without data loss: {}", issues.join("; "));
    }
    glb.playback_geometry()
        .context("GLB geometry/skin validation failed")?;

    let mat_count = arr(&glb.json, "materials").len();
    ensure!(
        material_index < mat_count,
        "material index {material_index} out of range (GLB has {mat_count} material(s); run `globberator glb inspect` to list indices)"
    );

    let mat = &glb.json["materials"][material_index];
    if let Some(reason) = material_block_reason(mat, material_index) {
        bail!("cannot edit material {material_index}: {reason}");
    }

    let material_name = mat.get("name").and_then(Value::as_str).map(String::from);
    let before = base_color_factor(mat, material_index)?;
    let after = [rgb[0], rgb[1], rgb[2], before[3]];
    let bin_bytes_preserved = raw_bin.map_or(0, <[u8]>::len);

    // Byte-exact no-op copy when requested RGB matches existing RGB.
    if before[0] == after[0] && before[1] == after[1] && before[2] == after[2] {
        return Ok(MaterialEdit {
            bytes: bytes.to_vec(),
            changed: false,
            material_index,
            material_name,
            before,
            after,
            bin_bytes_preserved,
        });
    }

    let mat_obj = glb.json["materials"][material_index]
        .as_object_mut()
        .context("material entry is not a JSON object")?;
    let pbr = mat_obj
        .entry("pbrMetallicRoughness")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .context("pbrMetallicRoughness is not a JSON object")?;
    pbr.insert(
        "baseColorFactor".into(),
        json!([after[0], after[1], after[2], after[3]]),
    );

    let out = pack_preserving_bin(&glb.json, raw_bin)?;
    Ok(MaterialEdit {
        bytes: out,
        changed: true,
        material_index,
        material_name,
        before,
        after,
        bin_bytes_preserved,
    })
}
