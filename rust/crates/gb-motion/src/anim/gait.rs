//! Deterministic footprint planning for opt-in multi-support walks.
use super::m3::{smooth, ZERO};
use gb_core::math::*;
use gb_rig::Asset;
use serde_json::{json, Value};
use std::f64::consts::PI;

/// The stance fractions the walk solver bakes. `motion.clips.*.gait.duty`
/// outside this range is rejected rather than silently clamped.
pub const AUTHORED_DUTY: (f64, f64) = (0.05, 0.95);

const GRAVITY_METERS: f64 = 9.81;
const DYNAMIC_FROUDE: f64 = 0.12;
const SAMPLES: usize = 48;

#[derive(Clone, Debug)]
pub struct MassEstimate {
    pub point: V3,
    pub volume: Option<f64>,
    source: &'static str,
}

impl MassEstimate {
    pub(crate) fn from_asset(asset: &Asset, authored: Option<V3>, hub: V3) -> Self {
        if let Some(point) = authored {
            return Self {
                point,
                volume: None,
                source: "authored",
            };
        }
        // Integrate signed tetrahedra relative to the nearby hub. Fused mesh
        // components contribute according to their enclosed volume.
        let mut volume = 0.;
        let mut moment = ZERO;
        let point = |i: u32| {
            sub(
                [0, 1, 2].map(|k| asset.positions[i as usize * 3 + k] as f64),
                hub,
            )
        };
        for tri in asset.indices.chunks_exact(3) {
            let (a, b, c) = (point(tri[0]), point(tri[1]), point(tri[2]));
            let signed = dot(a, cross(b, c));
            volume += signed;
            moment = add(moment, scale(add(add(a, b), c), signed));
        }
        if volume.abs() < 1e-12 {
            return Self {
                point: hub,
                volume: None,
                source: "inferred from rig hub",
            };
        }
        Self {
            point: add(hub, scale(moment, 0.25 / volume)),
            volume: Some(volume.abs() / 6.),
            source: "inferred uniform density",
        }
    }

    pub fn to_json(&self) -> Value {
        json!({"point":self.point,"volume":self.volume,"source":self.source})
    }
}

#[derive(Clone, Debug)]
pub struct WalkSupport {
    pub limb: String,
    pub(crate) index: usize,
    pub length: f64,
    pub reach: f64,
    pub footprint: V3,
    pub support_radius: f64,
    pub(crate) stride_limit: f64,
    pub(crate) authored_offset: Option<f64>,
    pub offset: f64,
}

#[derive(Clone, Debug)]
pub struct WalkPlan {
    pub supports: Vec<WalkSupport>,
    pub mass_center: V3,
    pub frequency: f64,
    pub duty: f64,
    pub stride: f64,
    pub speed: f64,
    pub requested_speed: f64,
    pub(crate) body_drop: f64,
    leg_length: f64,
    meters_per_unit: f64,
    stability: Stability,
    candidates: usize,
}

#[derive(Clone, Debug)]
struct Stability {
    dynamic: bool,
    froude: f64,
    margin: f64,
    phase: f64,
    touches: usize,
    touch_phase: f64,
    overlap: f64,
    limiter: usize,
    limiting_reason: &'static str,
    feasible: bool,
    score: f64,
}

