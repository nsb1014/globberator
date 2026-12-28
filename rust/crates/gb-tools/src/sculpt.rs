//! Repair checks for the sculpt stack.
//!
//! The sculpted build is compared with the same recipe built with every
//! operation off. Both are taken back to rest space (each build's own ground
//! shift removed). A vertex the stack did not touch keeps its exact position,
//! so only moved vertices need a look. Each finding names the operation
//! responsible: the last enabled op, in stack order, whose reach (mask, then
//! falloff, then the transition band) holds the finding. It also suggests a
//! smaller edit and gives the bounds involved.
//!
//! The faults are listed below. Findings that only need review go in `notes`.
//!
//! - `sculpt.leak`: a vertex moved more than `tolerance` outside every op's
//!   reach.
//! - `sculpt.protectedMoved`: a vertex inside a protected zone moved.
//! - `sculpt.topologyChanged`: a field gained or lost a piece or a handle,
//!   such as a hole torn or two surfaces bridged.
//! - `sculpt.bridged`: triangles now join two regions that did not touch.
//! - `sculpt.collapsedFaces` and `sculpt.foldover`: new degenerate or turned
//!   triangles among the moved ones.
//! - `sculpt.contactChanged`: the ground shift moved.
//! - `sculpt.weightsEscaped`: a vertex outside every reach changed its skin.
use anyhow::Result;
use gb_core::{json as j, math::*, Recipe};
use gb_rig::{Asset, AssembleOptions, SculptMode};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Transition band beyond an op's falloff, in voxels. Meshing reads cells a
/// voxel away, and the mesh smoothing carries a change a few vertices
/// further at a fraction of its size.
pub const BAND_VOXELS: f64 = 3.0;
/// Displacement below which a vertex counts as unmoved, in voxels.
pub const TOLERANCE_VOXELS: f64 = 0.05;

fn v3(p: &[f32], i: usize, ground: f64) -> V3 { [p[3 * i] as f64, p[3 * i + 1] as f64 - ground, p[3 * i + 2] as f64] }

fn key(p: V3) -> [i64; 3] { p.map(|x| (x * 1e6).round() as i64) }

/// Distance from points to a triangle soup, exact up to `cap`.
struct Surface<'a> { pos: &'a [f32], ground: f64, tris: &'a [u32], h: f64, cells: HashMap<[i64; 3], Vec<usize>> }

impl<'a> Surface<'a> {
    fn new(pos: &'a [f32], ground: f64, tris: &'a [u32], h: f64) -> Self {
        let mut cells: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
        let cell = |p: V3| p.map(|x| (x / h).floor() as i64);
        for t in 0..tris.len() / 3 {
            let c = [0, 1, 2].map(|k| v3(pos, tris[3 * t + k] as usize, ground));
            let lo = cell([0, 1, 2].map(|i| c[0][i].min(c[1][i]).min(c[2][i])));
            let hi = cell([0, 1, 2].map(|i| c[0][i].max(c[1][i]).max(c[2][i])));
            for x in lo[0]..=hi[0] { for y in lo[1]..=hi[1] { for z in lo[2]..=hi[2] { cells.entry([x, y, z]).or_default().push(t); } } }
        }
        Surface { pos, ground, tris, h, cells }
    }
    /// Within `rings` cells; beyond that, `rings * h`.
    fn distance(&self, p: V3, rings: i64) -> f64 {
        let c = p.map(|x| (x / self.h).floor() as i64);
        let mut best = f64::INFINITY;
        let mut seen = HashSet::new();
        // Outward, a shell of cells at a time, until no further one can be nearer.
        for ring in 0..=rings {
        if best <= (ring - 1) as f64 * self.h { break; }
        for x in -ring..=ring { for y in -ring..=ring { for z in -ring..=ring {
            if x.abs().max(y.abs()).max(z.abs()) != ring { continue; }
            for &t in self.cells.get(&[c[0] + x, c[1] + y, c[2] + z]).into_iter().flatten() {
                if !seen.insert(t) { continue; }
                let q = [0, 1, 2].map(|k| v3(self.pos, self.tris[3 * t + k] as usize, self.ground));
                best = best.min(crate::connections::point_triangle(p, q[0], q[1], q[2]));
            }
        }}}
        }
        best.min(rings as f64 * self.h)
    }
}

