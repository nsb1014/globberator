//! Finer clay in chosen places: grids of half the cell size, one inside the
//! other, meshed as one closed skin.
//!
//! A patch covers whole cells of the grid around it, which then have no surface
//! of their own. Skin crosses the border between the two along the coarser
//! grid's idea of it: the values on a patch's faces are the means of the coarser
//! corners, so both sides agree on where the surface passes. A quad is made round
//! every edge the surface crosses, from the vertices of the cells that touch it.
//! On a border two of those four are the same coarse cell, which leaves a triangle.
//! This is dual contouring's rule for octrees (Ju et al. 2002, "Dual Contouring of
//! Hermite Data"), with surface nets' vertices.
use crate::field::{Grid, Join, OUTSIDE};
use crate::mesh::{find, own_vertices, table, CORNERS, EDGES};
use crate::prim::{Bounds, Prim};
use crate::sculpt::{self, Kind, Op};
use anyhow::{bail, Result};
use gb_core::math::V3;
use std::collections::HashMap;

/// Eight times as fine is as far as it goes.
pub const MOST_LEVELS: u32 = 3;
/// Cells of each grid kept round the finer one inside it.
const RIM: i64 = 2;

/// A place that needs finer clay, and how many times to halve the cell there.
#[derive(Clone, Debug)]
pub struct Detail { pub name: String, pub bounds: Bounds, pub levels: u32 }

/// One finer grid. `lo` counts its own cells from the main grid's origin.
pub struct Patch {
    pub level: u32,
    pub voxel: f64,
    pub cells: [usize; 3],
    pub bounds: Bounds,
    lo: [i64; 3],
    parent: Option<usize>,
    /// Corner values, x fastest.
    values: Vec<f32>,
}

type Block = ([i64; 3], [i64; 3]);

fn merge(mut boxes: Vec<Block>) -> Vec<Block> {
    // Boxes that touch would border each other and not the grid around them.
    loop {
        let pair = (0..boxes.len()).flat_map(|i| (i + 1..boxes.len()).map(move |j| (i, j)))
            .find(|&(i, j)| (0..3).all(|k| boxes[i].0[k] - 2 * RIM <= boxes[j].1[k] && boxes[j].0[k] - 2 * RIM <= boxes[i].1[k]));
        let Some((i, j)) = pair else { return boxes };
        let b = boxes.remove(j);
        for k in 0..3 { boxes[i].0[k] = boxes[i].0[k].min(b.0[k]); boxes[i].1[k] = boxes[i].1[k].max(b.1[k]); }
    }
}

/// Where each finer grid lies: by level, those of a level apart from each other.
fn plan(grid: &Grid, details: &[Detail]) -> Vec<Patch> {
    let deepest = details.iter().map(|d| d.levels.min(MOST_LEVELS)).max().unwrap_or(0);
    // From the finest out, so each grid also holds the finer ones and a rim.
    let mut by_level: Vec<Vec<Block>> = vec![];
    for level in (1..=deepest).rev() {
        let cell = grid.voxel / (1u64 << (level - 1)) as f64;
        // In cells of the level above, which patches cover whole.
        let mut boxes: Vec<Block> = details.iter().filter(|d| d.levels.min(MOST_LEVELS) >= level && !d.bounds.is_empty()).map(|d| (
            [0, 1, 2].map(|k| ((d.bounds.min[k] - grid.origin[k]) / cell).floor().clamp(-1e9, 1e9) as i64),
            [0, 1, 2].map(|k| ((d.bounds.max[k] - grid.origin[k]) / cell).ceil().clamp(-1e9, 1e9) as i64))).collect();
        if let Some(inner) = by_level.last() {
            boxes.extend(inner.iter().map(|(lo, hi)| (lo.map(|v| v.div_euclid(2) - RIM), hi.map(|v| -(-v).div_euclid(2) + RIM))));
        }
        // Nothing lies on the main grid's own border, so cutting there loses no skin.
        // Each level is cut a cell further in, and stays inside the one around it.
        let scale = 1i64 << (level - 1);
        let inset = (1 + level as i64) * scale;
        let end = [0, 1, 2].map(|k| (grid.dims[k] as i64 - 1) * scale - inset);
        for b in &mut boxes { for k in 0..3 { b.0[k] = b.0[k].max(inset); b.1[k] = b.1[k].min(end[k]); } }
        boxes.retain(|b| (0..3).all(|k| b.0[k] < b.1[k]));
        by_level.push(merge(boxes));
    }
    by_level.reverse();
    let mut out: Vec<Patch> = vec![];
    for (i, boxes) in by_level.into_iter().enumerate() {
        let level = i as u32 + 1;
        for (lo, hi) in boxes {
            let parent = out.iter().position(|p| p.level + 1 == level && (0..3).all(|k| p.lo[k] < lo[k] && hi[k] < p.lo[k] + p.cells[k] as i64));
            if level > 1 && parent.is_none() { continue; }
            let cell = grid.voxel / (1u64 << (level - 1)) as f64;
            let at = |c: [i64; 3]| [0, 1, 2].map(|k| grid.origin[k] + c[k] as f64 * cell);
            out.push(Patch { level, voxel: 0.5 * cell, bounds: Bounds { min: at(lo), max: at(hi) }, cells: [0, 1, 2].map(|k| 2 * (hi[k] - lo[k]) as usize), lo: lo.map(|v| 2 * v), parent, values: vec![] });
        }
    }
    out
}

