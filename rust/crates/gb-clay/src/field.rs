//! Sample primitives onto a regular f32 grid with smooth union, in primitive
//! order. Each primitive touches only the cells inside its padded box; slabs
//! along z are filled in parallel, so results are deterministic.
use crate::prim::{Bounds, Prim, Role};
use anyhow::Result;
use gb_core::diagnostic::Diagnostic;
use serde_json::json;
use rayon::prelude::*;

pub const OUTSIDE: f32 = 1e3;

/// The shortcut is only offered when every actual lattice corner is in
/// the supported coordinate range. Joined scratch fields inherit this gate.
pub(crate) fn steady_grid(origin: [f64; 3], dims: [usize; 3], voxel: f64) -> bool {
    let limit = crate::prim::STEADY_LIMIT;
    voxel.is_finite() && voxel > 0.0 && voxel <= 2.0 * limit && (0..3).all(|i| {
        dims[i] > 0 && [origin[i], origin[i] + (dims[i] - 1) as f64 * voxel]
            .iter().all(|v| v.is_finite() && v.abs() <= limit)
    })
}

/// Quadratic smooth minimum; k <= 0 is a hard union.
#[inline]
pub fn smin(a: f64, b: f64, k: f64) -> f64 {
    if k <= 0.0 { return a.min(b); }
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

/// How an appendage's clay group joins everything before it: a smooth union
/// with the group's blend radius `k` at its root, fading to a hard union
/// past it, so a limb fillets into the body where it grows from it and
/// nowhere else (a leg lying near the chest wall does not web to it).
/// `root` is the root joint, `axis` the unit direction out along the first
/// bone; the blend is full up to `reach` along the axis and fades over `k`
/// to `floor`, a fillet of a voxel or two that softens a seam where shapes
/// cross without webbing across any gap wider than it.
#[derive(Clone, Debug)]
pub struct Join { pub group: u32, pub root: [f64; 3], pub axis: [f64; 3], pub reach: f64, pub k: f64, pub floor: f64 }

impl Join {
    #[inline]
    pub fn k_at(&self, p: [f64; 3]) -> f64 {
        let t = (p[0] - self.root[0]) * self.axis[0] + (p[1] - self.root[1]) * self.axis[1] + (p[2] - self.root[2]) * self.axis[2];
        if t <= self.reach { return self.k; }
        let floor = self.floor.min(self.k);
        let s = 1.0 - (t - self.reach) / self.k.max(1e-9);
        if s <= 0.0 { floor } else { floor + (self.k - floor) * s * s * (3.0 - 2.0 * s) }
    }
}

impl Join {
    /// How much this appendage shares with the rest at `p`: 1 up to `reach`
    /// along the axis, easing to 0 over `fade` past it. Skinning uses it so a
    /// vertex takes weight across the join only where the clay blends.
    #[inline]
    pub fn share(&self, p: [f64; 3], fade: f64) -> f64 {
        let t = (p[0] - self.root[0]) * self.axis[0] + (p[1] - self.root[1]) * self.axis[1] + (p[2] - self.root[2]) * self.axis[2];
        if t <= self.reach { return 1.0; }
        let s = 1.0 - (t - self.reach) / fade.max(1e-9);
        if s <= 0.0 { 0.0 } else { s * s * (3.0 - 2.0 * s) }
    }
}

/// The base primitives (group 0 and any group without a join) and, for each
/// join in order, its group's primitives, less those that only own skin. Primitive order is kept within each.
pub fn staged<'a>(prims: &'a [Prim], joins: &'a [Join]) -> Vec<(Option<&'a Join>, Vec<&'a Prim>)> {
    let joined = |g: u32| joins.iter().any(|j| j.group == g && g != 0);
    let mut out = vec![(None, prims.iter().filter(|p| p.role != Role::Skin && !joined(p.group)).collect::<Vec<_>>())];
    for j in joins.iter().filter(|j| j.group != 0) {
        out.push((Some(j), prims.iter().filter(|p| p.role != Role::Skin && p.group == j.group).collect()));
    }
    out
}

