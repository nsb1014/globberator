//! Keeps skin that a spring moves out of the rest of the body.
use crate::skinning::posed_point;
use gb_core::math::*;
use gb_rig::Asset;

/// A skin vertex, and how much of a loose area's motion it takes.
#[derive(Clone, Debug)]
pub struct Point { pub vertex: usize, pub rest: V3, pub normal: V3, pub on: [(usize, f64); 4], pub share: f64 }

impl Point {
    pub(crate) fn of(asset: &Asset, v: usize, share: f64) -> Point {
        let at = |a: &[f32]| [a[3 * v] as f64, a[3 * v + 1] as f64, a[3 * v + 2] as f64];
        Point { vertex: v, rest: at(&asset.positions), normal: at(&asset.normals), share,
            on: [0, 1, 2, 3].map(|k| (asset.skin_index[4 * v + k] as usize, asset.skin_weight[4 * v + k] as f64)) }
    }
}

/// The moving skin, and the skin it may not enter.
#[derive(Clone, Debug, Default)]
pub struct Contact { pub moving: Vec<Point>, others: Vec<Point>, slack: f64 }

/// More points than this along one moving surface tell nothing new.
const POINTS: usize = 64;

impl Contact {
    /// `share` says how much of the motion a clay vertex takes, 0 for none. What
    /// it may not enter is the clay of every region the moving skin is not part of.
    pub fn new(asset: &Asset, share: impl Fn(usize) -> f64) -> Contact {
        // Stiff pieces and membranes have two sides a voxel apart or none, so
        // they can't say what is inside.
        let clay = asset.mesh_start.first().copied().unwrap_or(asset.positions.len() / 3);
        let moving: Vec<(usize, f64)> = (0..clay).filter_map(|v| Some((v, share(v))).filter(|m| m.1 > 0.0)).collect();
        let mut own = vec![0usize; asset.regions.len()];
        for (v, _) in &moving { own[asset.region[*v] as usize] += 1; }
        let own: Vec<bool> = own.iter().map(|n| 10 * n >= moving.len().max(1)).collect();
        let near: Vec<(usize, f64)> = moving.iter().copied().filter(|m| own[asset.region[m.0] as usize]).collect();
        let step = near.len().div_ceil(POINTS).max(1);
        Contact {
            moving: near.iter().step_by(step).map(|&(v, s)| Point::of(asset, v, s)).collect(),
            others: (0..clay).filter(|&v| !own[asset.region[v] as usize] && share(v) <= 0.0).map(|v| Point::of(asset, v, 0.0)).collect(),
            slack: asset.report["voxel"].as_f64().unwrap_or(0.008),
        }
    }

    /// Less than this is within what the samples can tell.
    pub fn enough(&self) -> f64 { 0.25 * self.slack }

    /// The body near the moving points in one pose, when none of them goes
    /// further than `reach`. `shape` says how far the clip's shapes move a vertex.
    pub fn around(&self, at: &[V3], reach: f64, wm: &[[f64; 9]], wp: &[V3], rest: &[V3], shape: impl Fn(usize) -> V3) -> Around {
        if at.is_empty() || self.others.is_empty() { return Around(vec![]); }
        let far = reach + self.slack;
        let lo = [0, 1, 2].map(|k| at.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min) - far);
        let hi = [0, 1, 2].map(|k| at.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max) + far);
        let skin: Vec<(V3, V3)> = self.others.iter().filter_map(|o| {
            let (p, n) = posed_point(&Point { rest: add(o.rest, shape(o.vertex)), ..o.clone() }, wm, wp, rest);
            (0..3).all(|k| p[k] >= lo[k] && p[k] <= hi[k]).then_some((p, n))
        }).collect();
        Around(at.iter().enumerate().filter_map(|(point, &from)| {
            let gap = skin.iter().map(|s| sq(s.0, from)).fold(f64::INFINITY, f64::min).sqrt();
            if gap > far { return None; }
            // Wherever the point goes, the skin nearest to it is one of these.
            let wide = (2.0 * reach + gap).powi(2);
            let mut near = Near { point, from, gap, allowed: self.slack, spacing: self.slack, skin: skin.iter().copied().filter(|s| sq(s.0, from) <= wide).collect() };
            // As deep as the pose puts it, and a voxel more.
            let deep = near.depth(from).0.max(0.0);
            near.allowed += deep;
            if deep > 0.0 { near.gap = 0.0; }
            Some(near)
        }).collect())
    }
}

fn sq(a: V3, b: V3) -> f64 { let d = sub(a, b); dot(d, d) }

/// A moving point that can reach the body: where it is posed, how far it can go
/// before it could touch, how deep it may be, and the skin near it.
struct Near { point: usize, from: V3, gap: f64, allowed: f64, spacing: f64, skin: Vec<(V3, V3)> }

impl Near {
    /// How far under the nearest skin `p` is, and the way out.
    fn depth(&self, p: V3) -> (f64, V3) {
        let (mut best, mut least) = (0, f64::INFINITY);
        for (i, s) in self.skin.iter().enumerate() { let d = sq(s.0, p); if d < least { (best, least) = (i, d); } }
        let (at, n) = self.skin[best];
        let out = sub(at, p);
        let deep = dot(n, out);
        // From inside, the nearest skin is straight out. Past the edge of a thin
        // part it is off to the side, and may face away from a point outside.
        (if deep < 0.8 * len(out) && len(out) > self.spacing { 0.0 } else { deep }, n)
    }
}

pub struct Around(Vec<Near>);

impl Around {
    /// The point furthest past what it is allowed, and the move that frees it.
    /// `at` says where a point is now.
    pub fn deepest(&self, at: impl Fn(usize) -> V3) -> Option<(usize, V3)> {
        self.0.iter().filter_map(|near| {
            let p = at(near.point);
            if sq(p, near.from) <= near.gap * near.gap { return None; }
            let (d, n) = near.depth(p);
            (d > near.allowed + 1e-6).then_some((near.point, d - near.allowed, n))
        }).max_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, d, n)| (i, scale(n, d)))
    }
}
