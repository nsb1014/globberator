//! Sample primitives onto a regular f32 grid with smooth union, in primitive
//! order. Each primitive touches only the cells inside its padded box; slabs
//! along z are filled in parallel, so results are deterministic.
use crate::prim::{Bounds, Prim, Role};
use anyhow::{bail, Result};
use rayon::prelude::*;

pub const OUTSIDE: f32 = 1e3;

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
        if !voxel.is_finite() || voxel <= 0. { bail!("voxel size must be finite and positive"); }
        let origin = [0, 1, 2].map(|k| bounds.min[k] - voxel);
        let ext = [0, 1, 2].map(|k| (bounds.max[k] - bounds.min[k]) / voxel);
        if ext.iter().any(|n| !n.is_finite() || *n < 0. || *n > 1_000_000.) { bail!("invalid or unreasonably large grid bounds"); }
        let dims = ext.map(|n| n.ceil() as usize + 3);
        let count = dims.iter().try_fold(1usize, |n, d| n.checked_mul(*d));
        let Some(count) = count else { bail!("grid dimensions overflow"); };
        if count > 1_000_000_000 || dims[0] * dims[1] > 16_000_000 {
            bail!("grid of {}×{}×{} is too large; raise the voxel size", dims[0], dims[1], dims[2]);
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
            if count > 64_000_000 { bail!("a sculpted grid of {}×{}×{} is too large; raise the voxel size", g.dims[0], g.dims[1], g.dims[2]); }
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
        for (join, group) in staged(prims, joins) {
            let Some(join) = join else { fill(&mut self.values, origin, dims, voxel, &group); continue; };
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
            fill(&mut scratch, so, sub, voxel, &group);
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
fn fill(values: &mut [f32], origin: [f64; 3], dims: [usize; 3], voxel: f64, prims: &[&Prim]) {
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
            let cells = |vals: &mut [f32], x0, x1, y0, y1| {
                for y in y0..=y1 {
                    let py = origin[1] + y as f64 * voxel;
                    let row = y * nx;
                    for x in x0..=x1 {
                        let d = prim.sdf([origin[0] + x as f64 * voxel, py, pz]);
                        let f = vals[row + x] as f64;
                        vals[row + x] = if prim.subtract { -smin(-f, d, k) } else { smin(f, d, k) } as f32;
                    }
                }
            };
            let crate::prim::Shape::Sweep(sweep) = &prim.shape else { cells(vals, lo[0], hi[0], lo[1], hi[1]); return; };
            if !sweep.certified || !k.is_finite() { cells(vals, lo[0], hi[0], lo[1], hi[1]); return; }
            const TILE: usize = 8;
            for y0 in (lo[1]..=hi[1]).step_by(TILE) {
                for x0 in (lo[0]..=hi[0]).step_by(TILE) {
                    let (y1, x1) = ((y0 + TILE - 1).min(hi[1]), (x0 + TILE - 1).min(hi[0]));
                    if (y1 - y0 + 1) * (x1 - x0 + 1) >= 16 {
                        let b = Bounds {
                            min: [origin[0] + x0 as f64 * voxel, origin[1] + y0 as f64 * voxel, pz],
                            max: [origin[0] + x1 as f64 * voxel, origin[1] + y1 as f64 * voxel, pz],
                        };
                        let most = (y0..=y1).flat_map(|y| vals[y * nx + x0..=y * nx + x1].iter()).try_fold(f64::NEG_INFINITY, |m, v| {
                            v.is_finite().then(|| m.max(if prim.subtract { -*v as f64 } else { *v as f64 }))
                        });
                        if let Some(most) = most {
                            // Strictly beyond the blend, including the rounded sum:
                            // smin then leaves the original f32 bits (including -0).
                            let limit = (most + k.max(0.0)).next_up();
                            let mid = [0, 1, 2].map(|i| b.min[i] + 0.5 * (b.max[i] - b.min[i]));
                            let radius = 0.5 * (b.max[0] - b.min[0]).hypot(b.max[1] - b.min[1]);
                            // Midpoint is only a cheap guess, never the proof.
                            if limit.is_finite() && prim.sdf(mid) - radius > limit && sweep.above(b, limit) { continue; }
                        }
                    }
                    cells(vals, x0, x1, y0, y1);
                }
            }
        });
    }
}

#[cfg(test)]
mod sweep_tiles {
    use super::*;
    use gb_core::math::{hypot3, V3};
    use crate::prim::Shape;
    use std::sync::Arc;

    fn sweep(cones: Vec<Prim>) -> Prim {
        let min = std::array::from_fn(|k| cones.iter().map(|p| p.bounds.min[k]).fold(f64::INFINITY, f64::min));
        let max = std::array::from_fn(|k| cones.iter().map(|p| p.bounds.max[k]).fold(f64::NEG_INFINITY, f64::max));
        Prim::sweep(cones, min, max)
    }

    fn bits(v: &[f32]) -> Vec<u32> { v.iter().map(|x| x.to_bits()).collect() }

    fn unoptimized(p: &Prim) -> Prim {
        let mut out=p.clone(); let inner=p.clone();
        out.shape=Shape::Custom(Arc::new(move |v| inner.sdf(v))); out
    }

    fn compare(prim: &Prim, origin: V3, dims: [usize; 3], voxel: f64, values: &[f32]) -> Vec<f32> {
        let slow = unoptimized(prim);
        let mut a = values.to_vec(); let mut b = a.clone();
        fill(&mut a, origin, dims, voxel, &[&slow]);
        fill(&mut b, origin, dims, voxel, &[prim]);
        assert_eq!(bits(&b), bits(&a));
        b
    }