/// How many times the cell was halved where `p` is.
pub fn level(patches: &[Patch], p: V3) -> u8 { patches.iter().filter(|q| q.bounds.contains(p, 0.0)).map(|q| q.level as u8).max().unwrap_or(0) }

impl Patch {
    fn corners(&self) -> [usize; 3] { self.cells.map(|c| c + 1) }
    #[inline]
    fn at(&self, [x, y, z]: [usize; 3]) -> usize { let [nx, ny, _] = self.corners(); (z * ny + y) * nx + x }
    /// The cell of this patch that `c`, in its own cells from the origin, is.
    #[inline]
    fn cell(&self, c: [i64; 3]) -> Option<[usize; 3]> {
        let l = [0, 1, 2].map(|k| c[k] - self.lo[k]);
        (0..3).all(|k| l[k] >= 0 && l[k] < self.cells[k] as i64).then(|| l.map(|v| v as usize))
    }
    /// The cells of the grid around it that it covers.
    fn covers(&self, c: [i64; 3]) -> bool { (0..3).all(|k| 2 * c[k] >= self.lo[k] && 2 * c[k] < self.lo[k] + self.cells[k] as i64) }
}

/// The value at a corner of the main grid; None where a sparse grid has no surface near.
fn corner(grid: &Grid, c: [usize; 3]) -> Option<f32> {
    let [nx, ny, _] = grid.dims;
    match &grid.bricks {
        None => Some(grid.values[(c[2] * ny + c[1]) * nx + c[0]]),
        Some(b) => {
            use crate::sparse::{B, W};
            let i = [0, 1, 2].map(|k| (c[k] / B).min(b.dims[k] - 1));
            let r = [0, 1, 2].map(|k| c[k] - B * i[k]);
            b.values.get((i[2] * b.dims[1] + i[1]) * b.dims[0] + i[0])?.as_ref().map(|v| v[r[0] + W * (r[1] + W * r[2])])
        }
    }
}

