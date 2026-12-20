//! Spine frames for inspection: station frames by ID and arc fraction, even
//! samples along the trunk, and spine mounts with their normals, all from the
//! same evaluator the layout uses. Positions are recipe coordinates before
//! grounding. `rig inspect` draws them; `describe RECIPE` lists them.
use anyhow::Result;
use gb_core::{json as j, math::*, Recipe, Spine};
use serde_json::{json, Value};

const SAMPLES: usize = 20;

fn r6(v: V3) -> [f64; 3] { v.map(|x| round_dp(x, 6)) }

fn frame_json(f: &gb_core::Frame) -> Value {
    let section = match &f.section {
        Some(s) => json!({"left": round_dp(s.left, 6), "right": round_dp(s.right, 6), "dorsal": round_dp(s.dorsal, 6),
            "ventral": round_dp(s.ventral, 6), "exponent": round_dp(s.exponent, 6), "roll": round_dp(s.roll, 6)}),
        None => json!({"left": round_dp(f.w, 6), "right": round_dp(f.w, 6), "dorsal": round_dp(f.h, 6),
            "ventral": round_dp(f.h, 6), "exponent": 2.0, "roll": 0.0}),
    };
    json!({"center": r6(f.center), "tangent": r6(f.tangent), "lateral": r6(f.lateral), "up": r6(f.up), "section": section})
}

/// The frame at arc fraction `u`, by the same bind the layout would use.
pub fn frame_at_u(spine: &Spine, u: f64) -> Result<gb_core::Frame> {
    match spine.frame_at_arc(clamp(u, 0.0, 1.0) * spine.length()) {
        Some(f) => Ok(f),
        None => spine.frame_at(&spine.bind_for_u(u)),
    }
}

/// A point on the section boundary at `theta` degrees, `side` mirroring the lateral.
pub fn boundary(f: &gb_core::Frame, theta: f64, side: f64) -> V3 {
    let (lat, up) = match &f.section {
        Some(s) => gb_core::curve::section_point(s, theta, 1.0, side),
        None => { let (sn, cs) = theta.to_radians().sin_cos(); (cs * side * f.w, sn * f.h) }
    };
    add(f.center, add(scale(f.lateral, lat), scale(f.up, up)))
}

/// Outward surface normal of the section at `theta` on `side`.
pub fn normal(f: &gb_core::Frame, theta: f64, side: f64) -> V3 {
    let (w, h) = f.radii(theta, side);
    let (sn, cs) = theta.to_radians().sin_cos();
    norm(add(scale(f.lateral, cs * side / w.max(1e-9)), scale(f.up, sn / h.max(1e-9))))
}

pub fn frames(recipe: &Recipe, spine: &Spine) -> Result<Value> {
    let l = spine.length().max(1e-12);
    let mut stations = vec![];
    for (i, s) in spine.stations.iter().enumerate() {
        let f = match spine.frame_at_arc(spine.arc[i]) { Some(f) => f, None => spine.frame_at(&json!([s.id, s.id, 0.0]))? };
        let mut v = frame_json(&f);
        v["id"] = json!(s.id);
        v["u"] = json!(round_dp(spine.arc[i] / l, 6));
        v["arc"] = json!(round_dp(spine.arc[i], 6));
        stations.push(v);
    }
    let mut samples = vec![];
    let mut centres = vec![];
    for k in 0..=SAMPLES {
        let u = k as f64 / SAMPLES as f64;
        let f = frame_at_u(spine, u)?;
        centres.push(f.center);
        let mut v = frame_json(&f);
        v["u"] = json!(round_dp(u, 6));
        let b = spine.bind_for_u(u);
        v["between"] = json!([b[0], b[1]]);
        samples.push(v);
    }
    let mut mounts = vec![];
    let mut push = |kind: &str, item: &Value| -> Result<()> {
        let Some(mount) = item.get("mount").filter(|m| m.get("bind").is_some()) else { return Ok(()) };
        // The layout's pairing rules: limbs pair unless mirror is false;
        // procedural parts only when mirror is true; library parts off the
        // midline unless mirror is false.
        let procedural = matches!(j::s(item, "part"), Some("prims" | "blob" | "profile_head" | "drop_ear"));
        let off_midline = j::f(mount, "theta", 0.0).to_radians().cos().abs() >= 1e-3;
        let mirrored = match kind {
            "limb" => item.get("mirror") != Some(&Value::Bool(false)),
            _ if procedural => item.get("mirror") == Some(&Value::Bool(true)),
            _ => item.get("mirror").and_then(Value::as_bool).unwrap_or(off_midline),
        };
        let sides: &[(f64, &str)] = if mirrored { &[(1.0, "L"), (-1.0, "R")] } else { &[(1.0, "")] };
        let theta = j::f(mount, "theta", 0.0);
        for &(side, name) in sides {
            let mp = spine.mount_point(mount, side)?;
            mounts.push(json!({"uid": item["uid"], "kind": kind, "side": name, "bind": mount["bind"],
                "u": round_dp(spine.bind_arc(&mount["bind"])? / l, 6), "theta": theta, "depth": j::f(mount, "depth", 0.0),
                "point": r6(mp.point), "normal": r6(normal(&mp.frame, theta, side)),
                "frame": if spine.is_curved() { mount.get("frame").cloned().unwrap_or(json!("local")) } else { json!("world") }}));
        }
        Ok(())
    };
    for limb in recipe.limbs() { push("limb", limb)?; }
    for part in recipe.parts().iter().filter(|p| p.get("on").is_none() && p.get("onLimb").is_none()) { push("part", part)?; }
    let curve_length: f64 = centres.windows(2).map(|w| len(sub(w[1], w[0]))).sum();
    let span = |k: usize| centres.iter().map(|c| c[k]).fold(f64::NEG_INFINITY, f64::max) - centres.iter().map(|c| c[k]).fold(f64::INFINITY, f64::min);
    Ok(json!({
        "evaluator": if spine.is_curved() { "version 2: PCHIP curve, transported lateral, roll about the tangent" } else { "version 1: midline, lateral +X" },
        "axialLength": round_dp(spine.length(), 6),
        "sampledLength": round_dp(curve_length, 6),
        "forwardSpan": round_dp(span(2), 6), "lateralSpan": round_dp(span(0), 6), "verticalSpan": round_dp(span(1), 6),
        "lengths": "axialLength is the chord length through the stations that u and bind fractions use; sampledLength follows the evaluated centreline; forwardSpan is its projected extent along Z",
        "stations": stations, "samples": samples, "mounts": mounts,
    }))
}
