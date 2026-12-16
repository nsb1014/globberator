//! On-demand evidence. Never read by construction, skinning or motion.
use anyhow::{ensure, Result};
use gb_parts::library;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;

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

fn reference_tip(id: &str, class: &str) -> Result<()> {
    let mut recipe = crate::ops::new_recipe("probe", "quadruped")?;
    let mut limb = recipe["limbs"][0].clone();
    limb["role"] = json!(if class == "foot" { "foreleg" } else { "arm" });
    limb["tip"] = json!({"part":id});
    limb["mirror"] = json!(true);
    recipe["limbs"] = json!([limb]);
    let layout = gb_rig::layout(&gb_core::Recipe::from_value(recipe)?)?;
    ensure!(
        layout.limbs.len() == 2
            && layout
                .limbs
                .iter()
                .all(|(_, l)| l.joints.iter().flatten().all(|v| v.is_finite())),
        "{id}: paired reference failed"
    );
    Ok(())
}

fn samples(data: &Value, seed: u64) -> Vec<Value> {
    let mut samples = vec![json!({})];
    let mut state = seed;
    let mut combined = vec![json!({}); 4];
    for (k, r) in data["params"].as_object().into_iter().flatten() {
        let (lo, hi) = (r[0].as_f64().unwrap(), r[1].as_f64().unwrap());
        let discrete = data["discrete"]
            .as_array()
            .is_some_and(|a| a.iter().any(|d| d == k));
        if discrete {
            for i in lo.ceil() as i64..=hi.floor() as i64 {
                samples.push(json!({(k):i}));
            }
        } else {
            samples.extend([json!({(k):lo}), json!({(k):hi})]);
        }
        for c in &mut combined {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let x = lo + (hi - lo) * ((state >> 32) as f64 / u32::MAX as f64);
            c[k] = json!(if discrete { x.round() } else { x });
        }
    }
    for v in data["variants"].as_array().into_iter().flatten() {
        if v["assign"].is_object() {
            samples.push(v["assign"].clone());
        }
    }
    samples.extend(combined);
    samples
}

fn reference_slot(id: &str, card: &Value) -> Result<Value> {
    let kind = card["attach"]["kind"].as_str().unwrap_or_default();
    let mut r = crate::ops::new_recipe("slot", "quadruped")?;
    let mount = r["limbs"][0]["mount"].clone();
    r["parts"] = json!([]);
    r["limbs"] = json!([]);
    r["clay"]["voxel"] = json!(0.018);
    let fixture = match kind {
        "core" => {
            r = json!({"format":"globberator3js.recipe","body":{"part":id},"clay":{"voxel":0.018}});
            "standalone core"
        }
        "limb" => {
            r["limbs"] = json!([{"uid":"sample","generator":id,"mount":mount}]);
            "mirrored native limb"
        }
        "surface" => {
            let mut part = json!({"uid":"sample","part":id});
            let host = if card["attach"]["host"] == "limb" {
                part["onLimb"] = json!("proxy");
                r["limbs"] = json!([{"uid":"proxy","role":"arm","mount":mount,"segments":[[0.32,-0.13,0.],[0.21,-0.13,0.07]],"radii":[0.08,0.075,0.075]}]);
                "proxy arm"
            } else {
                "proxy spine"
            };
            r["parts"] = json!([part]);
            host
        }
        _ => anyhow::bail!("unsupported slot {kind}: {id}"),
    };
    let lay = gb_rig::layout(&gb_core::Recipe::from_value(r)?)?;
    ensure!(
        match kind {
            "core" => !lay.sockets.is_empty() && !lay.primitives.is_empty(),
            "limb" =>
                lay.limbs.len() == 2
                    && lay
                        .limbs
                        .iter()
                        .all(|(_, l)| l.bones.len() == l.joints.len() && l.joints.len() > 1),
            _ =>
                lay.parts.iter().any(|p| p.uid == "sample")
                    && lay
                        .primitives
                        .iter()
                        .any(|p| p.tag == "sample" && !p.subtract),
        },
        "catalog.slot {id}"
    );
    Ok(json!({"fixture":fixture,"state":"verified","controls":{},"bones":lay.bones.len()}))
}

