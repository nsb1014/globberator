//! Preserve-first GLB inspection and targeted material factor editing.
//!
//! Replaces only the GLB JSON chunk and copies every byte after the JSON chunk
//! verbatim (BIN, compressed buffers, trailing chunks, extra data), so untouched
//! data cannot be lost. Accepts sRGB color inputs matching Globberator recipes
//! and converts to/from glTF linear factors using IEC 61966-2-1.
use crate::{chunks, Glb};
use gb_core::diagnostic::Diagnostic;
use anyhow::{ensure, Context, Result};
use serde_json::{json, Map, Value};

/// Extensions on a targeted material whose semantics are known not to replace
/// the edited base/diffuse color (or are explicitly handled by this editor).
const KNOWN_MATERIAL_EXTENSIONS: &[&str] = &[
    "KHR_materials_unlit",
    "KHR_materials_pbrSpecularGlossiness",
    "KHR_materials_emissive_strength",
    "KHR_materials_ior",
    "KHR_materials_specular",
    "KHR_materials_clearcoat",
    "KHR_materials_sheen",
    "KHR_materials_transmission",
    "KHR_materials_volume",
    "KHR_materials_iridescence",
    "KHR_materials_anisotropy",
    "KHR_materials_dispersion",
];

const NOOP_EPS: f64 = 1e-6;

/// Exact IEC 61966-2-1 sRGB -> linear conversion, matching `gb_rig::asset::srgb_to_linear`.
pub fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Exact IEC 61966-2-1 linear -> sRGB conversion, matching `gb_game::bake::linear_to_srgb`.
pub fn linear_to_srgb(c: f64) -> f64 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn srgb3_to_linear(rgb: [f64; 3]) -> [f64; 3] {
    [srgb_to_linear(rgb[0]), srgb_to_linear(rgb[1]), srgb_to_linear(rgb[2])]
}

fn linear3_to_srgb(rgb: [f64; 3]) -> [f64; 3] {
    [linear_to_srgb(rgb[0]), linear_to_srgb(rgb[1]), linear_to_srgb(rgb[2])]
}

fn near3(a: [f64; 3], b: [f64; 3]) -> bool {
    (a[0] - b[0]).abs() <= NOOP_EPS && (a[1] - b[1]).abs() <= NOOP_EPS && (a[2] - b[2]).abs() <= NOOP_EPS
}

/// One material factor edit request (color inputs are sRGB in 0..=1, matching recipes).
#[derive(Debug, Clone)]
pub struct MaterialPatch {
    pub material: usize,
    pub base_color_srgb: Option<[f64; 3]>,
    pub metallic: Option<f64>,
    pub roughness: Option<f64>,
    pub emissive_srgb: Option<[f64; 3]>,
}

/// Result of applying one or more material factor patches to a GLB.
#[derive(Debug, Clone)]
pub struct EditReport {
    pub bytes: Vec<u8>,
    pub changed: bool,
    pub bytes_after_json_preserved: usize,
    pub edits: Vec<Value>,
    pub warnings: Vec<String>,
    pub unreadable: Vec<String>,
}

fn arr<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn strings(v: &Value, key: &str) -> Vec<String> {
    arr(v, key).iter().filter_map(Value::as_str).map(String::from).collect()
}

fn unit_error(path:&str,received:Value)->Diagnostic {
    Diagnostic::error("glb.materialFactor","material",path,"Material factor outside supported range",Some(received),
        json!({"type":"number","minimum":0,"maximum":1}))
}
fn check_unit(v: f64, what: &str) -> Result<f64> {
    if !(v.is_finite() && (0.0..=1.0).contains(&v)) {
        return Err(unit_error(what,if v.is_finite(){json!(v)}else{json!(v.to_string())}).into());
    }
    Ok(v)
}

fn read_rgba_factor(obj: &Value, key: &str, loc: &str) -> Result<[f64; 4]> {
    let Some(factor) = obj.get(key) else {
        return Ok([1.0, 1.0, 1.0, 1.0]);
    };
    let vals = factor
        .as_array()
        .filter(|a| a.len() == 4)
        .ok_or_else(|| Diagnostic::error("glb.materialFactorShape","material",format!("{loc}/{key}"),"Expected four-component factor",Some(factor.clone()),json!({"type":"array","minItems":4,"maxItems":4})))?;
    let mut out = [1.0; 4];
    for (k, v) in vals.iter().enumerate() {
        let x = v
            .as_f64()
            .filter(|x| x.is_finite() && (0.0..=1.0).contains(x))
            .ok_or_else(|| unit_error(&format!("{loc}/{key}/{k}"),v.clone()))?;
        out[k] = x;
    }
    Ok(out)
}

