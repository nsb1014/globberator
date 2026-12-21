//! Apply only to v2. Leave map keys (clip names, bones and limb IDs) open.
//! Existing typed readers still check operation variants, finWave, paint,
//! anatomy metrics, diffusion and deformation rules.
use super::{catalog, pointer};
use anyhow::Result;
use gb_core::{diagnostic::Diagnostic, json};
use serde_json::Value;

fn fields(v: &Value, path: &str, keys: &[&str]) -> Result<()> {
    for key in v.as_object().into_iter().flat_map(|o| o.keys()) {
        if !keys.contains(&key.as_str()) {
            return Err(Diagnostic::error(
                "recipe.unknownField",
                path,
                format!("{path}/{}", pointer(key)),
                format!("{path} has no field {key:?}"),
                format!("Use one of: {}", keys.join(", ")),
            )
            .into());
        }
    }
    Ok(())
}

fn style(v: &Value, path: &str) -> Result<()> {
    fields(
        v,
        path,
        &[
            "stride",
            "lift",
            "frequency",
            "bob",
            "settle",
            "footRoll",
            "wholeBody",
            "speed",
            "duty",
            "offsets",
        ],
    )?;
    fields(&v["duty"], &format!("{path}/duty"), &["walk", "run"])?;
    for (name, phase) in v["offsets"].as_object().into_iter().flatten() {
        fields(
            phase,
            &format!("{path}/offsets/{}", pointer(name)),
            &["walk", "run"],
        )?;
    }
    Ok(())
}

fn motion(v: &Value) -> Result<()> {
    fields(
        v,
        "/motion",
        &[
            "fps",
            "include",
            "clips",
            "style",
            "locomotion",
            "gait",
            "massCenter",
            "walkSpeed",
            "wholeBody",
            "trunkFlexibility",
            "dynamics",
        ],
    )?;
    style(&v["style"], "/motion/style")?;
    fields(&v["dynamics"], "/motion/dynamics", &["tail", "appendage"])?;
    for k in ["tail", "appendage"] {
        fields(
            &v["dynamics"][k],
            &format!("/motion/dynamics/{k}"),
            &[
                "freq", "damping", "inertia", "drag", "stiffen", "maxDeg", "gravity",
            ],
        )?;
    }
    for (name, clip) in v["clips"].as_object().into_iter().flatten() {
        let p = format!("/motion/clips/{}", pointer(name));
        // Union of the legacy quadruped and authored clip controls.
        fields(
            clip,
            &p,
            &[
                "base",
                "overlay",
                "tracks",
                "from",
                "loop",
                "length",
                "style",
                "finWave",
                "ops",
                "gait",
                "type",
                "tail",
                "period",
                "stride",
                "duty",
                "lift",
                "drop",
                "legs",
                "offsets",
                "bob",
                "roll",
                "yaw",
                "headNod",
                "pitch",
                "flex",
                "duration",
                "dips",
                "lower",
                "trunkPitch",
                "chestPitch",
                "headPitch",
                "sniffAmp",
                "sniffRate",
                "noseHeight",
                "maxNeck",
                "breath",
                "sway",
                "look",
            ],
        )?;
        style(&clip["style"], &format!("{p}/style"))?;
        for (k, keys) in [
            ("legs", &["foreleg", "hindleg"][..]),
            ("pitch", &["phase", "amp"]),
            ("flex", &["phase", "amp"]),
            ("bob", &["amp", "phase", "harmonic"]),
            ("headNod", &["amp", "phase", "harmonic", "bias"]),
            ("breath", &["period", "lift", "pitch"]),
            ("look", &["yaw", "pitch"]),
            ("tail", &["wag", "rate", "lift", "harmonic"]),
        ] {
            fields(&clip[k], &format!("{p}/{k}"), keys)?;
        }
        for k in ["foreleg", "hindleg"] {
            fields(
                &clip["legs"][k],
                &format!("{p}/legs/{k}"),
                &[
                    "girdleCycle",
                    "bendLimits",
                    "pasternEnd",
                    "pasternCycle",
                    "pasternFollow",
                    "pasternBias",
                    "lift",
                    "foldEnd",
                    "pastern",
                    "curl",
                    "reach",
                    "reachStart",
                    "reachPastern",
                    "center",
                ],
            )?;
        }
    }
    Ok(())
}