    #[test]
    fn rounded_coordinates_make_nominal_midpoint_unsound() {
        let origin = [1e12, 1e12, 0.0];
        let voxel = 0.002;
        let half = 3.5 * voxel;
        let corner = [origin[0] + 7.0 * voxel, origin[1] + 7.0 * voxel, 0.0];
        let mid = [origin[0] + half, origin[1] + half, 0.0];
        let center = [corner[0] + 0.5, corner[1] + 0.5, 0.0];
        let r = hypot3(0.5, 0.5, 0.0);
        let axes = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
        let sphere = Prim::ellipsoid(center, axes, [r; 3]);
        let cone = Prim::round_cone([center[0], center[1], -0.1], [center[0], center[1], 0.1], r, r);
        for q in [sphere, cone] {
            let mut prim = sweep(vec![q]);
            let true_corner = prim.sdf(corner);
            let naive_bound = prim.sdf(mid) - half.hypot(half) - 1e-6 * voxel;
            let f = 0.00005f32;
            // The proposed nominal midpoint could skip changing this very cell.
            assert!(true_corner < f as f64 && naive_bound > f as f64, "{true_corner} {naive_bound}");
            for subtract in [false, true] {
                prim.subtract = subtract;
                let initial = vec![if subtract { -f } else { f }; 64];
                let b = compare(&prim, origin, [8, 8, 1], voxel, &initial);
                assert_ne!(b[63].to_bits(), initial[63].to_bits());
            }
        }
    }

    #[test]
    fn sweep_bound_is_used_and_uncertain_shapes_fall_back() {
        let p = sweep(vec![Prim::round_cone([-0.5, -0.5, 0.], [0.5, 0.5, 0.], 0.02, 0.025)]);
        let Shape::Sweep(proof)=&p.shape else { panic!("not a sweep") };
        assert!(proof.above(Bounds { min: [-0.4, 0.4, 0.], max: [-0.36, 0.44, 0.] }, 0.05));
        assert!(!proof.above(Bounds { min: [-0.04, -0.04, 0.], max: [0.04, 0.04, 0.] }, 0.));
        let q = sweep(vec![Prim::round_cone([0.; 3], [1e-6, 0., 0.], 0.1, 0.1)]);
        assert!(matches!(&q.shape, Shape::Sweep(s) if !s.certified)); // short span uses an ellipsoid, not a cone
        assert!(matches!(p.clone().rotated_about([0.; 3], [[0.,1.,0.],[-1.,0.,0.],[0.,0.,1.]]).shape, Shape::Custom(_)));
    }

    #[test]
    fn raw_fields_keep_every_bit_with_blends_cuts_and_partial_tiles() {
        let origin = [-0.57, -0.63, -0.13];
        let dims = [37, 41, 11];
        let voxel = 0.031;
        let count = dims.iter().product();
        let mut initial: Vec<f32> = (0..count).map(|i| (((i * 317 + 41) % 913) as f32 / 913.0 - 0.5) * 0.22).collect();
        initial[3] = -0.0; initial[11] = 0.0; initial[17] = f32::NAN;
        let paths = [
            vec![Prim::round_cone([-0.5,-0.44,-0.09], [0.51,0.55,0.12], 0.02,0.036)],
            vec![Prim::round_cone([-0.48,0.49,-0.05], [0.01,0.05,0.08], 0.03,0.004), Prim::round_cone([0.01,0.05,0.08], [0.50,-0.42,0.12], 0.004,0.05)],
            vec![Prim::round_cone([-0.5,-0.4,0.], [0.5,0.4,0.06], 0.0001,0.0001), Prim::round_cone([0.5,0.4,0.06], [0.50001,0.40001,0.06], 0.001,0.001)],
        ];
        for cones in paths {
            let mut p = sweep(cones);
            for subtract in [false, true] {
                p.subtract = subtract;
                for k in [-0.001, 0., 1e-8, 0.003, 0.05] {
                    p.blend = k;
                    compare(&p, origin, dims, voxel, &initial);
                }
            }
        }
    }

    #[test]
    fn joined_groups_keep_identical_grid_values() {
        let mut limb = sweep(vec![Prim::round_cone([0.1,0.,0.], [0.6,0.4,0.15], 0.055,0.025), Prim::round_cone([0.6,0.4,0.15], [0.83,0.28,0.14], 0.025,0.01)]).blend(0.02);
        limb.group = 2;
        let mut cut = sweep(vec![Prim::round_cone([0.3,0.15,-0.02], [0.7,0.36,0.18], 0.012,0.008)]).blend(0.006);
        cut.group = 2; cut.subtract = true;
        let body = Prim::round_cone([-0.45,0.,0.], [0.3,0.,0.], 0.2,0.17);
        let prims = vec![body, limb, cut];
        let j = Join {group:2, root:[0.1,0.,0.], axis:[1.,0.,0.], reach:0.12, k:0.05, floor:0.01};
        let bounds = primitive_bounds(&prims, 0.014);
        let mut a=Grid::new_dense(bounds,0.014).unwrap(); let mut b=Grid::new_dense(bounds,0.014).unwrap();
        let slow: Vec<Prim> = prims.iter().map(unoptimized).collect();
        a.sample(&prims, &[j.clone()]).unwrap(); b.sample(&slow, &[j]).unwrap();
        assert_eq!(bits(&a.values),bits(&b.values));
    }
}
