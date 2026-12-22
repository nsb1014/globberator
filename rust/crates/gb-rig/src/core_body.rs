//! Radial and continuous support fields in the evaluated sculpt's own frame.
use crate::layout::Trunk;
use anyhow::{ensure, Context, Result};
use gb_clay::{BoneWeights, Prim};
use gb_core::{json as j, math::*};
use gb_parts::{library, BoneSpec};
use serde_json::Value;
use std::{f64::consts::TAU, sync::Arc};

#[derive(Clone)]
pub struct Socket {
    pub name: String,
    pub owner: String,
    pub point: V3,
    pub normal: V3,
    /// The socket's resolved up, across the normal: an authored joint's,
    /// shared by every consumer. None on a core socket (world up).
    pub up: Option<V3>,
}
pub fn socket<'a>(sockets: &'a [Socket], mount: &Value, side: f64) -> Result<&'a Socket> {
    let name = j::s(mount, "socket").context("core needs mount.socket")?;
    let s = sockets
        .iter()
        .find(|s| s.name == name)
        .with_context(|| format!("unknown core socket {name}"))?;
    if side > 0. {
        return Ok(s);
    }
    let target = [-s.normal[0], 0., s.normal[2]];
    sockets
        .iter()
        .find(|t| t.name != name && dot(target, t.normal) > 0.99999)
        .context("no distinct reflected core socket, set mirror false")
}

pub fn build(body: &Value, cell: f64) -> Result<(Trunk, Vec<Prim>, Vec<Socket>)> {
    let id = j::s(body, "part").context("missing core part")?;
    let data = library::load(id)?;
    let params = body.get("params").cloned().unwrap_or_else(||serde_json::json!({}));
    for (key, v) in params
        .as_object()
        .context("core params must be an object")?
    {
        let range = j::nums(&data["params"][key]);
        let n = v.as_f64().context("numeric core control required")?;
        ensure!(
            range.len() == 3
                && n >= range[0]
                && n <= range[1]
                && (!j::arr(&data, "discrete").iter().any(|d| d == key) || n.fract() == 0.),
            "invalid {id}.{key}"
        );
    }
    let size = j::f(&params, "size", 1.);
    let ev = library::evaluate(&data, &params)?;
    let mut bones = vec![
        BoneSpec::new("root", None, [0.; 3]),
        BoneSpec::new("core", Some("root"), [0.; 3]),
    ];
    let (prefix, n) = match id {
        "bell_radial" => ("rim", j::f(&params, "lobes", 8.) as usize),
        "urchin_test" => ("plate", 10),
        "sea_star_rayed_core" => ("ray", 5),
        "ray_continuous_pectoral_disc" => ("pectoral", 2),
        _ => anyhow::bail!("unknown core {id}"),
    };
    let mut sockets = vec![];
    for i in 0..n {
        let a = TAU * i as f64 / n as f64;
        let normal = if n == 2 {
            [a.cos(), 0., 0.]
        } else {
            [a.sin(), 0., a.cos()]
        };
        let point = ev
            .prims
            .iter()
            .filter(|p| !p.negative)
            .flat_map(|p| p.verts.iter())
            .map(|&v| scale(v, size))
            .max_by(|a, b| dot(*a, normal).total_cmp(&dot(*b, normal)))
            .context("empty core")?;
        let name = format!("{prefix}_{i}");
        let owner = if prefix == "plate" {
            "core".to_string()
        } else {
            bones.push(BoneSpec::new(
                &name,
                Some("core"),
                scale(normal, 0.24 * dot(point, normal)),
            ));
            name.clone()
        };
        sockets.push(Socket {
            name,
            owner,
            normal,
            point,
            up: None,
        });
    }
    let supports = sockets.clone();
    let weights: BoneWeights = Arc::new(move |p: V3| {
        if prefix == "plate" {
            return vec![("core".into(), 1.)];
        }
        let a = if n == 2 {
            if p[0] >= 0. {
                0.
            } else {
                1.
            }
        } else {
            p[0].atan2(p[2]).rem_euclid(TAU) * n as f64 / TAU
        };
        let k = a.floor() as usize % n;
        let t = smoothstep(0., 1., a.fract());
        let s = &supports[k];
        let span = dot(s.point, s.normal).max(1e-6);
        let r = if n == 2 { p[0].abs() } else { p[0].hypot(p[2]) };
        let w = smoothstep(0.18, 0.83, r / span);
        vec![
            ("core".into(), 1. - w),
            (s.owner.clone(), w * (1. - t)),
            (supports[(k + 1) % n].owner.clone(), w * t),
        ]
    });
    let mut prims = vec![];
    for p in ev.prims {
        let verts: Vec<_> = p.verts.into_iter().map(|v| scale(v, size)).collect();
        let mut prim = gb_clay::mesh_sdf::mesh_prim(&verts, &p.tris, cell)
            .context("invalid core mesh")?
            .weights(weights.clone())
            .tag("core");
        prim.subtract = p.negative;
        prims.push(prim);
    }
    Ok((
        Trunk {
            bones,
            weights,
            arcs: vec![],
            names: vec!["core".into()],
        },
        prims,
        sockets,
    ))
}