struct Ops<'a> { asset: &'a Asset, band: f64 }

impl Ops<'_> {
    /// How far outside an op's reach `p` lies (≤ 0 inside), per op.
    fn outside(&self, i: usize, p: V3) -> f64 {
        let o = &self.asset.layout.sculpt[i].op;
        o.mask.distance(p) - o.falloff - self.band
    }
    fn reached(&self, p: V3) -> bool { (0..self.asset.layout.sculpt.len()).any(|i| self.outside(i, p) <= 0.0) }
    /// The op responsible for a change at `p`: the last whose reach holds
    /// it, else the nearest.
    fn responsible(&self, p: V3) -> Option<usize> {
        let n = self.asset.layout.sculpt.len();
        (0..n).rev().find(|&i| self.outside(i, p) <= 0.0)
            .or_else(|| (0..n).min_by(|&a, &b| self.outside(a, p).total_cmp(&self.outside(b, p))))
    }
    fn protected(&self, p: V3) -> bool {
        self.asset.layout.sculpt.first().is_some_and(|o| o.op.protect.iter().any(|(m, _)| m.distance(p) <= 0.0))
    }
}

#[derive(Default)]
#[derive(Clone)]
struct Box3 { min: V3, max: V3, n: usize }
impl Box3 {
    fn add(&mut self, p: V3) {
        if self.n == 0 { self.min = p; self.max = p; } else { for k in 0..3 { self.min[k] = self.min[k].min(p[k]); self.max[k] = self.max[k].max(p[k]); } }
        self.n += 1;
    }
    fn json(&self) -> Value { json!({"min": self.min.map(|x| round_dp(x, 5)), "max": self.max.map(|x| round_dp(x, 5)), "count": self.n}) }
}

/// The smaller edit to try: half the strength, or for a leak a tighter
/// falloff.
fn suggestion(recipe: &Recipe, asset: &Asset, i: usize, code: &str) -> Value {
    let s = &asset.layout.sculpt[i];
    let v = &recipe.0["sculpt"]["ops"][s.index];
    let path = format!("/sculpt/ops/{}", s.index);
    if code == "sculpt.leak" {
        return json!({"op": "sculptSet", "id": s.id, "field": "falloff", "value": round_dp(s.op.falloff * 0.5, 5), "path": format!("{path}/falloff")});
    }
    match v.get("strength").and_then(Value::as_f64) {
        Some(x) => json!({"op": "sculptSet", "id": s.id, "field": "strength", "value": round_dp(x * 0.5, 5), "path": format!("{path}/strength")}),
        None => json!({"op": "sculptSet", "id": s.id, "field": "radius", "value": round_dp(j::f(v, "radius", 0.0).max(1e-4) * 0.5, 5), "path": format!("{path}/radius")}),
    }
}

/// Pieces and Euler characteristic of each field's triangles (direct meshes
/// excluded).
fn topology(asset: &Asset) -> (usize, i64) {
    let end = asset.mesh_start.first().copied().unwrap_or(asset.vertex_count());
    let tris: Vec<[u32; 3]> = asset.indices.chunks_exact(3).filter(|t| (t[0] as usize) < end).map(|t| [t[0], t[1], t[2]]).collect();
    let mut parent: Vec<usize> = (0..end).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize { while p[x] != x { p[x] = p[p[x]]; x = p[x]; } x }
    let mut used = vec![false; end];
    let mut edges = HashSet::new();
    for t in &tris {
        for k in 0..3 {
            let (a, b) = (t[k] as usize, t[(k + 1) % 3] as usize);
            used[a] = true;
            edges.insert((a.min(b), a.max(b)));
            let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
            if ra != rb { parent[ra] = rb; }
        }
    }
    let pieces = (0..end).filter(|&v| used[v] && find(&mut parent, v) == v).count();
    let v = used.iter().filter(|u| **u).count() as i64;
    (pieces, v - edges.len() as i64 + tris.len() as i64)
}

/// How many separate pieces the clay is in.
pub fn pieces(asset: &Asset) -> usize { topology(asset).0 }