/// The clay's field at one place: the shapes in order, blended as in the grid. Below 0 is inside.
pub fn value(prims: &[Prim], p: [f64; 3]) -> f64 { blended(prims.iter().filter(|q| q.role != Role::Skin), p) }

fn blended<'a>(prims: impl Iterator<Item = &'a Prim>, p: [f64; 3]) -> f64 {
    prims.fold(OUTSIDE as f64, |f, q| {
        if f < OUTSIDE as f64 && !q.bounds.contains(p, q.blend + f.abs()) { return f; }
        let d = q.sdf(p);
        if q.subtract { -smin(-f, d, q.blend) } else { smin(f, d, q.blend) }
    })
}

/// The same with every appendage merged in through its join.
pub fn joined(stages: &[(Option<&Join>, Vec<&Prim>)], p: [f64; 3]) -> f64 {
    stages.iter().fold(OUTSIDE as f64, |f, (join, group)| {
        let d = blended(group.iter().copied(), p);
        match join { Some(j) => smin(f, d, j.k_at(p)), None => d }
    })
}

pub fn primitive_bounds(prims: &[Prim], voxel: f64) -> Bounds {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for p in prims {
        let pad = p.blend + 2.0 * voxel;
        for k in 0..3 {
            min[k] = min[k].min(p.bounds.min[k] - pad);
            max[k] = max[k].max(p.bounds.max[k] + pad);
        }
    }
    Bounds { min, max }
}

pub struct Grid {
    pub origin: [f64; 3],
    pub dims: [usize; 3],
    pub voxel: f64,
    pub values: Vec<f32>,
    pub(crate) bricks: Option<crate::sparse::Bricks>,
}

impl Grid {
    pub fn new(bounds: Bounds, voxel: f64) -> Result<Self> {
        if !voxel.is_finite() || voxel <= 0. {return Err(Diagnostic::error("clay.invalidVoxel","clay","/clay/voxel",
            "Voxel size must be finite and positive",Some(if voxel.is_finite(){json!(voxel)}else{json!(voxel.to_string())}),json!({"type":"number","exclusiveMinimum":0})).into());}
        let origin = [0, 1, 2].map(|k| bounds.min[k] - voxel);
        let ext = [0, 1, 2].map(|k| (bounds.max[k] - bounds.min[k]) / voxel);
        if ext.iter().any(|n| !n.is_finite() || *n < 0. || *n > 1_000_000.) {
            return Err(Diagnostic::error("clay.gridExtent","clay","/clay/voxel","Grid extent in cells is outside bounds",
                Some(json!({"voxel":voxel,"extent":ext.map(|x|if x.is_finite(){json!(x)}else{json!(x.to_string())})})),
                json!({"extent":{"items":{"minimum":0,"maximum":1_000_000}}})).into());
        }
        let dims = ext.map(|n| n.ceil() as usize + 3);
        let count = dims.iter().try_fold(1usize, |n, d| n.checked_mul(*d));
        let Some(count) = count else {return Err(Diagnostic::error("clay.gridOverflow","clay","/clay/voxel","Grid dimension product overflows",
            Some(json!({"dimensions":dims,"voxel":voxel})),json!({"sampleCount":{"maximum":usize::MAX}})).into());};
        if count > 1_000_000_000 || dims[0] * dims[1] > 16_000_000 {
            return Err(Diagnostic::error("clay.gridBudget","clay","/clay/voxel","Grid dimensions exceed sample budget",
                Some(json!({"dimensions":dims,"samples":count,"sliceSamples":dims[0]*dims[1],"voxel":voxel})),
                json!({"samples":{"maximum":1_000_000_000},"sliceSamples":{"maximum":16_000_000}})).into());
        }
        // The small dense path is faster for coarse previews.
        let sparse = count > 8_000_000;
        Ok(Grid { origin, dims, voxel,
            values: if sparse { Vec::new() } else { vec![OUTSIDE; count] },
            bricks: sparse.then(|| crate::sparse::Bricks::new(dims)) })
    }

