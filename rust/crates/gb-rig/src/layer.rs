//! `layer`: pieces that lie over one another, like feathers, scales or armor.
//! The pieces of a row lean on one another like roof tiles, all by the least
//! angle that keeps them from piling up. After that a piece only ever moves
//! toward the side its plate faces (its z), and only as far as it takes to
//! clear the pieces it lies over.
use crate::layout::Layout;
use anyhow::Result;
use gb_core::{diagnostic::{pointer, Diagnostic}, json, math::*, Recipe};
use gb_parts::DirectMesh;
use serde_json::Value;
use std::sync::Arc;

use gb_core::field_fact::{FieldFact,FieldGroup,keys};
const LAYER_FIELDS: [FieldFact;4] = [
    FieldFact::new("next","over or under; orders stiff pieces of a row only."),
    FieldFact::new("over","Part or row UID or array of UIDs to lie over; must be stiff thin one-bone meshes."),
    FieldFact::new("gap","Nonnegative clearance in recipe units; default 0.1*voxel."),
    FieldFact::new("tilt","0..60 degrees fixed row lean; requires next; omitted calculated automatically."),
];
pub const LAYER_KEYS: [&str;4] = keys(&LAYER_FIELDS);
pub(crate) fn field_groups() -> Vec<FieldGroup> { vec![FieldGroup::new("parts.layer",&LAYER_FIELDS)] }

/// A stiff piece: its triangles and the side it faces.
#[derive(Clone, Debug)]
pub struct Sheet { pub points: Vec<V3>, pub up: V3, faces: Arc<[Face; 2]> }

/// One side of a sheet, its lower and then its upper: the triangles that face
/// that way, with their edges and corners.
#[derive(Clone, Debug, Default)]
struct Face { tris: Vec<[usize; 3]>, edges: Vec<[usize; 2]>, points: Vec<usize> }

#[derive(Clone, Debug)]
pub struct Piece {
    /// Its uid and side, which is also its region.
    pub name: String,
    /// Its meshes in the layout.
    pub meshes: Vec<usize>,
    /// The bone it follows.
    pub bone: String,
    /// Whether the bone is the piece's own, so that a clip can lift it.
    pub own: bool,
    /// The pieces it lies over, as indices into `Layers::pieces`.
    pub over: Vec<usize>,
    pub gap: f64,
    /// Its neighbor in the row and whether it lies over that one, for a row
    /// whose pieces lean.
    pub beside: Option<(usize, bool)>,
    /// The angle the recipe fixes for its row, in degrees.
    pub tilt: Option<f64>,
    /// The row or part it belongs to, with its side. Empty for a piece that is
    /// only lain on.
    pub layer: String,
}

/// How a piece came to rest.
#[derive(Clone, Copy, Debug, Default)]
pub struct Settled {
    /// How far it leans with its row, in degrees, and then moved.
    pub tilt: f64,
    pub lift: f64,
    /// The line through its root it turns about to clear the piece it follows,
    /// the way that raises it. None for pieces that lie side by side.
    pub hinge: Option<V3>,
}

/// The most a row is leaned by itself, in steps of 2 degrees.
const LEAN: usize = 20;

/// Every piece with an order, from the lowest up.
#[derive(Clone, Debug, Default)]
pub struct Layers { pub pieces: Vec<Piece> }