fn adjacency(asset: &Asset) -> HashSet<(u32, u32)> {
    let mut out = HashSet::new();
    for t in asset.indices.chunks_exact(3) {
        let r = [0, 1, 2].map(|k| asset.region[t[k] as usize]);
        for k in 0..3 { let (a, b) = (r[k], r[(k + 1) % 3]); if a != b { out.insert((a.min(b), a.max(b))); } }
    }
    out
}

/// Compare `asset` with its unsculpted build. None when the recipe has no
/// enabled operation or the build ran with sculpt off.
pub fn repair(recipe: &Recipe, asset: &Asset, voxel: Option<f64>, smoothing: Option<usize>) -> Result<Option<Value>> {
    if asset.layout.sculpt.is_empty() || asset.report["sculpt"]["mode"] == "off" { return Ok(None); }
    // The stack is written, and compared, before any cage.
    let asset = asset.uncaged.as_deref().unwrap_or(asset);
    // The unsculpted build made alongside, else a fresh one.
    let fresh;
    let base: &Asset = match &asset.unsculpted { Some(b) => b, None => {
        fresh = gb_rig::assemble(recipe, &AssembleOptions { voxel, smoothing, falloff: None, sculpt: SculptMode::Off, uncaged: true })?; &fresh } };
    // With envelopes and other ops in one stack: the envelopes alone, so
    // the merges they are allowed are told apart from other damage.
    let ops = &asset.layout.sculpt;
    let envelope_only = if ops.iter().any(|o| !o.group.is_empty()) && ops.iter().any(|o| o.group.is_empty()) {
        let mut r = recipe.clone();
        for o in ops.iter().filter(|o| o.group.is_empty()) { r.0["sculpt"]["ops"][o.index]["enabled"] = json!(false); }
        let mode = if asset.report["sculpt"]["mode"] == "dense" { SculptMode::Dense } else { SculptMode::Bounded };
        Some(gb_rig::assemble(&r, &AssembleOptions { voxel: asset.report["voxel"].as_f64().or(voxel), smoothing, falloff: None, sculpt: mode, uncaged: true })?)
    } else { None };
    Ok(Some(compare(recipe, asset, base, envelope_only.as_ref())))
}

