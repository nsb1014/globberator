//! Bounded, serial corrections for the opt-in ground walk.
use super::{animator::Animator, m3::*};
use gb_core::math::*;
use std::f64::consts::PI;

pub(crate) const MAX_PASSES: usize = 4;
const SWEEP_STEPS: usize = 4;
const SWEEP_REFINEMENTS: usize = 4;
const BODY_SHIFT_FRACTION: f64 = 0.055;
const SWING_SHIFT_FRACTION: f64 = 0.12;
// Start swiveling before same-side knees touch so the angular rate limit
// allows time to separate them. The measured capsules keep their true radii.
const KNEE_CLEARANCE_BUFFER_FRACTION: f64 = 0.04;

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

fn capped(v: V3, radius: f64) -> V3 {
    scale(v, (radius / len(v).max(1e-12)).min(1.0))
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

    fn leg_pressure(&self, si: usize) -> f64 {
        (PI * clamp(self.st[si].stance_t, 0.0, 1.0)).sin().powi(2)
    }

    fn translate_body(&mut self, shift: V3) {
        for &bone in &self.rig.spine {
            self.g[bone].o = add(self.g[bone].o, shift);
        }
    }

    fn nominated_shift(&self, error: V3, pressure: f64) -> V3 {
        // Prefer changing height over lateral translation. Contact pressure
        // vanishes at lift-off and touchdown, where the support set changes.
        scale([0.45 * error[0], error[1], 0.60 * error[2]], pressure)
    }

    pub(crate) fn center_reachable_supports(
        &mut self,
        order: &[usize],
        targets: &[Option<V3>],
    ) -> V3 {
        let mut wanted = ZERO;
        let mut total = 0.0;
        for &si in order {
            let Some(target) = targets[si] else {
                continue;
            };
            if self.st[si].swinging {
                continue;
            }
            self.follow_girdle(si, target);
            let end = self.ankle_target(si, target).0;
            let chord = sub(end, self.hip_now(si));
            let reach = self.st[si].reach;
            let pressure = self.leg_pressure(si);
            let excess = (len(chord) - reach).max(0.0);
            wanted = add(
                wanted,
                self.nominated_shift(scale(unit(chord), excess), pressure),
            );
            total += pressure;
        }
        let shift = capped(
            scale(wanted, 1.0 / total.max(1.0)),
            BODY_SHIFT_FRACTION * self.leg_len,
        );
        if len2(shift) > 1e-16 {
            self.translate_body(shift);
            self.correction.passes += 1;
            shift
        } else {
            ZERO
        }
    }

    pub(crate) fn refine_planted_supports(
        &mut self,
        order: &[usize],
        targets: &[Option<V3>],
        shift: V3,
    ) -> f64 {
        let mut wanted = ZERO;
        let mut total = 0.0;
        let objective = |anim: &Self| -> (f64, f64) {
            order
                .iter()
                .filter_map(|&si| {
                    let target = targets[si]?;
                    (!anim.st[si].swinging).then(|| len2(sub(target, anim.contact(si))))
                })
                .fold((0.0, 0.0_f64), |(sum, peak), err| {
                    (sum + err, peak.max(err))
                })
        };
        for &si in order {
            let Some(target) = targets[si] else {
                continue;
            };
            if self.st[si].swinging {
                continue;
            }
            let error = sub(target, self.contact(si));
            let pressure = self.leg_pressure(si);
            wanted = add(wanted, self.nominated_shift(error, pressure));
            total += pressure;
        }
        let corrected = capped(
            add(shift, scale(wanted, 1.0 / total.max(1.0))),
            BODY_SHIFT_FRACTION * self.leg_len,
        );
        let delta = sub(corrected, shift);
        self.correction.max_body_shift = len(shift);
        if len(delta) < 1e-5 * self.leg_len {
            return shift[1];
        }
        let original_error = objective(self);
        let original_pose = self.g.clone();
        let original_warm = self.joint_warm.clone();
        let original_missing = self.missing_ik_rotation.clone();
        self.correction.passes += 1;
        self.translate_body(delta);
        for &si in &self.legs.clone() {
            if let Some(target) = targets[si] {
                self.solve(si, target, true, false);
            }
        }
        let trial_error = objective(self);
        let tolerance = 1e-6 * self.leg_len;
        if trial_error.0 + tolerance.powi(2) < original_error.0
            && trial_error.1.sqrt() <= original_error.1.sqrt() + tolerance
        {
            self.correction.max_body_shift = len(corrected);
            corrected[1]
        } else {
            self.g = original_pose;
            self.joint_warm = original_warm;
            self.missing_ik_rotation = original_missing;
            shift[1]
        }
    }

    fn limb_capsules(&self, si: usize, pose: &[X]) -> Vec<Capsule> {
        let limb = self.limb(si);
        let st = &self.st[si];
        let radius = |k: usize| {
            limb.radii
                .get(k)
                .or(limb.radii.last())
                .copied()
                .unwrap_or(0.025 * st.length)
        };
        let mut capsules = Vec::with_capacity(2 * st.bones.len());
        for (k, span) in st.bones.windows(2).enumerate() {
            // Two half-spans approximate the taper without using the entire
            // proximal radius along the length of a slender lower segment.
            let (a, b) = (pose[span[0]].o, pose[span[1]].o);
            let m = lerp3(a, b, 0.5);
            let r = 0.5 * (radius(k) + radius(k + 1));
            capsules.push(Capsule {
                a,
                b: m,
                radius: radius(k).max(r),
            });
            capsules.push(Capsule {
                a: m,
                b,
                radius: r.max(radius(k + 1)),
            });
        }
        if limb.has_foot {
            let foot = pose[*st.bones.last().unwrap()];
            let (a, b) = match &st.contacts {
                Some(contact) => (foot.apply(contact.heel), foot.apply(contact.toe)),
                None => (
                    foot.o,
                    foot.apply(st.knuckle_local.unwrap_or(st.sole_local)),
                ),
            };
            let foot_radius = st
                .pad_roll_surface
                .as_ref()
                .map(|points| {
                    let (lo, hi) = points
                        .iter()
                        .map(|p| p[0])
                        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                            (lo.min(p), hi.max(p))
                        });
                    (hi - lo) * 0.5
                })
                .filter(|&r| r.is_finite() && r > 0.0)
                .unwrap_or_else(|| radius(st.bones.len().saturating_sub(1)));
            capsules.push(Capsule {
                a,
                b,
                radius: foot_radius,
            });
        }
        capsules
    }

    fn clearance_at_limb(
        &self,
        si: usize,
        candidate: &[Capsule],
        current: &[Vec<Capsule>],
        previous: Option<&[Vec<Capsule>]>,
        order: &[usize],
        buffer_fraction: f64,
    ) -> Clearance {
        let mut out = Clearance::default();
        for &other in order {
            if other == si {
                continue;
            }
            for (i, &a) in candidate.iter().enumerate() {
                for (j, &b) in current[other].iter().enumerate() {
                    // Fused hips can overlap at rest. Allow only that much
                    // overlap on the first anatomical span. A further inward
                    // bend, including one between keys, still costs clearance.
                    let mut proxy = a;
                    if i < 2
                        && j < 2
                        && self.st[si].bones.len() >= 2
                        && self.st[other].bones.len() >= 2
                        && self.limb(si).spine_bone == self.limb(other).spine_bone
                    {
                        let half_span = |limb: usize, index: usize| {
                            let bones = &self.st[limb].bones;
                            let (p, q) = (self.rest[bones[0]], self.rest[bones[1]]);
                            let mid = lerp3(p, q, 0.5);
                            if index == 0 {
                                (p, mid)
                            } else {
                                (mid, q)
                            }
                        };
                        let (p, q) = half_span(si, i);
                        let (r, s) = half_span(other, j);
                        let (u, v) = closest_segment_points(p, q, r, s);
                        let allowed = (a.radius + b.radius - len(sub(u, v))).max(0.);
                        proxy.radius -= allowed;
                    } else if buffer_fraction > 0.
                        && self.st[si].side * self.st[other].side > 0.
                        && i < 2 * self.st[si].bones.len().saturating_sub(1)
                        && j < 2 * self.st[other].bones.len().saturating_sub(1)
                    {
                        proxy.radius +=
                            buffer_fraction * self.st[si].length.min(self.st[other].length);
                    }
                    let (old_a, old_b) = previous.map_or((a, b), |old| (old[si][i], old[other][j]));
                    let hit = capsule_clearance(proxy, b, old_a, old_b);
                    if hit.swept > out.swept {
                        out.other = Some(other);
                    }
                    out.penetration = out.penetration.max(hit.penetration);
                    out.swept = out.swept.max(hit.swept);
                    out.score += hit.score;
                    out.normal = add(out.normal, hit.normal);
                    out.swing_score += hit.swing_score;
                    out.swing_normal=add(out.swing_normal,hit.swing_normal);
                    out.swing_depth=out.swing_depth.max(hit.swing_depth);
                }
            }
        }
        out
    }

    fn has_carried_limb(&self, si: usize) -> bool {
        self.st
            .iter()
            .enumerate()
            .filter(|&(other, _)| other != si)
            .any(|(other, _)| {
                let mut parent = self.limb(other).parent_bone as isize;
                let girdle = self.limb(si).girdle.map(|(bone, _)| bone);
                while parent >= 0 {
                    let bone = parent as usize;
                    if girdle == Some(bone) || self.st[si].bones.contains(&bone) {
                        return true;
                    }
                    parent = self.parents[bone];
                }
                false
            })
    }

    fn swivel_limb(&mut self, si: usize, base: &[X], angle: f64) -> bool {
        let bones = &self.st[si].bones;
        let root = bones[0];
        let end = *bones.last().unwrap();
        let origin = base[root].o;
        let axis = sub(base[end].o, origin);
        let rotation = rot(axis, angle);
        // Rotating the whole interior preserves the inner relative turns
        // and endpoint, but changes the root and terminal local rotations.
        // A clearance trial has no authority to invent extra joint DOFs.
        let parent = self.parents[root];
        let up = if parent >= 0 { base[parent as usize].b } else { I3 };
        let before_end = rotation.mul(&base[bones[bones.len()-2]].b);
        let allowed = |i:usize,q:Quat| {
            let limit=self.rig.joint_intents.rows[i].intent.effective_rotation();
            let tol=if matches!(limit,gb_rig::joint_limits::Limit::Zero|gb_rig::joint_limits::Limit::Fixed){0.0001}else{0.05};
            limit.past(q)<=tol
        };
        if angle != 0. && (!allowed(root,up.inv().mul(&rotation.mul(&base[root].b)).normalized().to_quat())
            || !allowed(end,before_end.inv().mul(&base[end].b).normalized().to_quat())) { return false; }
        for &bone in &bones[..bones.len() - 1] {
            self.g[bone].o = add(origin, rotation.mv(sub(base[bone].o, origin)));
            self.g[bone].b = rotation.mul(&base[bone].b);
        }
        true
    }

    /// Rotate the bend plane about the fixed hip-to-ankle chord. Start every
    /// limb at its prior correction before scoring any individual change.
    /// Otherwise a limb is optimized against uncorrected neighbors that will
    /// move later in the pass, even when the previous corrections still fit.
    fn separate_knees(
        &mut self,
        order: &[usize],
        targets: &[Option<V3>],
        current: &mut [Vec<Capsule>],
        previous: Option<&[Vec<Capsule>]>,
    ) {
        let base = self.g.clone();
        let mut prior = self.correction.swivels.clone();
        let eligible: Vec<_> = order
            .iter()
            .copied()
            .filter(|&si| {
                let bones = &self.st[si].bones;
                targets[si].is_some()
                    && bones.len() >= 3
                    && !self.has_carried_limb(si)
                    && self.limb(si).root_range.is_none()
                    && len(sub(base[*bones.last().unwrap()].o, base[bones[0]].o))
                        >= 1e-5 * self.st[si].length
            })
            .collect();
        for &si in &eligible {
            if prior[si] != 0. {
                if self.swivel_limb(si, &base, prior[si]) {
                    current[si] = self.limb_capsules(si, &self.g);
                } else { prior[si]=0.; self.correction.swivels[si]=0.; }
            }
        }
        let limit = 55_f64.to_radians();
        // Each pass can improve the joint choice, but the final angle remains
        // within one integration step of the previous pose.
        let delta = (self.correction.elapsed * 12.).clamp(0., limit);
        while self.correction.passes < MAX_PASSES {
            let mut attempted = false;
            let mut changed = false;
            for &si in &eligible {
                let current_angle = self.correction.swivels[si];
                let hit = self.clearance_at_limb(
                    si,
                    &current[si],
                    current,
                    previous,
                    order,
                    KNEE_CLEARANCE_BUFFER_FRACTION,
                );
                // The approach buffer only anticipates same-side crossings.
                // A measured conflict can also involve opposite knees.
                let conflict = hit.other.is_some_and(|other| targets[other].is_some());
                if current_angle == 0. && (!conflict || hit.score == 0.) {
                    continue;
                }
                attempted = true;
                let min = (prior[si] - delta).max(-limit);
                let max = (prior[si] + delta).min(limit);
                let angle_cost = 0.0005 * self.st[si].length;
                let penalty = |angle: f64| (angle_cost * angle).powi(2);
                let mut best = (hit.score + penalty(current_angle), current_angle);
                for angle in std::iter::once(0.0_f64.clamp(min, max))
                    .chain((0..=8).map(|i| lerp(min, max, f64::from(i) / 8.)))
                {
                    if angle == current_angle {
                        continue;
                    }
                    if !self.swivel_limb(si, &base, angle) { continue; }
                    let proxy = self.limb_capsules(si, &self.g);
                    let trial = self.clearance_at_limb(
                        si,
                        &proxy,
                        current,
                        previous,
                        order,
                        KNEE_CLEARANCE_BUFFER_FRACTION,
                    );
                    let score = trial.score + penalty(angle);
                    if score < best.0 {
                        best = (score, angle);
                    }
                }
                // best is the baseline or a previously measured valid trial.
                self.swivel_limb(si, &base, best.1);
                self.correction.swivels[si] = best.1;
                current[si] = self.limb_capsules(si, &self.g);
                changed |= current_angle != best.1;
            }
            self.correction.passes += usize::from(attempted);
            if !changed {
                break;
            }
        }
    }

    pub(crate) fn avoid_limb_interference(
        &mut self,
        order: &[usize],
        targets: &[Option<V3>],
        previous_pose: Option<&[X]>,
    ) {
        let mut current: Vec<Vec<Capsule>> = (0..self.st.len())
            .map(|si| self.limb_capsules(si, &self.g))
            .collect();
        let previous = previous_pose.map(|pose| {
            (0..self.st.len())
                .map(|si| self.limb_capsules(si, pose))
                .collect::<Vec<_>>()
        });
        let swing: Vec<usize> = order
            .iter()
            .copied()
            .filter(|&si| {
                targets[si].is_some() && self.st[si].swinging && !self.has_carried_limb(si)
            })
            .collect();
        let previous = previous.as_deref();
        let mut corrected = targets.to_vec();
        let mut last_pose = self.g.clone();
        self.correction.swivels.resize(self.st.len(), 0.);
        let reserve = order.iter().any(|&i| {
            if targets[i].is_none() {
                return false;
            }
            self.correction.swivels[i].abs() > 1e-6
                || self
                    .clearance_at_limb(
                        i,
                        &current[i],
                        &current,
                        previous,
                        order,
                        KNEE_CLEARANCE_BUFFER_FRACTION,
                    )
                    .other
                    .is_some_and(|j| targets[j].is_some())
        });
        while self.correction.passes + usize::from(reserve) < MAX_PASSES && !swing.is_empty() {
            let mut attempted = false;
            let mut improved = false;
            for &si in &swing {
                let clearance =
                    self.clearance_at_limb(si, &current[si], &current, previous, order, 0.);
                let tolerance = 1e-5 * self.st[si].length;
                if clearance.swing_score < tolerance * tolerance {
                    continue;
                }
                let cap = SWING_SHIFT_FRACTION
                    * self.st[si].reach
                    * (PI * clamp(self.st[si].swing_t, 0.0, 1.0)).sin().powi(2);
                if cap <= tolerance {
                    continue;
                }
                attempted = true;
                // Change only the swing destination within this frame. The
                // gait still owns touchdown, foot roll and every planted foot.
                let base = targets[si].unwrap();
                let goal = corrected[si].unwrap();
                // Outward in the limb's own mount frame, carried by the posed
                // spine bone: on a turned or bent trunk, not world X.
                let side = self.st[si].side;
                let outward = scale(self.local_lateral(si), if side == 0.0 { 1.0 } else { side.signum() });
                let mut away = clearance.swing_normal;
                away[1] = away[1].max(0.0);
                let directions = [
                    unit(away),
                    outward,
                    UPV,
                    unit(add(outward, UPV)),
                    BACKV,
                    scale(BACKV, -1.0),
                ];
                let step = (clearance.swing_depth * 1.25).clamp(cap * 0.2, cap);
                let mut score = clearance.swing_score;
                let mut best = goal;
                let end = *self.st[si].bones.last().unwrap();
                let initial_error = len(sub(self.ankle_target(si, goal).0, self.g[end].o));
                last_pose.clone_from(&self.g);
                let saved_warm=self.joint_warm.get(&si).cloned();
                let saved_missing=self.missing_ik_rotation.clone();
                for direction in directions {
                    if len2(direction) < 1e-12 {
                        continue;
                    }
                    let trial = add(
                        base,
                        capped(add(sub(goal, base), scale(direction, step)), cap),
                    );
                    self.solve(si, trial, true, false);
                    let error = len(sub(self.ankle_target(si, trial).0, self.g[end].o));
                    let candidate = self.limb_capsules(si, &self.g);
                    let clearance =
                        self.clearance_at_limb(si, &candidate, &current, previous, order, 0.);
                    let trial_score =
                        clearance.swing_score + 4.0 * (error - initial_error).max(0.0).powi(2);
                    if trial_score + tolerance * tolerance < score {
                        score = trial_score;
                        best = trial;
                    }
                    self.g.clone_from(&last_pose);
                    self.missing_ik_rotation.clone_from(&saved_missing);
                    if let Some(w)=&saved_warm { self.joint_warm.insert(si,w.clone()); } else { self.joint_warm.remove(&si); }
                }
                if best != goal {
                    self.solve(si, best, true, false);
                    current[si] = self.limb_capsules(si, &self.g);
                    corrected[si] = Some(best);
                    improved = true;
                }
            }
            self.correction.passes += usize::from(attempted);
            if !improved {
                break;
            }
        }
        if reserve && self.correction.passes < MAX_PASSES {
            self.separate_knees(order, targets, &mut current, previous);
        }
        for &si in order {
            let Some(target) = corrected[si] else {
                continue;
            };
            self.correction.max_swing_shift = self
                .correction
                .max_swing_shift
                .max(len(sub(target, targets[si].unwrap())));
            let end = *self.st[si].bones.last().unwrap();
            let reach_error = len(sub(self.ankle_target(si, target).0, self.g[end].o));
            if reach_error > self.correction.max_reach_error {
                self.correction.max_reach_error = reach_error;
                self.correction.limiting_limb =
                    (reach_error > 1e-6 * self.leg_len).then(|| self.limb(si).key.clone());
            }
            if !self.st[si].swinging {
                let world_contact = self.world.apply(self.contact(si));
                self.correction.max_planted_error = self
                    .correction
                    .max_planted_error
                    .max(len(sub(world_contact, self.st[si].plant)));
            }
            let clearance = self.clearance_at_limb(si, &current[si], &current, previous, order, 0.);
            self.correction.max_penetration =
                self.correction.max_penetration.max(clearance.penetration);
            if clearance.swept > self.correction.max_swept_penetration {
                self.correction.max_swept_penetration = clearance.swept;
                self.correction.closest_pair = clearance
                    .other
                    .map(|other| [self.limb(si).key.clone(), self.limb(other).key.clone()]);
            }
        }
    }
}

