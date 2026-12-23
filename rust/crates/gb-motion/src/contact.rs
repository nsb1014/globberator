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
        if at.is_empty() || self.others.is_empty() { return Around::default(); }
        let far = reach + self.slack;
        let lo = [0, 1, 2].map(|k| at.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min) - far);
        let hi = [0, 1, 2].map(|k| at.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max) + far);
        let skin = Skin::new(self.others.iter().filter_map(|o| {
            let (p, n) = posed_point(&Point { rest: add(o.rest, shape(o.vertex)), ..o.clone() }, wm, wp, rest);
            (0..3).all(|k| p[k] >= lo[k] && p[k] <= hi[k]).then_some((p, n))
        }).collect());
        let points = at.iter().enumerate().filter_map(|(point, &from)| {
            let gap = len(sub(skin.nearest(from)?.0, from));
            if gap > far { return None; }
            // As deep as the pose puts it, and a voxel more.
            let deep = skin.depth(from, self.slack)?.0.max(0.0);
            Some(Near { point, from, gap: if deep > 0.0 { 0.0 } else { gap }, allowed: self.slack + deep })
        }).collect();
        Around { points, skin, spacing: self.slack }
    }
}

fn sq(a: V3, b: V3) -> f64 { let d = sub(a, b); dot(d, d) }

/// A moving point that can reach the body: where it is posed, how far it can go
/// before it could touch, and how deep it may be.
struct Near { point: usize, from: V3, gap: f64, allowed: f64 }

/// Places on the body and which way they face, from left to right. All moving
/// points share it, so that a frame holds the body only once.
#[derive(Default)]
struct Skin(Vec<(V3, V3, u32)>);

impl Skin {
    fn new(all: Vec<(V3, V3)>) -> Skin {
        let mut all: Vec<_> = all.into_iter().enumerate().map(|(i, (p, n))| (p, n, i as u32)).collect();
        all.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
        Skin(all)
    }

    /// Searched outward from `p` to both sides, until all that is left is further
    /// off sideways alone than the best so far. Of places equally near, the one
    /// that came first in the skin counts.
    fn nearest<'s>(&'s self, p: V3) -> Option<&'s (V3, V3, u32)> {
        let from = self.0.partition_point(|s| s.0[0] < p[0]);
        let (mut best, mut least) = (None::<&(V3, V3, u32)>, f64::INFINITY);
        let mut look = |s: &'s (V3, V3, u32)| {
            if (s.0[0] - p[0]).powi(2) > least { return false; }
            let d = sq(s.0, p);
            if d < least || d == least && best.is_some_and(|b| s.2 < b.2) { (best, least) = (Some(s), d); }
            true
        };
        let (mut left, mut right) = (self.0[..from].iter().rev(), self.0[from..].iter());
        let (mut more_left, mut more_right) = (true, true);
        while more_left || more_right {
            more_left = more_left && left.next().is_some_and(&mut look);
            more_right = more_right && right.next().is_some_and(&mut look);
        }
        best
    }

    /// How far under the nearest skin `p` is, and the way out.
    fn depth(&self, p: V3, spacing: f64) -> Option<(f64, V3)> {
        let &(at, n, _) = self.nearest(p)?;
        let out = sub(at, p);
        let deep = dot(n, out);
        // From inside, the nearest skin is straight out. Past the edge of a thin
        // part it is off to the side, and may face away from a point outside.
        Some((if deep < 0.8 * len(out) && len(out) > spacing { 0.0 } else { deep }, n))
    }
}

#[derive(Default)]
pub struct Around { points: Vec<Near>, skin: Skin, spacing: f64 }

impl Around {
    /// The point furthest past what it is allowed, and the move that frees it.
    /// `at` says where a point is now.
    pub fn deepest(&self, at: impl Fn(usize) -> V3) -> Option<(usize, V3)> {
        self.points.iter().filter_map(|near| {
            let p = at(near.point);
            if sq(p, near.from) <= near.gap * near.gap { return None; }
            let (d, n) = self.skin.depth(p, self.spacing)?;
            (d > near.allowed + 1e-6).then_some((near.point, d - near.allowed, n))
        }).max_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, d, n)| (i, scale(n, d)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The search gives what looking at every place does, and a frame's skin is
    /// held once however many points move over it.
    #[test]
    fn the_nearest_skin_is_the_nearest_of_all() {
        let place = |i: usize| [(i as f64 * 0.7548).fract(), (i as f64 * 0.5698).fract(), (i as f64 * 0.3247).fract()];
        let all: Vec<(V3, V3)> = (0..2000).map(|i| (place(i), [0.0, 1.0, 0.0])).collect();
        let skin = Skin::new(all.clone());
        for i in 0..300 {
            let p = scale(sub(place(5000 + 7 * i), [0.2, 0.2, 0.2]), 1.6);
            let least = all.iter().map(|s| sq(s.0, p)).fold(f64::INFINITY, f64::min);
            assert_eq!(sq(skin.nearest(p).unwrap().0, p), least);
        }
        assert!(Skin::new(vec![]).nearest([0.0; 3]).is_none());
    }

    /// Of places equally near, the first in the skin's own order counts, as when
    /// every one was looked at in turn. They may face different ways.
    #[test]
    fn equally_near_skin_is_taken_in_its_own_order() {
        let scan = |all: &[(V3, V3)], p: V3, spacing: f64| {
            let (mut best, mut least) = (0, f64::INFINITY);
            for (i, s) in all.iter().enumerate() { let d = sq(s.0, p); if d < least { (best, least) = (i, d); } }
            let (at, n) = all[best];
            let out = sub(at, p);
            let deep = dot(n, out);
            (if deep < 0.8 * len(out) && len(out) > spacing { 0.0 } else { deep }, n)
        };
        // A lattice in a jumbled order, with two places at each spot.
        let all: Vec<(V3, V3)> = (0..250).map(|i| {
            let k = i * 7 % 125;
            let face = [(i as f64 * 0.7548).fract() - 0.5, (i as f64 * 0.5698).fract() - 0.5, (i as f64 * 0.3247).fract() - 0.5];
            ([(k % 5) as f64, (k / 5 % 5) as f64, (k / 25) as f64], norm(face))
        }).collect();
        let skin = Skin::new(all.clone());
        // On the places and halfway between them, where up to 16 are as near.
        for k in 0..11 * 11 * 11 {
            let p = [k % 11, k / 11 % 11, k / 121].map(|x| 0.5 * x as f64 - 0.5);
            assert_eq!(skin.depth(p, 0.1).unwrap(), scan(&all, p, 0.1), "{p:?}");
        }
    }
}