/// A saved matrix is evidence for exactly one engine and family revision.
pub fn lookup(matrix: &Value, id: &str) -> Result<Value> {
    let missing = json!({"state":"untested"});
    if matrix["engine"] != env!("GB_ENGINE_DIGEST") || matrix["schema"] != 1 {
        return Ok(missing);
    }
    let Some(row) = matrix["rows"]
        .as_array()
        .and_then(|a| a.iter().find(|r| r["id"] == id))
    else {
        return Ok(missing);
    };
    let mut h = Sha256::new();
    for path in [
        format!("parts/{id}.json"),
        format!("parts_geometry/{id}.json.gz"),
    ] {
        h.update(
            format!(
                "{:x}",
                Sha256::digest(fs::read(library::root().join(path))?)
            )
            .as_bytes(),
        );
    }
    if row["familyDigest"] != format!("{:x}", h.finalize()) {
        return Ok(missing);
    }
    Ok(row.clone())
}

pub fn audit(seed: u64) -> Result<Value> {
    let root = library::root();
    let lock: BTreeMap<String, String> =
        serde_json::from_slice(&fs::read(root.join("LOCK.json"))?)?;
    let mut rows = vec![];
    let mut count = 0;
    let mut implemented = 0;
    for file in lock
        .keys()
        .filter(|k| k.starts_with("parts/") && k.ends_with(".json"))
    {
        let id = &file[6..file.len() - 5];
        let geometry = format!("parts_geometry/{id}.json.gz");
        let mut revision = Sha256::new();
        for path in [file, &geometry] {
            let hash = format!("{:x}", Sha256::digest(fs::read(root.join(path))?));
            ensure!(lock.get(path) == Some(&hash), "catalog.stale: {path}");
            revision.update(hash.as_bytes());
        }
        let card = library::spec(id);
        let data = library::load(id)?;
        ensure!(card["id"] == id && data["id"] == id, "catalog.id: {id}");
        let params = samples(&data, seed);
        for sample in &params {
            let g = library::evaluate(&data, sample)?;
            ensure!(
                g.prims.iter().any(|p| !p.negative && !p.tris.is_empty())
                    && g.prims
                        .iter()
                        .all(|p| p.verts.iter().flatten().all(|v| v.is_finite())
                            && p.tris
                                .iter()
                                .flatten()
                                .all(|i| (*i as usize) < p.verts.len())),
                "catalog.geometry: {id} at {sample}"
            );
        }
        count += params.len();
        let kind = &card["attach"]["kind"];
        let mut placements = vec![];
        let generator = crate::ops::catalog_generator(&card);
        if generator == "implemented" {
            implemented += 1;
        }
        let slot = if kind == "tip" {
            Value::Null
        } else {
            reference_slot(id, &card)?
        };
        if kind == "limb" {
            for control in &params {
                let v = gb_parts::native::resolve(&json!({"generator":id,"params":control}))?;
                ensure!(
                    gb_core::json::arr(&v, "segments")
                        .iter()
                        .all(|p| gb_core::json::v3(p).is_some_and(|x| gb_core::math::len(x) > 0.)),
                    "catalog.station {id}"
                );
            }
        }
        if kind == "tip" {
            for class in sockets(&card) {
                require_tip(&card, class)?;
                reference_tip(id, class)?;
                placements.push(json!({"socket":class,"fixture":"mirrored chain","controls":{},"state":"verified"}));
            }
        }
        rows.push(json!({"id":id,"kind":kind,"generator":generator,"familyDigest":format!("{:x}",revision.finalize()),
            "declaredSockets":sockets(&card),"geometry":{"state":"verified","samples":params},
            "slot":slot,"attachment":if kind=="core"{"inapplicable"}else{"verified"},"placements":placements,
            "binding":"untested","articulation":"untested","behavior":"untested","export":"untested"}));
    }
    ensure!(
        rows.len() == 328 && implemented == rows.len(),
        "catalog.coverage: expected 328 families, found {}",
        rows.len()
    );
    let mut negatives = vec![];
    for (id, class) in [("foot_hoof", "hand"), ("hand_pincer", "foot")] {
        let result = require_tip(&library::spec(id), class);
        ensure!(
            result.is_err(),
            "catalog.negative: {id} accepted on {class}"
        );
        negatives.push(json!({"tip":id,"socket":class,"code":"socket.incompatible"}));
    }
    Ok(
        json!({"schema":1,"engine":env!("GB_ENGINE_DIGEST"),"seed":seed,"families":rows.len(),
        "implemented":implemented,"geometryCases":count,"negativePairs":negatives,"rows":rows}),
    )
}
