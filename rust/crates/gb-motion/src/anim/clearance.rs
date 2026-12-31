//! Bounded, serial corrections for the opt-in ground walk.
use super::{animator::Animator, m3::*};
use gb_core::math::*;

const SWEEP_STEPS: usize = 4;
const SWEEP_REFINEMENTS: usize = 4;

#[derive(Clone, Debug, Default)]
pub(crate) struct CorrectionFrame {
    pub active: bool,
    pub passes: usize,
    pub swivels: Vec<f64>,
    pub time: f64,
    pub elapsed: f64,
    pub max_planted_error: f64,
    pub max_reach_error: f64,
    pub max_penetration: f64,
    pub max_swept_penetration: f64,
    pub closest_pair: Option<[String; 2]>,
    pub max_body_shift: f64,
    pub max_swing_shift: f64,
    pub limiting_limb: Option<String>,
}

/// Closest points on two finite segments, including zero-length capsules.
pub(crate) fn closest_segment_points(a: V3, b: V3, c: V3, d: V3) -> (V3, V3) {
    let (u, v, w) = (sub(b, a), sub(d, c), sub(a, c));
    let (uu, vv, uv) = (dot(u, u), dot(v, v), dot(u, v));
    let (uw, vw) = (dot(u, w), dot(v, w));
    let (s, t) = if uu < 1e-20 {
        (0.0, clamp(vw / vv.max(1e-20), 0.0, 1.0))
    } else if vv < 1e-20 {
        (clamp(-uw / uu, 0.0, 1.0), 0.0)
    } else {
        let det = uu * vv - uv * uv;
        let mut s = if det > 1e-12 * uu * vv {
            clamp((uv * vw - uw * vv) / det, 0.0, 1.0)
        } else {
            0.0
        };
        let t = clamp((uv * s + vw) / vv, 0.0, 1.0);
        s = clamp((uv * t - uw) / uu, 0.0, 1.0);
        (s, t)
    };
    (add(a, scale(u, s)), add(c, scale(v, t)))
}

#[derive(Clone, Copy)]
struct Capsule {
    a: V3,
    b: V3,
    radius: f64,
}

impl Capsule {
    fn at(self, previous: Self, t: f64) -> Self {
        Self {
            a: lerp3(previous.a, self.a, t),
            b: lerp3(previous.b, self.b, t),
            radius: self.radius,
        }
    }
}

#[derive(Default)]
struct Clearance {
    penetration: f64,
    swept: f64,
    score: f64,
    normal: V3,
    // Swing candidates should not chase penetration inherited at the
    // fixed previous pose. Keep ordinary swept scoring for other uses.
    swing_score: f64,
    swing_normal: V3,
    swing_depth: f64,
    other: Option<usize>,
}

fn capsule_clearance(a: Capsule, b: Capsule, old_a: Capsule, old_b: Capsule) -> Clearance {
    let radius = a.radius + b.radius;
    if radius <= 0.0 {
        return Clearance::default();
    }
    // Register every capsule endpoint at the same times. A swing that passes
    // another limb between pose keys should affect the same score as a clash
    // at a key. Swept AABBs reject distant pairs before narrow-phase tests.
    for k in 0..3 {
        let bounds = |a: Capsule, b: Capsule| {
            let (lo, hi) = (a.a[k].min(a.b[k]), a.a[k].max(a.b[k]));
            (lo.min(b.a[k]).min(b.b[k]), hi.max(b.a[k]).max(b.b[k]))
        };
        let (a_min, a_max) = bounds(a, old_a);
        let (b_min, b_max) = bounds(b, old_b);
        if a_min > b_max + radius || b_min > a_max + radius {
            return Clearance::default();
        }
    }
    let (old_p, old_q) = closest_segment_points(old_a.a, old_a.b, old_b.a, old_b.b);
    let incoming = sub(old_p, old_q);
    let distance_at = |t: f64| {
        let (a, b) = (a.at(old_a, t), b.at(old_b, t));
        let (p, q) = closest_segment_points(a.a, a.b, b.a, b.b);
        let separation = sub(p, q);
        let distance = len(separation);
        let normal = if distance > 1e-9 {
            scale(separation, 1.0 / distance)
        } else {
            let through = unit(cross(sub(a.b, a.a), sub(b.b, b.a)));
            if len2(through) > 1e-12 {
                // At a crossing the closest points give no usable direction.
                // Prefer the incoming side of the plane spanned by the axes.
                scale(
                    through,
                    if dot(through, incoming) < 0.0 {
                        -1.0
                    } else {
                        1.0
                    },
                )
            } else if len2(incoming) > 1e-18 {
                unit(incoming)
            } else {
                unit(sub(add(a.a, a.b), add(b.a, b.b)))
            }
        };
        (distance, normal)
    };
    // A point on either segment moves at a convex combination of its endpoint
    // velocities. Their largest relative velocity bounds the gap's rate of
    // change and tells us which intervals can hide an overlap between probes.
    let (da, db) = (
        [sub(a.a, old_a.a), sub(a.b, old_a.b)],
        [sub(b.a, old_b.a), sub(b.b, old_b.b)],
    );
    let mut rate: f64 = 0.0;
    for u in da {
        for v in db {
            rate = rate.max(len(sub(u, v)));
        }
    }
    let mut clearance = Clearance::default();
    let mut peak_normal=ZERO;
    let mut current_normal=ZERO;
    let mut sample = |t: f64| {
        let (distance, normal) = distance_at(t);
        let overlap = (radius - distance).max(0.0);
        if t == 1.0 {
            clearance.penetration = overlap;
            current_normal=normal;
        }
        if overlap>clearance.swept{peak_normal=normal;}
        clearance.swept = clearance.swept.max(overlap);
        let weight = overlap * overlap * t;
        if weight > clearance.score {
            clearance.score = weight;
            clearance.normal = scale(normal, overlap * t);
        }
        distance
    };
    let mut left = (0.0, sample(0.0));
    for i in 1..=SWEEP_STEPS {
        let t = i as f64 / SWEEP_STEPS as f64;
        let right = (t, sample(t));
        probe_interval(&mut sample, radius, rate, left, right, SWEEP_REFINEMENTS);
        left = right;
    }
    clearance.score += clearance.penetration.powi(2);
    // Only the part of a swept overlap deeper than either endpoint is a
    // new crossing penalty. The real endpoint and swept depths are still
    // measured and reported exactly as before (including inherited overlap).
    let old_overlap=(radius-len(incoming)).max(0.);
    let crossing=(clearance.swept-old_overlap.max(clearance.penetration)).max(0.);
    clearance.swing_score=clearance.penetration.powi(2)+crossing.powi(2);
    clearance.swing_normal=add(scale(current_normal,clearance.penetration),scale(peak_normal,crossing));
    clearance.swing_depth=clearance.penetration.max(crossing);
    clearance
}