impl Sheet {
    pub fn of(meshes: &[&DirectMesh]) -> Option<Sheet> {
        let up = meshes.iter().find_map(|m| m.up)?;
        let (mut points, mut tris): (Vec<V3>, Vec<[usize; 3]>) = (vec![], vec![]);
        for m in meshes {
            let n = points.len();
            points.extend(m.positions.chunks_exact(3).map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]));
            tris.extend(m.indices.chunks_exact(3).map(|t| [0, 1, 2].map(|k| n + t[k] as usize)));
        }
        Some(Sheet::new(points, &tris, up))
    }

    pub fn new(points: Vec<V3>, tris: &[[usize; 3]], up: V3) -> Sheet {
        let faces = [-1.0, 1.0].map(|way| {
            let facing = |t: &&[usize; 3]| dot(cross(sub(points[t[1]], points[t[0]]), sub(points[t[2]], points[t[0]])), up) * way > 0.0;
            let mut tris: Vec<[usize; 3]> = { let own: Vec<_> = tris.iter().filter(facing).copied().collect(); if own.is_empty() { tris.to_vec() } else { own } };
            tris.sort_unstable();
            let mut edges: Vec<[usize; 2]> = tris.iter().flat_map(|t| [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]]).map(|[a, b]| [a.min(b), a.max(b)]).collect();
            edges.sort_unstable();
            edges.dedup();
            let mut corners: Vec<usize> = tris.iter().flatten().copied().collect();
            corners.sort_unstable();
            corners.dedup();
            Face { tris, edges, points: corners }
        });
        Sheet { points, up, faces: Arc::new(faces) }
    }

    /// The part of it more than `past` from `root`.
    pub fn beyond(&self, root: V3, past: f64) -> Sheet {
        let out = |k: &usize| len(sub(self.points[*k], root)) > past;
        let faces = [0, 1].map(|f| {
            let f = &self.faces[f];
            Face { tris: f.tris.iter().filter(|t| t.iter().all(out)).copied().collect(), edges: f.edges.iter().filter(|e| e.iter().all(out)).copied().collect(), points: f.points.iter().filter(|k| out(k)).copied().collect() }
        });
        Sheet { points: self.points.clone(), up: self.up, faces: Arc::new(faces) }
    }

    /// The same sheet with every point moved.
    pub fn moved(&self, up: V3, f: impl Fn(V3) -> V3) -> Sheet { Sheet { points: self.points.iter().map(|p| f(*p)).collect(), up, faces: self.faces.clone() } }
}

/// A flat box with the least and greatest height in it.
type Box3 = (V3, V3);

fn bounds(points: impl Iterator<Item = V3>) -> Box3 {
    points.fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(l, h), p| ([0, 1, 2].map(|i| l[i].min(p[i])), [0, 1, 2].map(|i| h[i].max(p[i]))))
}

/// Whether two sheets face more than 60 degrees apart, so that neither lies
/// over the other.
pub fn steep(top: &Sheet, under: &Sheet) -> bool { dot(top.up, under.up) < 0.5 }

