//! Features laid out after every bone and joint: membranes spanned between
//! anchor rails. They resolve their anchors against the finished skeleton,
//! in dependency order: a feature anchored on another's surface comes after
//! it, and a loop is refused.
use crate::anchor::{self, Anchor, Ctx};
use anyhow::Result;
use gb_core::diagnostic::{pointer, Diagnostic};
use gb_core::{json, math::*};
use gb_parts::membrane::{self as mem, RailPoint, Spec};
use gb_parts::DirectMesh;
use serde::Serialize;
use serde_json::Value;

/// Part ids laid out in this late pass.
pub const LATE: [&str; 1] = ["membrane"];

/// Params a membrane takes.
pub const MEMBRANE_KEYS: [&str; 8] = ["rails", "thickness", "edge", "columns", "rows", "billow", "tone", "support"];

/// A membrane as built: its rails' anchors, its grid and where its mesh sits
/// in the layout's direct meshes.
#[derive(Clone, Debug, Serialize)]
pub struct MembraneEntry {
    /// Uid with side suffix.
    pub name: String,
    pub uid: String,
    /// Index of the part in `parts`.
    pub source: usize,
    /// Index into the layout's direct meshes.
    pub mesh: usize,
    pub columns: usize,
    pub rows: usize,
    pub thickness: f64,
    /// Rail A and rail B anchors.
    pub rails: [Vec<Anchor>; 2],
    /// Grid point of each rail anchor (row 0 for rail A, the last row for B).
    pub roots: Vec<usize>,
}

fn err(code: &'static str, id: &str, path: String, message: String, fix: &str) -> anyhow::Error {
    Diagnostic::error(code, id, path, message, fix).into()
}

fn number(params: &Value, key: &str, default: f64, lo: f64, hi: f64, path: &str, id: &str) -> Result<f64> {
    match params.get(key) {
        None => Ok(default),
        Some(v) => v.as_f64().filter(|x| x.is_finite() && *x >= lo && *x <= hi).ok_or_else(|| err("recipe.invalidField", id,
            format!("{path}/{key}"), format!("{key} must be a number from {lo} to {hi}"), &format!("Set {key} between {lo} and {hi}"))),
    }
}

/// Indices of the parts laid out late, in dependency order.
pub fn order(parts: &[Value]) -> Result<Vec<usize>> {
    let late: Vec<usize> = (0..parts.len()).filter(|&i| json::s(&parts[i], "part").is_some_and(|p| LATE.contains(&p))).collect();
    let uid = |i: usize| json::s(&parts[i], "uid").unwrap_or("").to_string();
    // Dependencies: surfaces named by any anchor that are themselves late.
    let deps: Vec<Vec<(usize, String)>> = late.iter().map(|&i| {
        let mut d = vec![];
        for (r, rail) in parts[i]["params"]["rails"].as_array().into_iter().flatten().enumerate() {
            for (k, a) in rail.as_array().into_iter().flatten().enumerate() {
                for s in anchor::surfaces(a) {
                    if let Some(&j) = late.iter().find(|&&j| uid(j) == s) { d.push((j, format!("/parts/{i}/params/rails/{r}/{k}"))); }
                }
            }
        }
        d
    }).collect();
    let mut out = vec![];
    let mut state = vec![0u8; parts.len()];
    fn visit(i: usize, late: &[usize], deps: &[Vec<(usize, String)>], state: &mut [u8], out: &mut Vec<usize>, parts: &[Value]) -> Result<()> {
        match state[i] { 2 => return Ok(()), 1 => {
            let k = late.iter().position(|&x| x == i).unwrap();
            let path = deps[k].first().map(|d| d.1.clone()).unwrap_or_default();
            return Err(err("rig.cycle", json::s(&parts[i], "uid").unwrap_or(""), path,
                "anchors loop: each feature hangs from another's surface".into(), "Anchor one of them on a joint, station or socket"));
        } _ => {} }
        state[i] = 1;
        let k = late.iter().position(|&x| x == i).unwrap();
        for (j, _) in &deps[k] { visit(*j, late, deps, state, out, parts)?; }
        state[i] = 2;
        out.push(i);
        Ok(())
    }
    for &i in &late { visit(i, &late, &deps, &mut state, &mut out, parts)?; }
    Ok(out)
}

/// The nearest bone every named bone descends from (or is).
fn common_ancestor<'a>(bones: &[gb_parts::BoneSpec], names: impl Iterator<Item = &'a str>) -> Option<String> {
    let chain = |n: &str| {
        let mut out = vec![n.to_string()];
        while let Some(p) = bones.iter().find(|b| b.name == *out.last().unwrap()).and_then(|b| b.parent.clone()) { out.push(p); }
        out
    };
    let mut common: Option<Vec<String>> = None;
    for n in names {
        let c = chain(n);
        common = Some(match common { None => c, Some(prev) => prev.into_iter().filter(|b| c.contains(b)).collect() });
    }
    common.and_then(|c| c.into_iter().next())
}

