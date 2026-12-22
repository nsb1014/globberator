//! On-demand evidence. Never read by construction, skinning or motion.
use anyhow::{ensure, Context, Result};
use gb_core::{math::*, Recipe};
use gb_parts::library;
use gb_rig::Layout;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

pub mod native;

pub fn sockets(card: &Value) -> Vec<&str> {
    card["attach"]["socket_kinds"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .chain(card["motion"]["socket"]["kind"].as_str())
        .collect()
}

pub fn require_tip(card: &Value, class: &str) -> Result<()> {
    ensure!(
        card["attach"]["kind"] == "tip" && sockets(card).contains(&class),
        "socket.incompatible: {} requires a {class} tip",
        card["id"]
    );
    Ok(())
}

struct Sample {
    kind: &'static str,
    controls: Value,
}

fn samples(data: &Value, seed: u64) -> Vec<Sample> {
    let mut samples = vec![Sample {
        kind: "default",
        controls: json!({}),
    }];
    let mut state = seed;
    let mut combined = vec![json!({}); 4];
    for (key, range) in data["params"].as_object().into_iter().flatten() {
        let (lo, hi) = (range[0].as_f64().unwrap(), range[1].as_f64().unwrap());
        let discrete = data["discrete"]
            .as_array()
            .is_some_and(|a| a.iter().any(|d| d == key));
        if discrete {
            for i in lo.ceil() as i64..=hi.floor() as i64 {
                samples.push(Sample {
                    kind: "integerChoice",
                    controls: json!({(key):i}),
                });
            }
        } else {
            for value in [lo, hi] {
                samples.push(Sample {
                    kind: "boundary",
                    controls: json!({(key):value}),
                });
            }
        }
        for controls in &mut combined {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let value = lo + (hi - lo) * ((state >> 32) as f64 / u32::MAX as f64);
            controls[key] = json!(if discrete { value.round() } else { value });
        }
    }
    for variant in data["variants"].as_array().into_iter().flatten() {
        if variant["assign"]
            .as_object()
            .is_some_and(|assign| !assign.is_empty())
        {
            samples.push(Sample {
                kind: "variant",
                controls: variant["assign"].clone(),
            });
        }
    }
    samples.extend(combined.into_iter().map(|controls| Sample {
        kind: "combined",
        controls,
    }));
    samples
}

fn fixture(voxel: f64) -> Result<(Value, Value)> {
    let mut recipe = crate::ops::legacy_quadruped_fixture("catalog");
    let mount = recipe["limbs"][0]["mount"].clone();
    recipe.as_object_mut().unwrap().remove("scale");
    recipe["parts"] = json!([]);
    recipe["limbs"] = json!([]);
    recipe["clay"]["voxel"] = json!(voxel);
    Ok((recipe, mount))
}

fn core_fixture(id: &str, controls: &Value, voxel: f64) -> Value {
    json!({"format":"globberator3js.recipe","body":{"part":id,"params":controls},"clay":{"voxel":voxel}})
}

fn limb_fixture(id: &str, controls: &Value, voxel: f64) -> Result<Value> {
    let (mut recipe, mount) = fixture(voxel)?;
    recipe["limbs"] = json!([{"uid":"sample","generator":id,"mount":mount,"params":controls}]);
    Ok(recipe)
}

fn tip_placement(layout: &Layout, id: &str, class: &str) -> Result<Value> {
    ensure!(
        layout.limbs.len() == 2,
        "{id}: expected both sides on {class}"
    );
    let fit = layout.fits.iter().find(|fit| fit["part"] == id);
    let legacy = id == "paw_digitigrade";
    ensure!(
        legacy && class == "foot" || fit.is_some_and(|fit| fit["socketKind"] == class),
        "{id}: engine did not fit the requested {class} socket"
    );
    let mut sides = vec![];
    for (key, limb) in &layout.limbs {
        let (terminal, end) = (limb.bones.last().unwrap(), limb.joints.last().unwrap());
        let owner = if legacy {
            ensure!(
                ["heel", "toe"].iter().all(|&name| limb
                    .contacts
                    .iter()
                    .any(|(key, point)| key == name && point.iter().all(|x| x.is_finite()))),
                "{id}: missing procedural paw contacts on {key}"
            );
            terminal
        } else {
            let root = limb.tip_bone.as_ref().context("missing tip bone")?;
            ensure!(
                layout.bones.iter().any(|bone| &bone.name == root
                    && bone.parent.as_ref() == Some(terminal)
                    && len(sub(bone.position, *end)) < 1e-9),
                "{id}: tip root is not seated on {terminal}"
            );
            root
        };
        let tag = if legacy {
            format!("paw{}", limb.suffix)
        } else {
            "sample_tip".to_string()
        };
        let primitives = layout
            .primitives
            .iter()
            .filter(|p| {
                p.tag == tag
                    && !p.subtract
                    && p.bone_name().is_some_and(|name| {
                        name == owner
                            || name.starts_with("sample_tip_") && name.ends_with(&limb.suffix)
                    })
            })
            .count();
        let direct = layout
            .meshes
            .iter()
            .filter(|m| {
                !m.indices.is_empty()
                    && m.weights
                        .iter()
                        .flatten()
                        .any(|(bone, weight)| bone == owner && *weight > 0.)
            })
            .count();
        ensure!(
            primitives + direct > 0,
            "{id}: missing owned tip geometry on {key}"
        );
        sides.push(
            json!({"instance":key,"terminal":terminal,"tipOwner":owner,"end":end,
            "positivePrimitives":primitives,"directMeshes":direct,"contacts":limb.contacts.len()}),
        );
    }
    Ok(json!({"fit":fit,"sides":sides}))
}

fn reference_tip(id: &str, class: &str, controls: &Value) -> Result<Value> {
    let (mut recipe, mount) = fixture(0.018)?;
    let (role, segments) = match class {
        "foot" => (
            "foreleg",
            json!([[0.02, -0.22, -0.045], [0.01, -0.24, 0.04]]),
        ),
        "hand" => ("arm", json!([[0.17, -0.1, 0.05], [0.16, -0.03, 0.05]])),
        _ => anyhow::bail!("catalog.socket: missing reference host for {class}"),
    };
    recipe["limbs"] = json!([{"uid":"sample","mount":mount,"role":role,"mirror":true,
        "segments":segments,"radii":[0.062,0.044,0.034],"tip":{"part":id,"params":controls}}]);
    let layout = gb_rig::layout(&Recipe::from_value(recipe)?)?;
    let result = tip_placement(&layout, id, class)?;
    let end = layout.limbs[0].1.joints.last().unwrap();
    let opposite = layout.limbs[1].1.joints.last().unwrap();
    ensure!(
        len(sub([-end[0], end[1], end[2]], *opposite)) < 1e-9,
        "{id}: misplaced mirrored terminal"
    );
    Ok(result)
}

fn reference_slot(id: &str, kind: &str, card: &Value, controls: &Value) -> Result<Value> {
    let (recipe, host) = match kind {
        "core" => (core_fixture(id, controls, 0.018), "standalone core"),
        "limb" => (limb_fixture(id, controls, 0.018)?, "mirrored native limb"),
        "surface" => {
            let (mut recipe, mount) = fixture(0.018)?;
            let mut part = json!({"uid":"sample","part":id,"params":controls});
            let host = if card["attach"]["host"] == "limb" {
                part["onLimb"] = json!("proxy");
                recipe["limbs"] = json!([{"uid":"proxy","role":"arm","mount":mount,
                    "segments":[[0.32,-0.13,0.],[0.21,-0.13,0.07]],"radii":[0.08,0.075,0.075]}]);
                "proxy arm"
            } else {
                "proxy spine"
            };
            recipe["parts"] = json!([part]);
            (recipe, host)
        }
        _ => anyhow::bail!("unsupported slot {kind}: {id}"),
    };
    let layout = gb_rig::layout(&Recipe::from_value(recipe)?)?;
    let bones_valid = layout
        .bones
        .iter()
        .all(|bone| bone.position.iter().all(|n| n.is_finite()));
    ensure!(bones_valid, "catalog.skeleton: {id}");
    let checks = match kind {
        "core" => {
            ensure!(
                layout.spine.is_none()
                    && !layout.sockets.is_empty()
                    && !layout.primitives.is_empty(),
                "catalog.core: {id}"
            );
            for socket in &layout.sockets {
                ensure!(
                    layout.bones.iter().any(|bone| bone.name == socket.owner)
                        && socket.point.iter().all(|n| n.is_finite())
                        && (len(socket.normal) - 1.).abs() < 1e-9
                        && dot(socket.point, socket.normal) > 0.,
                    "catalog.coreSocket: {id} {}",
                    socket.name
                );
            }
            json!({"sockets": layout.sockets.iter().map(|s| json!({"name":s.name,
                "owner":s.owner,"point":s.point,"normal":s.normal})).collect::<Vec<_>>()})
        }
        "limb" => {
            ensure!(
                layout.limbs.len() == 2
                    && layout.limbs.iter().all(|(_, limb)| {
                        limb.bones.len() == limb.joints.len()
                            && limb.joints.len() > 1
                            && limb.joints.iter().flatten().all(|n| n.is_finite())
                            && limb.joints.windows(2).all(|j| len(sub(j[0], j[1])) > 0.)
                    }),
                "catalog.limb: {id}"
            );
            json!({"jointsPerSide": layout.limbs.iter().map(|(_, l)| l.joints.len()).collect::<Vec<_>>()})
        }
        _ => {
            ensure!(
                layout
                    .parts
                    .iter()
                    .any(|part| part.uid == "sample" && part.part == id)
                    && layout
                        .primitives
                        .iter()
                        .any(|prim| prim.tag == "sample" && !prim.subtract),
                "catalog.surface: {id}"
            );
            let fit = layout.fits.iter().find(|fit| fit["uid"] == "sample");
            json!({"fit":fit})
        }
    };
    Ok(
        json!({"fixture":host,"state":"verified","controls":controls,"bones":layout.bones.len(),"checks":checks}),
    )
}

fn native_terminal(id: &str, class: &str) -> Result<(Value, Value)> {
    let (tip, incompatible) = match class {
        "foot" => ("foot_hoof", "hand_pincer"),
        "hand" => ("hand_pincer", "foot_hoof"),
        _ => anyhow::bail!("catalog.socket: missing native terminal fixture for {class}"),
    };
    let mut recipe = limb_fixture(id, &json!({}), 0.018)?;
    recipe["limbs"][0]["tip"] = json!({"part":tip});
    let layout = gb_rig::layout(&Recipe::from_value(recipe.clone())?)?;
    let fit = tip_placement(&layout, tip, class)?;
    recipe["limbs"][0]["tip"] = json!({"part":incompatible});
    let error = gb_rig::layout(&Recipe::from_value(recipe)?)
        .err()
        .context("catalog.negative: incompatible tip accepted")?
        .to_string();
    ensure!(
        error.contains("socket.incompatible") && error.contains(id) && error.contains(incompatible),
        "catalog.negative: unexpected diagnostic for {id}/{incompatible}: {error}"
    );
    Ok((
        json!({"socket":class,"host":id,"tip":tip,"controls":{},"fit":fit,"state":"verified"}),
        json!({"socket":class,"host":id,"tip":incompatible,"code":"socket.incompatible","diagnostic":error}),
    ))
}

fn family_digest(lock: &BTreeMap<String, String>, id: &str) -> Result<String> {
    let root = library::root();
    let mut digest = Sha256::new();
    for file in [
        format!("parts/{id}.json"),
        format!("parts_geometry/{id}.json.gz"),
    ] {
        let hash = format!("{:x}", Sha256::digest(fs::read(root.join(&file))?));
        ensure!(lock.get(&file) == Some(&hash), "catalog.stale: {file}");
        digest.update(hash.as_bytes());
    }
    Ok(format!("{:x}", digest.finalize()))
}

/// A saved matrix is evidence for exactly one engine and family revision.
pub fn lookup(matrix: &Value, id: &str) -> Result<Value> {
    let missing = json!({"state":"untested"});
    if matrix["engine"] != env!("GB_ENGINE_DIGEST") || matrix["schema"] != 1 {
        return Ok(missing);
    }
    let Some(row) = matrix["rows"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["id"] == id))
    else {
        return Ok(missing);
    };
    let lock_bytes = fs::read(library::root().join("LOCK.json"))?;
    if matrix["libraryLockDigest"] != format!("{:x}", Sha256::digest(&lock_bytes)) {
        return Ok(missing);
    }
    let lock = serde_json::from_slice(&lock_bytes)?;
    let Ok(digest) = family_digest(&lock, id) else {
        return Ok(missing);
    };
    if row["familyDigest"] != digest {
        return Ok(missing);
    }
    Ok(row.clone())
}