fn controls(params: &Value, id: &str, path: &str) -> Result<()> {
    let Some(keys) = catalog(id) else {
        return Ok(());
    };
    for (k, v) in params.as_object().into_iter().flatten() {
        if (keys.contains(k) || super::LIBRARY_EXTRA.contains(&k.as_str())) && !v.is_number() {
            return Err(Diagnostic::error(
                "recipe.invalidControl",
                id,
                format!("{path}/{}", pointer(k)),
                format!("{id}.{k} requires a number"),
                "Use a numeric value from the catalog card",
            )
            .into());
        }
    }
    Ok(())
}

pub(super) fn validate(r: &Value) -> Result<()> {
    let body = &r["body"];
    let params = &body["params"];
    match body["part"].as_str() {
        Some("spine_body") => fields(params, "/body/params", &["samples", "caps", "blend"])?,
        Some("profile_body") => fields(params, "/body/params", &["samples", "profile", "blend"])?,
        Some(id) => {
            if let Some(keys) = catalog(id) {
                fields(
                    params,
                    "/body/params",
                    &keys.iter().map(String::as_str).collect::<Vec<_>>(),
                )?;
                controls(params, id, "/body/params")?;
            }
        }
        None => {}
    }
    fields(&r["rig"], "/rig", &["spine", "pivots", "exportMetadata"])?;
    for (i, row) in json::arr(&r["rig"], "spine").iter().enumerate() {
        fields(row, &format!("/rig/spine/{i}"), &["station", "name"])?;
    }
    fields(&r["skin"], "/skin", &["paint", "diffusion", "transfer"])?;
    fields(&r["anatomy"], "/anatomy", &["checks"])?;
    fields(
        &r["expectations"],
        "/expectations",
        &["clips", "views", "deformations"],
    )?;
    for (i, rule) in json::arr(&r["expectations"], "deformations")
        .iter()
        .enumerate()
    {
        let path = format!("/expectations/deformations/{i}");
        fields(rule, &path, &["clip", "bone", "region", "kind", "limit"])?;
        fields(
            &rule["region"],
            &format!("{path}/region"),
            &["center", "radius"],
        )?;
    }
    fields(
        &r["skin"]["diffusion"],
        "/skin/diffusion",
        &["iterations", "strength", "anchor", "regions"],
    )?;
    for (i, region) in json::arr(&r["skin"]["diffusion"], "regions")
        .iter()
        .enumerate()
    {
        fields(
            region,
            &format!("/skin/diffusion/regions/{i}"),
            &["bone", "strength", "anchor"],
        )?;
    }
    motion(&r["motion"])?;
    for (i, part) in json::arr(r, "parts").iter().enumerate() {
        if let Some(id) = json::s(part, "part") {
            if !matches!(id, "blob" | "prims" | "volume" | "membrane") {
                controls(&part["params"], id, &format!("/parts/{i}/params"))?;
            }
        }
    }
    for (i, l) in json::arr(r, "limbs").iter().enumerate() {
        if let Some(id) = json::s(l, "generator").filter(|id| gb_parts::LIMB_IDS.contains(id)) {
            controls(&l["params"], id, &format!("/limbs/{i}/params"))?;
        }
        if let Some(id) = json::s(&l["tip"], "part").filter(|id| gb_parts::library::exists(id)) {
            controls(&l["tip"]["params"], id, &format!("/limbs/{i}/tip/params"))?;
        }
    }
    Ok(())
}
