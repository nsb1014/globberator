//! Nested block validation for `clay`, `scale`, `sockets`, `body`, `body.params`, `motion`, `skin`,
//! `anatomy`, `expectations` and `rig`. Unknown keys are refused. Dynamic map keys (clip names, bones, limb IDs, track names) stay
//! open. Existing typed readers continue to check variant-specific schemas
//! (ops, finWave, paint, anatomy metrics, diffusion, deformation rules).
use super::pointer;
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
    fn diagnostic(&self) -> Diagnostic {
        Diagnostic::error("recipe.unknownField", &self.id, self.path.clone(), format!("{} has no field {:?}", self.owner, self.key),
            format!("Use one of: {}", self.known.join(", ")))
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

/// What a hanging chain takes, wherever it is written.
const DYNAMICS: [&str; 7] = ["freq", "damping", "inertia", "drag", "stiffen", "maxDeg", "gravity"];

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
            "drivers",
            "bell",
            "gait",
            "massCenter",
            "walkSpeed",
            "wholeBody",
            "trunkFlexibility",
            "touches",
            "corrections",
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
            &DYNAMICS,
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
                "drift",
                "tracks",
                "from",
                "rootMotion",
                "loop",
                "length",
                "style",
                "finWave",
                "ground",
                "ops",
                "copy",
                "mirror",
                "speed",
                "timing",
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
    collect_fields(&mut out, &r["clay"], "/clay", &["voxel", "smoothing", "weightFalloff", "detail"]);
    collect_fields(&mut out, &r["scale"], "/scale", &["measure", "meters", "metersPerUnit"]);
    for (i, row) in json::arr(r, "sockets").iter().enumerate() {
        collect_fields(&mut out, row, &format!("/sockets/{i}"), &["name", "bone", "at"]);
    }
    let body = &r["body"];
    collect_fields(&mut out, body, "/body", &["part", "params"]);
    let params = &body["params"];
    match body["part"].as_str() {
        Some("spine_body") => collect_fields(&mut out, params, "/body/params", &["samples", "caps", "blend"]),
        Some("profile_body") => collect_fields(&mut out, params, "/body/params", &["samples", "profile", "blend"]),
        Some("radial_body") => collect_fields(&mut out, params, "/body/params", &["arms", "armName", "rigid", "shapes", "blend", "tone", "offset", "pitch", "yaw", "roll"]),
        Some(_) => {}
        None => {}
    }
    collect_fields(&mut out, &r["rig"], "/rig", &["spine", "pivots", "links", "glides", "constraints", "exportMetadata"]);
    for (i, row) in json::arr(&r["rig"], "spine").iter().enumerate() {
        collect_fields(&mut out, row, &format!("/rig/spine/{i}"), &["station", "name"]);
    }
    collect_fields(&mut out, &r["skin"], "/skin", &["paint", "diffusion", "transfer", "rings"]);
    collect_fields(&mut out, &r["anatomy"], "/anatomy", &["checks"]);
    collect_fields(&mut out, &r["physics"], "/physics", &["density", "parts"]);
    for (i, row) in json::arr(&r["physics"], "parts").iter().enumerate() {
        collect_fields(&mut out, row, &format!("/physics/parts/{i}"), &["on", "density", "mass"]);
    }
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
    for (i, limb) in json::arr(r, "limbs").iter().enumerate() {
        collect_fields(&mut out, &limb["dynamics"], &format!("/limbs/{i}/dynamics"), &DYNAMICS);
    }
    for (i, part) in json::arr(r, "parts").iter().enumerate() {
        collect_fields(&mut out, &part["params"]["dynamics"], &format!("/parts/{i}/params/dynamics"), &DYNAMICS);
    }
    out
}

pub(super) fn refuse(r: &Value) -> Result<()> {
    if let Some(u) = collect_unknown(r).into_iter().next() {
        return Err(u.diagnostic().into());
    }
    Ok(())
}