fn read_rgb_factor(obj: &Value, key: &str, default: [f64; 3], loc: &str) -> Result<[f64; 3]> {
    let Some(factor) = obj.get(key) else {
        return Ok(default);
    };
    let vals = factor
        .as_array()
        .filter(|a| a.len() == 3)
        .ok_or_else(|| Diagnostic::error("glb.materialFactorShape","material",format!("{loc}/{key}"),"Expected three-component factor",Some(factor.clone()),json!({"type":"array","minItems":3,"maxItems":3})))?;
    let mut out = default;
    for (k, v) in vals.iter().enumerate() {
        let x = v
            .as_f64()
            .filter(|x| x.is_finite() && (0.0..=1.0).contains(x))
            .ok_or_else(|| unit_error(&format!("{loc}/{key}/{k}"),v.clone()))?;
        out[k] = x;
    }
    Ok(out)
}

fn read_unit_scalar(obj: &Value, key: &str, default: f64, loc: &str) -> Result<f64> {
    let Some(v) = obj.get(key) else {
        return Ok(default);
    };
    let x = v
        .as_f64()
        .filter(|x| x.is_finite() && (0.0..=1.0).contains(x))
        .ok_or_else(|| unit_error(&format!("{loc}/{key}"),v.clone()))?;
    Ok(x)
}

fn self_contained_issues(doc: &Value) -> Vec<String> {
    let mut issues = Vec::new();
    for (i, buf) in arr(doc, "buffers").iter().enumerate() {
        if buf.get("uri").is_some() {
            issues.push(format!("buffer {i} uses an external/data URI"));
        } else if i > 0 {
            issues.push(format!("buffer {i} is outside the embedded BIN chunk"));
        }
    }
    for (i, img) in arr(doc, "images").iter().enumerate() {
        if img.get("uri").is_some() {
            issues.push(format!("image {i} uses an external/data URI"));
        }
    }
    issues
}

/// Returns unknown required extensions attached to `mat` itself.
fn unknown_required_on_material(doc: &Value, mat: &Value) -> Vec<String> {
    let req = strings(doc, "extensionsRequired");
    let Some(mat_exts) = mat.get("extensions").and_then(Value::as_object) else {
        return Vec::new();
    };
    req.into_iter()
        .filter(|ext| mat_exts.contains_key(ext) && !KNOWN_MATERIAL_EXTENSIONS.contains(&ext.as_str()))
        .collect()
}

/// Check non-blocking read/draw limitations (compression, trailing chunks, external URIs, unreadable geometry).
fn collect_unreadable(doc: &Value, glb: &Glb, trailing: bool) -> (bool, bool, Vec<String>) {
    let sc_issues = self_contained_issues(doc);
    let self_contained = sc_issues.is_empty();
    let mut unreadable = sc_issues;
    if trailing {
        unreadable.push("GLB has trailing data after BIN (preserved verbatim on edit, not read by preview)".into());
    }
    for ext in strings(doc, "extensionsRequired") {
        if !KNOWN_MATERIAL_EXTENSIONS.contains(&ext.as_str()) {
            unreadable.push(format!("required extension {ext} is not decoded by Globberator preview/checks"));
        }
    }
    let geometry_valid = match glb.playback_geometry() {
        Ok(()) => true,
        Err(e) => {
            unreadable.push(format!("geometry/skin could not be read for preview or checks: {e}"));
            false
        }
    };
    (self_contained, geometry_valid, unreadable)
}

