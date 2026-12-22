//! Bounded secondary rotation on coordinated walks. Procedural support and
//! authored poses are baked first. Springs propose motion on the remaining
//! channels, then every frame of a chain shares one accepted blend weight.
use super::BoneTrack;
use crate::anim::{
    clearance::closest_segment_points,
    m3::{M3, X},
    rig::{AnimRig, LimbInfo},
};
use crate::dynamics::{simulate_frames, Chain};
use crate::pose::Poser;
use gb_core::math::*;
use serde_json::{json, Value};
use std::collections::HashMap;

const MAX_JOINT_DEG: f64 = 35.0;
const MAX_CHAIN_DEG: f64 = 30.0;
const MAX_ADDED_DEG_PER_SEC: f64 = 150.0;
const MAX_TOTAL_DEG_PER_SEC: f64 = 240.0;
const MAX_ADDED_SEAM_DEG_PER_SEC: f64 = 10.0;

type Overlay = HashMap<String, Vec<(f64, f64)>>;

#[derive(Clone, Copy)]
struct Span {
    a: usize,
    b: usize,
    radius: f64,
}

impl Span {
    fn ends(self, pose: &[X]) -> (V3, V3) {
        (pose[self.a].o, pose[self.b].o)
    }

    fn gap(self, other: Self, pose: &[X]) -> f64 {
        let (a, b) = self.ends(pose);
        let (c, d) = other.ends(pose);
        let (p, q) = closest_segment_points(a, b, c, d);
        len(sub(p, q)) - self.radius - other.radius
    }
}

pub(super) fn reserve(
    mut bone: usize,
    reason: &'static str,
    parents: &[Option<usize>],
    owners: &mut [Option<&'static str>],
) {
    // A parent rotation moves every descendant in export space, even when
    // the descendant's authored local channel is left byte-for-byte intact.
    while owners[bone].is_none() {
        owners[bone] = Some(reason);
        let Some(parent) = parents[bone] else { break };
        bone = parent;
    }
}

fn ownership(
    rig: &AnimRig,
    poser: &Poser,
    tracks: &[BoneTrack],
    overlay: Option<&Overlay>,
) -> Vec<Option<&'static str>> {
    let mut owners = vec![None; poser.len()];
    let has = |name: &str| overlay.is_some_and(|o| o.contains_key(name));
    for bone in 0..poser.len() {
        if tracks.iter().any(|t| t.rotates(bone) || t.translates(bone)) {
            reserve(bone, "bone overlay", &poser.parent, &mut owners);
        }
    }
    for limb in &rig.limbs {
        let authored = (limb.role == "tail" && has("tail_lift"))
            || (!matches!(limb.role.as_str(), "tail" | "leg" | "wing") && has("arms_up"))
            || overlay.is_some_and(|o| {
                o.keys().any(|key| {
                    [&limb.key, &limb.uid].iter().any(|name| {
                        key.strip_prefix(name.as_str())
                            .and_then(|s| s.strip_prefix('.'))
                            .is_some_and(|channel| {
                                matches!(
                                    channel,
                                    "hand.x"
                                        | "hand.y"
                                        | "hand.z"
                                        | "weight"
                                        | "swivel"
                                        | "hand_pitch"
                                        | "hand_yaw"
                                        | "hand_roll"
                                )
                            })
                    })
                })
            });
        let owner = match limb.role.as_str() {
            _ if authored => "limb overlay",
            "leg" => "gait support",
            "arm" => "arm pose",
            "wing" if has("flap") => "limb overlay",
            "wing" => "wing pose",
            _ => continue,
        };
        for &bone in limb.bones.iter().chain(&limb.joint_support) {
            reserve(bone, owner, &poser.parent, &mut owners);
        }
    }
    for part in &rig.parts {
        if part.cap == "flap" && (has("flap") || !part.stows.is_empty()) {
            reserve(
                part.bone,
                if has("flap") {
                    "part overlay"
                } else {
                    "stowed pose"
                },
                &poser.parent,
                &mut owners,
            );
        }
        if has("mouth") || has("finger_curl") || has("grasp") {
            for jaw in &part.jaws {
                reserve(jaw.bone, "part overlay", &poser.parent, &mut owners);
            }
        }
    }
    owners
}

fn radians(q: Quat) -> f64 {
    2.0 * len([q[0], q[1], q[2]]).atan2(q[3].abs())
}