/// Compare `asset` with `base`, its unsculpted build. `envelopes`, when the
/// stack mixes envelopes with other ops, is the build with the envelopes
/// alone: their merges are checked against `base`, and the other ops'
/// changes against it.
pub fn compare(recipe: &Recipe, asset: &Asset, base: &Asset, envelopes: Option<&Asset>) -> Value {
    let voxel = asset.report["voxel"].as_f64().unwrap_or(0.008);
    let tol = TOLERANCE_VOXELS * voxel;
    let ops = Ops { asset, band: BAND_VOXELS * voxel };
    let (ga, gb) = (asset.ground, base.ground);
    let known: HashMap<[i64; 3], usize> = (0..base.vertex_count()).map(|i| (key(v3(&base.positions, i, gb)), i)).collect();
    let base_surface = Surface::new(&base.positions, gb, &base.indices, 2.0 * voxel);
    let mut faults: Vec<Value> = vec![];
    let mut findings: BTreeMap<(String, usize), Box3> = BTreeMap::new();
    let mut moved = Box3::default();
    let mut max_move = 0f64;
    let mut max_leak = 0f64;
    let mut per_op: Vec<(Box3, f64)> = (0..asset.layout.sculpt.len()).map(|_| (Box3::default(), 0.0)).collect();
    let mut is_moved = vec![false; asset.vertex_count()];
    let mut weight_box = Box3::default();
    let mut by_region: BTreeMap<String, (Box3, BTreeMap<usize, usize>)> = BTreeMap::new();
    let mut weight_max = 0f64;
    for i in 0..asset.vertex_count() {
        let p = v3(&asset.positions, i, ga);
        if let Some(&b) = known.get(&key(p)) {
            // Unmoved: its skin must not change outside every reach.
            let w = |a: &Asset, v: usize| -> BTreeMap<u16, i64> { (0..4).filter(|&k| a.skin_weight[4 * v + k] > 0.0)
                .map(|k| (a.skin_index[4 * v + k], (a.skin_weight[4 * v + k] as f64 * 1e4).round() as i64)).collect() };
            let (wa, wb) = (w(asset, i), w(base, b));
            if wa != wb && !ops.reached(p) {
                let d = wa.keys().chain(wb.keys()).map(|k| (wa.get(k).copied().unwrap_or(0) - wb.get(k).copied().unwrap_or(0)).abs()).max().unwrap_or(0) as f64 * 1e-4;
                if d > 0.01 { weight_box.add(p); weight_max = weight_max.max(d); }
            }
            continue;
        }
        let d = base_surface.distance(p, 4);
        if d <= tol { continue; }
        is_moved[i] = true;
        moved.add(p);
        max_move = max_move.max(d);
        let Some(op) = ops.responsible(p) else { continue };
        let row = by_region.entry(asset.regions[asset.region[i] as usize].clone()).or_insert_with(|| (Box3::default(), BTreeMap::new()));
        row.0.add(p);
        *row.1.entry(op).or_insert(0usize) += 1;
        per_op[op].0.add(p);
        per_op[op].1 = per_op[op].1.max(d);
        if ops.protected(p) { findings.entry(("sculpt.protectedMoved".into(), op)).or_default().add(p); }
        if !ops.reached(p) { max_leak = max_leak.max(d); findings.entry(("sculpt.leak".into(), op)).or_default().add(p); }
    }
    // Removed surface: base vertices with nothing of the sculpted surface near.
    let surface = Surface::new(&asset.positions, ga, &asset.indices, 2.0 * voxel);
    let now: HashSet<[i64; 3]> = (0..asset.vertex_count()).map(|i| key(v3(&asset.positions, i, ga))).collect();
    for b in 0..base.vertex_count() {
        let p = v3(&base.positions, b, gb);
        if now.contains(&key(p)) { continue; }
        let d = surface.distance(p, 4);
        if d <= tol { continue; }
        max_move = max_move.max(d);
        moved.add(p);
        if let Some(op) = ops.responsible(p) {
            // Protected surface that was removed counts wherever its
            // replacement lies.
            if ops.protected(p) { findings.entry(("sculpt.protectedMoved".into(), op)).or_default().add(p); }
            if !ops.reached(p) { max_leak = max_leak.max(d); findings.entry(("sculpt.leak".into(), op)).or_default().add(p); }
        }
    }
    if weight_box.n > 0 {
        let at = scale(add(weight_box.min, weight_box.max), 0.5);
        if let Some(op) = ops.responsible(at) { findings.insert(("sculpt.weightsEscaped".into(), op), weight_box.clone()); }
    }
    // New degenerate and turned triangles among the moved ones.
    let tri_area = |a: &Asset, g: f64, t: &[u32]| -> (f64, V3, V3) {
        let q = [0, 1, 2].map(|k| v3(&a.positions, t[k] as usize, g));
        let n = cross(sub(q[1], q[0]), sub(q[2], q[0]));
        (0.5 * len(n), n, scale(add(add(q[0], q[1]), q[2]), 1.0 / 3.0))
    };
    let normal = |a: &Asset, v: usize| -> V3 { [a.normals[3 * v] as f64, a.normals[3 * v + 1] as f64, a.normals[3 * v + 2] as f64] };
    let tiny = 1e-4 * voxel * voxel;
    let count_bad = |a: &Asset, g: f64, only: Option<&[bool]>| -> (usize, usize) {
        let (mut collapsed, mut folded) = (0, 0);
        for t in a.indices.chunks_exact(3) {
            if let Some(m) = only { if !t.iter().any(|&v| m[v as usize]) { continue; } }
            let (area, n, _) = tri_area(a, g, t);
            if area < tiny { collapsed += 1; continue; }
            let avg = t.iter().fold([0.0; 3], |s, &v| add(s, normal(a, v as usize)));
            if dot(n, avg) < 0.0 { folded += 1; }
        }
        (collapsed, folded)
    };
    let (c_now, f_now) = count_bad(asset, ga, Some(&is_moved));
    let (c_base, f_base) = count_bad(base, gb, None);
    for t in asset.indices.chunks_exact(3).filter(|t| t.iter().any(|&v| is_moved[v as usize])) {
        let (area, n, c) = tri_area(asset, ga, t);
        let avg = t.iter().fold([0.0; 3], |s, &v| add(s, normal(asset, v as usize)));
        let code = if area < tiny { "sculpt.collapsedFaces" } else if dot(n, avg) < 0.0 { "sculpt.foldover" } else { continue };
        if let Some(op) = ops.responsible(c) { findings.entry((code.into(), op)).or_default().add(c); }
    }
    // Bridging: region pairs that touch now and did not.
    let before = adjacency(base);
    // Pairs an envelope joined: new with the envelopes alone (or, with
    // nothing but envelopes, in the result) and inside one envelope's group.
    let in_group = |a: u32, b: u32| asset.layout.sculpt.iter().any(|o| o.group.contains(&a) && o.group.contains(&b));
    let enveloped = envelopes.map(adjacency);
    let only_envelopes = asset.layout.sculpt.iter().all(|o| !o.group.is_empty());
    for t in asset.indices.chunks_exact(3) {
        let r = [0, 1, 2].map(|k| asset.region[t[k] as usize]);
        for k in 0..3 {
            let (a, b) = (r[k].min(r[(k + 1) % 3]), r[k].max(r[(k + 1) % 3]));
            if a == b || before.contains(&(a, b)) { continue; }
            let (_, _, c) = tri_area(asset, ga, t);
            let joined = in_group(a, b) && (only_envelopes || enveloped.as_ref().is_some_and(|e| e.contains(&(a, b))));
            if joined { continue; }
            let op = ops.responsible(c);
            if let Some(op) = op { findings.entry((format!("sculpt.bridged:{}:{}", asset.regions[a as usize], asset.regions[b as usize]), op)).or_default().add(c); }
        }
    }
    for ((code, op), b) in &findings {
        let s = &asset.layout.sculpt[*op];
        let (code, regions) = match code.strip_prefix("sculpt.bridged:") { Some(rest) => ("sculpt.bridged", Some(rest.split(':').collect::<Vec<_>>())), None => (code.as_str(), None) };
        let mut f = json!({"code": code, "op": s.name, "path": format!("/sculpt/ops/{}", s.index), "bounds": b.json(), "suggest": suggestion(recipe, asset, *op, code)});
        if let Some(r) = regions { f["regions"] = json!(r); }
        faults.push(f);
    }
    // Pieces and handles of the clay.
    // An envelope may merge pieces of the clay, never add a handle. Every
    // other op must keep the topology it was given: the base's, or the
    // envelopes' result when the stack has both.
    let (tp, te) = (topology(asset), topology(base));
    let genus = |t: (usize, i64)| 2 * t.0 as i64 - t.1;
    let at = scale(add(moved.min, moved.max), 0.5);
    let pick = |envelope: bool| (0..asset.layout.sculpt.len()).rev().filter(|&i| asset.layout.sculpt[i].group.is_empty() != envelope)
        .min_by(|&a, &b| ops.outside(a, at).max(0.0).total_cmp(&ops.outside(b, at).max(0.0)));
    let mut topo_fault = |op: usize, from: (usize, i64), to: (usize, i64)| {
        let s = &asset.layout.sculpt[op];
        faults.push(json!({"code": "sculpt.topologyChanged", "op": s.name, "path": format!("/sculpt/ops/{}", s.index),
            "pieces": [from.0, to.0], "euler": [from.1, to.1], "bounds": moved.json(), "suggest": suggestion(recipe, asset, op, "sculpt.topologyChanged")}));
    };
    let merge_ok = |from: (usize, i64), to: (usize, i64)| to.0 <= from.0 && genus(to) <= genus(from);
    if moved.n > 0 {
        if only_envelopes {
            if tp != te && !merge_ok(te, tp) { if let Some(op) = pick(true) { topo_fault(op, te, tp); } }
        } else if let Some(env) = envelopes {
            let tv = topology(env);
            if tv != te && !merge_ok(te, tv) { if let Some(op) = pick(true) { topo_fault(op, te, tv); } }
            if tp != tv { if let Some(op) = pick(false) { topo_fault(op, tv, tp); } }
        } else if tp != te {
            if let Some(op) = ops.responsible(at) { topo_fault(op, te, tp); }
        }
    }
    // Each contact, in rest space and by its height above the ground: one
    // lifted while another still holds the ground moves no ground shift.
    for (name, p) in &asset.contacts {
        let Some((_, q)) = base.contacts.iter().find(|(n, _)| n == name) else { continue };
        let (now, was) = ([p[0], p[1] - ga, p[2]], [q[0], q[1] - gb, q[2]]);
        let moved_by = len(sub(now, was)).max((p[1] - q[1]).abs());
        if moved_by <= tol { continue; }
        if let Some(op) = ops.responsible(now) {
            let s = &asset.layout.sculpt[op];
            faults.push(json!({"code": "sculpt.contactChanged", "op": s.name, "path": format!("/sculpt/ops/{}", s.index), "contact": name,
                "rest": [was.map(|x| round_dp(x, 5)), now.map(|x| round_dp(x, 5))], "height": [round_dp(q[1], 5), round_dp(p[1], 5)],
                "suggest": suggestion(recipe, asset, op, "sculpt.contactChanged")}));
        }
    }
    if (ga - gb).abs() > tol {
        let low = (0..asset.vertex_count()).map(|i| v3(&asset.positions, i, ga)).min_by(|a, b| a[1].total_cmp(&b[1])).unwrap_or([0.0; 3]);
        if let Some(op) = ops.responsible(low) {
            let s = &asset.layout.sculpt[op];
            faults.push(json!({"code": "sculpt.contactChanged", "op": s.name, "path": format!("/sculpt/ops/{}", s.index), "groundShift": [round_dp(gb, 5), round_dp(ga, 5)],
                "lowest": low.map(|x| round_dp(x, 5)), "suggest": suggestion(recipe, asset, op, "sculpt.contactChanged")}));
        }
    }
    let ops_out: Vec<Value> = asset.layout.sculpt.iter().zip(&per_op).map(|(s, (b, d))| json!({"name": s.name, "movedVertices": b.n, "maxDisplacement": round_dp(*d, 6),
        "bounds": (b.n > 0).then(|| b.json())})).collect();
    let regions: serde_json::Map<String, Value> = by_region.iter().map(|(name, (b, o))| (name.clone(), json!({"bounds": b.json(),
        "ops": o.iter().map(|(&i, &n)| json!({"name": asset.layout.sculpt[i].name, "path": format!("/sculpt/ops/{}", asset.layout.sculpt[i].index), "vertices": n})).collect::<Vec<_>>()}))).collect();
    // An op that moved no surface is usually a mask inside the clay or off
    // it: say so, without failing the build.
    let warnings: Vec<Value> = asset.layout.sculpt.iter().zip(&per_op).filter(|(_, (b, _))| b.n == 0).map(|(s, _)| json!({"code": "sculpt.noEffect", "op": s.name,
        "path": format!("/sculpt/ops/{}", s.index), "message": format!("{} moved no surface by more than {:.5}", s.name, tol),
        "fix": "Check the mask against the surface with `surface X Y Z` and `sculpt preview`: station w and h are half-extents"})).collect();
    json!({
        "regions": regions, "warnings": warnings,
        "pass": faults.is_empty(), "faults": faults, "tolerance": tol, "band": ops.band,
        "movedVertices": moved.n, "maxDisplacement": round_dp(max_move, 6), "maxLeak": round_dp(max_leak, 6),
        "movedBounds": (moved.n > 0).then(|| moved.json()), "ops": ops_out,
        "topology": {"pieces": [te.0, tp.0], "euler": [te.1, tp.1]},
        "degenerate": {"collapsed": [c_base, c_now], "folded": [f_base, f_now]},
        "weightsOutsideReach": {"vertices": weight_box.n, "max": round_dp(weight_max, 4)},
    })
}