impl WalkPlan {
    pub(crate) fn plan(
        mut supports: Vec<WalkSupport>,
        mass_center: V3,
        leg_length: f64,
        frequency: f64,
        requested_speed: f64,
        authored_duty: Option<f64>,
        body_drop: f64,
        meters_per_unit: f64,
        lift_height: f64,
    ) -> Self {
        supports.sort_by(|a, b| a.limb.cmp(&b.limb));
        let n = supports.len();
        let reach_limiter = (0..n)
            .min_by(|&a, &b| {
                supports[a]
                    .stride_limit
                    .total_cmp(&supports[b].stride_limit)
            })
            .unwrap();
        let reach_cap = supports[reach_limiter].stride_limit;
        let height = (mass_center[1] - body_drop).max(0.15 * leg_length);
        let gravity = GRAVITY_METERS / meters_per_unit;
        let requested_froude = requested_speed.powi(2) / (gravity * height);
        let default_duty = clamp(
            1.0 - 1.0 / n as f64 + 0.045 - 0.39 * requested_froude,
            0.54,
            0.89,
        );
        let duties = if let Some(duty) = authored_duty {
            vec![clamp(duty, AUTHORED_DUTY.0, AUTHORED_DUTY.1)]
        } else {
            vec![
                default_duty,
                (default_duty + 0.075).min(0.92),
                (default_duty - 0.07).max(0.52),
            ]
        };
        let orders = candidate_orders(&supports);
        let mut best: Option<(Vec<f64>, f64, f64, Stability)> = None;
        let mut candidates = 0;
        let stride_for_speed = |duty: f64| requested_speed * duty / frequency;
        for duty in duties {
            let stride_cap = stride_for_speed(duty).min(reach_cap).max(1e-6 * leg_length);
            for stride in [stride_cap, 0.82 * stride_cap, 0.64 * stride_cap] {
                let speed = stride * frequency / duty;
                for order in &orders {
                    if !honors_anchor_order(&supports, order) {
                        continue;
                    }
                    let offsets = offsets_for_order(&supports, order, duty, leg_length);
                    let mut stability = evaluate(
                        &supports,
                        &offsets,
                        mass_center,
                        leg_length,
                        height,
                        frequency,
                        duty,
                        stride,
                        speed,
                        gravity,
                        lift_height,
                    );
                    if reach_cap <= 0. {
                        stability.feasible = false;
                        stability.limiter = reach_limiter;
                        stability.limiting_reason = "unreachable contact";
                    } else if stride_for_speed(duty) > reach_cap && stability.feasible {
                        stability.limiter = reach_limiter;
                        stability.limiting_reason = "available stance reach";
                    }
                    stability.score -= 0.52 * ((requested_speed - speed) / requested_speed).max(0.);
                    // Very short swings leave too little time for recovery.
                    stability.score -= 0.08
                        * (speed * duty / ((1. - duty) * (gravity * leg_length).sqrt())).powi(2);
                    candidates += 1;
                    if best.as_ref().is_none_or(|(_, _, _, previous)| {
                        (stability.feasible && !previous.feasible)
                            || (stability.feasible == previous.feasible
                                && stability.score > previous.score + 1e-10)
                    }) {
                        best = Some((offsets, duty, stride, stability));
                    }
                }
            }
        }
        let (offsets, duty, stride, stability) = best.unwrap();
        for (support, offset) in supports.iter_mut().zip(offsets) {
            support.offset = offset;
        }
        Self {
            supports,
            mass_center,
            frequency,
            requested_speed,
            duty,
            stride,
            speed: stride * frequency / duty,
            body_drop,
            leg_length,
            meters_per_unit,
            stability,
            candidates,
        }
    }

    pub fn phase_transfer(&self, phase: f64) -> V3 {
        let height = (self.mass_center[1] - self.body_drop).max(0.15 * self.leg_length);
        let tau = (height * self.meters_per_unit / GRAVITY_METERS).sqrt();
        let gain = response_gain(self.stability.dynamic, self.frequency, tau);
        planned_transfer(
            self.supports.iter().map(|f| (f, f.offset)),
            phase,
            self.duty,
            self.stride,
            self.mass_center,
            self.leg_length,
            self.stability.dynamic,
            gain,
        )
    }