/// Fill a finer grid for each place that asks for one. `ops` are the sculpt
/// operations already applied to `grid`.
pub fn sample(grid: &Grid, details: &[Detail], prims: &[Prim], joins: &[Join], ops: &[Op]) -> Result<Vec<Patch>> {
    let mut patches = plan(grid, details);
    for i in 0..patches.len() {
        let p = &patches[i];
        let place = |c: [i64; 3]| -> V3 { [0, 1, 2].map(|k| grid.origin[k] + c[k] as f64 * p.voxel) };
        let hi = [0, 1, 2].map(|k| p.lo[k] + p.cells[k] as i64);
        // Smoothing moves values by cells, so finer cells take more passes for the same effect.
        let square = 1usize << (2 * p.level);
        let ops: Vec<Op> = ops.iter().map(|o| Op { kind: match o.kind.clone() {
            Kind::Smooth { strength, iterations } => Kind::Smooth { strength, iterations: iterations.max(1) * square },
            Kind::Envelope { offset, iterations } => Kind::Envelope { offset, iterations: iterations * square },
            k => k,
        }, ..o.clone() }).collect();
        let need = sculpt::needed(&ops, &Bounds { min: place(p.lo), max: place(hi) }, grid.voxel, p.voxel);
        let from = [0, 1, 2].map(|k| p.lo[k].min(((need.min[k] - grid.origin[k]) / p.voxel).floor() as i64));
        let to = [0, 1, 2].map(|k| hi[k].max(((need.max[k] - grid.origin[k]) / p.voxel).ceil() as i64));
        let dims = [0, 1, 2].map(|k| (to[k] - from[k]) as usize + 1);
        let count = dims.iter().product::<usize>();
        if count > 64_000_000 { bail!("the finer clay takes a grid of {}×{}×{}, which is too large. Make the place in clay.detail smaller, or its voxel larger", dims[0], dims[1], dims[2]); }
        let mut fine = Grid { origin: place(from), dims, voxel: p.voxel, values: vec![OUTSIDE; count], bricks: None };
        fine.sample(prims, joins)?;
        if !ops.is_empty() { sculpt::apply(&mut fine, prims, &ops, false)?; }
        let n = p.corners();
        let skip = [0, 1, 2].map(|k| (p.lo[k] - from[k]) as usize);
        let mut values = Vec::with_capacity(n[0] * n[1] * n[2]);
        for z in 0..n[2] { for y in 0..n[1] {
            let row = ((z + skip[2]) * dims[1] + y + skip[1]) * dims[0] + skip[0];
            values.extend_from_slice(&fine.values[row..row + n[0]]);
        } }
        patches[i].values = values;
        join(grid, &mut patches, i);
    }
    Ok(patches)
}

/// Give a patch's faces the values that the coarser cells beyond them have there.
fn join(grid: &Grid, patches: &mut [Patch], i: usize) {
    let p = &patches[i];
    let n = p.corners();
    let around = |c: [usize; 3]| -> f32 {
        let g = [0, 1, 2].map(|k| (p.lo[k] + c[k] as i64) / 2);
        // Two grids sample the same field, so where a sparse one kept no value its own will do.
        match p.parent {
            Some(q) => { let q = &patches[q]; q.values[q.at([0, 1, 2].map(|k| (g[k] - q.lo[k]) as usize))] }
            None => corner(grid, g.map(|v| v as usize)).unwrap_or_else(|| p.values[p.at(c)]),
        }
    };
    let mut set: Vec<(usize, f32)> = vec![];
    for k in 0..3 { for side in [0, n[k] - 1] {
        let (u, v) = ((k + 1) % 3, (k + 2) % 3);
        for b in 0..n[v] { for a in 0..n[u] {
            let mut c = [0; 3];
            (c[k], c[u], c[v]) = (side, a, b);
            let ends = |x: usize| if x % 2 == 0 { [x, x] } else { [x - 1, x + 1] };
            let (us, vs) = (ends(a), ends(b));
            let f = [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(i, j)| { let mut e = c; e[u] = us[i]; e[v] = vs[j]; around(e) });
            let mut mean = f.iter().map(|x| *x as f64).sum::<f64>() / 4.0;
            // Where inside and outside corners alternate, the inside ones are kept apart.
            let inside = f.map(|x| x < 0.0);
            if inside[0] == inside[2] && inside[1] == inside[3] && inside[0] != inside[1] { mean = mean.max(1e-6 * p.voxel); }
            set.push((p.at(c), mean as f32));
        } }
    } }
    for (at, v) in set { patches[i].values[at] = v; }
}

