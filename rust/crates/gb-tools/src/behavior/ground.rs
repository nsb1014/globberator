use gb_core::{json as j, math::*};
use gb_render::scene::JointTransform;
use serde_json::{json, Value};

pub(crate) struct GroundFrame {
    root_motion: bool,
    speed: f64,
    /// The trunk's heading from +Z toward +X, radians: in-place and root
    /// motion travel along it.
    heading: f64,
    travel: Vec<[f64; 4]>,
    /// When each row is, if they are not evenly spaced.
    travel_times: Vec<f64>,
}

impl GroundFrame {
    pub(crate) fn new(meta: &Value) -> Self {
        Self {
            root_motion: meta["rootMotion"] == true,
            speed: j::f(meta, "speed", 0.0),
            heading: j::f(meta, "heading", 0.0).to_radians(),
            travel: j::arr(meta, "travel")
                .iter()
                .filter_map(|row| {
                    let numbers = j::nums(row);
                    numbers.try_into().ok()
                })
                .collect(),
            travel_times: j::nums(&meta["travelTimes"]),
        }
    }

    pub(crate) fn point(&self, p: V3, t: f64, duration: f64) -> V3 {
        if self.root_motion {
            return p;
        }
        if self.travel.len() < 2 {
            return add(p, self.advance(t));
        }
        let r = gb_motion::reuse::along(&self.travel, &self.travel_times, t, duration);
        let (s, c) = r[3].to_radians().sin_cos();
        [
            c * p[0] + s * p[2] + r[0],
            p[1] + r[1],
            -s * p[0] + c * p[2] + r[2],
        ]
    }

    /// The unit direction of travel on the ground.
    pub(crate) fn forward(&self) -> V3 {
        let (s, c) = self.heading.sin_cos();
        [s, 0.0, c]
    }

    /// Travel after `t` seconds at the declared speed, along the heading.
    pub(crate) fn advance(&self, t: f64) -> V3 {
        scale(self.forward(), self.speed * t)
    }

    fn source(&self) -> &'static str {
        if self.root_motion {
            "exported root transform"
        } else if self.travel.len() >= 2 {
            "exported travel and yaw"
        } else {
            "exported forward speed"
        }
    }
}

#[derive(Clone, Copy)]
enum Phase {
    Stance,
    Swing,
    Unknown,
}

fn phases(meta: &Value, key: &str, steps: usize) -> Vec<Phase> {
    let events = j::arr(meta, "events");
    let mut marks: Vec<_> = events
        .iter()
        .filter(|e| e["foot"] == key)
        .filter_map(|e| {
            let phase = e["phase"].as_f64()?;
            let state = match e["type"].as_str()? {
                "footup" => Phase::Swing,
                "footdown" => Phase::Stance,
                _ => return None,
            };
            (0.0..=1.0).contains(&phase).then_some((phase, state))
        })
        .collect();
    if marks.is_empty() {
        // Other feet can have explicit events while this one never changes
        // state. The export alone cannot distinguish always up from down.
        let phase = if meta["supportIntent"] == "explicit" || events
            .iter()
            .any(|e| matches!(e["type"].as_str(), Some("footup" | "footdown")))
            || j::f(meta, "speed", 0.0).abs() > 1e-8
        {
            Phase::Unknown
        } else {
            Phase::Stance
        };
        return vec![phase; steps + 1];
    }
    marks.sort_by(|a, b| a.0.total_cmp(&b.0));
    let initial = if meta["loop"] == false {
        match marks[0].1 {
            Phase::Stance => Phase::Swing,
            _ => Phase::Stance,
        }
    } else {
        marks.last().unwrap().1
    };
    (0..=steps)
        .map(|i| {
            let p = i as f64 / steps as f64;
            let at = marks.partition_point(|(phase, _)| *phase <= p);
            if at == 0 {
                initial
            } else {
                marks[at - 1].1
            }
        })
        .collect()
}

pub(super) struct Foot {
    pub key: String,
    pub sole: usize,
    pub rolling: Option<[usize; 2]>,
    pub length: f64,
}

pub(crate) type Xz = [f64; 2];

fn turn(a: Xz, b: Xz, c: Xz) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

pub(crate) fn hull(mut points: Vec<Xz>) -> Vec<Xz> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let half = |seq: &mut dyn Iterator<Item = &Xz>| {
        let mut boundary = Vec::new();
        for &p in seq {
            while boundary.len() >= 2
                && turn(
                    boundary[boundary.len() - 2],
                    boundary[boundary.len() - 1],
                    p,
                ) <= 0.0
            {
                boundary.pop();
            }
            boundary.push(p);
        }
        boundary.pop();
        boundary
    };
    let mut polygon = half(&mut points.iter());
    polygon.extend(half(&mut points.iter().rev()));
    polygon
}