fn probe_interval(
    sample: &mut impl FnMut(f64) -> f64,
    radius: f64,
    rate: f64,
    left: (f64, f64),
    right: (f64, f64),
    remaining: usize,
) {
    let gap_bound = 0.5 * (left.1 + right.1 - rate * (right.0 - left.0));
    if remaining == 0 || gap_bound >= radius || rate < 1e-12 {
        return;
    }
    let mid = 0.5 * (left.0 + right.0);
    let middle = (mid, sample(mid));
    probe_interval(sample, radius, rate, left, middle, remaining - 1);
    probe_interval(sample, radius, rate, middle, right, remaining - 1);
}

impl Animator {
    pub(crate) fn clearance_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.st.len()).collect();
        order.sort_by(|&a, &b| self.limb(a).key.cmp(&self.limb(b).key));
        order
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closest_finite_segments_handles_crossing_parallel_and_point_spans() {
        let (a, b) = closest_segment_points(
            [-1.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, -1.0, 0.0],
        );
        assert_eq!((a, b), (ZERO, ZERO));
        let (a, b) =
            closest_segment_points(ZERO, [2.0, 0.0, 0.0], [1.0, 1.0, 0.0], [3.0, 1.0, 0.0]);
        assert_eq!(len(sub(a, b)), 1.0);
        let (a, b) = closest_segment_points(ZERO, ZERO, [2.0, 1.0, 0.0], [2.0, -1.0, 0.0]);
        assert_eq!((a, b), (ZERO, [2.0, 0.0, 0.0]));
    }

    #[test]
    fn crossing_between_keys_has_swept_penetration() {
        let swing_start = Capsule {
            a: [-1.0, 0.0, 0.0],
            b: [-1.0, 1.0, 0.0],
            radius: 0.12,
        };
        let swing_end = Capsule {
            a: [1.0, 0.0, 0.0],
            b: [1.0, 1.0, 0.0],
            radius: 0.12,
        };
        let planted = Capsule {
            a: [0.0, 0.5, -1.0],
            b: [0.0, 0.5, 1.0],
            radius: 0.15,
        };
        let report = capsule_clearance(swing_end, planted, swing_start, planted);
        assert_eq!(report.penetration, 0.0);
        assert_eq!(report.swept, 0.27);
        assert!(report.score > 0.0);
        assert!(report.swing_score > 0.0); // real between-key crossing remains penalized
        assert!(report.normal[0] < 0.0, "normal {:?}", report.normal);
    }

    #[test]
    fn sweep_reports_overlap_at_fixed_start() {
        let point = Capsule {
            a: ZERO,
            b: ZERO,
            radius: 0.1,
        };
        let end = Capsule {
            a: [1.0, 0.0, 0.0],
            b: [1.0, 0.0, 0.0],
            ..point
        };
        let report = capsule_clearance(end, point, point, point);
        assert_eq!(report.penetration, 0.0);
        assert_eq!(report.swept, 0.2);
        assert_eq!(report.swing_score,0.0); // leaving the inherited contact is not penalized
    }

    #[test]
    fn swept_probes_refine_a_narrow_crossing() {
        let swing_start = Capsule {
            a: [-0.63, 0.0, 0.0],
            b: [-0.63, 1.0, 0.0],
            radius: 0.005,
        };
        let swing_end = Capsule {
            a: [1.37, 0.0, 0.0],
            b: [1.37, 1.0, 0.0],
            radius: 0.005,
        };
        let planted = Capsule {
            a: [0.0, 0.5, -1.0],
            b: [0.0, 0.5, 1.0],
            radius: 0.005,
        };
        let report = capsule_clearance(swing_end, planted, swing_start, planted);
        assert_eq!(report.penetration, 0.0);
        assert!(report.swept > 0.0049 && report.swept <= 0.01);
    }
}