    pub fn to_json(&self) -> Value {
        let s = &self.stability;
        let mut footfall_order: Vec<_> = self.supports.iter().collect();
        footfall_order.sort_by(|a, b| {
            (-a.offset)
                .rem_euclid(1.)
                .total_cmp(&(-b.offset).rem_euclid(1.))
        });
        json!({
            "wholeBody":true,"units":"grounded recipe units","metersPerUnit":self.meters_per_unit,
            "speed":self.speed,"requestedSpeed":self.requested_speed,"speedMetersPerSecond":self.speed*self.meters_per_unit,
            "speedReduced":self.speed < self.requested_speed * (1. - 1e-8),
            "stride":self.stride,"frequencyHz":self.frequency,"duty":self.duty,
            "bodyDrop":self.body_drop,"minimumSupportCount":s.touches,"minimumSupportPhase":s.touch_phase,
            "feasible":s.feasible,"unsupportedWalk":!s.feasible,"limitingLimb":self.supports[s.limiter].limb,
            "limitingReason":s.limiting_reason,
            "candidateCount":self.candidates,"footfallOrder":footfall_order.iter().map(|f|&f.limb).collect::<Vec<_>>(),
            "stability":{"criterion":if s.dynamic {"predictedCaptureRegion"}else{"slowSupportRegion"},
                "froude":s.froude,"dynamicThreshold":DYNAMIC_FROUDE,"worstPhase":s.phase,
                "margin":s.margin,"marginLegLengths":s.margin/self.leg_length,
                "minimumRequiredSupports":if s.dynamic {2}else{3},
                "marginTolerance":margin_tolerance(s.dynamic)*self.leg_length,
                "touchdownWeighting":if s.dynamic {Some("exponential capture time")} else {None},
                "maximumFootprintOverlap":s.overlap,"footprintOverlapTolerance":0.015*self.leg_length},
            "supports":self.supports.iter().map(|f|json!({"limb":f.limb,"length":f.length,"effectiveReach":f.reach,
                "offset":f.offset,"authoredOffset":f.authored_offset.is_some(),"footprint":f.footprint,"supportRadius":f.support_radius,
                "strideLimit":f.stride_limit,"footUp":(self.duty-f.offset).rem_euclid(1.),"footDown":(-f.offset).rem_euclid(1.)})).collect::<Vec<_>>()
        })
    }
}

// Harmonic response of the inverted pendulum to a moving support center.
// At high cadence, following every exchange with full body displacement
// would create a lateral capture velocity beyond the feet.
fn response_gain(dynamic: bool, frequency: f64, tau: f64) -> f64 {
    if dynamic {
        1. / (1. + (2. * PI * frequency * tau).powi(2))
    } else {
        1.
    }
}

fn planned_transfer<'a>(
    feet: impl Iterator<Item = (&'a WalkSupport, f64)>,
    phase: f64,
    duty: f64,
    stride: f64,
    mass: V3,
    length: f64,
    dynamic: bool,
    gain: f64,
) -> V3 {
    let (mut weighted, mut load) = (ZERO, 0.);
    for (foot, offset) in feet {
        let p = (phase + offset).rem_euclid(1.);
        if p >= duty {
            continue;
        }
        let t = p / duty;
        let pressure = (PI * t).sin().powi(2);
        let target = add(foot.footprint, [0., 0., stride * (0.5 - t)]);
        weighted = add(weighted, scale(target, pressure));
        load += pressure;
    }
    scale(transfer(weighted, load, mass, length, dynamic), gain)
}

fn transfer(weighted: V3, load: f64, mass: V3, length: f64, dynamic: bool) -> V3 {
    let delta = sub(scale(weighted, 1. / load.max(1e-8)), mass);
    let gain = smoothstep(0., 0.65, load);
    let shift =
        |d: f64, cap: f64, slope: f64| gain * cap * length * (slope * d / (cap * length)).tanh();
    // During slow transfers give the remaining feet more influence when
    // their combined pressure falls below two fully loaded supports. Blend
    // continuously as a foot unloads, keeping the same lateral travel cap.
    let boost = if dynamic {
        0.
    } else {
        0.04 * (1. - smoothstep(1.5, 2., load))
    };
    [
        shift(delta[0], 0.06, 0.47 + boost),
        0.,
        shift(delta[2], 0.04, 0.24),
    ]
}