fn planar_distance(a: V3, b: V3) -> f64 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

fn segment_distance(p: Xz, a: Xz, b: Xz) -> f64 {
    let v = [b[0] - a[0], b[1] - a[1]];
    let u = [p[0] - a[0], p[1] - a[1]];
    let f = ((u[0] * v[0] + u[1] * v[1]) / (v[0] * v[0] + v[1] * v[1])).clamp(0.0, 1.0);
    (u[0] - f * v[0]).hypot(u[1] - f * v[1])
}

pub(crate) fn margin(p: Xz, hull: &[Xz]) -> Option<f64> {
    match hull {
        [] => None,
        [a] => Some(-(p[0] - a[0]).hypot(p[1] - a[1])),
        [a, b] => Some(-segment_distance(p, *a, *b)),
        _ => {
            let mut inside = true;
            let mut nearest = f64::INFINITY;
            for (&a, &b) in hull.iter().zip(hull.iter().cycle().skip(1)) {
                inside &= turn(a, b, p) >= 0.0;
                nearest = nearest.min(segment_distance(p, a, b));
            }
            Some(if inside { nearest } else { -nearest })
        }
    }
}

fn add_measured_landing(points: &mut Vec<Xz>, planted_count: usize, touchdown: Xz, weight: f64) {
    for i in 0..planted_count {
        let start = points[i];
        points.push(std::array::from_fn(|axis| {
            start[axis] + weight * (touchdown[axis] - start[axis])
        }));
    }
}

fn point_record(value: f64, frame: usize, label: &str, length: f64, dt: f64, n: usize) -> Value {
    json!({"valueM":value,"ofLegLength":value/length,"frame":frame,"phase":frame as f64/n as f64,
        "time":frame as f64*dt,"bone":label})
}