/// The surface of the main grid with its patches: vertices and CCW quads, where a
/// triangle repeats its last corner.
pub fn nets(grid: &Grid, patches: &[Patch]) -> (Vec<f32>, Vec<u32>) {
    let t = table();
    let mut positions: Vec<f32> = vec![];
    let mut quads: Vec<u32> = vec![];
    // For each side of a quad, the line on a cell's face that it stands for.
    let mut sides: Vec<Option<Side>> = vec![];
    // For each grid, the cells with skin in them: first vertex and corner signs.
    let mut found: Vec<HashMap<[i64; 3], (u32, u8)>> = vec![HashMap::new(); patches.len() + 1];
    let inner = |g: usize| patches.iter().filter(move |p| p.parent.map_or(0, |q| q + 1) == g);
    let mut add = |g: usize, c: [i64; 3], voxel: f64, f: &[f64; 8]| {
        let mask = (0..8).fold(0u32, |m, i| m | u32::from(f[i] < 0.0) << i);
        if mask == 0 || mask == 255 || inner(g).any(|p| p.covers(c)) { return; }
        found[g].insert(c, ((positions.len() / 3) as u32, mask as u8));
        for piece in 0..t.count[mask as usize] {
            let (mut s, mut n) = ([0.0; 3], 0.0);
            for (e, [i, j]) in EDGES.into_iter().enumerate() {
                if t.edge[mask as usize][e] != piece { continue; }
                let u = f[i] / (f[i] - f[j]);
                for k in 0..3 { s[k] += CORNERS[i][k] as f64 + (CORNERS[j][k] as f64 - CORNERS[i][k] as f64) * u; }
                n += 1.0;
            }
            for k in 0..3 { positions.push((grid.origin[k] + (c[k] as f64 + s[k] / n) * voxel) as f32); }
        }
    };
    each_cell(grid, &mut |c, f| add(0, c.map(|v| v as i64), grid.voxel, f));
    for (i, p) in patches.iter().enumerate() {
        let [nx, ny, _] = p.corners();
        let offsets = CORNERS.map(|c| c[0] + nx * (c[1] + ny * c[2]));
        for z in 0..p.cells[2] { for y in 0..p.cells[1] { for x in 0..p.cells[0] {
            let base = p.at([x, y, z]);
            add(i + 1, [0, 1, 2].map(|k| p.lo[k] + [x, y, z][k] as i64), p.voxel, &offsets.map(|o| p.values[base + o] as f64));
        } } }
    }
    // Round the edge that leaves corner `c` of grid `g` along axis `k`: the cells that
    // touch it in order, and which of their own edges it is.
    let around: [[([i64; 3], usize); 4]; 3] = [
        [([0, -1, -1], 3), ([0, 0, -1], 2), ([0, 0, 0], 0), ([0, -1, 0], 1)],
        [([-1, 0, -1], 7), ([-1, 0, 0], 5), ([0, 0, 0], 4), ([0, 0, -1], 6)],
        [([-1, -1, 0], 11), ([0, -1, 0], 10), ([0, 0, 0], 8), ([-1, 0, 0], 9)],
    ];
    let mut edge = |g: usize, c: [i64; 3], k: usize, inside: bool| {
        // Each cell: its vertex, grid, place, corner signs and its own edge.
        let mut at = [(0u32, 0usize, [0i64; 3], 0u8, 0usize); 4];
        for (n, (step, e)) in around[k].into_iter().enumerate() {
            let cell = [0, 1, 2].map(|a| c[a] + step[a]);
            // A finer grid there makes the quads of this edge itself.
            if inner(g).any(|p| p.covers(cell)) { return; }
            let (g, cell, e) = if g == 0 || patches[g - 1].cell(cell).is_some() { (g, cell, Some(e)) } else { (patches[g - 1].parent.map_or(0, |q| q + 1), cell.map(|x| x.div_euclid(2)), None) };
            let (first, mask) = found[g][&cell];
            let e = e.unwrap_or_else(|| coarse_edge(c, k, cell, mask));
            at[n] = (first + t.edge[mask as usize][e] as u32, g, cell, mask, e);
        }
        // Where two are the same coarse cell there is no side between them.
        let mut ring: Vec<(u32, Side)> = Vec::with_capacity(4);
        for n in 0..4 {
            let (a, b) = (at[n], at[(n + 1) % 4]);
            if (a.1, a.2) == (b.1, b.2) { continue; }
            // The face between them is a face of the finer one.
            let fine = if a.1 == g { a } else { b };
            let (from, to) = (around[k][n].0, around[k][(n + 1) % 4].0);
            let axis = (0..3).find(|&x| from[x] != to[x]).unwrap();
            // Which of its two faces along that axis: the edge lies on both.
            let high = CORNERS[EDGES[fine.4][0]][axis];
            ring.push((a.0, side(fine.1, fine.2, fine.3, fine.4, axis, high)));
        }
        if !inside {
            let n = ring.len();
            ring = (0..n).map(|i| (ring[(n - i) % n].0, ring[n - 1 - i].1)).collect();
        }
        if ring.len() < 3 { return; }
        for n in 0..4 {
            let (v, s) = ring[n.min(ring.len() - 1)];
            quads.push(v);
            // A triangle's last corner stands twice, and its side goes with the second.
            sides.push((ring.len() == 4 || n != 2).then_some(s));
        }
    };
    for g in 0..=patches.len() {
        if g == 0 {
            each_cell(grid, &mut |c, f| {
                if c.contains(&0) { return; }
                for (k, far) in [1, 2, 4].into_iter().enumerate() {
                    if (f[0] < 0.0) != (f[far] < 0.0) { edge(0, c.map(|v| v as i64), k, f[0] < 0.0); }
                }
            });
            continue;
        }
        let p = &patches[g - 1];
        let n = p.corners();
        for z in 0..n[2] { for y in 0..n[1] { for x in 0..n[0] {
            let c = [x, y, z];
            let inside = p.values[p.at(c)] < 0.0;
            for k in 0..3 {
                let mut d = c;
                d[k] += 1;
                if d[k] < n[k] && inside != (p.values[p.at(d)] < 0.0) { edge(g, [0, 1, 2].map(|a| p.lo[a] + c[a] as i64), k, inside); }
            }
        } } }
    }
    sew(&mut positions, &mut quads, &sides);
    (positions, quads)
}

