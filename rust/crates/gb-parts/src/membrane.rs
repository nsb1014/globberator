//! A thin membrane spanned between two ordered rails of anchors.
//!
//! The patch grid runs `columns` steps along the rails (by arc length on
//! each rail, with a column on every anchor) and `rows` steps across, from rail A to rail B. Each grid point
//! is skinned by blending its two rail points' weights across the patch; a
//! rail point blends its neighbouring anchors' weights along the rail. The
//! surface is a closed slab `thickness` thick (thicker toward the two free
//! edges that join the rails' ends, by `edge`), built as a direct mesh so
//! voxel fusion cannot erase it. `billow` bows the middle of each span along
//! the patch normal by that fraction of the span.
//!
//! A closed sheet is a ring: its rails end where they start, the last column
//! lies on the first and the faces join there, with no free edge.
//!
//! [`check`] reads a posed mid-surface grid and reports crossed rails,
//! inverted faces and collapsed spans, so the same test runs at rest (in the
//! layout) and at folded and extended poses (on the export).
use crate::DirectMesh;
use gb_core::math::*;

/// One resolved anchor on a rail.
#[derive(Clone, Debug)]
pub struct RailPoint { pub point: V3, pub weights: Vec<(String, f64)> }

#[derive(Clone, Debug)]
pub struct Spec {
    pub thickness: f64,
    pub edge: f64,
    pub columns: usize,
    pub rows: usize,
    pub billow: f64,
    pub tone: Option<f64>,
    /// Mid-span support: a bone the rails share (their nearest common
    /// ancestor) and the share of the skin it takes at the middle row,
    /// falling to zero on each rail. Two branches that turn opposite ways
    /// carry a vertex weighted half to each in the same direction (the
    /// linear-blend lever), so the free edge bows; the shared bone holds it.
    pub support: Option<(String, f64)>,
    /// The rails are loops, each given with its first point again at the end.
    pub closed: bool,
}

/// The mid-surface grid: `(columns + 1) * (rows + 1)` points, row-major
/// (index `r * (columns + 1) + c`), with their weights and half-thickness.
#[derive(Clone, Debug)]
pub struct Grid { pub columns: usize, pub rows: usize, pub closed: bool, pub points: Vec<V3>, pub weights: Vec<Vec<(String, f64)>>, pub half: Vec<f64> }

impl Grid {
    pub fn index(&self, c: usize, r: usize) -> usize { r * (self.columns + 1) + c }
    pub fn len(&self) -> usize { self.points.len() }
    pub fn is_empty(&self) -> bool { self.points.is_empty() }
}

fn merge(out: &mut Vec<(String, f64)>, w: &[(String, f64)], k: f64) {
    if k <= 0.0 { return; }
    for (n, x) in w {
        match out.iter_mut().find(|(m, _)| m == n) { Some(e) => e.1 += k * x, None => out.push((n.clone(), k * x)) }
    }
}

fn normalized(mut w: Vec<(String, f64)>) -> Vec<(String, f64)> {
    w.retain(|(_, x)| *x > 1e-9);
    let s: f64 = w.iter().map(|(_, x)| x).sum();
    for e in &mut w { e.1 /= s; }
    w
}

/// Arc length at each of the `n + 1` columns: even, but for the column nearest
/// each anchor, which sits on it so that the sheet does not cut its corner.
fn stops(arc: &[f64], n: usize) -> Vec<f64> {
    let (total, last) = (*arc.last().unwrap(), arc.len() - 1);
    // Too few columns to give each anchor its own.
    if last > n { return (0..=n).map(|i| total * i as f64 / n as f64).collect(); }
    let mut at = vec![0];
    for (k, s) in arc.iter().enumerate().take(last).skip(1) {
        let near = (s / total.max(1e-12) * n as f64).round() as usize;
        at.push(near.clamp(at[k - 1] + 1, n - (last - k)));
    }
    at.push(n);
    let mut out = vec![0.0];
    for k in 0..last { for i in at[k] + 1..=at[k + 1] {
        out.push(arc[k] + (arc[k + 1] - arc[k]) * (i - at[k]) as f64 / (at[k + 1] - at[k]) as f64);
    } }
    out
}

