//! Joint stations for catalog limbs. Keep the analytic skeleton in the same
//! +X, +Y up, +Z forward frame as the evaluated sculpt.
use crate::{library, limb::LimbOut};
use anyhow::{ensure, Context, Result};
use gb_core::{json as j, math::*};
use serde_json::{json, Value};
use std::sync::Arc;

pub fn resolve(l: &Value) -> Result<Value> {
    let id = j::s(l, "generator").unwrap_or("chain");
    if id == "chain" {
        return Ok(l.clone());
    }
    ensure!(crate::LIMB_IDS.contains(&id), "unknown limb generator {id}");
    let card = library::spec(id);
    let data = library::load(id)?;
    let params = j::obj(l, "params");
    let mut v = l.clone();
    let mut controls = serde_json::Map::new();
    for (key, r) in data["params"]
        .as_object()
        .context("missing limb controls")?
    {
        let value = params
            .get(key)
            .unwrap_or(&r[2])
            .as_f64()
            .context("numeric limb control required")?;
        ensure!(
            value >= r[0].as_f64().unwrap() && value <= r[1].as_f64().unwrap(),
            "{id}.{key} outside catalog range"
        );
        if data["discrete"]
            .as_array()
            .is_some_and(|a| a.iter().any(|x| x == key))
        {
            ensure!(value.fract() == 0., "{id}.{key} needs an integer");
        }
        controls.insert(key.clone(), json!(value));
    }
    let f = |key: &str| controls[key].as_f64().unwrap();
    let size = f("size") * j::f(l, "scale", 1.);
    ensure!(size.is_finite() && size > 0., "invalid limb scale");
    v["scale"] = json!(size);
    v["family"] = json!(id);
    v["radii"] = card["chain"]["radii"].clone();
    v["segments"] = card["chain"]["segments"].clone();
    // Joint formulas follow globberator/parts/research_legs.py.
    match id {
        "leg_digitigrade" => {
            let a = (44. - 30. * f("hock_lift")).to_radians();
            v["segments"] = json!([
                [
                    0.012,
                    -0.36 * 16f64.to_radians().cos(),
                    0.36 * 16f64.to_radians().sin()
                ],
                [
                    0.012,
                    -0.34 * 21f64.to_radians().cos(),
                    -0.34 * 21f64.to_radians().sin()
                ],
                [0.006, -0.21 * a.cos(), 0.21 * a.sin()]
            ]);
        }
        _ => {}
    }
    let n = v["segments"].as_array().context("missing chain")?.len();
    ensure!(
        n > 0 && v["radii"].as_array().is_some_and(|r| r.len() == n + 1),
        "invalid {id} chain"
    );
    if let Some(names) = v.get("joints") {
        ensure!(
            names
                .as_array()
                .is_some_and(|a| a.len() == n && a.iter().all(Value::is_string)),
            "{id} expects {n} joint names"
        );
    }
    if v.get("role").is_none() {
        v["role"] = card["motion"]["role"].clone();
    }
    let socket = &card["motion"]["socket"];
    if v.get("tip").is_none() {
        if let Some(tip) = socket["default_tip"].as_str() {
            v["tip"] = json!({"part":tip});
        }
    }
    if !v["tip"].is_null() {
        let tip = v["tip"]["part"].as_str().context("tip needs a part")?;
        let class = socket["kind"]
            .as_str()
            .context("limb has no terminal socket")?;
        ensure!(
            card["attach"]["compatible_tips"]
                .as_array()
                .is_some_and(|a| a.iter().any(|x| x == tip)),
            "socket.incompatible: {id} cannot seat {tip}"
        );
        if class == "foot" && tip != "paw_digitigrade" && v["tip"].get("contactMode").is_none() {
            v["tip"]["contactMode"] = json!("tipMesh");
        }
    }
    ensure!(
        l.get("shapes").is_none(),
        "native sculpt cannot also specify shapes"
    );
    Ok(v)
}

pub fn sculpt(l: &Value, lo: &mut LimbOut, side: f64, suffix: &str, cell: f64) -> Result<()> {
    let id = l["generator"].as_str().context("missing generator")?;
    let data = library::load(id)?;
    let ev = library::evaluate(&data, &j::obj(l, "params"))?;
    let size = j::f(l, "scale", 1.);
    let origin = lo.joints[0];
    let names: Vec<_> = lo
        .out
        .bones
        .iter()
        .skip(usize::from(lo.girdle.is_some()))
        .map(|b| b.name.clone())
        .collect();
    let points = lo.joints.clone();
    let weights = Arc::new(move |p: V3| {
        let mut nearest = (f64::INFINITY, 0, 0.);
        for (i, pair) in points.windows(2).enumerate() {
            let axis = sub(pair[1], pair[0]);
            let t = clamp(
                dot(sub(p, pair[0]), axis) / dot(axis, axis).max(1e-12),
                0.,
                1.,
            );
            let d = sub(p, lerp3(pair[0], pair[1], t));
            if dot(d, d) < nearest.0 {
                nearest = (dot(d, d), i, t);
            }
        }
        let (_, i, t) = nearest;
        let j = if t < 0.5 { i } else { i + 1 };
        let a = j.saturating_sub(1);
        let mix = smoothstep(-0.18, 0.18, t + i as f64 - j as f64);
        if a == j {
            vec![(names[j].clone(), 1.)]
        } else {
            vec![(names[a].clone(), 1. - mix), (names[j].clone(), mix)]
        }
    });
    lo.out.primitives.truncate(usize::from(lo.girdle.is_some()));
    let tag = format!("{}{suffix}", l["uid"].as_str().unwrap());
    for (i, p) in ev.prims.iter().enumerate() {
        let verts: Vec<_> = p
            .verts
            .iter()
            .map(|v| add(origin, scale([v[0] * side, v[1], v[2]], size)))
            .collect();
        let Some(prim) = gb_clay::mesh_sdf::mesh_prim(&verts, &p.tris, cell) else {
            continue;
        };
        let blend = if i == 0 {
            j::f(l, "rootBlend", 0.05)
        } else {
            0.004 * size
        };
        let mut prim = prim
            .weights(weights.clone())
            .blend(blend)
            .tag(&tag)
            .tone(j::fo(l, "tone"));
        prim.subtract = p.negative;
        lo.out.primitives.push(prim);
    }
    ensure!(
        lo.out.primitives.len() > usize::from(lo.girdle.is_some()),
        "{id} has no resolved sculpt"
    );
    Ok(())
}