fn relative(a: Quat, b: Quat) -> Quat {
    quat_mul(quat_conj(a), b)
}

fn angular_velocity(a: Quat, b: Quat, fps: f64) -> V3 {
    let q = relative(a, b);
    scale(
        norm([q[0], q[1], q[2]]),
        radians(q).to_degrees().copysign(q[3]) * fps,
    )
}

#[derive(Default)]
struct RotationBounds {
    peak: f64,
    chain: f64,
    added_speed: f64,
    speed: f64,
    seam: f64,
    exceeds_speed: bool,
}

fn rotation_bounds(
    base: &[Vec<Quat>],
    posed: &[Vec<Quat>],
    bones: &[usize],
    fps: f64,
) -> RotationBounds {
    let mut bounds = RotationBounds::default();
    let n = posed.len() - 1;
    for i in 0..n {
        let mut excursion = 0.0;
        for &bone in bones {
            let old = base[i][bone];
            let new = posed[i][bone];
            let delta = relative(old, new);
            let next = relative(base[i + 1][bone], posed[i + 1][bone]);
            let angle = radians(delta).to_degrees();
            excursion += angle;
            bounds.peak = bounds.peak.max(angle);
            bounds.added_speed = bounds
                .added_speed
                .max(len(angular_velocity(delta, next, fps)));
            let before = len(angular_velocity(old, base[i + 1][bone], fps));
            let after = len(angular_velocity(new, posed[i + 1][bone], fps));
            bounds.speed = bounds.speed.max(after);
            bounds.exceeds_speed |= after > before.max(MAX_TOTAL_DEG_PER_SEC) + 1e-8;
        }
        bounds.chain = bounds.chain.max(excursion);
    }
    for &bone in bones {
        let jump = |frames: &[Vec<Quat>]| {
            let first = angular_velocity(frames[0][bone], frames[1][bone], fps);
            let last = angular_velocity(frames[n - 1][bone], frames[n][bone], fps);
            len(sub(first, last))
        };
        bounds.seam = bounds.seam.max((jump(posed) - jump(base)).max(0.0));
    }
    bounds
}

struct Samples<'a> {
    parents: &'a [Option<usize>],
    trans: &'a [Vec<V3>],
    scales: &'a [Vec<V3>],
}

impl Samples<'_> {
    fn pose(&self, quats: &[Vec<Quat>], i: usize, t: f64) -> Vec<X> {
        let mut poses = vec![X::default(); self.parents.len()];
        for (bone, parent) in self.parents.iter().enumerate() {
            let q = quat_slerp(quats[i][bone], quats[i + 1][bone], t);
            let s = lerp3(self.scales[i][bone], self.scales[i + 1][bone], t);
            let offset = lerp3(self.trans[i][bone], self.trans[i + 1][bone], t);
            let local = X::new(M3::from_quat(q).mul(&M3::diag(s[0], s[1], s[2])), offset);
            poses[bone] = parent.map_or(local, |p| poses[p].then(&local));
        }
        poses
    }

    fn for_each(
        &self,
        base: &[Vec<Quat>],
        posed: &[Vec<Quat>],
        mut test: impl FnMut(usize, &[X], &[X]) -> bool,
    ) -> bool {
        (0..base.len() - 1).all(|i| {
            [0.0, 0.5]
                .into_iter()
                .all(|t| test(i, &self.pose(base, i, t), &self.pose(posed, i, t)))
        })
    }
}

/// Spring constraints are checked against the baked hierarchy, including
/// nonuniform scale and midpoint interpolation. Allow existing seam overlaps
/// in the proxy geometry while disallowing additional penetration.
fn check_spans(
    samples: &Samples,
    base: &[Vec<Quat>],
    posed: &[Vec<Quat>],
    spans: &[Span],
    obstacles: &[Span],
    tolerance: f64,
) -> Result<(f64, f64), &'static str> {
    let mut result: Result<(f64, f64), _> = Ok((0.0, f64::INFINITY));
    samples.for_each(base, posed, |_, before, after| {
        for &span in spans {
            let (a, b) = span.ends(before);
            let (c, d) = span.ends(after);
            let stretch = (len(sub(a, b)) - len(sub(c, d))).abs();
            if stretch > tolerance {
                result = Err("segment length");
                return false;
            }
            let ground_before = a[1].min(b[1]) - span.radius;
            let ground = c[1].min(d[1]) - span.radius;
            if ground < ground_before.min(0.0) - tolerance {
                result = Err("ground clearance");
                return false;
            }
            let (stretch_max, gap_min) = result.as_mut().unwrap();
            *stretch_max = (*stretch_max).max(stretch);
            *gap_min = (*gap_min).min(ground);
            for &other in obstacles {
                if [span.a, span.b]
                    .iter()
                    .any(|b| *b == other.a || *b == other.b)
                {
                    continue;
                }
                let gap = span.gap(other, after);
                if gap < span.gap(other, before).min(0.0) - tolerance {
                    result = Err("appendage clearance");
                    return false;
                }
                *gap_min = (*gap_min).min(gap);
            }
        }
        true
    });
    result
}