/// Name, on each failing connection, the sculpt operations that moved its
/// own or its targets' surface, with the moved bounds.
pub fn annotate_connections(connections: &mut Value, repair: &Value) {
    let Some(list) = connections["connections"].as_array_mut() else { return };
    for c in list {
        if c["faults"].as_array().is_none_or(|f| f.is_empty()) { continue; }
        let mut names = vec![c["name"].as_str().unwrap_or("").to_string()];
        names.extend(c["targets"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(String::from)));
        let moved: Vec<Value> = names.iter().filter_map(|n| repair["regions"].get(n).map(|r| json!({"region": n, "bounds": r["bounds"], "ops": r["ops"]}))).collect();
        if moved.is_empty() { continue; }
        let mut ops: Vec<Value> = moved.iter().flat_map(|m| m["ops"].as_array().cloned().unwrap_or_default()).map(|o| json!({"name": o["name"], "path": o["path"]})).collect();
        ops.dedup();
        c["sculpt"] = json!({"ops": ops, "moved": moved});
        for f in c["faults"].as_array_mut().unwrap() { f["sculpt"] = json!(ops.iter().map(|o| o["name"].clone()).collect::<Vec<_>>()); }
    }
}

/// Displacement of each vertex of `asset` from the surface of `base`, in rest
/// space.
pub fn displacement(asset: &Asset, base: &Asset) -> Vec<f64> {
    let voxel = asset.report["voxel"].as_f64().unwrap_or(0.008);
    let (ga, gb) = (asset.ground, base.ground);
    let known: HashSet<[i64; 3]> = (0..base.vertex_count()).map(|i| key(v3(&base.positions, i, gb))).collect();
    let s = Surface::new(&base.positions, gb, &base.indices, 2.0 * voxel);
    (0..asset.vertex_count()).map(|i| { let p = v3(&asset.positions, i, ga); if known.contains(&key(p)) { 0.0 } else { s.distance(p, 4) } }).collect()
}