/// A rail sampled at `n + 1` points along its length, with weights.
fn sample(rail: &[RailPoint], n: usize) -> Vec<(V3, Vec<(String, f64)>)> {
    let mut arc = vec![0.0];
    for w in rail.windows(2) { arc.push(arc.last().unwrap() + len(sub(w[1].point, w[0].point))); }
    stops(&arc, n).into_iter().map(|s| {
        let k = (0..rail.len() - 1).find(|&k| s <= arc[k + 1] + 1e-12).unwrap_or(rail.len() - 2);
        let seg = (arc[k + 1] - arc[k]).max(1e-12);
        let t = ((s - arc[k]) / seg).clamp(0.0, 1.0);
        let mut w = vec![];
        merge(&mut w, &rail[k].weights, 1.0 - t);
        merge(&mut w, &rail[k + 1].weights, t);
        (lerp3(rail[k].point, rail[k + 1].point, t), normalized(w))
    }).collect()
}

/// Area-weighted mean normal of a grid (unnormalized cross products summed).
pub fn mean_normal(columns: usize, rows: usize, p: &[V3]) -> V3 {
    let at = |c: usize, r: usize| p[r * (columns + 1) + c];
    let mut m = [0.0; 3];
    for r in 0..rows { for c in 0..columns {
        m = add(m, cross(sub(at(c + 1, r + 1), at(c, r)), sub(at(c, r + 1), at(c + 1, r))));
    } }
    m
}

/// The columns either side of one, across the join of a ring.
fn beside(c: usize, nc: usize, closed: bool) -> (usize, usize) {
    if closed { (if c == 0 { nc - 1 } else { c - 1 }, if c == nc { 1 } else { c + 1 }) } else { (c.saturating_sub(1), (c + 1).min(nc)) }
}

/// Per-point unit normals of a grid, oriented along `m`.
fn normals(g: &Grid, m: V3) -> Vec<V3> {
    let (nc, nr) = (g.columns, g.rows);
    (0..=nr).flat_map(|r| (0..=nc).map(move |c| (c, r))).map(|(c, r)| {
        let (before, after) = beside(c, nc, g.closed);
        let du = sub(g.points[g.index(after, r)], g.points[g.index(before, r)]);
        let dv = sub(g.points[g.index(c, (r + 1).min(nr))], g.points[g.index(c, r.saturating_sub(1))]);
        let n = cross(du, dv);
        let n = if len(n) > 1e-12 { norm(n) } else { norm(m) };
        // A ring's normals go all the way round, so no one direction is up.
        if !g.closed && dot(n, m) < 0.0 { scale(n, -1.0) } else { n }
    }).collect()
}

pub fn grid(rails: [&[RailPoint]; 2], spec: &Spec) -> Grid {
    let (nc, nr) = (spec.columns.max(1), spec.rows.max(1));
    let a = sample(rails[0], nc);
    let b = sample(rails[1], nc);
    let mut points = vec![];
    let mut weights = vec![];
    let mut half = vec![];
    for r in 0..=nr {
        let s = r as f64 / nr as f64;
        for c in 0..=nc {
            points.push(lerp3(a[c].0, b[c].0, s));
            let mut w = vec![];
            merge(&mut w, &a[c].1, 1.0 - s);
            merge(&mut w, &b[c].1, s);
            if let Some((bone, k)) = &spec.support {
                let share = (k * 4.0 * s * (1.0 - s)).clamp(0.0, 1.0);
                if share > 0.0 {
                    let mut held: Vec<(String, f64)> = normalized(w).into_iter().map(|(n, x)| (n, x * (1.0 - share))).collect();
                    merge(&mut held, &[(bone.clone(), 1.0)], share);
                    w = held;
                }
            }
            weights.push(normalized(w));
            // Thicker toward the free edges (the first and last columns).
            let e = if spec.closed { 0.0 } else { 1.0 - (c.min(nc - c) as f64).min(1.0) };
            half.push(0.5 * (spec.thickness + e * (spec.edge - spec.thickness).max(0.0)));
        }
    }
    let mut g = Grid { columns: nc, rows: nr, closed: spec.closed, points, weights, half };
    if spec.billow != 0.0 {
        let n = normals(&g, mean_normal(nc, nr, &g.points));
        for r in 0..=nr { for c in 0..=nc {
            let s = r as f64 / nr as f64;
            let span = len(sub(b[c].0, a[c].0));
            let k = g.index(c, r);
            g.points[k] = add(g.points[k], scale(n[k], spec.billow * 4.0 * s * (1.0 - s) * span));
        } }
    }
    g
}