    /// A grid that always keeps every value, for sculpting: operations read
    /// and write cells away from the surface. Bounded at 64 million cells.
    pub fn new_dense(bounds: Bounds, voxel: f64) -> Result<Self> {
        let mut g = Self::new(bounds, voxel)?;
        if g.bricks.is_some() {
            let count = g.dims[0] * g.dims[1] * g.dims[2];
            if count > 64_000_000 {
                return Err(Diagnostic::error("clay.denseGridBudget","clay","/clay/voxel","Dense sculpting grid exceeds sample budget",
                    Some(json!({"dimensions":g.dims,"samples":count,"voxel":voxel})),json!({"samples":{"maximum":64_000_000}})).into());
            }
            g.bricks = None;
            g.values = vec![OUTSIDE; count];
        }
        Ok(g)
    }

    /// Sample the primitives: the base group by smooth union in primitive
    /// order, then each joined group on its own, merged in through its join.
    pub fn sample(&mut self, prims: &[Prim], joins: &[Join]) -> Result<()> {
        if let Some(bricks) = &mut self.bricks {
            return bricks.sample(prims, joins, self.origin, self.dims, self.voxel);
        }
        let (origin, voxel, dims) = (self.origin, self.voxel, self.dims);
        let use_steady = steady_grid(origin, dims, voxel);
        for (join, group) in staged(prims, joins) {
            let Some(join) = join else { fill(&mut self.values, origin, dims, voxel, &group, use_steady); continue; };
            if group.is_empty() { continue; }
            // The group's own field over its padded box, then merged in.
            let (mut lo, mut hi) = ([usize::MAX; 3], [0usize; 3]);
            for p in &group {
                let (a, b) = cell_box(p, origin, dims, voxel);
                for k in 0..3 { lo[k] = lo[k].min(a[k]); hi[k] = hi[k].max(b[k]); }
            }
            if (0..3).any(|k| lo[k] > hi[k]) { continue; }
            let sub = [hi[0] - lo[0] + 1, hi[1] - lo[1] + 1, hi[2] - lo[2] + 1];
            let so = [0, 1, 2].map(|k| origin[k] + lo[k] as f64 * voxel);
            let mut scratch = vec![OUTSIDE; sub[0] * sub[1] * sub[2]];
            fill(&mut scratch, so, sub, voxel, &group, use_steady && steady_grid(so, sub, voxel));
            let [nx, ny, _] = dims;
            let plane = nx * ny;
            let slab = &mut self.values[lo[2] * plane..(hi[2] + 1) * plane];
            slab.par_chunks_mut(plane).enumerate().for_each(|(dz, vals)| {
                let pz = so[2] + dz as f64 * voxel;
                for y in 0..sub[1] {
                    let py = so[1] + y as f64 * voxel;
                    for x in 0..sub[0] {
                        let g = scratch[(dz * sub[1] + y) * sub[0] + x] as f64;
                        if g >= OUTSIDE as f64 { continue; }
                        let i = (lo[1] + y) * nx + lo[0] + x;
                        let k = join.k_at([so[0] + x as f64 * voxel, py, pz]);
                        vals[i] = smin(vals[i] as f64, g, k) as f32;
                    }
                }
            });
        }
        Ok(())
    }
}

/// The grid cells a primitive touches (its box padded by its blend and two voxels).
fn cell_box(prim: &Prim, origin: [f64; 3], dims: [usize; 3], voxel: f64) -> ([usize; 3], [usize; 3]) {
    let pad = prim.blend + 2.0 * voxel;
    let lo = [0, 1, 2].map(|a| (((prim.bounds.min[a] - pad - origin[a]) / voxel).floor()).max(0.0) as usize);
    let hi = [0, 1, 2].map(|a| {
        let h = ((prim.bounds.max[a] + pad - origin[a]) / voxel).ceil();
        (h.max(0.0) as usize).min(dims[a] - 1)
    });
    (lo, hi)
}