fn candidate_orders(feet: &[WalkSupport]) -> Vec<Vec<usize>> {
    let n = feet.len();
    // Fix one foot to remove rotationally equivalent cycles. For larger
    // rigs, try geometric orders instead of a factorial search.
    fn permutations(order: &mut [usize], i: usize, out: &mut Vec<Vec<usize>>) {
        if i == order.len() {
            out.push(order.to_vec());
            return;
        }
        for j in i..order.len() {
            order.swap(i, j);
            permutations(order, i + 1, out);
            order.swap(i, j);
        }
    }
    let mut order: Vec<_> = (0..n).collect();
    let mut out = vec![];
    // The fallback guarantees an order even if every geometric candidate
    // conflicts with the authored anchors.
    if feet.iter().any(|f| f.authored_offset.is_some()) {
        order.sort_by(|&a, &b| {
            feet[b]
                .authored_offset
                .unwrap_or(f64::NEG_INFINITY)
                .total_cmp(&feet[a].authored_offset.unwrap_or(f64::NEG_INFINITY))
                .then(a.cmp(&b))
        });
        out.push(order.clone());
        order.sort_unstable();
        if feet.iter().all(|f| f.authored_offset.is_some()) {
            return out;
        }
    }
    if n <= 6 {
        permutations(
            &mut order,
            if feet.iter().any(|f| f.authored_offset.is_some()) {
                0
            } else {
                1
            },
            &mut out,
        );
        return out;
    }
    let mut center = ZERO;
    for f in feet {
        center = add(center, f.footprint);
    }
    center = scale(center, 1. / n as f64);
    for angle in [false, true] {
        order.sort_by(|&a, &b| {
            let key = |i: usize| {
                let p = sub(feet[i].footprint, center);
                if angle {
                    p[2].atan2(p[0])
                } else {
                    p[2]
                }
            };
            key(a).total_cmp(&key(b)).then(a.cmp(&b))
        });
        let starts = n.min(8);
        for anchor in 0..starts {
            let start = anchor * n / starts;
            for direction in [1, n - 1] {
                out.push((0..n).map(|i| order[(start + direction * i) % n]).collect());
            }
            let mut staggered = Vec::with_capacity(n);
            for i in 0..n.div_ceil(2) {
                staggered.push(order[(start + i) % n]);
                if i < n / 2 {
                    staggered.push(order[(start + i + n.div_ceil(2)) % n]);
                }
            }
            out.push(staggered);
        }
    }
    out
}

fn honors_anchor_order(feet: &[WalkSupport], order: &[usize]) -> bool {
    let anchors: Vec<_> = order
        .iter()
        .filter_map(|&i| feet[i].authored_offset)
        .collect();
    anchors
        .iter()
        .zip(anchors.iter().cycle().skip(1))
        .filter(|(a, b)| a < b)
        .count()
        <= 1
}

fn offsets_for_order(feet: &[WalkSupport], order: &[usize], duty: f64, length: f64) -> Vec<f64> {
    let weights: Vec<_> = order
        .iter()
        .enumerate()
        .map(|(i, &idx)| {
            let a = &feet[idx];
            let b = &feet[order[(i + 1) % order.len()]];
            let spacing = len(sub(a.footprint, b.footprint)) / length;
            let reach = ((a.reach - b.reach) / length).clamp(-0.6, 0.6);
            // Give short-reach feet more recovery time before their neighbors lift.
            1. + 0.09 / (0.2 + spacing) - 0.24 * reach
        })
        .collect();
    let anchors: Vec<_> = order
        .iter()
        .enumerate()
        .filter_map(|(slot, &foot)| {
            feet[foot]
                .authored_offset
                .map(|offset| (slot, (duty - offset).rem_euclid(1.)))
        })
        .collect();
    let mut offsets = vec![0.; feet.len()];
    if anchors.is_empty() {
        let total = weights.iter().sum::<f64>();
        let mut phase = 0.;
        for (&foot, weight) in order.iter().zip(weights) {
            offsets[foot] = (duty - phase).rem_euclid(1.);
            phase += weight / total;
        }
        return offsets;
    }
    let count = order.len();
    for (i, &(start, phase)) in anchors.iter().enumerate() {
        let (end, next_phase) = anchors[(i + 1) % anchors.len()];
        let span = if i + 1 == anchors.len() && anchors.iter().all(|&(_, p)| p == phase) {
            1.
        } else {
            (next_phase - phase).rem_euclid(1.)
        };
        let end = if end <= start { end + count } else { end };
        let total = (start..end).map(|slot| weights[slot % count]).sum::<f64>();
        let mut elapsed = 0.;
        for slot in start..end {
            let foot = order[slot % count];
            offsets[foot] = feet[foot]
                .authored_offset
                .unwrap_or_else(|| (duty - phase - span * elapsed / total).rem_euclid(1.));
            elapsed += weights[slot % count];
        }
    }
    offsets
}