/// The sides a late feature is built on.
pub fn sides(part: &Value) -> Vec<&'static str> {
    if part.get("mirror") == Some(&Value::Bool(true)) { vec!["_L", "_R"] } else { vec![""] }
}

/// Build one side of a membrane part.
pub fn membrane(ctx: &Ctx, part: &Value, index: usize, suffix: &str, mesh_index: usize) -> Result<(DirectMesh, MembraneEntry)> {
    let uid = json::s(part, "uid").unwrap_or("");
    let path = format!("/parts/{index}/params");
    let params = &part["params"];
    for k in params.as_object().into_iter().flat_map(|o| o.keys()) {
        if !MEMBRANE_KEYS.contains(&k.as_str()) {
            return Err(err("recipe.unknownField", uid, format!("{path}/{}", pointer(k)), format!("membrane has no parameter {k:?}"),
                &format!("Remove it, or check the spelling against: {}", MEMBRANE_KEYS.join(", "))));
        }
    }
    let rails_v = params["rails"].as_array().filter(|r| r.len() == 2)
        .ok_or_else(|| err("recipe.invalidField", uid, format!("{path}/rails"), "rails is two arrays of two or more anchors".into(),
            "Write rails: [[ANCHOR, ANCHOR, ...], [ANCHOR, ANCHOR, ...]], each rail root first"))?;
    if let Some(r) = rails_v.iter().position(|x| !x.as_array().is_some_and(|a| a.len() >= 2)) {
        return Err(err("recipe.invalidField", uid, format!("{path}/rails/{r}"), "a rail is an array of two or more anchors, root first".into(),
            "Add an anchor so the rail runs from its root to its tip"));
    }
    let thickness = number(params, "thickness", 0.004, 1e-5, 1.0, &path, uid)?;
    let edge = number(params, "edge", thickness, thickness, 1.0, &path, uid)?;
    let columns = number(params, "columns", 12.0, 1.0, 96.0, &path, uid)?.round() as usize;
    let rows = number(params, "rows", 6.0, 1.0, 48.0, &path, uid)?.round() as usize;
    let billow = number(params, "billow", 0.0, -0.5, 0.5, &path, uid)?;
    let tone = match params.get("tone") { None => None, Some(_) => Some(number(params, "tone", 0.55, 0.0, 1.0, &path, uid)?) };
    let mut rails: [Vec<Anchor>; 2] = [vec![], vec![]];
    for (r, rail) in rails_v.iter().enumerate() {
        for (k, a) in rail.as_array().unwrap().iter().enumerate() {
            rails[r].push(anchor::resolve(ctx, a, &format!("{path}/rails/{r}/{k}"), uid, suffix)?);
        }
        for w in rails[r].windows(2) {
            if len(sub(w[1].point, w[0].point)) < 1e-6 {
                return Err(err("membrane.collapsedRail", uid, w[1].path.clone(), "two consecutive anchors of a rail coincide".into(), "Move one anchor or remove it"));
            }
        }
    }
    let to_rail = |r: &[Anchor]| r.iter().map(|a| RailPoint { point: a.point, weights: a.weights.clone() }).collect::<Vec<_>>();
    let (ra, rb) = (to_rail(&rails[0]), to_rail(&rails[1]));
    let support = number(params, "support", 0.75, 0.0, 1.0, &path, uid)?;
    let shared = common_ancestor(ctx.bones, rails.iter().flatten().map(|a| a.bone.as_str()));
    let spec = Spec { thickness, edge, columns, rows, billow, tone, support: shared.filter(|_| support > 0.0).map(|b| (b, support)) };
    let grid = mem::grid([&ra, &rb], &spec);
    // At rest: rails must not cross, faces not invert, spans not collapse.
    if let Some(f) = mem::check(columns, rows, &grid.points, 2.0 * thickness).first() {
        let what = match f.code {
            "membrane.crossedRails" => "the rails cross",
            "membrane.invertedFace" => "a face of the patch turns over",
            _ => "the span between the rails collapses below twice the thickness",
        };
        return Err(err(f.code, &format!("{uid}{suffix}"), format!("{path}/rails"),
            format!("{what} at column {} of {columns}{} (rest pose)", f.column, f.row.map(|r| format!(", row {r}")).unwrap_or_default()),
            "Reorder the rail anchors so both rails run root to tip the same way, or move them apart"));
    }
    let mut m = mem::mesh(&grid, tone);
    m.tag = format!("{uid}{suffix}");
    // Rail anchors sit on grid points: rail A on row 0, rail B on the last row,
    // at the column nearest each anchor's arc position.
    let mut roots = vec![];
    for (r, rail) in rails.iter().enumerate() {
        let row = if r == 0 { 0 } else { rows };
        for a in rail {
            let k = (0..=columns).min_by(|&x, &y| {
                let d = |c: usize| len(sub(grid.points[grid.index(c, row)], a.point));
                d(x).partial_cmp(&d(y)).unwrap()
            }).unwrap();
            roots.push(grid.index(k, row));
        }
    }
    Ok((m, MembraneEntry { name: format!("{uid}{suffix}"), uid: uid.into(), source: index, mesh: mesh_index, columns, rows, thickness, rails, roots }))
}