/// Smooth-union primitives into a dense block of values, in order.
fn fill(values: &mut [f32], origin: [f64; 3], dims: [usize; 3], voxel: f64, prims: &[&Prim], use_steady: bool) {
    let [nx, ny, _] = dims;
    let plane = nx * ny;
    for prim in prims {
        let k = prim.blend;
        let (lo, hi) = cell_box(prim, origin, dims, voxel);
        if lo[2] > hi[2] || lo[1] > hi[1] || lo[0] > hi[0] { continue; }
        let slab = &mut values[lo[2] * plane..(hi[2] + 1) * plane];
        slab.par_chunks_mut(plane).enumerate().for_each(|(dz, vals)| {
            let z = lo[2] + dz;
            let pz = origin[2] + z as f64 * voxel;
            // A thin sweep across a big box touches few of its cells. One sample in the middle of
            // a tile says whether any cell in it could change.
            const TILE: usize = 8;
            for y0 in (lo[1]..=hi[1]).step_by(TILE) { for x0 in (lo[0]..=hi[0]).step_by(TILE) {
                let (y1, x1) = ((y0 + TILE - 1).min(hi[1]), (x0 + TILE - 1).min(hi[0]));
                if use_steady && prim.steady {
                    let near = |x: usize, y: usize| [origin[0] + x as f64 * voxel, origin[1] + y as f64 * voxel, pz];
                    let tile = (y0..=y1).flat_map(|y| vals[y * nx + x0..=y * nx + x1].iter());
                    if prim.leaves(near(x0, y0), near(x1, y1), tile) { continue; }
                }
                for y in y0..=y1 {
                    let py = origin[1] + y as f64 * voxel;
                    let row = y * nx;
                    for x in x0..=x1 {
                        let d = prim.sdf([origin[0] + x as f64 * voxel, py, pz]);
                        let f = vals[row + x] as f64;
                        vals[row + x] = if prim.subtract { -smin(-f, d, k) } else { smin(f, d, k) } as f32;
                    }
                }
            } }
        });
    }
}

#[cfg(test)]
mod steady_tests {
    use super::*;

    #[test]
    fn all_grid_corners_must_be_in_range() {
        assert!(steady_grid([999_990., -1_000_000., 0.], [11, 11, 11], 1.));
        assert!(!steady_grid([999_991., -1_000_000., 0.], [11, 11, 11], 1.));
        assert!(!steady_grid([0., -1_000_001., 0.], [11, 11, 11], 1.));
        assert!(!steady_grid([0.; 3], [203; 3], 2f64.powi(540)));
        assert!(!steady_grid([f64::NAN, 0., 0.], [3; 3], 1.));
    }

    #[test]
    fn rounded_coordinates_use_the_original_fill() {
        let origin = [1e12, 1e12, 0.];
        let voxel = 0.002;
        let half = 3.5 * voxel;
        let corner = [origin[0] + 7.0 * voxel, origin[1] + 7.0 * voxel, 0.0];
        let mid = [origin[0] + half, origin[1] + half, 0.0];
        let c = [corner[0] + 0.5, corner[1] + 0.5, 0.0];
        let r = 0.5f64.hypot(0.5);
        let mut fast = Prim::sweep_stations(&[([c[0], c[1], -0.1], r), ([c[0], c[1], 0.1], r)]);
        let incoming = 0.00005f32;
        assert!(fast.sdf(corner) < incoming as f64);
        assert!(fast.sdf(mid) - half.hypot(half) - 1e-6 * voxel > incoming as f64);
        assert!(!steady_grid(origin, [8, 8, 1], voxel));
        for subtract in [false, true] {
            fast.subtract = subtract;
            let mut slow = fast.clone(); slow.steady = false;
            let mut a = vec![if subtract { -incoming } else { incoming }; 64];
            let mut b = a.clone();
            fill(&mut a, origin, [8, 8, 1], voxel, &[&fast], steady_grid(origin, [8, 8, 1], voxel));
            fill(&mut b, origin, [8, 8, 1], voxel, &[&slow], false);
            assert_ne!(b[63].to_bits(), (if subtract { -incoming } else { incoming }).to_bits());
            assert!(a.iter().zip(&b).all(|(a, b)| a.to_bits() == b.to_bits()));
        }
    }
}
