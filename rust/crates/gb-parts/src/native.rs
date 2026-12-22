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
            if j::s(l, "role") == Some("foreleg") {
                // The elbow trails the shoulder. The carpus leads the elbow
                // and the short pastern slopes forward into the pad.
                let a = (16. - 9. * f("hock_lift")).to_radians();
                v["segments"] = json!([
                    [0.012, -0.312, -0.149],
                    [0., -0.325, 0.069],
                    [0.004, -0.218 * a.cos(), 0.218 * a.sin()]
                ]);
                v["radii"] = json!([0.105, 0.076, 0.052, 0.039]);
            } else {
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
        }
        "leg_plantigrade" => {
            let half = 0.5 * f("knee_bend_deg").to_radians();
            let incline = f("incline_deg").to_radians();
            let spread = (f("ankle_outset") / 0.694).asin();
            let span = |d: f64, a: f64| {
                [
                    d * a.cos() * spread.sin(),
                    -d * a.cos() * spread.cos(),
                    d * a.sin(),
                ]
            };
            v["segments"] = json!([span(0.34, incline + half), span(0.354, incline - half)]);
        }
        "leg_sprawling" => {
            let a = f("sprawl_deg").to_radians();
            v["segments"][0] = json!([0.41 * a.sin(), -0.41 * a.cos(), -0.17]);
        }
        "leg_jumping" => {
            let fold = f("fold");
            let a = (12. + 64. * fold).to_radians();
            let b = (8. + 73. * fold).to_radians();
            let c = (12. + 45. * fold).to_radians();
            v["segments"] = json!([
                scale([0.92 * a.sin(), -a.cos(), 0.392 * a.sin()], 0.34),
                scale([0.19 * b.sin(), -b.cos(), -0.982 * b.sin()], 0.39),
                scale([-0.22 * c.sin(), -c.cos(), 0.976 * c.sin()], 0.195)
            ]);
        }
        "leg_arthropod" => {
            let a = f("sprawl_deg").to_radians();
            let n = f("segments") as usize - 2;
            let mut spans = vec![
                [0.047, -0.012, 0.008],
                [0.43 * a.sin(), 0.39 * a.cos(), -0.055],
                [-0.015, -0.383, 0.144],
            ];
            let mut radii = vec![0.061, 0.044, 0.037, 0.023];
            for i in 1..=n {
                spans.push(scale([-0.085, -0.17, 0.165], 1. / n as f64));
                radii.push(0.023 - 0.009 * i as f64 / n as f64);
            }
            v["segments"] = json!(spans);
            v["radii"] = json!(radii);
        }
        "arm_hydrostatic" => {
            let mut spans = vec![
                [0.096, -0.04, 0.013],
                [0.109, -0.074, 0.016],
                [0.129, -0.033, 0.019],
                [0.125, 0.035, 0.024],
            ];
            for (i, d) in [0.095, 0.079, 0.064, 0.049, 0.035, 0.023]
                .into_iter()
                .enumerate()
            {
                let a = 0.42 + 3.10 * f("curl") * (i as f64 / 5.).powf(1.14);
                spans.push(scale([a.cos(), a.sin(), 0.15], d));
            }
            let mut radii = vec![0.044 * f("taper")];
            for s in spans.iter().rev() {
                radii.push(radii.last().unwrap() + len(*s) * 4.965f64.to_radians().tan());
            }
            radii.reverse();
            v["segments"] = json!(spans);
            v["radii"] = json!(radii);
        }
        "seahorse_grasping_tail" => {
            let mut spans = vec![[0.; 3]; 8];
            for i in 0..32 {
                let a = 0.14 + f("curl") * 8.7 * ((i as f64 + 0.5) / 32.).powf(2.18);
                spans[i / 4] = add(spans[i / 4], scale([0., -a.cos(), a.sin()], 0.93 / 32.));
            }
            v["segments"] = json!(spans);
        }
        "tail_flexible" => {
            v["radii"] = json!((0..=5)
                .map(|i| {
                    let t = i as f64 / 5.;
                    let volume = 0.063
                        * (1.
                            + (f("taper") - 1.) * t
                            + 0.64
                                * f("brush")
                                * (std::f64::consts::PI * t).sin().max(0.).powf(0.75));
                    volume * ((1. - 0.59 * f("compress")) * (1. + 0.3 * f("compress"))).sqrt()
                })
                .collect::<Vec<_>>());
        }
        "tail_segmented" => {
            let n = f("segments") as usize;
            let bounds = [0., 2.2, 4.9, 7.85, 11.3, 16.95];
            let station = |i: usize| {
                let u = 5. * i as f64 / n as f64;
                let j = (u as usize).min(4);
                0.835 * (bounds[j] + (bounds[j + 1] - bounds[j]) * (u - j as f64)) / 16.95
            };
            v["segments"] = json!((0..n)
                .map(|i| {
                    let a = -0.66 + (0.93 + 2.45 * f("arch")) * (i as f64 + 0.5) / n as f64;
                    scale([0., a.cos(), a.sin()], station(i + 1) - station(i))
                })
                .collect::<Vec<_>>());
            v["radii"] = json!((0..=n)
                .map(|i| 0.058 - 0.01 * i as f64 / n as f64)
                .collect::<Vec<_>>());
        }
        "wing_feathered" => {
            let f = f("fold");
            v["segments"] = json!([
                [0.16, 0.025, -0.095],
                scale(norm([0.22 - 0.07 * f, 0.03, 0.109 - 0.12 * f]), 0.226),
                scale(norm([0.17 - 0.02 * f, 0.004, -0.069 - 0.01 * f]), 0.139)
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
        v["role"] = if id == "pincer_limb" {
            json!("arm")
        } else {
            card["motion"]["role"].clone()
        };
    }
    let socket = &card["motion"]["socket"];
    if v.get("tip").is_none() {
        if let Some(tip) = socket["default_tip"].as_str().filter(|id| !id.is_empty()) {
            v["tip"] = if id == "leg_digitigrade" && tip == "paw_digitigrade" {
                json!({"part":tip,"params":{"size":0.78}})
            } else {
                json!({"part":tip})
            };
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
            v["tip"]["contactMode"] = json!(if tip == "tarsal_hook" {
                "anatomical"
            } else {
                "tipMesh"
            });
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
    // Continuous analytic tapers retain signed distances across the entire
    // root blend. The sculpt's narrow-band mesh grid clamps outside three
    // cells, producing a box outline when blended into the shoulder.
    if id == "leg_digitigrade" {
        let size = j::f(l, "scale", 1.);
        let base = usize::from(lo.girdle.is_some());
        // Blend the distal taper into the terminal even when a replacement
        // foot has an independent root and owns the entire sole.
        let lower = lo.out.bones[base + 2].name.clone();
        let terminal = lo.terminal.clone();
        let a = lo.joints[2];
        let axis = sub(lo.joints[3], a);
        let distal = &mut lo.out.primitives[base + 2];
        *distal = distal.clone().weights(Arc::new(move |p| {
            let t = smoothstep(0.76, 1.04, dot(sub(p, a), axis) / dot(axis, axis));
            vec![(lower.clone(), 1. - t), (terminal.clone(), t)]
        }));
        let root = &lo.out.bones[base].name;
        let fore = j::s(l, "role") == Some("foreleg");
        let tag = format!("{}{suffix}", l["uid"].as_str().unwrap());
        let p = lo.joints[0];
        let q = lo.joints[1];
        let start = add(
            p,
            scale([0., 0.025, if fore { -0.026 } else { -0.045 }], size),
        );
        let end = lerp3(p, q, 0.72);
        lo.out.primitives.push(
            gb_clay::Prim::round_cone(
                start,
                end,
                if fore { 0.093 } else { 0.112 } * size,
                0.077 * size,
            )
            .bone(root)
            .blend(0.045 * size)
            .tag(&tag),
        );
        return Ok(());
    }
    let data = library::load(id)?;
    let mut params = j::obj(l, "params");
    // Apply bilateral bulk to the chela. The stored positive asymmetry
    // sample cannot be reflected as a simple mirror of the larger claw.
    let mut bulk = 1.;
    if id == "pincer_limb" {
        bulk =
            j::f(&params, "claw_bulk", 1.2) * (1. + side * 0.24 * j::f(&params, "asymmetry", 0.));
        params["asymmetry"] = json!(0.);
        params["claw_bulk"] = json!(bulk);
    }
    let ev = library::evaluate(&data, &params)?;
    let size = j::f(l, "scale", 1.);
    let origin = lo.joints[0];
    let names: Vec<_> = lo
        .out
        .bones
        .iter()
        .skip(usize::from(lo.girdle.is_some()))
        .map(|b| b.name.clone())
        .collect();
    let rigid = id == "leg_arthropod";
    let points = lo.joints.clone();
    let jaw = format!("{}_jaw{suffix}", l["uid"].as_str().unwrap());
    if id == "pincer_limb" {
        let spread = 0.65 + 0.35 * bulk.clamp(0.5, 2.5) / 1.2;
        let a = norm([0.141, 0.014, 0.033]);
        let t = 40f64.to_radians();
        let d = [0.181, 0.014 - 0.05 * spread, 0.052];
        let rotated = add(
            add(scale(d, t.cos()), scale(cross(a, d), t.sin())),
            scale(a, dot(a, d) * (1. - t.cos())),
        );
        let p = add([0.377, -0.006, 0.04], rotated);
        let pivot = add(origin, scale([side * p[0], p[1], p[2]], size));
        lo.out.bones.last_mut().unwrap().leaf = false;
        lo.out
            .bones
            .push(crate::BoneSpec::new(&jaw, Some(&lo.terminal), pivot));
        let hinge = &data["bones"][0];
        lo.out.anim = Some(
            json!({"frame":[[side,0,0],[0,1,0],[0,0,1]],"hinges":[{"bone":jaw,"role":"grip","axis":hinge["axis"],"angle":hinge["angle"]}]}),
        );
    }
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
        if rigid {
            return vec![(names[i].clone(), 1.)];
        }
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
        // A closed feather or membrane can be thinner than a single cell.
        // Preserve its actual triangles and skin vertices in the evaluated
        // support field. Keep the proximal wing mass in the fused clay.
        if (id == "wing_feathered" && p.slot != "base")
            || (id == "bat_flight_wing" && p.slot != "forelimb")
        {
            let mut m = direct(
                &verts,
                &p.tris,
                verts.iter().map(|&v| weights(v)).collect(),
                j::fo(l, "tone"),
            );
            m.tag = tag.clone();
            lo.out.meshes.push(m);
            continue;
        }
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
        if id == "pincer_limb" {
            if p.piece == "jaw" {
                prim = prim.bone(&jaw);
            } else if p.slot == "accent" {
                prim = prim.bone(&lo.terminal);
            }
        }
        if id == "tail_segmented" && i > 0 {
            let bone =
                &lo.out.bones[usize::from(lo.girdle.is_some()) + (i - 1).min(lo.joints.len() - 2)];
            prim = prim.bone(&bone.name);
        }
        prim.subtract = p.negative;
        lo.out.primitives.push(prim);
    }
    ensure!(
        lo.out.primitives.len() > usize::from(lo.girdle.is_some()),
        "{id} has no resolved sculpt"
    );
    Ok(())
}

/// Orient the evaluated closed mesh outward after any reflection.
pub(crate) fn direct(
    verts: &[V3],
    tris: &[[u32; 3]],
    weights: Vec<Vec<(String, f64)>>,
    tone: Option<f64>,
) -> crate::DirectMesh {
    let volume: f64 = tris
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|k| verts[k as usize]);
            dot(a, cross(b, c))
        })
        .sum();
    let indices = tris
        .iter()
        .flat_map(|&[a, b, c]| if volume < 0. { [a, c, b] } else { [a, b, c] })
        .collect();
    crate::DirectMesh {
        positions: verts.iter().flatten().map(|&p| p as f32).collect(),
        indices,
        weights,
        tone,
        tag: String::new(),
    }
}