fn evaluate(
    feet: &[WalkSupport],
    offsets: &[f64],
    mass: V3,
    length: f64,
    height: f64,
    frequency: f64,
    duty: f64,
    stride: f64,
    speed: f64,
    gravity: f64,
    lift_height: f64,
) -> Stability {
    let froude = speed * speed / (gravity * height);
    let dynamic = froude >= DYNAMIC_FROUDE;
    let capture_time = (height / gravity).sqrt();
    let mut out = Stability {
        dynamic,
        froude,
        margin: f64::INFINITY,
        phase: 0.,
        touches: feet.len(),
        touch_phase: 0.,
        overlap: 0.,
        limiter: 0,
        limiting_reason: "support margin",
        feasible: true,
        score: 0.,
    };
    let mut points = Vec::with_capacity(feet.len() * 4);
    let mut landings = Vec::with_capacity(feet.len());
    let mut locations = Vec::with_capacity(feet.len());
    let mut touches = vec![false; feet.len()];
    let mut hull = Vec::with_capacity(feet.len() * 4);
    let mut worst_lift = 0;
    let cycle_distance = speed / frequency;
    let mut neighboring_feet = vec![];
    for (a, first) in feet.iter().enumerate() {
        for (b, second) in feet.iter().enumerate().skip(a + 1) {
            let radius = first.support_radius + second.support_radius;
            let baseline = sub(first.footprint, second.footprint);
            if baseline[0].abs() < radius && baseline[2].abs() < radius + 2. * cycle_distance {
                neighboring_feet.push((a, b, radius));
            }
        }
    }
    // Check each side of contact transitions and of the dynamic forecast
    // window, where an upcoming touchdown becomes available to the model.
    let events = offsets.iter().flat_map(|&o| {
        let touchdown = -o;
        let earliest = touchdown - capture_time * frequency;
        [Some(touchdown), Some(duty - o), dynamic.then_some(earliest)]
            .into_iter()
            .flatten()
            .flat_map(|event| [(event - 1e-8).rem_euclid(1.), (event + 1e-8).rem_euclid(1.)])
    });
    let mut sample_count = 0;
    for cycle in (0..SAMPLES)
        .map(|i| i as f64 / SAMPLES as f64)
        .chain(events)
    {
        sample_count += 1;
        points.clear();
        landings.clear();
        locations.clear();
        let (mut load, mut weighted) = (0., ZERO);
        for (i, f) in feet.iter().enumerate() {
            let p = (cycle + offsets[i]).rem_euclid(1.);
            touches[i] = p < duty;
            let mut at = f.footprint;
            if touches[i] {
                let t = p / duty;
                at[2] += stride * (0.5 - t);
                let pressure = (PI * t).sin().powi(2);
                load += pressure;
                weighted = add(weighted, scale(at, pressure));
                points.extend(footprint_points(at, f.support_radius));
            } else {
                let t = (p - duty) / (1. - duty);
                let lift = lift_height * (PI * t).sin();
                at[1] += lift;
                at[2] +=
                    -0.5 * stride - cycle_distance * t * (1. - duty) + cycle_distance * smooth(t);
                if dynamic && (1. - p) / frequency <= capture_time {
                    let mut landing = f.footprint;
                    landing[2] += 0.5 * stride + cycle_distance * (1. - p);
                    landings.push((landing, f.support_radius, (1. - p) / frequency));
                }
            }
            locations.push(at);
        }
        let count = touches.iter().filter(|&&planted| planted).count();
        if count < out.touches {
            out.touches = count;
            out.touch_phase = cycle;
        }
        let gain = response_gain(dynamic, frequency, capture_time);
        let com = add(
            mass,
            scale(transfer(weighted, load, mass, length, dynamic), gain),
        );
        let mut point = [com[0], com[2]];
        if dynamic {
            // Include both lateral transfer velocity and propulsion. Sample
            // a centered derivative across the periodic phase boundary.
            let delta = 0.5 / SAMPLES as f64;
            let shift = |phase| {
                planned_transfer(
                    feet.iter().zip(offsets.iter().copied()),
                    phase,
                    duty,
                    stride,
                    mass,
                    length,
                    dynamic,
                    gain,
                )
            };
            let velocity = scale(
                sub(shift(cycle + delta), shift(cycle - delta)),
                frequency / (2. * delta),
            );
            point[0] += velocity[0] * capture_time;
            point[1] += (speed + velocity[2]) * capture_time;
        }
        extend_capture_region(&mut points, &landings, capture_time);
        let margin = support_margin(point, &mut points, &mut hull, length);
        out.score += margin.max(-length).min(0.12 * length) / length;
        if margin < out.margin {
            out.margin = margin;
            out.phase = cycle;
            worst_lift = (0..feet.len())
                .filter(|&i| !touches[i])
                .min_by(|&a, &b| {
                    let distance =
                        |i: usize| (point[0] - locations[i][0]).hypot(point[1] - locations[i][2]);
                    distance(a).total_cmp(&distance(b))
                })
                .unwrap_or(0);
        }
        for &(a, b, radius) in &neighboring_feet {
            let overlap = radius - len(sub(locations[a], locations[b]));
            if overlap > out.overlap {
                out.overlap = overlap;
                out.limiter = if touches[a] { b } else { a };
            }
        }
    }
    let minimum_count = if dynamic { 2 } else { 3 };
    let overlap_tolerance = 0.015 * length;
    out.feasible = out.touches >= minimum_count
        && out.margin >= -margin_tolerance(dynamic) * length
        && out.overlap <= overlap_tolerance;
    if out.overlap <= overlap_tolerance {
        out.limiter = worst_lift;
        if out.touches < minimum_count {
            out.limiting_reason = "insufficient support count";
        }
    } else {
        out.limiting_reason = "footprint interference";
    }
    out.score = out.score / sample_count as f64
        + 0.8 * out.margin.max(-length).min(0.12 * length) / length
        - 2.5 * out.overlap / length
        - 0.3 * minimum_count.saturating_sub(out.touches) as f64;
    out
}