/// Review images for the stack: for each op (or the one named), close-ups
/// of the unsculpted and sculpted surface, the mask's weight on the
/// unsculpted surface, and the displacement on the sculpted one. Also the
/// whole creature's displacement from three views.
pub fn preview(recipe: &Recipe, out: &std::path::Path, only: Option<&str>, voxel: Option<f64>, size: (usize, usize)) -> Result<Value> {
    use gb_render::{contact_sheet, render, Camera, Options};
    gb_render::picture_size::raster(size.0,size.1,2)?;
    gb_render::picture_size::sheet(size.0/2,size.1/2,3,3,true)?;
    gb_core::file_access::create_dir_all(out)?;
    let asset = gb_rig::assemble(recipe, &AssembleOptions { voxel, uncaged: true, ..Default::default() })?;
    if asset.layout.sculpt_entries.is_empty() { anyhow::bail!("the recipe has no sculpt ops"); }
    if asset.layout.sculpt_entries.iter().any(|e| only.is_none_or(|id| e.name == id || e.name.trim_end_matches("_L").trim_end_matches("_R") == id) && asset.layout.sculpt.iter().any(|s| s.name==e.name)) {
        gb_render::picture_size::sheet(size.0/2,size.1/2,4,4,true)?;
    }
    let fresh;
    let base: &Asset = match &asset.unsculpted { Some(b) => b, None => { fresh = gb_rig::assemble(recipe, &AssembleOptions { voxel, sculpt: SculptMode::Off, uncaged: true, ..Default::default() })?; &fresh } };
    let disp = displacement(&asset, base);
    let max = disp.iter().cloned().fold(0.0, f64::max).max(1e-9);
    let opts = Options { width: size.0, height: size.1, ..Default::default() };
    let scene = |a: &Asset, heat: Option<Vec<f32>>| -> Result<Vec<gb_render::RenderMesh>> {
        let mut s = gb_render::from_asset(a, None, 0.0, None)?;
        s.meshes[0].heat = heat;
        Ok(s.meshes)
    };
    let (lo, hi) = asset.bounds();
    let centre = scale(add(lo, hi), 0.5);
    let mut files = vec![];
    let mut rows = vec![];
    // Whole creature: displacement, as a share of the largest.
    let heat: Vec<f32> = disp.iter().map(|d| (d / max) as f32).collect();
    let mut tiles = vec![];
    for view in ["side", "front", "top"] {
        let cam = gb_render::camera_for(view, lo, hi, None, None, size.0 as f64 / size.1 as f64);
        let img = render(&scene(&asset, Some(heat.clone()))?, &cam, &opts);
        let f = out.join(format!("displacement_{view}.png"));
        img.save(&f)?;
        files.push(f.display().to_string());
        tiles.push((format!("displacement {view} (max {:.4})", max), img.downsample(2)));
    }
    let sheet = contact_sheet(&tiles, 3, Some("sculpt displacement"))?;
    let f = out.join("displacement_sheet.png");
    sheet.save(&f)?;
    files.push(f.display().to_string());
    drop(sheet);
    drop(tiles); // do not retain the three-view sheet while accumulating an op sheet
    let selected: Vec<_> = asset.layout.sculpt_entries.iter()
        .filter(|e| only.is_none_or(|id| e.name == id || e.name.trim_end_matches("_L").trim_end_matches("_R") == id))
        .map(|e| (e, asset.layout.sculpt.iter().find(|s| s.name == e.name))).collect();
    let stems: Vec<_> = selected.iter().filter(|(_, op)| op.is_some()).map(|(e, _)| format!("op_{}", e.name)).collect();
    let mut leaves = crate::portable_name::names(&stems, ".png", 255).into_iter();
    for (e, op) in selected {
        let Some(op) = op else {
            rows.push(json!({"name": e.name, "enabled": false}));
            continue;
        };
        // Look at the op's box from outside the creature.
        let g = [0.0, asset.ground, 0.0];
        let target = add(scale(add(e.bounds[0], e.bounds[1]), 0.5), g);
        let size_box = len(sub(e.bounds[1], e.bounds[0])).max(4.0 * asset.report["voxel"].as_f64().unwrap_or(0.008));
        let mut dir = sub(target, centre);
        dir[1] = dir[1].max(0.2 * len(dir));
        if len(dir) < 1e-9 { dir = [0.0, 0.3, 1.0]; }
        let dist = (size_box * 3.0).max(0.12);
        let cam = Camera { eye: add(target, scale(norm(dir), dist)), target, fov_deg: 30.0, near: dist / 100.0, far: dist * 10.0 };
        let mask: Vec<f32> = (0..base.vertex_count()).map(|i| op.op.weight(v3(&base.positions, i, base.ground)) as f32).collect();
        // This op's displacement: within its reach, where it is the op responsible.
        let band = BAND_VOXELS * asset.report["voxel"].as_f64().unwrap_or(0.008);
        let ops = Ops { asset: &asset, band };
        let index = asset.layout.sculpt.iter().position(|s| s.name == e.name).unwrap();
        let mine: Vec<f64> = disp.iter().enumerate().map(|(i, d)| {
            let p = v3(&asset.positions, i, asset.ground);
            if *d > 0.0 && ops.outside(index, p) <= 0.0 && ops.responsible(p) == Some(index) { *d } else { 0.0 }
        }).collect();
        let local = mine.iter().cloned().fold(0.0, f64::max);
        let dheat: Vec<f32> = mine.iter().map(|d| (d / local.max(1e-9)).min(1.0) as f32).collect();
        let tiles = vec![
            ("before".to_string(), render(&scene(base, None)?, &cam, &opts).downsample(2)),
            ("after".to_string(), render(&scene(&asset, None)?, &cam, &opts).downsample(2)),
            ("mask weight".to_string(), render(&scene(base, Some(mask))?, &cam, &opts).downsample(2)),
            (format!("displacement (max {local:.4})"), render(&scene(&asset, Some(dheat))?, &cam, &opts).downsample(2)),
        ];
        let sheet = contact_sheet(&tiles, 4, Some(&format!("{} ({})", e.name, e.op)))?;
        let f = out.join(leaves.next().unwrap());
        sheet.save(&f)?;
        files.push(f.display().to_string());
        rows.push(json!({"name": e.name, "op": e.op, "path": e.path, "maxDisplacement": round_dp(local, 6), "sheet": f.display().to_string()}));
    }
    Ok(json!({"maxDisplacement": round_dp(max, 6), "ops": rows, "files": files}))
}