/// Inspect a GLB for material indices, names, sRGB/linear factors, clips, and explicit read/edit status.
pub fn inspect_glb(bytes: &[u8]) -> Result<Value> {
    let c = chunks(bytes)?;
    let trailing = c.trailing;
    let bin_bytes = c.bin.map_or(0, <[u8]>::len);
    let after_json_bytes = bytes.len().saturating_sub(20 + c.json.len());
    let glb = Glb::from_chunks(c)?;
    let doc = &glb.json;

    ensure!(doc.is_object(), "GLB JSON root is not an object");
    ensure!(
        doc["asset"]["version"].as_str() == Some("2.0"),
        "unsupported glTF asset.version {:?}; expected \"2.0\"",
        doc["asset"]["version"]
    );

    let (self_contained, geometry_valid, unreadable) = collect_unreadable(doc, &glb, trailing);

    let materials: Vec<Value> = arr(doc, "materials")
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let pbr = m.get("pbrMetallicRoughness").filter(|v| v.is_object());
            let sg = m
                .get("extensions")
                .and_then(|e| e.get("KHR_materials_pbrSpecularGlossiness"))
                .filter(|v| v.is_object());
            let has_pbr = pbr.is_some();
            let has_sg = sg.is_some();
            let base_lin = if has_pbr || !has_sg {
                pbr.map_or(Ok([1.0; 4]), |p| read_rgba_factor(p, "baseColorFactor", &format!("/materials/{i}/pbrMetallicRoughness"))).ok()
            } else {
                None
            };
            let diff_lin = sg
                .and_then(|s| read_rgba_factor(s, "diffuseFactor", &format!("/materials/{i}/extensions/KHR_materials_pbrSpecularGlossiness")).ok());
            let emissive_lin = read_rgb_factor(m, "emissiveFactor", [0.0; 3], &format!("/materials/{i}")).ok();
            let unknown_req = unknown_required_on_material(doc, m);
            let blocked = if !m.is_object() {
                Some(format!("material {i} is not a JSON object"))
            } else if !unknown_req.is_empty() {
                Some(format!(
                    "material {i} uses unknown required extension(s): {}",
                    unknown_req.join(", ")
                ))
            } else {
                None
            };
            let exts: Vec<String> = m
                .get("extensions")
                .and_then(Value::as_object)
                .map(|o| o.keys().cloned().collect())
                .unwrap_or_default();
            json!({
                "index": i,
                "name": m.get("name").and_then(Value::as_str),
                "model": match (has_pbr, has_sg) {
                    (true, true) => "both",
                    (false, true) => "specularGlossiness",
                    _ => "metallicRoughness",
                },
                "baseColorFactor": base_lin,
                "baseColorSrgb": base_lin.map(|f| linear3_to_srgb([f[0], f[1], f[2]])),
                "diffuseFactor": diff_lin,
                "diffuseSrgb": diff_lin.map(|f| linear3_to_srgb([f[0], f[1], f[2]])),
                "alpha": base_lin.or(diff_lin).map(|f| f[3]),
                "hasBaseColorTexture": pbr.and_then(|p| p.get("baseColorTexture")).is_some(),
                "hasDiffuseTexture": sg.and_then(|s| s.get("diffuseTexture")).is_some(),
                "hasMetallicRoughnessTexture": pbr.and_then(|p| p.get("metallicRoughnessTexture")).is_some(),
                "hasEmissiveTexture": m.get("emissiveTexture").is_some(),
                "metallicFactor": pbr.and_then(|p| p.get("metallicFactor")).and_then(Value::as_f64).unwrap_or(1.0),
                "roughnessFactor": pbr.and_then(|p| p.get("roughnessFactor")).and_then(Value::as_f64).unwrap_or(1.0),
                "emissiveFactor": emissive_lin,
                "emissiveSrgb": emissive_lin.map(linear3_to_srgb),
                "alphaMode": m.get("alphaMode").and_then(Value::as_str).unwrap_or("OPAQUE"),
                "doubleSided": m.get("doubleSided").and_then(Value::as_bool).unwrap_or(false),
                "extensions": exts,
                "editable": blocked.is_none(),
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
        "selfContained": self_contained,
        "geometryValid": geometry_valid,
        "unreadable": unreadable,
        "scopeNote": "glb inspect reports container/material/clip metadata only; `render --glb` reports rendered shading and previewLimitations",
        "bytes": bytes.len(),
        "binBytes": bin_bytes,
        "bytesAfterJson": after_json_bytes,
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

/// Replace only the JSON chunk and copy every byte after the original JSON chunk verbatim.
fn replace_json_chunk(gltf: &Value, after_json: &[u8]) -> Result<Vec<u8>> {
    let remaining=crate::MAX_GLB_BYTES.checked_sub(20).and_then(|n|n.checked_sub(after_json.len()))
        .context("GLB data exceeds the file size limit")?;
    let mut js=crate::JsonSize{len:0,limit:remaining};
    serde_json::to_writer(&mut js,gltf).context("count GLB JSON chunk")?;
    let js_len=crate::aligned(js.len)?;
    let total=20usize.checked_add(js_len).and_then(|n|n.checked_add(after_json.len()))
        .context("GLB total byte size overflow")?;
    ensure!(total<=crate::MAX_GLB_BYTES,"GLB requires {total} bytes; limit is {} bytes",crate::MAX_GLB_BYTES);
    let total_u32=u32::try_from(total).context("GLB exceeds 4 GiB header limit")?;
    let js_u32=u32::try_from(js_len).context("GLB JSON chunk exceeds 4 GiB limit")?;
    let mut out=Vec::new();
    out.try_reserve_exact(total).context("cannot allocate bounded GLB file")?;
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&total_u32.to_le_bytes());
    out.extend_from_slice(&js_u32.to_le_bytes());
    out.extend_from_slice(b"JSON");
    serde_json::to_writer(&mut out,gltf).context("serialize GLB JSON chunk")?;
    out.resize(20+js_len,b' ');
    out.extend_from_slice(after_json);
    Ok(out)
}

/// Apply one or more material factor patches, replacing only the JSON chunk and copying
/// all bytes after the JSON chunk verbatim. Returns byte-exact input when nothing changes.
pub fn edit_materials(bytes: &[u8], patches: &[MaterialPatch]) -> Result<EditReport> {
    ensure!(!patches.is_empty(), "at least one material edit is required");
    ensure!(bytes.len()<=crate::MAX_GLB_BYTES,"GLB input is {} bytes; limit is {} bytes",bytes.len(),crate::MAX_GLB_BYTES);

    let c = chunks(bytes)?;
    let trailing = c.trailing;
    let after_json = &bytes[20 + c.json.len()..];
    let mut glb = Glb::from_chunks(c)?;

    ensure!(glb.json.is_object(), "GLB JSON root is not an object");
    ensure!(
        glb.json["asset"]["version"].as_str() == Some("2.0"),
        "unsupported glTF asset.version {:?}; expected \"2.0\"",
        glb.json["asset"]["version"]
    );

    let (_, _, unreadable) = collect_unreadable(&glb.json, &glb, trailing);
    let mat_count = arr(&glb.json, "materials").len();

    let mut any_changed = false;
    let mut edit_reports = Vec::with_capacity(patches.len());
    let mut warnings = Vec::new();

    for patch in patches {
        ensure!(
            patch.base_color_srgb.is_some()
                || patch.metallic.is_some()
                || patch.roughness.is_some()
                || patch.emissive_srgb.is_some(),
            "material {} edit specifies no factor; pass --base-color, --metallic, --roughness or --emissive",
            patch.material
        );
        if patch.material>=mat_count {
            return Err(Diagnostic::error("glb.materialIndex","material","--material","Material index out of range",
                Some(json!(patch.material)),json!({"minimum":0,"exclusiveMaximum":mat_count})).into());
        }

        let idx = patch.material;
        let mat_snapshot = glb.json["materials"][idx].clone();
        ensure!(mat_snapshot.is_object(), "material {idx} is not a JSON object");

        let unknown_req = unknown_required_on_material(&glb.json, &mat_snapshot);
        if !unknown_req.is_empty() {
            return Err(Diagnostic::error("glb.materialRequiredExtension","material",format!("/materials/{idx}/extensions"),
                "Material uses unknown required extensions",Some(json!(unknown_req)),json!({"items":{"enum":KNOWN_MATERIAL_EXTENSIONS}})).into());
        }

        let material_name = mat_snapshot.get("name").and_then(Value::as_str).map(String::from);
        let has_pbr = mat_snapshot.get("pbrMetallicRoughness").is_some();
        let has_sg = mat_snapshot
            .get("extensions")
            .and_then(|e| e.get("KHR_materials_pbrSpecularGlossiness"))
            .is_some();
        if has_pbr {
            ensure!(
                mat_snapshot["pbrMetallicRoughness"].is_object(),
                "material {idx}: pbrMetallicRoughness must be a JSON object"
            );
        }
        if has_sg {
            ensure!(
                mat_snapshot["extensions"]["KHR_materials_pbrSpecularGlossiness"].is_object(),
                "material {idx}: KHR_materials_pbrSpecularGlossiness must be a JSON object"
            );
        }
        let has_base_tex = has_pbr
            && mat_snapshot["pbrMetallicRoughness"]
                .get("baseColorTexture")
                .is_some();
        let has_diff_tex = has_sg
            && mat_snapshot["extensions"]["KHR_materials_pbrSpecularGlossiness"]
                .get("diffuseTexture")
                .is_some();
        let has_mr_tex = has_pbr
            && mat_snapshot["pbrMetallicRoughness"]
                .get("metallicRoughnessTexture")
                .is_some();
        let has_emissive_tex = mat_snapshot.get("emissiveTexture").is_some();

        let mut mat_changed = false;
        let mut pbr_preview_unshaded = false;
        let mut entry = Map::new();
        entry.insert("materialIndex".into(), json!(idx));
        entry.insert("materialName".into(), json!(material_name));

        // 1. Base / diffuse color (sRGB input -> linear glTF factor, alpha preserved).
        if let Some(srgb) = patch.base_color_srgb {
            for &v in &srgb {
                check_unit(v, "--base-color")?;
            }
            let lin = srgb3_to_linear(srgb);
            let edit_pbr = has_pbr || !has_sg;
            let edit_sg = has_sg;
            let mut updated_both = false;

            if edit_pbr {
                let before = if has_pbr {
                    read_rgba_factor(
                        &glb.json["materials"][idx]["pbrMetallicRoughness"],
                        "baseColorFactor",
                        &format!("/materials/{idx}/pbrMetallicRoughness"),
                    )?
                } else {
                    [1.0, 1.0, 1.0, 1.0]
                };
                let after = [lin[0], lin[1], lin[2], before[3]];
                let changed = !near3([before[0], before[1], before[2]], lin);
                if changed {
                    let pbr = glb.json["materials"][idx]
                        .as_object_mut()
                        .unwrap()
                        .entry("pbrMetallicRoughness")
                        .or_insert_with(|| Value::Object(Map::new()))
                        .as_object_mut()
                        .unwrap();
                    pbr.insert("baseColorFactor".into(), json!(after));
                    mat_changed = true;
                }
                entry.insert(
                    "baseColor".into(),
                    json!({
                        "beforeSrgb": linear3_to_srgb([before[0], before[1], before[2]]),
                        "afterSrgb": srgb,
                        "beforeLinear": before,
                        "afterLinear": after,
                        "alphaPreserved": true,
                        "changed": changed,
                    }),
                );
            }

            if edit_sg {
                let before = read_rgba_factor(
                    &glb.json["materials"][idx]["extensions"]["KHR_materials_pbrSpecularGlossiness"],
                    "diffuseFactor",
                    &format!("/materials/{idx}/extensions/KHR_materials_pbrSpecularGlossiness"),
                )?;
                let after = [lin[0], lin[1], lin[2], before[3]];
                let changed = !near3([before[0], before[1], before[2]], lin);
                if changed {
                    let sg_obj = glb.json["materials"][idx]["extensions"]["KHR_materials_pbrSpecularGlossiness"]
                        .as_object_mut()
                        .unwrap();
                    sg_obj.insert("diffuseFactor".into(), json!(after));
                    mat_changed = true;
                }
                if edit_pbr {
                    updated_both = true;
                }
                entry.insert(
                    "diffuseColor".into(),
                    json!({
                        "beforeSrgb": linear3_to_srgb([before[0], before[1], before[2]]),
                        "afterSrgb": srgb,
                        "beforeLinear": before,
                        "afterLinear": after,
                        "alphaPreserved": true,
                        "changed": changed,
                    }),
                );
            }

            if updated_both {
                let note = format!(
                    "material {idx} defines both pbrMetallicRoughness and KHR_materials_pbrSpecularGlossiness; updated both baseColorFactor and diffuseFactor"
                );
                entry.insert("updatedBothModels".into(), json!(true));
                warnings.push(note);
            }
            if has_base_tex || has_diff_tex {
                let note = format!(
                    "material {idx} has a base/diffuse texture: color factor multiplies (tints) the texture, so dark texels cannot brighten past the texture"
                );
                entry.insert("tintNote".into(), json!(note));
            }
        }

        // 2. metallicFactor
        if let Some(m) = patch.metallic {
            check_unit(m, "--metallic")?;
            if has_sg && !has_pbr {
                return Err(Diagnostic::error("glb.materialModel","material","--metallic",
                    "Metallic requires metallic-roughness PBR",Some(json!({"material":idx,"metallic":m,"specularGlossiness":true})),
                    json!({"required":["pbrMetallicRoughness"]})).into());
            }
            let before = if has_pbr {
                read_unit_scalar(
                    &glb.json["materials"][idx]["pbrMetallicRoughness"],
                    "metallicFactor",
                    1.0,
                    &format!("/materials/{idx}/pbrMetallicRoughness"),
                )?
            } else {
                1.0
            };
            let changed = (before - m).abs() > NOOP_EPS;
            if changed {
                let pbr = glb.json["materials"][idx]
                    .as_object_mut()
                    .unwrap()
                    .entry("pbrMetallicRoughness")
                    .or_insert_with(|| Value::Object(Map::new()))
                    .as_object_mut()
                    .unwrap();
                pbr.insert("metallicFactor".into(), json!(m));
                mat_changed = true;
                pbr_preview_unshaded = true;
            }
            entry.insert("metallic".into(), json!({"before": before, "after": m, "changed": changed}));
            if has_mr_tex {
                entry.insert(
                    "metallicTintNote".into(),
                    json!(format!(
                        "material {idx} has a metallicRoughnessTexture: metallicFactor multiplies its blue channel, so zero/dark texels stay non-metallic"
                    )),
                );
            }
        }

        // 3. roughnessFactor
        if let Some(r) = patch.roughness {
            check_unit(r, "--roughness")?;
            if has_sg && !has_pbr {
                return Err(Diagnostic::error("glb.materialModel","material","--roughness",
                    "Roughness requires metallic-roughness PBR",Some(json!({"material":idx,"roughness":r,"specularGlossiness":true})),
                    json!({"required":["pbrMetallicRoughness"]})).into());
            }
            let before = if has_pbr {
                read_unit_scalar(
                    &glb.json["materials"][idx]["pbrMetallicRoughness"],
                    "roughnessFactor",
                    1.0,
                    &format!("/materials/{idx}/pbrMetallicRoughness"),
                )?
            } else {
                1.0
            };
            let changed = (before - r).abs() > NOOP_EPS;
            if changed {
                let pbr = glb.json["materials"][idx]
                    .as_object_mut()
                    .unwrap()
                    .entry("pbrMetallicRoughness")
                    .or_insert_with(|| Value::Object(Map::new()))
                    .as_object_mut()
                    .unwrap();
                pbr.insert("roughnessFactor".into(), json!(r));
                mat_changed = true;
                pbr_preview_unshaded = true;
            }
            entry.insert("roughness".into(), json!({"before": before, "after": r, "changed": changed}));
            if has_mr_tex {
                entry.insert(
                    "roughnessTintNote".into(),
                    json!(format!(
                        "material {idx} has a metallicRoughnessTexture: roughnessFactor multiplies its green channel, so zero/dark texels stay smooth"
                    )),
                );
            }
        }

        // 4. emissiveFactor (sRGB input -> linear glTF factor)
        if let Some(srgb) = patch.emissive_srgb {
            for &v in &srgb {
                check_unit(v, "--emissive")?;
            }
            let lin = srgb3_to_linear(srgb);
            let before = read_rgb_factor(&glb.json["materials"][idx], "emissiveFactor", [0.0; 3], &format!("/materials/{idx}"))?;
            let changed = !near3(before, lin);
            if changed {
                glb.json["materials"][idx]
                    .as_object_mut()
                    .unwrap()
                    .insert("emissiveFactor".into(), json!(lin));
                mat_changed = true;
                pbr_preview_unshaded = true;
            }
            entry.insert(
                "emissive".into(),
                json!({
                    "beforeSrgb": linear3_to_srgb(before),
                    "afterSrgb": srgb,
                    "beforeLinear": before,
                    "afterLinear": lin,
                    "changed": changed,
                }),
            );
            if has_emissive_tex {
                entry.insert(
                    "emissiveTintNote".into(),
                    json!(format!(
                        "material {idx} has an emissiveTexture: emissiveFactor multiplies the texture, so black texels stay unlit"
                    )),
                );
            }
        }

        if pbr_preview_unshaded {
            entry.insert(
                "previewNote".into(),
                json!("render --glb does not shade metallic, roughness or emissive yet; verify these changes in an external glTF viewer or with glb inspect"),
            );
        }

        entry.insert("changed".into(), json!(mat_changed));
        any_changed |= mat_changed;
        edit_reports.push(Value::Object(entry));
    }

    if edit_reports.iter().any(|e| e.get("previewNote").is_some()) {
        warnings.push(
            "render --glb does not shade metallic, roughness or emissive yet; verify these changes in an external glTF viewer or with glb inspect"
                .into(),
        );
    }

    let out = if any_changed {
        replace_json_chunk(&glb.json, after_json)?
    } else {
        bytes.to_vec()
    };

    Ok(EditReport {
        bytes: out,
        changed: any_changed,
        bytes_after_json_preserved: after_json.len(),
        edits: edit_reports,
        warnings,
        unreadable,
    })
}
