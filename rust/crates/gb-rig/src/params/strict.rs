//! Nested block validation for `body`, `body.params`, `motion`, `skin`,
//! `anatomy`, `expectations`, `rig`, and numeric catalog control values.
//! Version 2 refuses unknown keys and non-numeric catalog controls; version 1
//! reports unknown keys as `recipe.ignoredField` warnings at the same JSON
//! Pointers. Dynamic map keys (clip names, bones, limb IDs, track names) stay
//! open. Existing typed readers continue to check variant-specific schemas
//! (ops, finWave, paint, anatomy metrics, diffusion, deformation rules).
use super::{catalog, pointer};
use anyhow::Result;
use gb_core::{diagnostic::Diagnostic, json};
use serde_json::Value;

struct NestedUnknown {
    id: String,
    path: String,
    owner: String,
    key: String,
    known: Vec<String>,
}

impl NestedUnknown {
    fn diagnostic(&self, error: bool) -> Diagnostic {
        let msg = format!("{} has no field {:?}", self.owner, self.key);
        let fix = format!("Use one of: {}", self.known.join(", "));
        if error {
            Diagnostic::error("recipe.unknownField", &self.id, self.path.clone(), msg, fix)
        } else {
            Diagnostic::warning("recipe.ignoredField", self.id.clone(), self.path.clone(), msg, fix)
        }
    }
}

fn collect_fields(out: &mut Vec<NestedUnknown>, v: &Value, path: &str, keys: &[&str]) {
    for key in v.as_object().into_iter().flat_map(|o| o.keys()) {
        if !keys.contains(&key.as_str()) {
            out.push(NestedUnknown {
                id: path.into(),
                path: format!("{path}/{}", pointer(key)),
                owner: path.into(),
                key: key.clone(),
                known: keys.iter().map(|s| (*s).to_owned()).collect(),
            });
        }
    }
}

fn collect_style(out: &mut Vec<NestedUnknown>, v: &Value, path: &str) {
    collect_fields(
        out,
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
    );
    collect_fields(out, &v["duty"], &format!("{path}/duty"), &["walk", "run"]);
    for (name, phase) in v["offsets"].as_object().into_iter().flatten() {
        collect_fields(
            out,
            phase,
            &format!("{path}/offsets/{}", pointer(name)),
            &["walk", "run"],
        );
    }
}

fn collect_motion(out: &mut Vec<NestedUnknown>, v: &Value) {
    collect_fields(
        out,
        v,
        "/motion",
        &[
            "fps",
            "include",
            "clips",
            "style",
            "locomotion",
            "bell",
            "gait",
            "massCenter",
            "walkSpeed",
            "wholeBody",
            "trunkFlexibility",
            "dynamics",
        ],
    );
    collect_style(out, &v["style"], "/motion/style");
    collect_fields(out, &v["dynamics"], "/motion/dynamics", &["tail", "appendage"]);
    for k in ["tail", "appendage"] {
        collect_fields(
            out,
            &v["dynamics"][k],
            &format!("/motion/dynamics/{k}"),
            &["freq", "damping", "inertia", "drag", "stiffen", "maxDeg", "gravity"],
        );
    }
    for (name, clip) in v["clips"].as_object().into_iter().flatten() {
        let p = format!("/motion/clips/{}", pointer(name));
        // Union of the legacy quadruped and authored clip controls.
        collect_fields(
            out,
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
        );
        collect_style(out, &clip["style"], &format!("{p}/style"));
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
            collect_fields(out, &clip[k], &format!("{p}/{k}"), keys);
        }
        for k in ["foreleg", "hindleg"] {
            collect_fields(
                out,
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
            );
        }
    }
}

fn collect_unknown(r: &Value) -> Vec<NestedUnknown> {
    let mut out = vec![];
    let body = &r["body"];
    collect_fields(&mut out, body, "/body", &["part", "params"]);
    let params = &body["params"];
    match body["part"].as_str() {
        Some("spine_body") => collect_fields(&mut out, params, "/body/params", &["samples", "caps", "blend"]),
        Some("profile_body") => collect_fields(&mut out, params, "/body/params", &["samples", "profile", "blend"]),
        Some(id) => {
            if let Some(keys) = catalog(id) {
                let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
                collect_fields(&mut out, params, "/body/params", &refs);
            }
        }
        None => {}
    }
    collect_fields(&mut out, &r["rig"], "/rig", &["spine", "pivots", "exportMetadata"]);
    for (i, row) in json::arr(&r["rig"], "spine").iter().enumerate() {
        collect_fields(&mut out, row, &format!("/rig/spine/{i}"), &["station", "name"]);
    }
    collect_fields(&mut out, &r["skin"], "/skin", &["paint", "diffusion", "transfer"]);
    collect_fields(&mut out, &r["anatomy"], "/anatomy", &["checks"]);
    collect_fields(&mut out, &r["expectations"], "/expectations", &["clips", "views", "deformations"]);
    for (i, rule) in json::arr(&r["expectations"], "deformations").iter().enumerate() {
        let path = format!("/expectations/deformations/{i}");
        collect_fields(&mut out, rule, &path, &["clip", "bone", "region", "kind", "limit"]);
        collect_fields(&mut out, &rule["region"], &format!("{path}/region"), &["center", "radius"]);
    }
    collect_fields(&mut out, &r["skin"]["diffusion"], "/skin/diffusion", &["iterations", "strength", "anchor", "regions"]);
    for (i, region) in json::arr(&r["skin"]["diffusion"], "regions").iter().enumerate() {
        collect_fields(&mut out, region, &format!("/skin/diffusion/regions/{i}"), &["bone", "strength", "anchor"]);
    }
    collect_motion(&mut out, &r["motion"]);
    out
}

fn check_controls(params: &Value, id: &str, path: &str) -> Result<()> {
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

pub(super) fn refuse(r: &Value) -> Result<()> {
    if let Some(u) = collect_unknown(r).into_iter().next() {
        return Err(u.diagnostic(true).into());
    }
    if let Some(id) = r["body"]["part"].as_str().filter(|id| !matches!(*id, "spine_body" | "profile_body")) {
        check_controls(&r["body"]["params"], id, "/body/params")?;
    }
    for (i, part) in json::arr(r, "parts").iter().enumerate() {
        if let Some(id) = json::s(part, "part") {
            if !matches!(id, "blob" | "prims" | "volume" | "membrane") {
                check_controls(&part["params"], id, &format!("/parts/{i}/params"))?;
            }
        }
    }
    for (i, l) in json::arr(r, "limbs").iter().enumerate() {
        if let Some(id) = json::s(l, "generator").filter(|id| gb_parts::LIMB_IDS.contains(id)) {
            check_controls(&l["params"], id, &format!("/limbs/{i}/params"))?;
        }
        if let Some(id) = json::s(&l["tip"], "part").filter(|id| gb_parts::library::exists(id)) {
            check_controls(&l["tip"]["params"], id, &format!("/limbs/{i}/tip/params"))?;
        }
    }
    Ok(())
}

pub(super) fn warnings(r: &Value) -> Vec<Diagnostic> {
    collect_unknown(r).into_iter().map(|u| u.diagnostic(false)).collect()
}