pub fn audit(seed: u64) -> Result<Value> {
    let lock_bytes = fs::read(library::root().join("LOCK.json"))?;
    let lock: BTreeMap<String, String> = serde_json::from_slice(&lock_bytes)?;
    let mut rows = vec![];
    let mut negatives = vec![];
    let mut geometry_cases = 0;
    let mut counts = BTreeMap::new();
    let mut claimed_classes = BTreeSet::new();
    let mut tested_classes = BTreeSet::new();
    for file in lock
        .keys()
        .filter(|key| key.starts_with("parts/") && key.ends_with(".json"))
    {
        let id = &file[6..file.len() - 5];
        let digest = family_digest(&lock, id)?;
        let card = library::spec(id);
        let data = library::load(id)?;
        let kind = card["attach"]["kind"].as_str().context("missing slot")?;
        ensure!(
            card["id"] == id && data["id"] == id && data["attach"] == kind,
            "catalog.id: {id}"
        );
        *counts.entry(kind.to_string()).or_insert(0) += 1;
        let generator = crate::ops::catalog_generator(&card);
        ensure!(
            generator == "implemented",
            "catalog.unsupported: {id} ({kind})"
        );

        let samples = samples(&data, seed);
        let mut geometry = vec![];
        let mut placements = vec![];
        let mut slot_cases = vec![];
        let declared = sockets(&card);
        if kind == "tip" {
            ensure!(
                !declared.is_empty() && card["attach"]["socket_kinds"] == data["mount"]["kinds"],
                "catalog.socket: {id} card and geometry differ"
            );
            claimed_classes.extend(declared.iter().map(|s| s.to_string()));
        }
        for (case, sample) in samples.iter().enumerate() {
            let g = library::evaluate(&data, &sample.controls)?;
            ensure!(
                g.prims.iter().any(|p| !p.negative && !p.tris.is_empty())
                    && g.prims
                        .iter()
                        .all(|p| p.verts.iter().flatten().all(|v| v.is_finite())
                            && p.tris
                                .iter()
                                .flatten()
                                .all(|i| (*i as usize) < p.verts.len())),
                "catalog.geometry: {id} at {}",
                sample.controls
            );
            geometry.push(
                json!({"case":case,"kind":sample.kind,"controls":sample.controls,
                "variant":g.variant,"snapped":g.snapped}),
            );
            if kind == "tip" {
                for class in &declared {
                    require_tip(&card, class)?;
                    let fit = reference_tip(id, class, &sample.controls).with_context(|| {
                        format!("catalog.tip {id}/{class} at {}", sample.controls)
                    })?;
                    placements.push(json!({"case":case,"socket":class,"fixture":"mirrored chain",
                        "controls":sample.controls,"variant":g.variant,"fit":fit,"state":"verified"}));
                }
            } else if kind != "surface" || matches!(sample.kind, "default" | "combined") {
                let mut slot = reference_slot(id, kind, &card, &sample.controls)
                    .with_context(|| format!("catalog.slot {id} at {}", sample.controls))?;
                slot["case"] = json!(case);
                slot["variant"] = g.variant;
                slot_cases.push(slot);
            }
        }
        geometry_cases += samples.len();
        if kind == "limb" {
            for class in &declared {
                let (placement, negative) = native_terminal(id, class)?;
                placements.push(placement);
                negatives.push(negative);
                tested_classes.insert(class.to_string());
            }
        }
        let slot = slot_cases.first().cloned();
        let static_surface = kind == "surface"
            && card["construction"] == "rigid"
            && card["motion"].is_null()
            && card["capability"].is_null()
            && data["bones"].as_array().is_none_or(Vec::is_empty);
        let native_export = if matches!(kind, "core" | "limb") {
            Some(
                native::probe(id, kind, &json!({}))
                    .with_context(|| format!("catalog.export {id}"))?,
            )
        } else {
            None
        };
        let artifact_state = if native_export.is_some() {
            "verified"
        } else {
            "untested"
        };
        let articulation = if static_surface || id == "urchin_test" {
            "inapplicable"
        } else {
            artifact_state
        };
        let pending = if native_export.is_some() {
            vec![
                "behavioral tolerances and visual review",
                "boundary and topology exports",
            ]
        } else if static_surface {
            vec![
                "skin binding and export reimport",
                "visible fit on other hosts",
            ]
        } else {
            vec![
                "skin binding and export reimport",
                "action exercise and visual review",
            ]
        };
        rows.push(json!({"id":id,"kind":kind,"generator":generator,"familyDigest":digest,
            "declaredSockets":declared,"declaredFit":{"attach":card["attach"],"socket":card["motion"]["socket"],
                "role":card["motion"]["role"],"controls":card["controls"]},
            "geometry":{"state":"verified","samples":samples.iter().map(|s| &s.controls).collect::<Vec<_>>(),"cases":geometry},
            "slot":slot,"slotCases":slot_cases,"attachment":if kind=="core"{"inapplicable"}else{"verified"},
            "placements":placements,"binding":artifact_state,"articulation":articulation,
            "behavior":if static_surface{"inapplicable"}else{"untested"},"export":artifact_state,
            "nativeExport":native_export,"pending":pending}));
    }
    ensure!(
        counts
            == BTreeMap::from([
                ("surface".to_string(), 269),
                ("tip".to_string(), 40),
                ("limb".to_string(), 15),
                ("core".to_string(), 4)
            ]),
        "catalog.coverage: unexpected catalog counts {counts:?}"
    );
    ensure!(
        claimed_classes == tested_classes,
        "catalog.socket: missing negative class fixture"
    );
    Ok(
        json!({"schema":1,"engine":env!("GB_ENGINE_DIGEST"),"libraryLockDigest":format!("{:x}",Sha256::digest(lock_bytes)),
        "seed":seed,"families":rows.len(),"implemented":rows.len(),"counts":counts,
        "geometryCases":geometry_cases,"negativePairs":negatives,"rows":rows}),
    )
}