/// Where a side of a quad crosses from one cell to the next: a grid, the axis and place
/// of the cell face, and on a face the skin crosses twice, which of the two lines.
type Side = (usize, usize, [i64; 3], usize);

fn side(g: usize, cell: [i64; 3], mask: u8, e: usize, axis: usize, high: usize) -> Side {
    let mut place = cell;
    place[axis] += high as i64;
    let inside = |i: usize| (mask >> i) & 1 == 1;
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let corner = |a: usize, b: usize| (0..8).find(|&i| CORNERS[i][axis] == high && CORNERS[i][u] == a && CORNERS[i][v] == b).unwrap();
    let f = [corner(0, 0), corner(1, 0), corner(1, 1), corner(0, 1)].map(inside);
    // Each line goes round an inside corner.
    let line = if f[0] == f[2] && f[1] == f[3] && f[0] != f[1] {
        let i = EDGES[e].into_iter().find(|&i| inside(i)).unwrap();
        1 + CORNERS[i][u] + 2 * CORNERS[i][v]
    } else { 0 };
    (g, axis, place, line)
}

/// Join quads at the lines they share, and only there: sheets that merely touch get
/// vertices of their own, and every edge has two faces.
fn sew(positions: &mut Vec<f32>, quads: &mut Vec<u32>, sides: &[Option<Side>]) {
    let next = |c: usize| c - c % 4 + (c + 1) % 4;
    let mut lines: Vec<(Side, u32)> = sides.iter().enumerate().filter_map(|(c, s)| s.map(|s| (s, c as u32))).collect();
    lines.sort_unstable();
    let mut parent: Vec<u32> = (0..quads.len()).map(|c| if c % 4 == 3 && sides[c - 1].is_none() { c as u32 - 1 } else { c as u32 }).collect();
    let mut pairs = Vec::with_capacity(lines.len() / 2);
    for group in lines.chunk_by(|a, b| a.0 == b.0) {
        let &[(_, a), (_, b)] = group else { continue };
        let (a, b) = (a as usize, b as usize);
        for (x, y) in [(a, next(b)), (next(a), b)] {
            let (rx, ry) = (find(&mut parent, x as u32), find(&mut parent, y as u32));
            if rx != ry { parent[rx.max(ry) as usize] = rx.min(ry); }
        }
        pairs.push((a, b));
    }
    own_vertices(positions, quads, &mut parent);
    // Two lines between the same two vertices would be one edge with four faces, so
    // all but the first get a vertex halfway.
    let mut seen: std::collections::HashSet<(u32, u32)> = Default::default();
    let mut halfway: HashMap<usize, u32> = HashMap::new();
    for (a, b) in pairs {
        let (p, q) = (quads[a], quads[next(a)]);
        if seen.insert((p.min(q), p.max(q))) { continue; }
        let m = (positions.len() / 3) as u32;
        for k in 0..3 { positions.push(0.5 * (positions[3 * p as usize + k] + positions[3 * q as usize + k])); }
        halfway.insert(a, m);
        halfway.insert(b, m);
    }
    if halfway.is_empty() { return; }
    let mut out = Vec::with_capacity(quads.len());
    for (i, q) in quads.chunks_exact(4).enumerate() {
        if (0..4).all(|k| !halfway.contains_key(&(4 * i + k))) { out.extend_from_slice(q); continue; }
        let mut ring: Vec<u32> = vec![];
        for k in 0..4 {
            if sides[4 * i + k].is_none() { continue; }
            ring.push(q[k]);
            ring.extend(halfway.get(&(4 * i + k)));
        }
        let m = (positions.len() / 3) as u32;
        for k in 0..3 { let s: f32 = ring.iter().map(|&v| positions[3 * v as usize + k]).sum(); positions.push(s / ring.len() as f32); }
        for n in 0..ring.len() { out.extend_from_slice(&[ring[n], ring[(n + 1) % ring.len()], m, m]); }
    }
    *quads = out;
}