/// How far `top` has to move along the way it faces to lie over `under`, at
/// the closest place where one covers the other, if that is more than `least`.
/// `None` too when they are `steep`.
pub fn lift(top: &Sheet, under: &Sheet, least: f64) -> Option<f64> {
    let up = top.up;
    if steep(top, under) { return None; }
    let side = norm(cross(up, if up[0].abs() < 0.8 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
    let along = cross(up, side);
    let flat = |s: &Sheet| -> Vec<V3> { s.points.iter().map(|p| [dot(*p, side), dot(*p, along), dot(*p, up)]).collect() };
    let (a, b) = (flat(under), flat(top));
    // Only the upper side of the one below and the lower side of the one above can meet.
    let (fa, fb) = (&under.faces[1], &top.faces[0]);
    let mut most = least;
    // Whether `p` of the one below can still need a greater lift from `q` of the one above.
    let near = |p: &Box3, q: &Box3, most: f64| (0..2).all(|i| p.0[i] <= q.1[i] && q.0[i] <= p.1[i]) && p.1[2] - q.0[2] > most;
    let (all_a, all_b) = (bounds(fa.points.iter().map(|&k| a[k])), bounds(fb.points.iter().map(|&k| b[k])));
    if !near(&all_a, &all_b, most) { return None; }
    // Both are made of flat triangles, so the difference in height is greatest
    // at a corner of one inside a triangle of the other, or where edges cross.
    let height = |p: V3, t: [V3; 3]| -> Option<f64> {
        let (u, v, w) = (sub(t[1], t[0]), sub(t[2], t[0]), sub(p, t[0]));
        let det = u[0] * v[1] - u[1] * v[0];
        if det.abs() < 1e-14 { return None; }
        let (x, y) = ((w[0] * v[1] - w[1] * v[0]) / det, (u[0] * w[1] - u[1] * w[0]) / det);
        (x >= 0.0 && y >= 0.0 && x + y <= 1.0).then(|| t[0][2] + x * u[2] + y * v[2])
    };
    let corners: Vec<V3> = fa.points.iter().map(|&k| a[k]).filter(|p| near(&(*p, *p), &all_b, most)).collect();
    for t in fb.tris.iter().map(|t| t.map(|k| b[k])) {
        let k = bounds(t.into_iter());
        for p in &corners { if near(&(*p, *p), &k, most) { if let Some(h) = height(*p, t) { most = most.max(p[2] - h); } } }
    }
    let corners: Vec<V3> = fb.points.iter().map(|&k| b[k]).filter(|p| near(&all_a, &(*p, *p), most)).collect();
    for t in fa.tris.iter().map(|t| t.map(|k| a[k])) {
        let k = bounds(t.into_iter());
        for p in &corners { if near(&k, &(*p, *p), most) { if let Some(h) = height(*p, t) { most = most.max(h - p[2]); } } }
    }
    let edges = |f: &Face, p: &[V3]| -> Vec<([V3; 2], Box3)> { f.edges.iter().map(|e| e.map(|k| p[k])).map(|e| (e, bounds(e.into_iter()))).collect() };
    let eb: Vec<_> = edges(fb, &b).into_iter().filter(|(_, k)| near(&all_a, k, most)).collect();
    for (p, k) in edges(fa, &a).iter().filter(|(_, k)| near(k, &all_b, least)) {
        for (q, l) in &eb {
            if !near(k, l, most) { continue; }
            let (u, v, w) = (sub(p[1], p[0]), sub(q[1], q[0]), sub(q[0], p[0]));
            let det = u[0] * v[1] - u[1] * v[0];
            if det.abs() < 1e-14 { continue; }
            let (x, y) = ((w[0] * v[1] - w[1] * v[0]) / det, (w[0] * u[1] - w[1] * u[0]) / det);
            if (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y) { most = most.max(p[0][2] + x * u[2] - q[0][2] - y * v[2]); }
        }
    }
    (most > least).then_some(most)
}

/// The move toward its own side that puts `top` over everything it lies on.
pub fn clear<'a>(top: &Sheet, under: impl Iterator<Item = &'a Sheet>, gap: f64) -> f64 {
    let ball = |s: &Sheet| { let (l, h) = bounds(s.points.iter().copied()); (scale(add(l, h), 0.5), 0.5 * len(sub(h, l))) };
    let own = ball(top);
    // Start with the piece most likely to need the greatest move.
    let mut near: Vec<(&Sheet, f64)> = under.filter_map(|u| { let b = ball(u); (len(sub(own.0, b.0)) < own.1 + b.1).then(|| (u, dot(sub(b.0, own.0), top.up))) }).collect();
    near.sort_by(|a, b| b.1.total_cmp(&a.1));
    let by = near.iter().fold(-gap, |most, (u, _)| lift(top, u, most).unwrap_or(most));
    by + gap
}

/// Read every part's `layer`. The recipe's rows are written out already.
pub fn resolve(recipe: &Recipe, meshes: &[DirectMesh], voxel: f64) -> Result<Layers> {
    let parts = recipe.parts();
    if parts.iter().all(|p| p.get("layer").is_none()) { return Ok(Layers::default()); }
    let mut pieces: Vec<Piece> = vec![];
    // The meshes of a part on one side, as a piece. None when it has none.
    let find = |pieces: &mut Vec<Piece>, name: &str| -> Option<usize> {
        if let Some(i) = pieces.iter().position(|p| p.name == name) { return Some(i); }
        let own: Vec<usize> = (0..meshes.len()).filter(|&i| meshes[i].tag == name).collect();
        let bone = meshes[*own.first()?].weights.first()?.first()?.0.clone();
        pieces.push(Piece { name: name.into(), own: bone == name, bone, meshes: own, over: vec![], gap: 0.0, beside: None, tilt: None, layer: String::new() });
        Some(pieces.len() - 1)
    };
    // What each row is made of, by its first name.
    for (i, p) in parts.iter().enumerate() {
        let Some(l) = p.get("layer") else { continue };
        let uid = json::s(p, "uid").unwrap_or("");
        let fail = |at: &str, message: String, received: Option<Value>, allowed: Value| -> anyhow::Error { Diagnostic::error("layer.invalid", uid, format!("/parts/{i}/layer{at}"), format!("part {uid}: {message}"), received, allowed).into() };
        let o = l.as_object().ok_or_else(|| fail("", "layer is an object".into(), Some(l.clone()), serde_json::json!({"type":"object"})))?;
        if let Some(k) = o.keys().find(|k| !LAYER_KEYS.contains(&k.as_str()) && !k.starts_with('_')) { return Err(fail(&format!("/{}", pointer(k)), format!("layer has no field {k:?}"), Some(serde_json::json!(k)), serde_json::json!({"enum":LAYER_KEYS}))); }
        let gap = match l.get("gap") { None => 0.1 * voxel, Some(g) => g.as_f64().filter(|g| *g >= 0.0).ok_or_else(|| fail("/gap", "gap is a distance, 0 or more".into(), Some(g.clone()), serde_json::json!({"type":"number","minimum":0})))? };
        let over: Vec<&str> = match l.get("over") {
            None => vec![],
            Some(Value::String(s)) => vec![s],
            Some(Value::Array(a)) if a.iter().all(Value::is_string) => a.iter().filter_map(Value::as_str).collect(),
            Some(_) => return Err(fail("/over", "over names a part or row".into(), l.get("over").cloned(), serde_json::json!({"oneOf":[{"type":"string"},{"type":"array","items":{"type":"string"}}]}))),
        };
        if let Some(n) = over.iter().find(|n| !parts.iter().any(|q| q["uid"] == **n)) { return Err(fail("/over", format!("no part {n:?}"), Some(serde_json::json!(n)), serde_json::json!({"enum":parts.iter().filter_map(|p|p["uid"].as_str()).collect::<Vec<_>>()}))); }
        // Pieces of the same row that this one lies over.
        let (row, k) = (json::s(l, "_row"), l["_index"].as_u64().unwrap_or(0) as usize);
        let mut under: Vec<String> = over.iter().map(|s| s.to_string()).collect();
        match (json::s(l, "next"), l.get("next"), row) {
            (Some("over"), _, Some(r)) => under.extend((0..k).map(|j| gb_core::row::piece(r, j))),
            (Some("under"), _, Some(r)) => under.extend((k + 1..l["_count"].as_u64().unwrap_or(0) as usize).map(|j| gb_core::row::piece(r, j))),
            (_, None, _) => {}
            (Some("over" | "under"), _, None) => return Err(fail("/next", "next orders the pieces of a row, and this part has none".into(), l.get("next").cloned(), serde_json::json!({"not":{}}))),
            _ => return Err(fail("/next", "next is \"over\" or \"under\"".into(), l.get("next").cloned(), serde_json::json!({"enum":["over","under"]}))),
        }
        if under.is_empty() && l.get("next").is_none() { return Err(fail("", "nothing to lie over".into(), Some(l.clone()), serde_json::json!({"anyOf":[{"required":["next"]},{"required":["over"]}]}))); }
        let tilt = match l.get("tilt") {
            None => None,
            Some(_) if l.get("next").is_none() => return Err(fail("/tilt", "tilt leans the pieces of a row on each other".into(), l.get("tilt").cloned(), serde_json::json!({"not":{}}))),
            Some(t) => Some(t.as_f64().filter(|t| (0.0..=60.0).contains(t)).ok_or_else(|| fail("/tilt", "tilt is an angle from 0 to 60 degrees".into(), Some(t.clone()), serde_json::json!({"type":"number","minimum":0.0,"maximum":60.0})))?),
        };
        let mut any = false;
        for side in ["", "_L", "_R"] {
            let Some(me) = find(&mut pieces, &format!("{uid}{side}")) else { continue };
            any = true;
            let stiff = |p: &Piece| p.meshes.iter().all(|&m| meshes[m].up.is_some() && meshes[m].weights.iter().all(|w| w.len() == 1 && w[0].0 == p.bone));
            if !stiff(&pieces[me]) { return Err(fail("", "only stiff pieces can be layered".into(), Some(l.clone()), serde_json::json!({"description":"stiff piece"}))); }
            let mut list = vec![];
            for u in &under {
                // The piece on its own side, or one that has no side.
                let at = find(&mut pieces, &format!("{u}{side}")).or_else(|| find(&mut pieces, u));
                match at {
                    Some(j) if stiff(&pieces[j]) => list.push(j),
                    _ if over.contains(&u.as_str()) => return Err(fail("/over", format!("{u} is not a stiff, thin piece on this side"), Some(serde_json::json!(u)), serde_json::json!({"description":"stiff thin piece on same side"}))),
                    _ => {}
                }
            }
            if let (Some(r), Some(n)) = (row, json::s(l, "next")) {
                // The piece before it, and for the first the piece after it.
                let j = if k == 0 { 1 } else { k - 1 };
                pieces[me].beside = find(&mut pieces, &format!("{}{side}", gb_core::row::piece(r, j))).map(|p| (p, (n == "over") == (j < k)));
            }
            pieces[me].tilt = tilt;
            pieces[me].over = list;
            pieces[me].gap = gap;
            pieces[me].layer = format!("{}{side}", row.unwrap_or(uid));
        }
        if !any { return Err(fail("", "only stiff pieces can be layered".into(), Some(l.clone()), serde_json::json!({"description":"stiff piece"}))); }
    }
    // Lowest first, so that each piece settles on ones already in place.
    let mut order: Vec<usize> = vec![];
    while order.len() < pieces.len() {
        let ready: Vec<usize> = (0..pieces.len()).filter(|i| !order.contains(i) && pieces[*i].over.iter().all(|j| order.contains(j))).collect();
        if ready.is_empty() {
            let left: Vec<&str> = (0..pieces.len()).filter(|i| !order.contains(i)).map(|i| pieces[i].name.as_str()).collect();
            return Err(Diagnostic::error("layer.cycle", left[0], "/parts", format!("these lie over each other in a circle: {}", left.join(", ")), Some(serde_json::json!(left)), serde_json::json!({"description":"acyclic layer dependencies"})).into());
        }
        order.extend(ready);
    }
    let place: Vec<usize> = (0..pieces.len()).map(|i| order.iter().position(|&o| o == i).unwrap()).collect();
    let mut out: Vec<Piece> = order.iter().map(|&i| pieces[i].clone()).collect();
    for p in &mut out {
        for j in &mut p.over { *j = place[*j]; }
        if let Some((j, _)) = &mut p.beside { *j = place[*j]; }
    }
    Ok(Layers { pieces: out })
}

impl Layers {
    /// Settle every piece at rest, about where it is attached. A piece on the
    /// body lies over another by being further out, so `out` turns round the
    /// side it faces if its plate was laid face down.
    pub fn settle(&self, meshes: &mut [DirectMesh], root: impl Fn(&Piece) -> V3, out: impl Fn(&Piece, V3) -> Option<V3>) -> Vec<Settled> {
        for p in &self.pieces {
            let Some(out) = out(p, root(p)) else { continue };
            for &m in &p.meshes { if let Some(up) = &mut meshes[m].up { if dot(*up, out) < -0.2 * len(out) { *up = scale(*up, -1.0); } } }
        }
        let flat: Vec<Sheet> = self.pieces.iter().map(|p| Sheet::of(&p.meshes.iter().map(|&m| &meshes[m]).collect::<Vec<_>>()).expect("checked when resolved")).collect();
        // Each piece turns so that its side toward a neighbor below rises:
        // about its length, for ones that lie side by side like feathers, or
        // across it, for ones that follow each other like scales down a back.
        let lean: Vec<[Option<(V3, V3)>; 2]> = self.pieces.iter().enumerate().map(|(i, p)| {
            let Some((j, over)) = p.beside else { return [None; 2] };
            let middle = |s: &Sheet| { let (l, h) = bounds(s.points.iter().copied()); scale(add(l, h), 0.5) };
            let (from, me, other) = (root(p), middle(&flat[i]), middle(&flat[j]));
            let line = sub(me, from);
            if len(line) < 1e-9 { return [None; 2]; }
            [norm(line), norm(cross(flat[i].up, line))].map(|axis| {
                let way = dot(cross(axis, sub(other, me)), flat[i].up) * if over { 1.0 } else { -1.0 };
                (way.abs() > 1e-12).then(|| (from, scale(axis, way.signum())))
            })
        }).collect();
        let turned = |i: usize, (about, angle): (usize, f64)| match lean[i][about] {
            Some((from, axis)) if angle > 0.0 => { let q = quat_axis_angle(axis, angle.to_radians()); flat[i].moved(quat_rotate(q, flat[i].up), |v| add(from, quat_rotate(q, sub(v, from)))) }
            _ => flat[i].clone(),
        };
        // The furthest a row piles up when all of it leans alike.
        let pile = |row: &[usize], by: (usize, f64)| {
            let mut done: std::collections::BTreeMap<usize, Sheet> = Default::default();
            row.iter().map(|&i| {
                let s = turned(i, by);
                let by = clear(&s, self.pieces[i].over.iter().filter_map(|j| done.get(j)), self.pieces[i].gap);
                done.insert(i, s.moved(s.up, |v| add(v, scale(s.up, by))));
                by
            }).fold(0.0, f64::max)
        };
        let mut leans = vec![(0, 0.0); self.pieces.len()];
        for name in self.pieces.iter().filter(|p| p.beside.is_some()).map(|p| &p.layer).collect::<std::collections::BTreeSet<_>>() {
            let row: Vec<usize> = (0..self.pieces.len()).filter(|&i| self.pieces[i].layer == *name).collect();
            let (gap, fixed) = (self.pieces[row[0]].gap, self.pieces[row[0]].tilt);
            // Down their length, both where they are attached and as a whole.
            let middle = |i: usize| { let (l, h) = bounds(flat[i].points.iter().copied()); scale(add(l, h), 0.5) };
            let follows = row.iter().all(|&i| self.pieces[i].beside.is_some_and(|(j, _)| {
                let (from, me) = (root(&self.pieces[i]), middle(i));
                let along = norm(sub(me, from));
                [sub(root(&self.pieces[j]), from), sub(middle(j), me)].iter().all(|to| dot(along, *to).abs() > 0.7 * len(*to))
            }));
            let about = follows as usize;
            let angle = fixed.unwrap_or_else(|| {
                let tried: Vec<f64> = (0..=LEAN).map(|k| pile(&row, (about, 2.0 * k as f64))).collect();
                // Past the least angle that does, more only opens the row up.
                let enough = tried.iter().copied().fold(f64::INFINITY, f64::min) + gap;
                let k = tried.iter().position(|p| *p <= enough).unwrap_or(0);
                let (mut low, mut high) = (2.0 * k.saturating_sub(1) as f64, 2.0 * k as f64);
                for _ in 0..4 { let mid = 0.5 * (low + high); if pile(&row, (about, mid)) <= enough { high = mid; } else { low = mid; } }
                high
            });
            for i in row { if lean[i][about].is_some() { leans[i] = (about, angle); } }
        }
        let mut sheets: Vec<Sheet> = vec![];
        self.pieces.iter().enumerate().map(|(i, p)| {
            let sheet = turned(i, leans[i]);
            let by = clear(&sheet, p.over.iter().map(|&j| &sheets[j]), p.gap);
            let step = scale(sheet.up, by);
            let sheet = sheet.moved(sheet.up, |v| add(v, step));
            if by > 0.0 || leans[i].1 > 0.0 {
                let mut at = sheet.points.iter();
                for &m in &p.meshes {
                    for (v, q) in meshes[m].positions.chunks_exact_mut(3).zip(&mut at) { for k in 0..3 { v[k] = q[k] as f32; } }
                    meshes[m].up = Some(sheet.up);
                }
            }
            sheets.push(sheet);
            // Only one whose tip lies on its neighbor clears it by opening.
            let hinge = lean[i][1].filter(|(from, axis)| leans[i].0 == 1 && {
                let (l, h) = bounds(sheets[i].points.iter().copied());
                dot(cross(*axis, sub(scale(add(l, h), 0.5), *from)), sheets[i].up) > 0.0
            }).map(|(_, axis)| axis);
            Settled { tilt: leans[i].1, lift: by, hinge }
        }).collect()
    }
}

impl Layout {
    /// The names of the layers, in order.
    pub fn layer_names(&self) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for p in &self.layers.pieces { if !p.layer.is_empty() && !out.contains(&p.layer) { out.push(p.layer.clone()); } }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(tilt: f64, at: V3) -> Sheet {
        let q = quat_axis_angle([0.0, 1.0, 0.0], tilt.to_radians());
        let points = [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0]].map(|p| add(at, quat_rotate(q, p))).to_vec();
        Sheet::new(points, &[[0, 1, 2], [0, 2, 3]], quat_rotate(q, [0.0, 0.0, 1.0]))
    }

    #[test]
    fn the_lift_is_the_deepest_place_where_one_covers_the_other() {
        let base = sheet(0.0, [0.0; 3]);
        let lift = |a: &Sheet, b: &Sheet| lift(a, b, -10.0);
        assert!((lift(&sheet(0.0, [0.5, 0.5, -0.3]), &base).unwrap() - 0.3).abs() < 1e-12);
        assert!((lift(&sheet(0.0, [0.5, 0.5, 0.3]), &base).unwrap() + 0.3).abs() < 1e-12);
        assert!(lift(&sheet(0.0, [2.5, 0.0, 0.0]), &base).is_none(), "side by side");
        assert!(lift(&sheet(80.0, [0.0; 3]), &base).is_none(), "standing up");
        // Tilted about its middle, it dips under one edge: at the edge of the base, not at its own.
        let t = sheet(20.0, [0.5, 0.0, 0.0]);
        let by = lift(&t, &base).unwrap();
        let up = t.moved(t.up, |p| add(p, scale(t.up, by)));
        assert!(by > 0.0 && lift(&up, &base).unwrap().abs() < 1e-9);
        // A small one in the middle of a large one has no corner of the other inside it.
        let small = base.moved(base.up, |p| [0.1 * p[0], 0.1 * p[1], -0.2]);
        assert!((lift(&small, &base).unwrap() - 0.2).abs() < 1e-12 && (lift(&base, &small).unwrap() + 0.2).abs() < 1e-12);
        // Two long strips that cross: no corner of either is over the other.
        let (x, y) = (base.moved(base.up, |p| [5.0 * p[0], 0.1 * p[1], 0.0]), base.moved(base.up, |p| [0.1 * p[0], 5.0 * p[1], -0.4]));
        assert!((lift(&y, &x).unwrap() - 0.4).abs() < 1e-12);
    }
}