/// The closed slab: the top sheet (vertices `0..n`), the bottom sheet
/// (`n..2n`), and walls round all four edges. Vertex `k` and `k + n` sit on
/// grid point `k`.
pub fn mesh(g: &Grid, tone: Option<f64>) -> DirectMesh {
    let n = g.len();
    let m = mean_normal(g.columns, g.rows, &g.points);
    let nrm = normals(g, m);
    let mut positions = vec![];
    for sign in [1.0, -1.0] {
        for k in 0..n {
            let p = add(g.points[k], scale(nrm[k], sign * g.half[k]));
            positions.extend([p[0] as f32, p[1] as f32, p[2] as f32]);
        }
    }
    let (nc, nr) = (g.columns, g.rows);
    // A ring's faces close on its first column; the last keeps its place in the grid.
    let v = |c: usize, r: usize| (r * (nc + 1) + if g.closed && c == nc { 0 } else { c }) as u32;
    let mut tris: Vec<[u32; 3]> = vec![];
    let quad = |t: &mut Vec<[u32; 3]>, a: u32, b: u32, c: u32, d: u32| { t.push([a, b, c]); t.push([a, c, d]); };
    for r in 0..nr { for c in 0..nc {
        let (a, b, cc, d) = (v(c, r), v(c + 1, r), v(c + 1, r + 1), v(c, r + 1));
        // Top faces along +normal (counter-clockwise seen from +m), bottom reversed.
        quad(&mut tris, a, b, cc, d);
        let o = n as u32;
        quad(&mut tris, a + o, d + o, cc + o, b + o);
    } }
    // Walls: walk the boundary once, joining top and bottom.
    let mut ring = vec![];
    for c in 0..nc { ring.push(v(c, 0)); }
    if !g.closed { for r in 0..nr { ring.push(v(nc, r)); } }
    let near = ring.len();
    for c in (1..=nc).rev() { ring.push(v(c, nr)); }
    if !g.closed { for r in (1..=nr).rev() { ring.push(v(0, r)); } }
    let o = n as u32;
    // A ring has two boundaries, one along each rail.
    let loops = if g.closed { vec![&ring[..near], &ring[near..]] } else { vec![&ring[..]] };
    for ring in loops { for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        quad(&mut tris, b, a, a + o, b + o);
    } }
    let verts: Vec<V3> = positions.chunks_exact(3).map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]).collect();
    let weights = (0..2 * n).map(|k| g.weights[k % n].clone()).collect();
    direct(&verts, &tris, weights, tone)
}