/// Which edge of the coarse cell `big` stands for a finer edge on its border: the
/// one it is half of, or else one that the same piece of skin crosses.
fn coarse_edge(c: [i64; 3], k: usize, big: [i64; 3], mask: u8) -> usize {
    // Twice the place of the edge's middle, in the coarse cell's own corners from 0 to 4.
    let m = [0, 1, 2].map(|a| 2 * (c[a] - 2 * big[a]) + i64::from(a == k));
    let crosses = |e: usize| { let [i, j] = EDGES[e]; (mask >> i) & 1 != (mask >> j) & 1 };
    let far = |e: usize| {
        let [i, j] = EDGES[e];
        (0..3).map(|a| { let (p, q) = (4 * CORNERS[i][a] as i64, 4 * CORNERS[j][a] as i64); (p.min(q) - m[a]).max(m[a] - p.max(q)).max(0).pow(2) }).sum::<i64>()
    };
    // Only edges of the faces it lies on can carry the same piece.
    let on = |e: usize| (0..3).all(|a| a == k || (m[a] != 0 && m[a] != 4) || EDGES[e].iter().all(|&i| 4 * CORNERS[i][a] as i64 == m[a]));
    (0..12).filter(|&e| crosses(e) && on(e)).min_by_key(|&e| far(e)).unwrap_or(0)
}

