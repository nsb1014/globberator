//! Radial and continuous support fields in the evaluated sculpt's own frame.
use crate::layout::Trunk;
use anyhow::{anyhow, ensure, Context, Result};
use gb_clay::{BoneWeights, Prim};
use gb_core::{json as j, math::*};
use gb_parts::BoneSpec;
use serde_json::{Value,json};
use gb_core::diagnostic::Diagnostic;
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

/// A body without a spine: the author's shapes around the origin, with a
/// socket at the end of each of `arms` evenly spaced directions. The first
/// faces forward (two face left and right). Each has a bone for the clay
/// beyond the middle, unless `rigid`.
pub fn build(body: &Value, cell: f64) -> Result<(Trunk, Vec<Prim>, Vec<Socket>)> {
    let id = j::s(body, "part").context("missing core part")?;
    ensure!(id == "radial_body", gb_parts::missing("body", id, gb_parts::BODY_IDS));
    let mut params = body.get("params").cloned().unwrap_or_else(|| serde_json::json!({}));
    let own = params.as_object_mut().context("body.params must be an object")?;
    let n = match own.remove("arms") {
        None => 5,
        Some(v) => v.as_u64().filter(|n| (2..=64).contains(n)).ok_or_else(|| Diagnostic::error("rig.radialArmCount",id,"/body/params/arms","radial arm count must be an integer from 2 to 64",Some(v.clone()),json!({"type":"integer","minimum":2,"maximum":64})))? as usize,
    };
    let rigid = match own.remove("rigid") { None => false, Some(v) => v.as_bool().context("radial_body: rigid must be true or false")? };
    let prefix = match own.remove("armName") { None => "arm".to_string(), Some(v) => v.as_str().filter(|s| !s.is_empty()).context("radial_body: armName must be text")?.to_string() };
    let made = gb_parts::prims::prims("core", 1., "", [0.; 3], "core", &params, cell)?;
    ensure!(made.meshes.is_empty(), "radial_body: a body must be clay; remove keep from its mesh");
    let mut bones = vec![
        BoneSpec::new("root", None, [0.; 3]),
        BoneSpec::new("core", Some("root"), [0.; 3]),
    ];
    let ends = ends(&made.primitives, n, cell)?;
    let mut sockets = vec![];
    for (i, (normal, point)) in ends.into_iter().enumerate() {
        let name = format!("{prefix}_{i}");
        let owner = if rigid {
            "core".to_string()
        } else {
            bones.push(BoneSpec::new(&name, Some("core"), scale(normal, 0.24 * dot(point, normal))));
            name.clone()
        };
        sockets.push(Socket { name, owner, normal, point, up: None });
    }
    let supports = sockets.clone();
    let weights: BoneWeights = Arc::new(move |p: V3| {
        if rigid {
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
    let prims = made.primitives.into_iter().map(|p| p.weights(weights.clone()).tag("core")).collect();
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

/// The farthest clay in each direction. Found on a grid centred on the origin,
/// so opposite arms agree, then moved out to the surface.
fn ends(prims: &[Prim], n: usize, cell: f64) -> Result<Vec<(V3, V3)>> {
    let solid = |p: V3| {
        let d = prims.iter().filter(|q| !q.subtract).map(|q| q.sdf(p)).fold(f64::INFINITY, f64::min);
        prims.iter().filter(|q| q.subtract).fold(d, |d, q| d.max(-q.sdf(p)))
    };
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for q in prims.iter().filter(|q| !q.subtract) { for k in 0..3 { lo[k] = lo[k].min(q.bounds.min[k]); hi[k] = hi[k].max(q.bounds.max[k]); } }
    ensure!((0..3).all(|k| lo[k].is_finite() && hi[k] > lo[k]), "radial_body has no clay");
    // Coarse enough to stay quick on a large body; the last step is exact.
    let step = cell.max((0..3).map(|k| hi[k] - lo[k]).fold(0., f64::max) / 96.);
    let normals: Vec<V3> = (0..n).map(|i| {
        let a = TAU * i as f64 / n as f64;
        if n == 2 { [a.cos(), 0., 0.] } else { [a.sin(), 0., a.cos()] }
    }).collect();
    let missing = |i: usize| Diagnostic::error("rig.radialMissingDirection","radial_body","/body/params/shapes",format!("no clay reaches direction {i} of {n}"),Some(json!({"directionIndex":i,"directionCount":n})),json!({"description":"clay extends in every radial direction"}));
    // A body moved off the origin is refused here, before any sampling.
    for (i, normal) in normals.iter().enumerate() {
        let far: f64 = (0..3).map(|k| (normal[k] * lo[k]).max(normal[k] * hi[k])).sum();
        ensure!(far > step, missing(i));
    }
    // Multiples of the step, but only those in the shapes' own box.
    let [xs, ys, zs] = [0, 1, 2].map(|k| (lo[k] / step).floor() as i64..=(hi[k] / step).ceil() as i64);
    let mut best: Vec<Option<(f64, V3)>> = vec![None; n];
    for x in xs { for y in ys.clone() { for z in zs.clone() {
        let p = [x, y, z].map(|i| i as f64 * step);
        if solid(p) > 0. { continue; }
        for (b, normal) in best.iter_mut().zip(&normals) {
            // On a tie, the point nearest the arm's own line and the middle height.
            let rank = dot(p, *normal) - 1e-3 * (dot(p, [normal[2], 0., -normal[0]]).abs() + p[1].abs());
            if b.is_none_or(|(r, _)| rank >= r) { *b = Some((rank, p)); }
        }
    } } }
    normals.into_iter().zip(best).enumerate().map(|(i, (normal, b))| {
        let (_, mut p) = b.ok_or_else(|| anyhow!("radial_body: its shapes are thinner than the clay cell"))?;
        ensure!(dot(p, normal) > step, missing(i));
        for _ in 0..64 { let d = solid(p); if d > -1e-6 { break; } p = add(p, scale(normal, -d)); }
        Ok((normal, p))
    }).collect()
}