fn limb_span(limb: &LimbInfo, k: usize, a: usize, b: usize, rest: &[V3]) -> Span {
    let fallback = 0.03 * len(sub(rest[b], rest[a]));
    let r = |i: usize| {
        limb.radii
            .get(i)
            .copied()
            .or_else(|| limb.radii.last().copied())
            .unwrap_or(fallback)
    };
    Span {
        a,
        b,
        radius: r(k).max(r(k + 1)).max(0.0),
    }
}

fn chain_spans(rig: &AnimRig, poser: &Poser, chain: &Chain) -> Vec<Span> {
    let limb = rig.limbs.iter().find(|l| l.key == chain.name);
    chain
        .bones
        .iter()
        .zip(&chain.ends)
        .enumerate()
        .filter_map(|(k, (&a, &end))| {
            let next = limb
                .and_then(|l| l.bones.get(k + 1))
                .or_else(|| chain.bones.get(k + 1))
                .copied();
            let matches =
                |b: usize| poser.parent[b] == Some(a) && len(sub(poser.rest_local[b], end)) < 1e-9;
            let b = match next {
                Some(b) if matches(b) => b,
                Some(_) => return None,
                None => {
                    let mut children = (0..poser.len()).filter(|&b| matches(b));
                    let first = children.next()?;
                    if children.next().is_some() {
                        return None;
                    }
                    first
                }
            };
            Some(limb.map_or(
                Span {
                    a,
                    b,
                    radius: 0.03 * len(end),
                },
                |l| limb_span(l, k, a, b, &rig.rest),
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_length_and_floor_at_interpolated_poses() {
        let parents = [None, Some(0)];
        let trans = vec![vec![[0.0, 0.3, 0.0], [1.0, 0.0, 0.0]]; 3];
        let scales = vec![vec![[1.0; 3]; 2]; 3];
        let base = vec![vec![QID; 2]; 3];
        let mut candidate = base.clone();
        candidate[1][0] = quat_axis_angle([0.0, 0.0, 1.0], -0.5);
        let spans = [Span {
            a: 0,
            b: 1,
            radius: 0.1,
        }];
        let samples = Samples {
            parents: &parents,
            trans: &trans,
            scales: &scales,
        };
        assert_eq!(
            check_spans(&samples, &base, &candidate, &spans, &[], 1e-6),
            Err("ground clearance")
        );

        // Rotating a chain below a nonuniform scale can stretch its links
        // even when the secondary solver writes only local rotations.
        let parents = [None, Some(0), Some(1)];
        let trans = vec![vec![[0.0, 1.0, 0.0], [0.0; 3], [1.0, 0.0, 0.0]]; 3];
        let scales = vec![vec![[2.0, 1.0, 1.0], [1.0; 3], [1.0; 3]]; 3];
        let base = vec![vec![QID; 3]; 3];
        let mut candidate = base.clone();
        candidate[1][1] = quat_axis_angle([0.0, 0.0, 1.0], 0.5);
        let spans = [Span {
            a: 1,
            b: 2,
            radius: 0.1,
        }];
        let samples = Samples {
            parents: &parents,
            trans: &trans,
            scales: &scales,
        };
        assert_eq!(
            check_spans(&samples, &base, &candidate, &spans, &[], 1e-6),
            Err("segment length")
        );
    }

    #[test]
    fn measures_cumulative_excursion_and_speed_through_loop_seam() {
        let base = vec![vec![QID; 2]; 3];
        let mut candidate = base.clone();
        candidate[1] = vec![quat_axis_angle([1.0, 0.0, 0.0], 20.0 * D2R); 2];
        let bounds = rotation_bounds(&base, &candidate, &[0, 1], 30.0);
        assert!((bounds.chain - 40.0).abs() < 1e-10);
        assert!((bounds.added_speed - 600.0).abs() < 1e-10);
        assert!((bounds.seam - 1200.0).abs() < 1e-10);
        assert!(bounds.exceeds_speed);
    }
}

pub(super) fn coordinate(
    rig: &AnimRig,
    poser: &Poser,
    tracks: &[BoneTrack],
    overlay: Option<&Overlay>,
    locked: &[(usize, &'static str)],
    chains: &[Chain],
    quats: &mut [Vec<Quat>],
    trans: &[Vec<V3>],
    scales: &[Vec<V3>],
    stance: &[Vec<bool>],
    leg_keys: &[String],
    fps: f64,
    speed: f64,
) -> Value {
    let samples = Samples {
        parents: &poser.parent,
        trans,
        scales,
    };
    let mut owners = ownership(rig, poser, tracks, overlay);
    for &(bone, owner) in locked {
        reserve(bone, owner, &poser.parent, &mut owners);
    }
    let before_secondary = quats.to_vec();
    let mut ordered = chains.iter().collect::<Vec<_>>();
    ordered.sort_by(|a, b| a.name.cmp(&b.name));
    let geometry = ordered
        .iter()
        .map(|ch| chain_spans(rig, poser, ch))
        .collect::<Vec<_>>();
    let obstacles: Vec<_> = rig
        .spine
        .windows(2)
        .enumerate()
        .map(|(k, span)| {
            let (w, h) = rig.spine_radii[k];
            let (nw, nh) = rig.spine_radii[k + 1];
            Span {
                a: span[0],
                b: span[1],
                radius: w.min(h).min(nw.min(nh)).max(0.0),
            }
        })
        .chain(rig.limbs.iter().flat_map(|limb| {
            limb.bones
                .windows(2)
                .enumerate()
                .map(|(k, span)| limb_span(limb, k, span[0], span[1], &rig.rest))
        }))
        .chain(
            ordered
                .iter()
                .zip(&geometry)
                .filter(|(ch, _)| !rig.limbs.iter().any(|l| l.key == ch.name))
                .flat_map(|(_, spans)| spans.iter().copied()),
        )
        .collect();
    let mut report = Vec::with_capacity(chains.len());
    for (ch, spans) in ordered.into_iter().zip(&geometry) {
        let mut owned = ch.clone();
        owned.bones.clear();
        owned.ends.clear();
        owned.contacts.clear();
        let mut blocked = vec![];
        for (k, (&bone, &end)) in ch.bones.iter().zip(&ch.ends).enumerate() {
            if let Some(owner) = owners[bone] {
                blocked.push(json!({"bone":rig.names[bone], "owner":owner}));
            } else if len(end) > 1e-9 {
                owned.bones.push(bone);
                owned.ends.push(end);
                owned.contacts.extend(ch.contacts.get(k).cloned());
            }
        }
        if owned.bones.is_empty() {
            report.push(json!({"chain":ch.name, "blocked":blocked, "blend":0.0, "peakDeg":0.0}));
            continue;
        }
        if spans.len() != ch.bones.len() {
            report.push(json!({"chain":ch.name, "blocked":blocked, "blend":0.0, "peakDeg":0.0, "limit":"unresolved segment"}));
            continue;
        }
        // A secondary rotation also moves any attached appendage below it.
        // Include those links in the same floor, stretch and pair checks.
        let mut carried = vec![false; poser.len()];
        for (bone, parent) in poser.parent.iter().enumerate() {
            carried[bone] = owned.bones.contains(&bone) || parent.is_some_and(|p| carried[p]);
        }
        let carried_spans = obstacles
            .iter()
            .copied()
            .filter(|s| carried[s.a] || carried[s.b])
            .collect::<Vec<_>>();
        let tolerance = ch.ends.iter().copied().map(len).sum::<f64>().max(0.001) * 1e-6;
        let base = quats.to_vec();
        let mut spring = base.clone();
        let p = &mut owned.params;
        p.max_deg = p.max_deg.clamp(0.0, MAX_JOINT_DEG);
        // The existing fixed-step spring integrator stays comfortably stable
        // when spring frequency and damping are bounded relative to its step.
        p.damping = p.damping.min(2.0);
        p.freq = p.freq.min(fps / (6.0 * (1.0 + p.stiffen)));
        let joint_limit = p.max_deg;
        simulate_frames(
            poser,
            &mut spring,
            trans,
            std::slice::from_ref(&owned),
            fps,
            speed,
            None,
        );
        let mut blend = 0.0;
        let mut used = RotationBounds::default();
        let mut stretch = None;
        let mut clearance = None;
        let mut limit = None;
        if spring.iter().all(|f| {
            owned
                .bones
                .iter()
                .all(|&b| f[b].iter().all(|x| x.is_finite()))
        }) {
            let mut candidate = base.clone();
            for weight in [1.0, 0.5, 0.25, 0.125] {
                for ((row, base), spring) in candidate.iter_mut().zip(&base).zip(&spring) {
                    for &b in &owned.bones {
                        row[b] = quat_slerp(base[b], spring[b], weight);
                    }
                }
                let bounds = rotation_bounds(&base, &candidate, &owned.bones, fps);
                let rejected = if bounds.peak > joint_limit + 1e-8 || bounds.chain > MAX_CHAIN_DEG {
                    Some("excursion")
                } else if bounds.exceeds_speed || bounds.added_speed > MAX_ADDED_DEG_PER_SEC {
                    Some("joint speed")
                } else if bounds.seam > MAX_ADDED_SEAM_DEG_PER_SEC {
                    Some("loop velocity")
                } else {
                    match check_spans(&samples, &base, &candidate, &carried_spans, &obstacles, tolerance) {
                        Ok(_) if bounds.peak <= 1e-8 => Some("no spring excursion"),
                        Ok((d, gap)) => {
                            blend = weight;
                            stretch = Some(d);
                            clearance = Some(gap);
                            used = bounds;
                            quats.clone_from_slice(&candidate);
                            break;
                        }
                        Err(reason) => Some(reason),
                    }
                };
                limit = rejected;
            }
        } else {
            limit = Some("nonfinite spring result");
        }
        if blend > 0.0 {
            for &bone in &owned.bones {
                reserve(bone, "earlier secondary chain", &poser.parent, &mut owners);
            }
        }
        // The spring kept clear at full strength. A share of it may not.
        let inside = (blend > 0.0).then(|| crate::dynamics::still_inside(&owned, poser, trans, &base, quats)).flatten()
            .map(|(by, f)| json!({"by":round_dp(by, 5), "time":round_dp(f as f64 / fps, 4)}));
        report.push(json!({"chain":ch.name, "bones":owned.bones.iter().map(|&b| &rig.names[b]).collect::<Vec<_>>(),
            "stillInside":inside, "blocked":blocked, "blend":blend, "limit":limit,
            "peakDeg":used.peak, "cumulativeDeg":used.chain, "maxDegPerSecond":used.speed,
            "maxAddedDegPerSecond":used.added_speed, "addedLoopVelocityJumpDegPerSecond":used.seam,
            "maxLengthChange":stretch, "minProxyClearance":clearance}));
    }
    let mut max_planted_delta: f64 = 0.0;
    let mut max_contact_delta: f64 = 0.0;
    let supports: Vec<_> = leg_keys
        .iter()
        .filter_map(|key| rig.limbs.iter().find(|l| l.key == *key))
        .collect();
    if !chains.is_empty() {
        samples.for_each(&before_secondary, quats, |i, a, b| {
            for (k, limb) in supports.iter().enumerate() {
                let bone = *limb.bones.last().unwrap();
                let mut check = |p| {
                    let change = len(sub(a[bone].apply(p), b[bone].apply(p)));
                    max_contact_delta = max_contact_delta.max(change);
                    if stance[i][k] {
                        max_planted_delta = max_planted_delta.max(change);
                    }
                };
                check(limb.sole_local);
                if let Some(contacts) = &limb.contacts {
                    check(contacts.heel);
                    check(contacts.toe);
                }
            }
            true
        });
    }
    json!({"chains":report, "supportCheck":{
        "maxPlantedContactChange":max_planted_delta,"maxContactChange":max_contact_delta,
        "sampledMidpoints":!chains.is_empty(), "clearanceModel":"bone capsules and floor"
    }})
}