#[cfg(test)]
#[path = "../../../gb-tools/tests/common/bodies.rs"]
mod bodies;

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

    #[test]
    fn authored_supports_do_not_invent_motion_for_attached_tail() {
        let mut recipe = gb_core::Recipe::from_value(super::bodies::walker("walker")).unwrap();
        recipe.0["motion"]["wholeBody"] = serde_json::json!(false);
        recipe.0["scale"] = serde_json::json!({"metersPerUnit":0.5});
        recipe.0["motion"]["style"] = serde_json::json!({"footRoll":0,"wholeBody":true,
            "offsets":{"hind_L":{"walk":0.0},"hind_R":{"walk":0.5},"fore_L":{"walk":0.25},"fore_R":{"walk":0.75}}
        });
        let asset = gb_rig::assemble(&recipe,&gb_rig::AssembleOptions{voxel:Some(0.025),..Default::default()}).unwrap();
        let rig = crate::anim::AnimRig::from_asset(&asset,&recipe).unwrap();
        let mut a = Animator::new(rig);
        let tail: Vec<usize> = a.rig.limbs.iter().filter(|l|l.role=="tail").flat_map(|l|l.bones.iter().copied()).collect();
        assert!(!tail.is_empty());
        assert!(a.play("walk"));
        assert_eq!(a.walk_plan.as_ref().unwrap().to_json()["metersPerUnit"],0.5);
        let first_support = a.legs[0];
        let p0 = a.contact(first_support);
        let mut moved = 0.0_f64;
        for _ in 0..64 {
            a.step(1./64.);
            moved = moved.max(len(sub(a.contact(first_support),p0)));
            for &bone in &tail {
                let parent=asset.bones[bone].parent.unwrap();
                let local=a.g[parent].inv().then(&a.g[bone]);
                assert!(len(sub(local.o,sub(a.rest[bone],a.rest[parent])))<1e-9);
                for axis in [RIGHTV,UPV,BACKV] { assert!(len(sub(local.b.mv(axis),axis))<1e-9); }
            }
        }
        assert!(moved>0.01, "actually moving supports, not a static control");
    }

    #[test]
    fn seeded_limb_interference_is_corrected_with_fixed_supports() {
        let mut recipe = gb_core::Recipe::from_value(super::bodies::walker("walker")).unwrap();
        recipe.0["motion"]["wholeBody"] = serde_json::json!(true);
        recipe.0["motion"]["style"] = serde_json::json!({
            "offsets":{"hind_L":{"walk":0.0},"hind_R":{"walk":0.5},"fore_L":{"walk":0.25},"fore_R":{"walk":0.75}}
        });
        let asset = gb_rig::assemble(
            &recipe,
            &gb_rig::AssembleOptions {
                voxel: Some(0.025),
                ..Default::default()
            },
        )
        .unwrap();
        let rig = crate::anim::AnimRig::from_asset(&asset, &recipe).unwrap();
        let mut animator = Animator::new(rig);
        assert!(animator.play("walk"));
        assert!(animator.correction.active);
        let order = animator.clearance_order();
        let swing = order
            .iter()
            .copied()
            .find(|&i| animator.limb(i).key == "fore_L")
            .unwrap();
        let planted = order
            .iter()
            .copied()
            .find(|&i| animator.limb(i).key == "fore_R")
            .unwrap();
        let inv = animator.world.inv();
        let mut targets = vec![None; animator.st.len()];
        for &si in &animator.legs {
            animator.st[si].swinging = false;
            targets[si] = Some(inv.apply(animator.st[si].foot));
        }
        animator.st[swing].swinging = true;
        animator.st[swing].swing_t = 0.5;
        let target = add(targets[swing].unwrap(), scale(UPV, 0.08 * animator.leg_len));
        targets[swing] = Some(target);
        animator.solve(swing, target, true, false);
        // Move the opposite limb's posed lower segment into the swinging
        // limb's path. Give the two legs a separating direction.
        for (&b, &a) in animator.st[planted]
            .bones
            .iter()
            .zip(&animator.st[swing].bones)
        {
            animator.g[b] = animator.g[a];
            animator.g[b].o[0] -= 0.018 * animator.st[swing].side;
        }
        let bones_before = animator.g.clone();
        let plants_before: Vec<V3> = animator.st.iter().map(|st| st.plant).collect();
        let before: Vec<Vec<Capsule>> = order
            .iter()
            .enumerate()
            .map(|(si, _)| animator.limb_capsules(si, &animator.g))
            .collect();
        let original =
            animator.clearance_at_limb(swing, &before[swing], &before, Some(&before), &order, 0.);
        assert!(original.score > 0.0);
        animator.correction = CorrectionFrame {
            active: true,
            ..Default::default()
        };
        animator.avoid_limb_interference(&order, &targets, Some(&bones_before));
        assert!((1..=MAX_PASSES).contains(&animator.correction.passes));
        assert!(
            animator.correction.max_swing_shift > 0.0,
            "{:?}",
            animator.correction
        );
        assert!(
            animator.correction.max_swing_shift
                <= SWING_SHIFT_FRACTION * animator.st[swing].reach + 1e-12
        );
        let after: Vec<Vec<Capsule>> = (0..animator.st.len())
            .map(|si| animator.limb_capsules(si, &animator.g))
            .collect();
        let result =
            animator.clearance_at_limb(swing, &after[swing], &after, Some(&before), &order, 0.);
        assert!(result.score < original.score);
        for &si in &animator.legs {
            assert_eq!(animator.st[si].plant, plants_before[si]);
            if si == swing {
                continue;
            }
            for &bone in &animator.st[si].bones {
                // Solved again to the same pose, so the last bit can differ.
                let (now, was) = (&animator.g[bone], &bones_before[bone]);
                assert!(len(sub(now.o, was.o)) < 1e-12);
                assert!([[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]
                    .iter()
                    .all(|&axis| len(sub(now.b.mv(axis), was.b.mv(axis))) < 1e-12));
            }
        }
    }
}