/// Each cell of the main grid that could hold skin, with its corner values.
fn each_cell(grid: &Grid, look: &mut dyn FnMut([usize; 3], &[f64; 8])) {
    let [nx, ny, nz] = grid.dims;
    let Some(bricks) = &grid.bricks else {
        let offsets = CORNERS.map(|c| c[0] + nx * (c[1] + ny * c[2]));
        for z in 0..nz - 1 { for y in 0..ny - 1 { for x in 0..nx - 1 {
            let f = offsets.map(|o| grid.values[x + nx * (y + ny * z) + o] as f64);
            let inside = f.iter().filter(|v| **v < 0.0).count();
            if inside > 0 && inside < 8 { look([x, y, z], &f); }
        } } }
        return;
    };
    use crate::sparse::{B, W};
    let offsets = CORNERS.map(|c| c[0] + W * (c[1] + W * c[2]));
    for (i, v) in bricks.values.iter().enumerate() {
        let Some(v) = v else { continue };
        let at = [i % bricks.dims[0], (i / bricks.dims[0]) % bricks.dims[1], i / (bricks.dims[0] * bricks.dims[1])];
        for z in 0..B { for y in 0..B { for x in 0..B {
            let c = [0, 1, 2].map(|k| at[k] * B + [x, y, z][k]);
            if (0..3).any(|k| c[k] + 1 >= grid.dims[k]) { continue; }
            let f = offsets.map(|o| v[x + W * (y + W * z) + o] as f64);
            let inside = f.iter().filter(|v| **v < 0.0).count();
            if inside > 0 && inside < 8 { look(c, &f); }
        } } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::primitive_bounds;
    use crate::mesh::{mesh_field, mesh_nested, signed_volume, triangulate};
    use crate::sculpt::Mask;

    fn hash(x: i64, y: i64, z: i64, seed: i64) -> f32 {
        let mut h = (x.wrapping_mul(73856093) ^ y.wrapping_mul(19349663) ^ z.wrapping_mul(83492791) ^ seed.wrapping_mul(2654435761)) as u64;
        h ^= h >> 13; h = h.wrapping_mul(0x9E37_79B9_7F4A_7C15); h ^= h >> 29;
        (h % 10007) as f32 / 10007.0 - 0.5
    }

    /// Every edge has one triangle each way, and every vertex one fan.
    fn closed(tris: &[u32], what: &str) {
        let mut next: HashMap<(u32, u32), u32> = HashMap::new();
        let mut around: HashMap<u32, usize> = HashMap::new();
        for t in tris.chunks_exact(3) {
            for k in 0..3 {
                assert!(next.insert((t[k], t[(k + 1) % 3]), t[(k + 2) % 3]).is_none(), "{what}: an edge is used twice the same way");
                *around.entry(t[k]).or_default() += 1;
            }
        }
        for (a, b) in next.keys() { assert!(next.contains_key(&(*b, *a)), "{what}: an open edge"); }
        let mut from: HashMap<u32, u32> = HashMap::new();
        for (a, b) in next.keys() { from.insert(*a, *b); }
        for (v, count) in around {
            let (mut at, mut steps) = (from[&v], 0);
            loop { at = next[&(v, at)]; steps += 1; if at == from[&v] || steps > count { break; } }
            assert_eq!(steps, count, "{what}: vertex {v} joins two fans");
        }
    }

    fn place(name: &str, min: V3, max: V3, levels: u32) -> Detail { Detail { name: name.into(), bounds: Bounds { min, max }, levels } }

    #[test]
    fn noise_is_closed_across_every_border() {
        // Noise crosses the borders in every way two grids can meet.
        for seed in 0..12 {
            let n = 34usize;
            let mut grid = Grid { origin: [0.0; 3], dims: [n; 3], voxel: 1.0, values: vec![1.0; n * n * n], bricks: None };
            for z in 2..n - 2 { for y in 2..n - 2 { for x in 2..n - 2 { grid.values[(z * n + y) * n + x] = hash(x as i64, y as i64, z as i64, seed); } } }
            let mut patches = plan(&grid, &[place("a", [7.2, 8.0, 7.0], [11.0, 11.5, 12.0], 3), place("b", [24.0; 3], [27.0; 3], 1)]);
            assert_eq!(patches.iter().map(|p| p.level).collect::<Vec<_>>(), [1, 1, 2, 3]);
            for i in 0..patches.len() {
                let c = patches[i].corners();
                patches[i].values = (0..c[0] * c[1] * c[2]).map(|v| hash(v as i64, i as i64, 7, seed)).collect();
                join(&grid, &mut patches, i);
            }
            let (positions, quads) = nets(&grid, &patches);
            closed(&triangulate(&positions, &quads), &format!("seed {seed}"));
        }
    }

    fn body() -> Vec<Prim> {
        let axes = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
        // Two thin fingers that a coarse grid can't hold, on a body.
        vec![Prim::ellipsoid([0.; 3], axes, [0.3, 0.2, 0.2]), Prim::round_cone([0.25, 0.0, 0.03], [0.5, 0.0, 0.05], 0.025, 0.012), Prim::round_cone([0.25, 0.0, -0.03], [0.5, 0.0, -0.05], 0.025, 0.012)]
    }

    #[test]
    fn a_fine_place_is_nearer_the_shape_and_the_rest_is_as_it_was() {
        let prims = body();
        for voxel in [0.03, 0.0016] {
            // The second is fine enough for the sparse grid.
            let b = primitive_bounds(&prims, voxel);
            let mut grid = Grid::new(Bounds::padded(b.min, b.max, 4.0 * voxel), voxel).unwrap();
            assert_eq!(grid.bricks.is_some(), voxel < 0.01);
            grid.sample(&prims, &[]).unwrap();
            let place = place("tips", [0.44, -0.03, -0.08], [0.52, 0.03, 0.08], if voxel < 0.01 { 1 } else { 2 });
            let patches = sample(&grid, &[place.clone()], &prims, &[], &[]).unwrap();
            let (plain, fine) = (mesh_field(&grid, 3), mesh_nested(&grid, &patches, 3));
            closed(&fine.indices, &format!("voxel {voxel}"));
            let off = |m: &crate::ClayMesh| m.positions.chunks_exact(3).map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]).filter(|p| place.bounds.contains(*p, 0.0))
                .map(|p| prims.iter().map(|q| q.sdf(p)).fold(f64::MAX, f64::min).abs()).fold((0.0f64, 0usize), |a, d| (a.0.max(d), a.1 + 1));
            let (a, b) = (off(&plain), off(&fine));
            assert!(b.1 > 3 * a.1 && b.0 < 0.5 * a.0.max(0.012 * voxel / 0.03), "{voxel}: {a:?} {b:?}");
            // Far from it, every vertex is one the plain mesh has.
            let far = |m: &crate::ClayMesh| { let mut v: Vec<[u32; 3]> = m.positions.chunks_exact(3).filter(|p| p[0] < 0.0).map(|p| [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()]).collect(); v.sort_unstable(); v };
            assert_eq!(far(&plain), far(&fine));
        }
    }

    #[test]
    fn a_sculpted_place_is_the_same_shape_when_finer() {
        let prims = vec![Prim::ellipsoid([0.; 3], [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]], [0.3, 0.2, 0.2])];
        let op = |id: &str, kind, r| Op { id: id.into(), kind, mask: Mask::Sphere { c: [0.3, 0.0, 0.0], r }, falloff: 0.05, protect: vec![], origin: [0.3, 0.0, 0.0], axes: [[0., 1., 0.], [0., 0., 1.], [1., 0., 0.]] };
        // The grab brings skin into the fine place from outside it.
        for ops in [vec![op("pull", Kind::Grab([0.12, 0.0, 0.0]), 0.05)], vec![op("bump", Kind::Inflate(0.04), 0.03), op("smooth", Kind::Smooth { strength: 0.6, iterations: 12 }, 0.12)]] {
            let build = |voxel: f64, detail: &[Detail]| {
                let mut grid = Grid::new_dense(Bounds { min: [-0.5; 3], max: [0.6; 3] }, voxel).unwrap();
                grid.sample(&prims, &[]).unwrap();
                sculpt::apply(&mut grid, &prims, &ops, false).unwrap();
                let patches = sample(&grid, detail, &prims, &[], &ops).unwrap();
                mesh_nested(&grid, &patches, 0)
            };
            let tip = |m: &crate::ClayMesh| m.positions.chunks_exact(3).map(|p| p[0]).fold(0.0, f32::max);
            let coarse = build(0.01, &[]);
            let fine = build(0.01, &[place("tip", [0.36, -0.05, -0.05], [0.5, 0.05, 0.05], 2)]);
            closed(&fine.indices, &ops[0].id);
            assert!((tip(&coarse) - tip(&fine)).abs() < 0.005, "{} {} {}", ops[0].id, tip(&coarse), tip(&fine));
            let v = |m: &crate::ClayMesh| signed_volume(&m.positions, &m.indices);
            assert!((v(&coarse) / v(&fine) - 1.0).abs() < 0.005, "{} {}", v(&coarse), v(&fine));
        }
    }
}