// A landing adds less capture authority the longer it takes to arrive.
// In the linear inverted pendulum model, the future pressure contribution
// beyond time t is weighted by exp(-t/tau). Keep the current region and
// add its weighted sums with each reachable landing patch. This estimates
// feasible capture with the present stance maintained until touchdown.
fn extend_capture_region(points: &mut Vec<[f64; 2]>, landings: &[(V3, f64, f64)], tau: f64) {
    let planted_points = points.len();
    for &(landing, radius, time) in landings {
        let patch = footprint_points(landing, radius);
        let weight = (-time / tau).exp();
        for i in 0..planted_points {
            let [x, z] = points[i];
            points.extend(
                patch
                    .iter()
                    .map(|&[u, v]| [x + weight * (u - x), z + weight * (v - z)]),
            );
        }
    }
}

fn margin_tolerance(dynamic: bool) -> f64 {
    if dynamic {
        0.08
    } else {
        0.025
    }
}

fn footprint_points(p: V3, radius: f64) -> [[f64; 2]; 4] {
    [(0., -1.), (-1., 0.), (1., 0.), (0., 1.)].map(|(x, z)| [p[0] + x * radius, p[2] + z * radius])
}

fn support_margin(
    point: [f64; 2],
    points: &mut [[f64; 2]],
    hull: &mut Vec<[f64; 2]>,
    length: f64,
) -> f64 {
    if points.is_empty() {
        return -length;
    }
    points.sort_unstable_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let cross = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    hull.clear();
    for backwards in [false, true] {
        let start = hull.len();
        for i in 0..points.len() {
            let p = points[if backwards { points.len() - 1 - i } else { i }];
            while hull.len() >= start + 2
                && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.
            {
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
    }
    if hull.len() <= 2 {
        let a = hull[0];
        let b = *hull.last().unwrap();
        let edge = [b[0] - a[0], b[1] - a[1]];
        let squared = edge[0].powi(2) + edge[1].powi(2);
        let along = if squared > 0. {
            (((point[0] - a[0]) * edge[0] + (point[1] - a[1]) * edge[1]) / squared).clamp(0., 1.)
        } else {
            0.
        };
        return -(point[0] - a[0] - along * edge[0]).hypot(point[1] - a[1] - along * edge[1]);
    }
    (0..hull.len())
        .map(|i| {
            let (a, b) = (hull[i], hull[(i + 1) % hull.len()]);
            cross(a, b, point) / (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-12)
        })
        .fold(f64::INFINITY, f64::min)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quadruped(offset: Option<f64>) -> Vec<WalkSupport> {
        [(-0.32, -0.45), (0.32, -0.45), (-0.32, 0.45), (0.32, 0.45)]
            .into_iter()
            .enumerate()
            .map(|(index, (x, z))| WalkSupport {
                limb: format!("foot{index}"),
                index,
                length: 0.68,
                reach: 0.65,
                footprint: [x, 0., z],
                support_radius: 0.047,
                stride_limit: 0.62,
                authored_offset: offset,
                offset: 0.,
            })
            .collect()
    }

    #[test]
    fn free_footfalls_are_distributed_between_authored_anchors() {
        let mut feet = quadruped(None);
        feet[0].authored_offset = Some(0.18);
        feet[2].authored_offset = Some(0.68);
        let duty = 0.76;
        let order = [0, 1, 2, 3];
        let offsets = offsets_for_order(&feet, &order, duty, 0.68);
        assert_eq!(offsets[0], 0.18);
        assert_eq!(offsets[2], 0.68);
        // Positions 0 and 2 straddle the cycle boundary. The inferred
        // neighbors should interpolate on their own side of the anchors.
        for (a, b, next) in [(0, 1, 2), (2, 3, 0)] {
            let phase = |i: usize| (duty - offsets[i]).rem_euclid(1.);
            let span = (phase(next) - phase(a)).rem_euclid(1.);
            let inferred = (phase(b) - phase(a)).rem_euclid(1.);
            assert!(inferred > 0.2 && inferred < span - 0.2, "{offsets:?}");
        }

        feet[1].authored_offset = Some(0.93);
        assert!(honors_anchor_order(&feet, &order));
        assert!(!honors_anchor_order(&feet, &[0, 2, 1, 3]));
    }

    #[test]
    fn delayed_landing_has_less_capture_authority() {
        let landing = [0., 0., 1.];
        let margin = |time| {
            let mut points = vec![];
            points.extend(footprint_points(ZERO, 0.05));
            extend_capture_region(&mut points, &[(landing, 0.05, time)], 0.2);
            support_margin([0., 0.75], &mut points, &mut vec![], 1.)
        };
        assert!(margin(0.02) > 0.);
        assert!(margin(0.18) < 0.);
        let mut points = vec![];
        extend_capture_region(&mut points, &[(landing, 0.05, 0.02)], 0.2);
        assert!(points.is_empty());
        let mut line = [[-0.05, 0.], [0.05, 0.]];
        assert_eq!(
            support_margin([0., 0.75], &mut line, &mut vec![], 1.),
            -0.75
        );
    }

    #[test]
    fn walking_stability_depends_on_speed_scale_mass_and_authored_supports() {
        let plan = |speed, meters_per_unit, x, offset| {
            WalkPlan::plan(
                quadruped(offset),
                [x, 0.58, 0.01],
                0.68,
                2.4,
                speed,
                Some(0.76),
                0.04,
                meters_per_unit,
                0.09,
            )
        };
        let slow = plan(0.16, 1., 0., None);
        let dynamic = plan(1.25, 1., 0., None);
        assert!(slow.stability.feasible, "{:?}", slow.stability);
        assert!(dynamic.stability.feasible, "{:?}", dynamic.stability);
        assert!(!slow.stability.dynamic);
        assert!(dynamic.stability.dynamic);
        let smaller = plan(1.25, 0.15, 0., None);
        assert!(!smaller.stability.dynamic);
        let heavy_left = plan(0.16, 1., -0.9, None);
        assert!(!heavy_left.stability.feasible);
        assert!(heavy_left.stability.margin < slow.stability.margin);
        assert_ne!(heavy_left.phase_transfer(0.28), slow.phase_transfer(0.28));
        let forced_air = plan(0.16, 1., 0., Some(0.));
        assert!(!forced_air.stability.feasible);
        assert_eq!(forced_air.stability.touches, 0);
        assert!(forced_air.supports.iter().all(|f| f.offset == 0.));
    }
}