/// Restrict stage summaries to an exact sampled assignment. Geometry and
/// mounting are independent probes. A terminal layout is not a tip exchange.
pub fn scoped(row: &Value, controls: &Value, socket: Option<&str>) -> Value {
    let controls = crate::jsfmt::normalize(controls.clone());
    let matches = |p: &Value| crate::jsfmt::normalize(p["controls"].clone()) == controls;
    let Some(case) = row["geometry"]["cases"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|p| matches(p))
    else {
        return json!({"state":"untested","controls":controls});
    };
    let placements: Vec<_> = row["placements"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| {
            matches(p)
                && socket.is_none_or(|s| p["socket"] == s)
                && p["state"] == "verified"
                && (row["kind"] == "limb" || p["variant"] == case["variant"])
        })
        .collect();
    let layout = socket.is_none()
        && row["slotCases"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|p| matches(p) && p["variant"] == case["variant"] && p["state"] == "verified");
    let artifact = matches(&row["nativeExport"]);
    let status = |key: &str, tested: bool| {
        if tested || row[key] == "inapplicable" {
            row[key].clone()
        } else {
            json!("untested")
        }
    };
    json!({"controls":controls,"variant":case["variant"],"case":case["case"],"geometry":{"state":row["geometry"]["state"]},
        "attachment":status("attachment",layout || !placements.is_empty()),"placements":placements,
        "binding":status("binding",artifact),"articulation":status("articulation",artifact),
        "behavior":status("behavior",artifact),"export":status("export",artifact)})
}

#[test]
fn sampled_placement_does_not_certify_other_controls_sockets_or_exports() {
    let row = json!({"kind":"tip","geometry":{"state":"verified","cases":[{"case":1,"controls":{"size":3},"variant":{"digits":2}}]},
        "attachment":"verified","export":"verified","nativeExport":{"controls":{}},
        "placements":[{"socket":"foot","state":"verified","controls":{"size":3},"variant":{"digits":2}}]});
    let hit = scoped(&row, &json!({"size":3.0}), Some("foot"));
    assert_eq!(hit["attachment"], "verified");
    assert_eq!(hit["export"], "untested");
    assert_eq!(
        scoped(&row, &json!({"size":3}), Some("hand"))["attachment"],
        "untested"
    );
    assert_eq!(
        scoped(&row, &json!({"size":2.99}), Some("foot"))["state"],
        "untested"
    );
    assert_eq!(
        scoped(&json!({"state":"untested"}), &json!({}), None)["state"],
        "untested"
    );
}