/// A membrane fault at one pose.
#[derive(Clone, Debug, PartialEq)]
pub struct Fault { pub code: &'static str, pub column: usize, pub row: Option<usize>, pub value: f64 }

/// Crossed rails, inverted faces and collapsed spans of a posed mid-surface
/// grid. A column whose width, measured across the patch and signed by the
/// patch's mean normal, turns negative means the rails crossed; a cell either
/// of whose two emitted triangles turns over while its column does not is
/// inverted; a span
/// shorter than `min_span` has collapsed.
pub fn check(columns: usize, rows: usize, closed: bool, p: &[V3], min_span: f64) -> Vec<Fault> {
    if closed { return check_ring(columns, rows, p, min_span); }
    let at = |c: usize, r: usize| p[r * (columns + 1) + c];
    // The patch's orientation: its mean normal, unless the patch folds back on
    // itself so far that the mean cancels; then the root column's.
    let quad = |c: usize, r: usize| cross(sub(at(c + 1, r + 1), at(c, r)), sub(at(c, r + 1), at(c + 1, r)));
    let total: f64 = (0..rows).flat_map(|r| (0..columns).map(move |c| (c, r))).map(|(c, r)| len(quad(c, r))).sum();
    let mut m = mean_normal(columns, rows, p);
    if len(m) < 0.25 * total { m = (0..rows).fold([0.0; 3], |acc, r| add(acc, quad(0, r))); }
    let m = if len(m) > 1e-15 { norm(m) } else { return vec![Fault { code: "membrane.collapsedSpan", column: 0, row: None, value: 0.0 }] };
    let mut out = vec![];
    let mut crossed = vec![false; columns + 1];
    for c in 0..=columns {
        let across = sub(at(c, rows), at(c, 0));
        let span = len(across);
        if span < min_span { out.push(Fault { code: "membrane.collapsedSpan", column: c, row: None, value: span }); continue; }
        let along = sub(at((c + 1).min(columns), 0), at(c.saturating_sub(1), 0));
        let along_b = sub(at((c + 1).min(columns), rows), at(c.saturating_sub(1), rows));
        let w = dot(cross(add(along, along_b), across), m);
        if w < 0.0 { crossed[c] = true; out.push(Fault { code: "membrane.crossedRails", column: c, row: None, value: w }); }
    }
    for r in 0..rows { for c in 0..columns {
        if crossed[c] || crossed[c + 1] { continue; }
        // Each emitted triangle on its own, as `mesh` splits the cell
        // (a, b, cc) and (a, cc, d): a quad's total area can stay positive
        // while one of its two triangles turns over.
        let (a, b, cc, d) = (at(c, r), at(c + 1, r), at(c + 1, r + 1), at(c, r + 1));
        let s = dot(cross(sub(b, a), sub(cc, a)), m).min(dot(cross(sub(cc, a), sub(d, a)), m));
        if s < 0.0 { out.push(Fault { code: "membrane.invertedFace", column: c, row: Some(r), value: s }); }
    } }
    out
}

/// The same faults on a ring, which faces every way, so there is no common
/// normal. Its rails cross where they run opposite ways beside each other; a
/// sharp corner that both turn is not a crossing. Each face is held against
/// its own column.
fn check_ring(columns: usize, rows: usize, p: &[V3], min_span: f64) -> Vec<Fault> {
    let at = |c: usize, r: usize| p[r * (columns + 1) + c];
    let mut out = vec![];
    let facing: Vec<V3> = (0..columns).map(|c| {
        let (a, b, cc, d) = (at(c, 0), at(c + 1, 0), at(c + 1, rows), at(c, rows));
        cross(sub(cc, a), sub(d, b))
    }).collect();
    let mut bad = vec![false; columns];
    for c in 0..columns {
        let span = len(sub(at(c, rows), at(c, 0)));
        if span < min_span { bad[c] = true; out.push(Fault { code: "membrane.collapsedSpan", column: c, row: None, value: span }); continue; }
        let turn = dot(sub(at(c + 1, 0), at(c, 0)), sub(at(c + 1, rows), at(c, rows)));
        if turn < 0.0 { bad[c] = true; out.push(Fault { code: "membrane.crossedRails", column: c, row: None, value: turn }); }
    }
    for r in 0..rows { for c in (0..columns).filter(|&c| !bad[c]) {
        let (a, b, cc, d) = (at(c, r), at(c + 1, r), at(c + 1, r + 1), at(c, r + 1));
        let s = dot(cross(sub(b, a), sub(cc, a)), facing[c]).min(dot(cross(sub(cc, a), sub(d, a)), facing[c]));
        if s < 0.0 { out.push(Fault { code: "membrane.invertedFace", column: c, row: Some(r), value: s }); }
    } }
    out
}

/// Orient the evaluated closed mesh outward after any reflection.
fn direct(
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
        up: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rail(points: &[V3], bone: &str) -> Vec<RailPoint> {
        points.iter().map(|&p| RailPoint { point: p, weights: vec![(bone.to_string(), 1.0)] }).collect()
    }
    fn spec() -> Spec { Spec { thickness: 0.01, edge: 0.01, columns: 6, rows: 4, billow: 0.0, tone: None, support: None, closed: false } }

    #[test]
    fn a_flat_patch_is_closed_blended_and_clean() {
        let a = rail(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]], "a");
        let b = rail(&[[0.0, 0.0, 1.0], [1.0, 0.0, 1.0]], "b");
        let g = grid([&a, &b], &spec());
        assert_eq!(g.len(), 7 * 5);
        assert!(check(g.columns, g.rows, false, &g.points, 0.02).is_empty());
        // Halfway across, half of each rail's bone.
        let w = &g.weights[g.index(3, 2)];
        assert!(w.iter().all(|(_, x)| (x - 0.5).abs() < 1e-12), "{w:?}");
        let m = mesh(&g, None);
        // Closed: every edge is shared by exactly two faces.
        let mut edges = std::collections::HashMap::new();
        for t in m.indices.chunks_exact(3) { for (x, y) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *edges.entry((x.min(y), x.max(y))).or_insert(0) += 1;
        } }
        assert!(edges.values().all(|&k| k == 2));
        // Thickness 0.01 across the sheet.
        let y: Vec<f32> = m.positions.chunks_exact(3).map(|p| p[1]).collect();
        let (lo, hi) = (y.iter().copied().fold(f32::INFINITY, f32::min), y.iter().copied().fold(f32::NEG_INFINITY, f32::max));
        assert!(((hi - lo) as f64 - 0.01).abs() < 1e-6);
    }

    /// One cell whose quad area and rails stay positive while one of the two
    /// triangles `mesh` emits turns over.
    #[test]
    fn a_single_flipped_triangle_is_an_inverted_face() {
        // Grid order (c, r): a = (0,0), b = (1,0), d = (0,1), cc = (1,1).
        let (a, b, d, cc) = ([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-0.2, 0.8, 0.0]);
        let quad = cross(sub(cc, a), sub(d, b));
        assert!(quad[2] > 0.0, "the quad's signed area stays positive");
        assert!(cross(sub(b, a), sub(cc, a))[2] > 0.0 && cross(sub(cc, a), sub(d, a))[2] < 0.0);
        let f = check(1, 1, false, &[a, b, d, cc], 0.02);
        assert_eq!(f.iter().map(|x| (x.code, x.column, x.row)).collect::<Vec<_>>(), [("membrane.invertedFace", 0, Some(0))], "{f:?}");
        // The same cell unflipped is clean.
        assert!(check(1, 1, false, &[a, b, d, [1.0, 1.0, 0.0]], 0.02).is_empty());
    }

    #[test]
    fn crossed_rails_inverted_faces_and_collapsed_spans_are_found() {
        let a = rail(&[[0.0, 0.0, 0.0], [1.0, 0.0, 1.0]], "a");
        let b = rail(&[[0.0, 0.0, 1.0], [1.0, 0.0, 0.0]], "b");
        let g = grid([&a, &b], &Spec { columns: 7, ..spec() });
        let f = check(g.columns, g.rows, false, &g.points, 0.02);
        assert!(f.iter().any(|x| x.code == "membrane.crossedRails"), "{f:?}");
        let a = rail(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]], "a");
        let b = rail(&[[0.0, 0.0, 0.5], [1.0, 0.0, 0.005]], "b");
        let g = grid([&a, &b], &spec());
        let f = check(g.columns, g.rows, false, &g.points, 0.02);
        assert_eq!(f.iter().map(|x| (x.code, x.column)).collect::<Vec<_>>(), [("membrane.collapsedSpan", 6)]);
        // Fold one interior row back over itself.
        let a = rail(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]], "a");
        let b = rail(&[[0.0, 0.0, 1.0], [1.0, 0.0, 1.0]], "b");
        let mut g = grid([&a, &b], &spec());
        let k = g.index(3, 2);
        g.points[k][0] += 0.4;
        let f = check(g.columns, g.rows, false, &g.points, 0.02);
        assert!(f.iter().any(|x| x.code == "membrane.invertedFace"), "{f:?}");
    }

    /// A tube and a flat collar both close without a seam, and a twist is found.
    #[test]
    fn a_ring_joins_its_ends() {
        let circle = |r: f64, z: f64, dir: f64, bone: &str| rail(&(0..=8).map(|k| {
            let a = dir * std::f64::consts::TAU * (k % 8) as f64 / 8.0;
            [r * a.cos(), r * a.sin(), z]
        }).collect::<Vec<_>>(), bone);
        for (r, z) in [(1.0, 1.0), (0.4, 0.0)] {
            let g = grid([&circle(1.0, 0.0, 1.0, "a"), &circle(r, z, 1.0, "b")], &Spec { columns: 16, closed: true, ..spec() });
            assert!(check(g.columns, g.rows, true, &g.points, 0.02).is_empty());
            let m = mesh(&g, None);
            let mut edges = std::collections::HashMap::new();
            for t in m.indices.chunks_exact(3) { for (x, y) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] { *edges.entry((x, y)).or_insert(0) += 1; } }
            assert!(edges.iter().all(|(&(x, y), &k)| k == 1 && edges.get(&(y, x)) == Some(&1)));
            // Same thickness at the join as anywhere.
            for k in 0..g.len() {
                let q = |i: usize| [0, 1, 2].map(|c| m.positions[3 * i + c] as f64);
                assert!((len(sub(q(k), q(k + g.len()))) - 0.01).abs() < 1e-6);
            }
        }
        // Three flat sides turn 120 degrees at each corner, and nothing crosses.
        let three = |z: f64| rail(&(0..=3).map(|k| { let a = std::f64::consts::TAU * (k % 3) as f64 / 3.0; [a.cos(), a.sin(), z] }).collect::<Vec<_>>(), "a");
        for columns in [3, 12] {
            let g = grid([&three(0.0), &three(1.0)], &Spec { columns, closed: true, ..spec() });
            let f = check(g.columns, g.rows, true, &g.points, 0.02);
            assert!(f.is_empty(), "{columns}: {f:?}");
        }
        // Half a turn between the rails pinches the middle.
        let mut half = circle(1.0, 1.0, 1.0, "b");
        half.pop();
        half.rotate_left(4);
        half.push(half[0].clone());
        let g = grid([&circle(1.0, 0.0, 1.0, "a"), &half], &Spec { columns: 16, closed: true, ..spec() });
        assert!(check(g.columns, g.rows, true, &g.points, 0.02).iter().any(|f| f.code == "membrane.crossedRails"));
        let g = grid([&circle(1.0, 0.0, 1.0, "a"), &circle(1.0, 1.0, -1.0, "b")], &Spec { columns: 16, closed: true, ..spec() });
        assert!(check(g.columns, g.rows, true, &g.points, 0.02).iter().any(|f| f.code == "membrane.crossedRails"));
    }

    /// Bent rails keep their corners, however the columns fall.
    #[test]
    fn every_anchor_has_a_column() {
        for n in 3..12 {
            let at = stops(&[0.0, 0.1, 0.13, 1.0], n);
            assert_eq!(at.len(), n + 1);
            assert!(at.windows(2).all(|w| w[1] > w[0]), "{at:?}");
            for a in [0.0, 0.1, 0.13, 1.0] { assert!(at.iter().any(|x| (x - a).abs() < 1e-12), "{a} {at:?}"); }
        }
        // Anchors already on columns change nothing, and too few columns stay even.
        assert!(stops(&[0.0, 0.5, 1.0], 4).iter().zip([0.0, 0.25, 0.5, 0.75, 1.0]).all(|(a, b)| (a - b).abs() < 1e-12));
        assert_eq!(stops(&[0.0, 0.1, 0.2, 1.0], 2), [0.0, 0.5, 1.0]);
    }
}