pub(super) fn report(
    meta: &Value,
    rest: &[JointTransform],
    frames: &[Vec<JointTransform>],
    duration: f64,
    feet: &[Foot],
    mass_center: Option<(usize, V3, &str)>,
    scheduled_support: bool,
) -> Value {
    if meta["grounded"] == false || feet.is_empty() {
        return json!({"status":"inapplicable","reason": if feet.is_empty() {"no fitted foot markers"} else {"clip is airborne or aquatic"}});
    }
    let steps = frames.len() - 1;
    let dt = duration / steps as f64;
    if !(0..=steps).any(|i| j::on_ground(meta, i as f64 * dt)) {
        return json!({"status":"inapplicable","reason":"the clip's ground times fall between these samples; see the ground gate"});
    }
    let ground = GroundFrame::new(meta);
    let mut supports = vec![Vec::new(); frames.len()];
    let mut rows = Vec::with_capacity(feet.len());
    let mut findings = Vec::new();
    for foot in feet {
        let on = |i: usize| j::on_ground(meta, i as f64 * dt);
        let mut phase = phases(meta, &foot.key, steps);
        for (i, p) in phase.iter_mut().enumerate() { if !on(i) { *p = Phase::Unknown; } }
        let contacts: &[usize] = if let Some(ref p) = foot.rolling {
            p
        } else {
            std::slice::from_ref(&foot.sole)
        };
        let point = |frame: usize, k: usize| {
            ground.point(frames[frame][k].position, frame as f64 * dt, duration)
        };
        let lowest = |frame: usize, candidates: &[usize]| {
            candidates
                .iter()
                .map(|&k| (point(frame, k), k))
                .min_by(|a, b| a.0[1].total_cmp(&b.0[1]))
                .unwrap()
        };
        let record = |v, i, k: usize| point_record(v, i, &rest[k].name, foot.length, dt, steps);
        let mut stance_count = 0;
        let mut slip: Option<(f64, usize, usize)> = None;
        let mut penetration = (0.0, 0, foot.sole);
        let mut low_swing = None;
        let mut high_swing = None;
        for (i, state) in phase.iter().enumerate() {
            let check = contacts.iter().copied().chain([foot.sole]);
            for k in check {
                let y = point(i, k)[1];
                if on(i) && -y > penetration.0 {
                    penetration = (-y, i, k);
                }
            }
            let (p, k) = lowest(i, contacts);
            match state {
                Phase::Stance => {
                    stance_count += 1;
                    supports[i].push((&foot.key, [p[0], p[2]]));
                }
                Phase::Swing => {
                    if low_swing.is_none_or(|(y, _, _)| p[1] < y) {
                        low_swing = Some((p[1], i, k));
                    }
                    if high_swing.is_none_or(|(y, _, _)| p[1] > y) {
                        high_swing = Some((p[1], i, k));
                    }
                }
                Phase::Unknown => {}
            }
        }
        // Each contiguous run gets a separate mid-stance anchor. Trim
        // touchdown/lift-off interpolation without trimming a clip boundary.
        let trim = (steps as f64 * 0.02).ceil() as usize;
        for run in (0..phase.len()).collect::<Vec<_>>().chunk_by(|&a, &b| {
            matches!(phase[a], Phase::Stance) == matches!(phase[b], Phase::Stance)
        }) {
            let start = run[0];
            let end = *run.last().unwrap();
            if !matches!(phase[start], Phase::Stance) || end - start < 2 {
                continue;
            }
            let lo = start + if start == 0 { 0 } else { trim };
            let hi = end.saturating_sub(if end == steps { 0 } else { trim });
            if lo >= hi {
                continue;
            }
            let anchor = (lo + hi) / 2;
            for i in lo..=hi {
                let (dist, k) = contacts
                    .iter()
                    .map(|&k| (planar_distance(point(i, k), point(anchor, k)), k))
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .unwrap();
                if slip.is_none_or(|(peak, _, _)| dist > peak) {
                    slip = Some((dist, i, k));
                }
            }
        }
        let slip = slip.map(|(v, i, k)| record(v, i, k));
        let penetration = record(penetration.0, penetration.1, penetration.2);
        let min_clearance = low_swing.map(|(v, i, k)| record(v, i, k));
        let peak_clearance = high_swing.map(|(v, i, k)| record(v, i, k));
        for (code, sample, limit, view) in [
            ("motion.stanceSlip", slip.as_ref(), 0.08, "three_quarter"),
            ("motion.groundPenetration", Some(&penetration), 0.08, "side"),
        ] {
            if let Some(sample) = sample.filter(|s| j::f(s, "ofLegLength", 0.0) > limit) {
                let mut finding = sample.clone();
                finding["code"] = json!(code);
                finding["class"] = json!("physical");
                finding["blocking"] = json!(false);
                finding["units"] = json!("m");
                finding["reference"] = Value::Null;
                finding["view"] = json!(view);
                finding["foot"] = json!(foot.key);
                finding["screenAtOfLegLength"] = json!(limit);
                findings.push(finding);
            }
        }
        rows.push(json!({"foot":foot.key,"legLengthM":foot.length,"stanceSamples":stance_count,
            "schedule": if phase.iter().all(|s| matches!(s, Phase::Unknown)) {"unknown"}
                else if j::arr(meta, "events").iter().any(|e| e["foot"] == foot.key) {"exported events"}
                else {"stationary assumption"},
            "markers":contacts.iter().map(|&k| &rest[k].name).collect::<Vec<_>>(),
            "peakHorizontalSlip":slip,"peakGroundPenetration":penetration,
            "minSwingClearance":min_clearance,"peakSwingClearance":peak_clearance}));
    }

    let leg_length = feet.iter().map(|f| f.length).sum::<f64>() / feet.len() as f64;
    let support = mass_center.filter(|_| scheduled_support).map(|(carrier, offset, source)| {
        let dynamic = meta["stabilityCriterion"] == "predictedCaptureRegion";
        let trajectory: Vec<_> = frames.iter().enumerate().map(|(i, frame)| {
            let joint = &frame[carrier];
            let carried = joint.basis.iter().zip(offset).fold(joint.position, |p, (&axis, weight)| add(p, scale(axis, weight)));
            ground.point(carried, i as f64 * dt, duration)
        }).collect();
        // A straight, closed support cycle can borrow actual early landings from
        // the next cycle. Its travel-space displacement includes root motion
        // exactly once. Never extrapolate a turn or a one-shot action.
        let advance = sub(trajectory[steps], trajectory[0]);
        let repeat = meta["loop"] == true && ground.travel.is_empty()
            && len(sub(advance, ground.advance(duration))) < 1e-3*leg_length;
        let mut worst: Option<(f64, usize)> = None;
        let mut empty = 0;
        let samples: Vec<_> = supports.iter().enumerate().map(|(i, planted)| {
            let p = trajectory[i];
            let mut target = [p[0], p[2]];
            let mut points: Vec<_> = planted.iter().map(|(_, xz)| *xz).collect();
            let mut upcoming = Vec::new();
            let mut complete = true;
            let capture_time = dynamic.then(|| (p[1].max(0.0) / 9.80665).sqrt());
            if let Some(horizon) = capture_time {
                let velocity = if repeat && (i == 0 || i == steps) {
                    scale(sub(add(trajectory[1],advance),trajectory[steps-1]),0.5/dt)
                } else {
                    let lo = i.saturating_sub(1);
                    let hi = (i + 1).min(steps);
                    scale(sub(trajectory[hi],trajectory[lo]),1./((hi-lo) as f64*dt))
                };
                target = [p[0] + velocity[0]*horizon, p[2] + velocity[2]*horizon];
                let until = i.saturating_add((horizon/dt).floor() as usize);
                let last = if repeat {i+steps} else {steps};
                complete = until <= last;
                for k in i+1..=until.min(last) {
                    let index = if k > steps {k-steps} else {k};
                    for (foot, xz) in &supports[index] {
                        if !planted.iter().any(|(f,_)|f == foot)
                            && !supports[index-1].iter().any(|(f,_)|f == foot)
                            && !upcoming.iter().any(|(f,_,_)|f == foot) {
                            let touchdown = if k > steps {
                                [xz[0] + advance[0], xz[1] + advance[2]]
                            } else {
                                *xz
                            };
                            let weight = (-((k - i) as f64 * dt) / horizon).exp();
                            upcoming.push((*foot, k, weight));
                            add_measured_landing(&mut points, planted.len(), touchdown, weight);
                        }
                    }
                }
            }
            let hull = hull(points);
            let m = complete.then(|| margin(target, &hull)).flatten();
            empty += usize::from(planted.is_empty());
            if let Some(m) = m {
                if worst.is_none_or(|(low, _)| m < low) { worst = Some((m, i)); }
            }
            json!({"frame":i,"phase":i as f64 / steps as f64,"time":i as f64 * dt,
                "projectedCenterM":[p[0],p[2]],"feet":planted.iter().map(|(foot, _)| *foot).collect::<Vec<_>>(),
                "capturePointM":dynamic.then_some(target),"captureHorizonSeconds":capture_time,"horizonComplete":complete,
                "upcomingFootfalls":upcoming.iter().map(|(foot,frame,weight)| json!({"foot":foot,"frame":if *frame>steps {*frame-steps} else {*frame},"cycle":usize::from(*frame>steps),"captureWeight":weight})).collect::<Vec<_>>(),
                "hullM":hull,"marginM":m,"marginOfLegLength":m.map(|v|v/leg_length)})
        }).collect();
        json!({"status":"estimated","source":source,"criterion":if dynamic {"predictedCaptureRegion"} else {"slowSupportRegion"},
            "meanLegLengthM":leg_length,"airborneOrUnknownSamples":empty,
            "touchdownWeighting":dynamic.then_some("exponential capture time"),
            "worstMargin":worst.map(|(m,i)|point_record(m,i,&rest[carrier].name,leg_length,dt,steps)),
            "samples":samples,"reference":null,"blocking":false})
    });
    json!({"status":"measured","space":"travel-compensated ground plane","travelSource":ground.source(),
        "feet":rows,"support":support.unwrap_or_else(||json!({"status":"unavailable","reason":
            if scheduled_support {"no mass center or carrier"} else {"no explicit support schedule; use motion balance for this action"}})),
        "findings":findings})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapping_stance_and_unreported_foot_are_distinct() {
        let meta = json!({"speed":0.3,"events":[
            {"foot":"leg_L","type":"footup","phase":0.2},
            {"foot":"leg_L","type":"footdown","phase":0.8}
        ]});
        let known = phases(&meta, "leg_L", 10);
        assert!(matches!(known[0], Phase::Stance));
        assert!(matches!(known[5], Phase::Swing));
        assert!(matches!(known[9], Phase::Stance));
        assert!(phases(&meta, "leg_R", 10)
            .iter()
            .all(|p| matches!(p, Phase::Unknown)));
    }

    #[test]
    fn support_margin_is_signed_and_handles_two_contacts() {
        let triangle = hull(vec![[0., 0.], [2., 0.], [0., 2.]]);
        assert_eq!(margin([0.5, 0.5], &triangle), Some(0.5));
        assert_eq!(margin([-0.5, 0.5], &triangle), Some(-0.5));
        assert_eq!(margin([0., 0.5], &[[0., 0.], [2., 0.]]), Some(-0.5));
        assert_eq!(margin([0., 0.], &[]), None);
    }

    #[test]
    fn delayed_touchdown_extends_measured_capture_region_partway() {
        let mut points = vec![[-1., 0.], [1., 0.]];
        add_measured_landing(&mut points, 2, [0., 2.], 0.5);
        assert!(margin([0., 0.75], &hull(points.clone())).unwrap() > 0.);
        assert!(margin([0., 1.25], &hull(points)).unwrap() < 0.);
    }

    #[test]
    fn travel_compensation_is_applied_once() {
        let meta = json!({"speed": 0.4, "travel":[[0.,0.,0.,0.],[1.,0.,2.,90.]]});
        let p = GroundFrame::new(&meta).point([0., 0., 1.], 1., 1.);
        assert!(len(sub(p, [2., 0., 2.])) < 1e-10);
        let mut baked = meta;
        baked["rootMotion"] = json!(true);
        assert_eq!(GroundFrame::new(&baked).point(p, 1., 1.), p);
    }
}
