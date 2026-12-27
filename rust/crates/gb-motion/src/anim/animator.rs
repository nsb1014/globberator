//! Mechanical ground support and explicit pose solver. Every selected
//! support's phase/timing/travel is authored by the recipe. No named actions
//! supply choreography. All math uses recipe space (+Y up, +Z forward).
use super::m3::*;
use super::rig::*;
use super::gait::{WalkPlan, WalkSupport};
use gb_core::math::*;
use std::collections::HashMap;
use std::f64::consts::PI;

pub const CRAWL_SPEED_FACTOR: f64 = 0.48;
pub const SPRAWL_LIMIT: f64 = 0.35;
const SIDESTEP: f64 = 3.0;
const SIDESTEP_CAP: f64 = 3.2;
const MAX_PELVIS_DROP: f64 = 0.45;
const KNUCKLE_WRIST_TRAVEL: f64 = 15.0 * PI / 180.0;
const CONTACT_SLIP: f64 = 0.02;
pub const STANCE_SHARE: f64 = 0.3;

pub fn step_rate_ease() -> f64 { SIDESTEP_CAP.ln() }

pub struct Action { pub length: f64, pub tracks: HashMap<String, Vec<(f64, f64)>> }

#[derive(Clone, Debug)]
pub struct CurlTable { pub v: Vec<V3>, pub bends: Vec<(V3, f64)>, pub frames: Vec<M3>, pub samples: Vec<(f64, f64)>, pub rest: f64 }

#[derive(Clone, Debug)]
pub struct ArmInfo { pub hand: f64, pub span_clearance: Vec<(usize, f64, f64)>, pub floor: f64, pub curl: Option<CurlTable>, pub out: V3 }

/// Per-limb animation state (the Python `st` dict).
#[derive(Clone, Debug)]
pub struct St {
    pub l: usize,
    pub bones: Vec<usize>,
    pub rest_j: Vec<V3>,
    pub lengths: Vec<f64>,
    pub length: f64,
    pub side: f64,
    pub u: f64,
    pub sole_local: V3,
    pub plant: V3,
    pub swinging: bool,
    pub swing_t: f64,
    pub swing_dur: f64,
    pub lift: V3,
    pub phase: f64,
    pub prev_phase: f64,
    pub offset: f64,
    pub walk_offset: f64,
    pub run_offset: f64,
    pub foot: V3,
    pub lift_h: f64,
    pub tip_frame: M3,
    pub pad_roll_surface: Option<Vec<V3>>,
    pub knuckle_local: Option<V3>,
    pub knuckle_level: Option<M3>,
    pub bend_ref: Vec<Option<V3>>,
    pub reach: f64,
    pub contacts: Option<Contacts>,
    pub stance_ankles: Option<HashMap<&'static str, Vec<(f64, V3)>>>,
    pub footprint_shift: f64,
    pub stance_t: f64,
    pub pivot: Option<V3>,
    /// Folded wing shapes by the pose they were asked for.
    pub clear: Option<ArmInfo>,
}

pub struct Animator {
    pub rig: AnimRig,
    pub(super) joint_warm:HashMap<usize,Vec<Quat>>,
    pub(super) joint_misses:HashMap<String,f64>,
    // Unprojected procedural rotation requests for this pose, not warm-up.
    pub(super) missing_ik_rotation:std::collections::BTreeMap<usize,f64>,
    pub(super) seed_fallbacks:HashMap<String,usize>,
    pub(super) joint_order:Vec<usize>,
    pub(super) part_order:Vec<usize>,
    /// Direct explicit pose controls, preserving bind for unrelated joints.
    pub(super) authored_rest_pose: bool,
    pub(super) authored_ground_pose: bool,
    pub rest: Vec<V3>,
    pub parents: Vec<isize>,
    pub g: Vec<X>,
    pub flag: Vec<bool>,
    pub world: X,
    pub time: f64,
    pub speed: f64,
    pub turn: f64,
    pub target_speed: f64,
    pub target_turn: f64,
    pub clip: String,
    pub action: String,
    pub action_t: f64,
    pub st: Vec<St>,
    pub legs: Vec<usize>,
    pub arms: Vec<usize>,
    pub apps: Vec<usize>,
    pub leg_len: f64,
    pub gait_clock: f64,
    pub gait_freq: f64,
    pub duty: f64,
    pub profile: String,
    pub run_progress: f64,
    pub bob_vel: f64,
    pub prev_bob: f64,
    pub humanoid: bool,
    pub walk_speed: f64,
    /// What kept the walk below the speed the recipe asks for: a limb that
    /// would lose its footing, or the longest step the legs take.
    pub walk_limit: Option<String>,
    /// How the walk's step rate changes for a stated speed.
    pub walk_pace: f64,
    pub walk_plan: Option<WalkPlan>,
    pub(crate) correction: super::clearance::CorrectionFrame,
    pub run_speed: f64,
    pub step_boost: f64,
    pub walk_settle: f64,
    pub run_settle: f64,
    pub move_dir: V3,
    pub setup_done: bool,
    /// Recipe-authored actions (motion.clips with tracks).
    pub custom: HashMap<String, Action>,
    /// Tracks added over each loop cycle (phase 0..1) by a custom clip's overlay.
    pub overlay: Option<HashMap<String, Vec<(f64, f64)>>>,
}

fn signed_bend_correction(incoming: V3, outgoing: V3, reference: Option<V3>, minimum: f64, maximum: f64) -> Option<M3> {
    let mut axis = cross(incoming, outgoing);
    let mut ang = angle(incoming, outgoing);
    if len2(axis) < 1e-10 {
        match reference {
            None => return bend_correction(incoming, outgoing, minimum, maximum),
            Some(r) => { axis = r; ang = 0.0; }
        }
    }
    let sign = if reference.map_or(false, |r| dot(axis, r) < 0.0) { -1.0 } else { 1.0 };
    let target = clamp(sign * ang, minimum, maximum);
    if (target - sign * ang).abs() < 1e-7 { return None; }
    Some(rot(axis, sign * target - ang))
}

fn bend_correction(incoming: V3, outgoing: V3, minimum: f64, maximum: f64) -> Option<M3> {
    let ang = angle(incoming, outgoing);
    let target = clamp(ang, minimum, maximum);
    if (ang - target).abs() < 1e-7 { return None; }
    let mut axis = cross(incoming, outgoing);
    if len2(axis) < 1e-10 {
        axis = cross(incoming, RIGHTV);
        if len2(axis) < 1e-10 { axis = cross(incoming, UPV); }
    }
    Some(rot(axis, target - ang))
}

pub use gb_rig::joint_limits::bend_about;

/// True for a leg that sprawls like an arthropod's (leg_pose.sprawls).
pub fn sprawls(rest_joints: &[V3], side: f64, length: f64, limit: f64) -> bool {
    let hip = rest_joints[0];
    let length = length.max(1e-6);
    let side = if side == 0.0 { 1.0 } else { side };
    if rest_joints[1..].iter().map(|j| (j[0] - hip[0]) * side).fold(f64::NEG_INFINITY, f64::max) > limit * length { return true; }
    rest_joints[1..rest_joints.len() - 1].iter().any(|j| j[1] > hip[1] + 0.02 * length)
}

impl Animator {
    pub fn new(rig: AnimRig) -> Animator {
        let rest = rig.rest.clone();
        let parents = rig.parents.clone();
        let n = rest.len();
        // The planner re-roots the spine at its hub; a parent's asset ID
        // can be greater than a child's. Its FK must follow that topology.
        let mut joint_order: Vec<_> = (0..n).collect();
        joint_order.sort_by_key(|&i| {
            let mut depth = 0;
            let mut at = parents[i];
            while at >= 0 { depth += 1; at = parents[at as usize]; }
            depth
        });
        let mut rank=vec![0;n];
        for (k,&i) in joint_order.iter().enumerate(){rank[i]=k;}
        let mut part_order:Vec<_>=(0..rig.parts.len()).collect();
        part_order.sort_by_key(|&i|rank[rig.parts[i].bone]);
        let mut a = Animator {
            authored_rest_pose: false, authored_ground_pose: false, g: vec![X::default(); n], flag: vec![false; n],
            world: X::default(), time: 0.0, speed: 0.0, turn: 0.0, target_speed: 0.0, target_turn: 0.0,
            clip: "idle".into(), action: String::new(), action_t: 0.0,
            st: vec![], legs: vec![], arms: vec![], apps: vec![], leg_len: rig.leg_len.max(0.05),
            gait_clock: 0.0, gait_freq: 1.0, duty: 0.6, profile: "walk".into(), run_progress: 0.0,
            bob_vel: 0.0, prev_bob: 0.0, humanoid: false, walk_speed: 0.0, walk_limit: None, walk_pace: 1.0, run_speed: 0.0, step_boost: 1.0,
            walk_plan: None, correction: Default::default(),
            walk_settle: 0.0, run_settle: 0.0, move_dir: BACKV,

            setup_done: false, custom: HashMap::new(), overlay: None,
            rest, parents, rig,joint_warm:HashMap::new(),joint_misses:HashMap::new(),missing_ik_rotation:Default::default(),seed_fallbacks:HashMap::new(),joint_order,part_order,
        };
        for li in 0..a.rig.limbs.len() {
            let l = a.rig.limbs[li].clone();
            let jj = l.joints.clone();
            let lengths: Vec<f64> = (1..jj.len()).map(|k| len(sub(jj[k], jj[k - 1]))).collect();
            let length = lengths.iter().sum();
            let mut st = St {
                l: li, bones: l.bones.clone(), rest_j: jj.clone(), lengths, length, side: l.side, u: l.u, sole_local: l.sole_local,
                plant: ZERO, swinging: false, swing_t: 0.0, swing_dur: 0.3, lift: ZERO, phase: 0.0, prev_phase: 0.0, offset: 0.0,
                walk_offset: 0.0, run_offset: 0.0, foot: ZERO, lift_h: 0.1, tip_frame: l.tip_frame, pad_roll_surface: l.pad_roll_surface.clone(),
                knuckle_local: l.knuckle_local, knuckle_level: None,  bend_ref: vec![], reach: 0.0,
                contacts: l.contacts.clone(), stance_ankles: None, footprint_shift: 0.0, stance_t: 0.0, pivot: None,
                clear: None,
            };
            if let Some(_k) = l.knuckle_local {
                let down = neg(UPV);
                st.knuckle_level = Some(M3::from_quat(rotation_difference(l.tip_frame.col(2), down)));
            }
            st.bend_ref = Self::bend_references(&jj, &l);
            st.reach = Self::straightest_reach(&jj, &l, &st.bend_ref);
            let idx = a.st.len();
            match l.role.as_str() { "leg" => a.legs.push(idx), "arm" => a.arms.push(idx), _ => a.apps.push(idx) }
            a.st.push(st);
        }
        a.humanoid = a.legs.len() == 2 && a.upright();
        a.setup_gait();
        if a.rig.style.whole_body.unwrap_or(a.rig.whole_body) && a.legs.len() >= 3 {
            a.setup_adaptive_walk();
        }
        let extra = a.rig.style.settle * a.leg_len;
        a.walk_settle = a.walk_plan.as_ref().map_or_else(
            || a.standing_clearance("walk") + extra,
            |plan| plan.body_drop,
        );
        a.run_settle = a.standing_clearance("run") + extra;
        a.setup_done = true;
        a.reset();
        a
    }

    pub fn limb(&self, si: usize) -> &LimbInfo { &self.rig.limbs[self.st[si].l] }
    /// A support's mount lateral (toward the left) in body space, carried by
    /// its posed spine bone. World X on a straight trunk.
    pub fn local_lateral(&self, si: usize) -> V3 {
        let l = self.limb(si);
        if l.lateral == RIGHTV { return RIGHTV; }
        unit(self.g[l.spine_bone].b.mv(l.lateral))
    }

    pub fn active_walk_plan(&self) -> Option<&WalkPlan> {
        self.walk_plan.as_ref().filter(|_| self.clip == "walk" && self.run_progress == 0.)
    }

    // ---------------------------------------------------------- gait setup
    pub fn bend_references(jj: &[V3], l: &LimbInfo) -> Vec<Option<V3>> {
        gb_rig::joint_limits::bend_references(jj,&l.joint_limits,&l.joint_any,&l.joint_axes,&l.hinges)
    }

    fn straightest_reach(jj: &[V3], l: &LimbInfo, references: &[Option<V3>]) -> f64 {
        let mut segments: Vec<V3> = jj.windows(2).map(|w| sub(w[1], w[0])).collect();
        let top = l.joint_limits.len().min(jj.len().saturating_sub(2));
        for k in (1..=top).rev() {
            let Some((low, high)) = l.joint_limits[k - 1] else { continue };
            let (incoming, outgoing) = (segments[k - 1], segments[k]);
            let axis = cross(incoming, outgoing);
            let reference = references.get(k - 1).copied().flatten();
            if reference.is_none() && len2(axis) < 1e-12 { continue; }
            let mut rest = angle(incoming, outgoing);
            if let Some(r) = reference { if dot(axis, r) < 0.0 { rest = -rest; } }
            if let Some(Some(h)) = l.hinges.get(k - 1) { rest = bend_about(*h, incoming, outgoing); }
            let turn = rot(reference.unwrap_or_else(|| unit(axis)), clamp(0.0, low.to_radians(), high.to_radians()) - rest);
            for s in segments.iter_mut().skip(k) { *s = turn.mv(*s); }
        }
        let total = segments.iter().fold(ZERO, |a, s| add(a, *s));
        len(total).min(segments.iter().map(|s| len(*s)).sum())
    }

    /// Inner joint k's (1-based) signed limits and rest bend axis carried with the incoming span.
    pub fn joint_limits(&self, si: usize, k: usize, incoming: V3, gp: &X) -> Option<(f64, f64, Option<V3>)> {
        let l = self.limb(si);
        let (low, high) = (*l.joint_limits.get(k - 1)?)?;
        let st = &self.st[si];
        let mut reference = st.bend_ref.get(k - 1).copied().flatten();
        if let Some(r) = reference {
            let rest_in = gp.b.mv(sub(st.rest_j[k], st.rest_j[k - 1]));
            reference = Some(arc(unit(rest_in), unit(incoming)).mv(gp.b.mv(r)));
        }
        Some((low.to_radians(), high.to_radians(), reference))
    }

    pub fn limit_bend(&self, si: usize, k: usize, incoming: V3, outgoing: V3, gp: &X) -> Option<M3> {
        let (low, high, reference) = self.joint_limits(si, k, incoming, gp)?;
        signed_bend_correction(incoming, outgoing, reference, low, high)
    }

    pub fn restore_length(&self, si: usize, j: Vec<V3>, gp: &X, length: f64, held: &[usize]) -> Vec<V3> {
        let root = j[0];
        let n = j.len();
        let bent = |points: &[V3], k: usize, delta: f64, axis: V3| -> Vec<V3> {
            let turn = rot(axis, delta);
            let mut out = points[..=k].to_vec();
            for p in &points[k + 1..] { out.push(add(points[k], turn.mv(sub(*p, points[k])))); }
            out
        };
        for k in 1..n.saturating_sub(1) {
            if held.contains(&k) { continue; }
            let (incoming, outgoing) = (sub(j[k], j[k - 1]), sub(j[k + 1], j[k]));
            let limits = self.joint_limits(si, k, incoming, gp);
            let axis = cross(incoming, outgoing);
            if len2(axis) < 1e-12 { continue; }
            let axis = unit(axis);
            let ang = angle(incoming, outgoing);
            let (lo, hi) = match limits {
                None => (0.0, PI * 0.95),
                Some((mut low, mut high, reference)) => {
                    if reference.map_or(false, |r| dot(axis, r) < 0.0) { let t = low; low = -high; high = -t; }
                    (low.max(0.0), high.max(0.0))
                }
            };
            let (mut a, mut b) = (lo - ang, hi - ang);
            if a >= b { continue; }
            let gap = |d: f64| len(sub(*bent(&j, k, d, axis).last().unwrap(), root)) - length;
            let (mut fa, fb) = (gap(a), gap(b));
            if fa * fb > 0.0 { continue; }
            for _ in 0..30 {
                let mid = 0.5 * (a + b);
                let fm = gap(mid);
                if fa * fm <= 0.0 { b = mid; } else { a = mid; fa = fm; }
            }
            return bent(&j, k, 0.5 * (a + b), axis);
        }
        j
    }

    fn upright(&self) -> bool {
        let pts: Vec<V3> = self.rig.spine.iter().map(|&b| self.rest[b]).collect();
        if pts.len() < 2 { return false; }
        let rise = pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max) - pts.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        let run = pts.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max) - pts.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
        rise > run
    }

    fn setup_gait(&mut self) {
        let n = self.legs.len();
        if n == 0 {
            self.walk_speed = clamp(self.rig.body_len * 0.35, 0.2, 2.0);
            self.run_speed = self.walk_speed * 2.2;
            return;
        }
        // Default is not a choreography. Every support schedule supplies
        // explicit offsets; ordinary rig inspection does not invent groups.
        // Authored phase offsets (style.offsets by limb key, then uid).
        for &si in &self.legs.clone() {
            let (key, uid) = (self.limb(si).key.clone(), self.limb(si).uid.clone());
            if let Some(&(w, r)) = self.rig.style.offsets.get(&key).or_else(|| self.rig.style.offsets.get(&uid)) {
                if let Some(w) = w { self.st[si].walk_offset = w.rem_euclid(1.0); self.st[si].offset = self.st[si].walk_offset; }
                if let Some(r) = r { self.st[si].run_offset = r.rem_euclid(1.0); }
            }
        }
        let l = self.leg_len;
        let mut cap = self.stride_cap();
        self.step_boost = 1.0;
        let mut sweep = self.legs.iter().filter(|&&si| { let s = &self.st[si]; sprawls(&s.rest_j, s.side, s.length, SPRAWL_LIMIT) })
            .map(|&si| { let s = &self.st[si]; let d = sub(*s.rest_j.last().unwrap(), s.rest_j[0]); 2.0 * hypot2(d[0], d[2]) * 30f64.to_radians().sin() })
            .fold(f64::INFINITY, f64::min);
        for &si in &self.legs.clone() {
            if self.st[si].knuckle_level.is_some() && self.st[si].lengths.len() == 2 {
                let height = self.st[si].rest_j[0][1] - 0.1 * l;
                let ends: Vec<f64> = [-KNUCKLE_WRIST_TRAVEL, KNUCKLE_WRIST_TRAVEL].iter().map(|&a| Self::knuckle_wrist_z(&self.st[si], height, a)).collect();
                let travel = (0.02 * l).max(0.9 * (ends[1] - ends[0]).abs());
                sweep = sweep.min(travel);
            }
        }
        let stride = (0.6 * l).min(cap).min(sweep);
        let point_cap = self.fit_point_footprints(stride, cap);
        sweep = sweep.min(point_cap);
        if sweep < (0.6 * l).min(cap) {
            self.step_boost = ((0.6 * l).min(cap) / sweep).min(1.6);
            cap = sweep;
        }
        cap = cap.min(point_cap);
        let ks = self.rig.style.stride;
        let mut strides: [(&str, f64); 2] = [("walk", (0.6 * l * ks).min(cap)), ("run", (0.95 * l * ks).min(cap))];
        // The longest walking step that keeps every sole down, and whose it is.
        let mut footing: (f64, Option<String>) = (f64::INFINITY, None);
        if self.humanoid {
            for &si in &self.legs.clone() {
                if self.st[si].knuckle_level.is_some() { continue; }
                let mut ankles = HashMap::new();
                let reach = 0.985 * self.st[si].reach;
                for (profile, stride) in strides.iter_mut() {
                    if *profile == "walk" && self.limb(si).walk_sole_z.is_none() { continue; }
                    let samples = self.stance_ankles(si, profile);
                    for (fraction, ankle) in &samples {
                        if fraction.abs() < 1e-6 { continue; }
                        let dy = (ankle[1] + MAX_PELVIS_DROP * l).min(0.0);
                        let room = (reach * reach - ankle[0] * ankle[0] - dy * dy).max(0.0).sqrt();
                        let half = (room - 1f64.copysign(*fraction) * ankle[2]) / fraction.abs();
                        let most = 2.0 * half.max(0.02 * l);
                        *stride = stride.min(most);
                        if *profile == "walk" && most < footing.0 { footing = (most, Some(self.limb(si).key.clone())); }
                    }
                    ankles.insert(if *profile == "walk" { "walk" } else { "run" }, samples);
                }
                self.st[si].stance_ankles = Some(ankles);
            }
        }
        self.walk_speed = strides[0].1 * self.freq("walk") / self.duty_of("walk");
        // A slower or faster walk changes both how often it steps and how far,
        // unless the recipe sets how often.
        if let Some(speed) = self.rig.style.speed.or(self.rig.requested_walk_speed) {
            if !self.rig.style.paced { self.walk_pace = (speed / self.walk_speed.max(1e-9)).sqrt().clamp(0.15, 1.6); }
            let most = cap.min(footing.0) * self.freq("walk") / self.duty_of("walk");
            self.walk_speed = speed.min(most);
            self.walk_limit = (speed > most * (1.0 + 1e-9)).then(|| footing.1.filter(|_| footing.0 < cap).map_or("the longest step its legs take".into(), |k| format!("the reach of {k}")));
        }
        self.run_speed = strides[1].1 * self.freq("run") / self.duty_of("run");
    }

    fn setup_adaptive_walk(&mut self) {
        let length = self.leg_len;
        let frequency = self.freq("walk").max(0.01);
        let speed = self.rig.style.speed.or(self.rig.requested_walk_speed).unwrap_or(self.walk_speed).max(1e-6 * length);
        let drop = (self.standing_clearance("walk") + (self.rig.style.settle + 0.045) * length)
            .clamp(0., MAX_PELVIS_DROP * length);
        let supports = self.legs.iter().map(|&si| {
            let st = &self.st[si];
            let limb = self.limb(si);
            let root = st.rest_j[0];
            let end = *st.rest_j.last().unwrap();
            // This is Animator::home at nominal forward travel speed.
            let footprint = [end[0] + st.sole_local[0], 0., root[2] + st.sole_local[2] + st.footprint_shift];
            let reach = 0.95 * st.reach;
            let mut half_stride = f64::INFINITY;
            let mut reachable = true;
            for i in 0..17 {
                let t = i as f64 / 16.;
                let (pitch, pivot) = self.foot_roll(si, Some(t), Some("walk"));
                let adjustment = sub(pivot, self.foot_basis(si, pitch).mv(pivot));
                let hip = sub(root, [0., drop, 0.]);
                let ankle = sub(add(sub(footprint, st.sole_local), adjustment), hip);
                let room = (reach.powi(2) - ankle[0].powi(2) - ankle[1].powi(2)).max(0.).sqrt();
                let fraction = 1. - 2. * t;
                reachable &= ankle[2].abs() <= room + 1e-8;
                if fraction.abs() > 1e-6 {
                    let limit = (room - ankle[2] * f64::signum(fraction)) / fraction.abs();
                    half_stride = half_stride.min(limit);
                }
            }
            WalkSupport {
                limb: limb.key.clone(), index: si, length: st.length, reach: st.reach,
                footprint, support_radius: limb.support_radius,
                stride_limit: if reachable { (2. * half_stride).max(0.) } else { 0. },
                authored_offset: self.rig.style.offsets.get(&limb.key).or_else(|| self.rig.style.offsets.get(&limb.uid))
                    .and_then(|(walk, _)| *walk).map(|offset| offset.rem_euclid(1.)),
                offset: st.walk_offset,
            }
        }).collect();
        let plan = WalkPlan::plan(
            supports, self.rig.mass.point, length, frequency, speed,
            self.rig.style.duty_walk, drop, self.rig.meters_per_unit, self.lift_height(),
        );
        for support in &plan.supports {
            let st = &mut self.st[support.index];
            st.walk_offset = support.offset;
            st.offset = support.offset;
        }
        self.walk_speed = plan.speed;
        self.walk_plan = Some(plan);
    }

    fn stance_ankles(&self, si: usize, profile: &str) -> Vec<(f64, V3)> {
        let st = &self.st[si];
        let (root, end) = (st.rest_j[0], *st.rest_j.last().unwrap());
        let sole = st.sole_local;
        let center = if profile == "walk" { self.limb(si).walk_sole_z.unwrap_or(sole[2]) } else { sole[2] };
        let contact = [end[0] + sole[0] - root[0], -root[1], sole[2] - center];
        (0..17).map(|k| {
            let t = k as f64 / 16.0;
            let (pitch, pivot) = self.foot_roll(si, Some(t), Some(profile));
            let basis = self.foot_basis(si, pitch);
            (1.0 - 2.0 * t, add(sub(contact, sole), sub(pivot, basis.mv(pivot))))
        }).collect()
    }

    fn fit_point_footprints(&mut self, stride: f64, reach_cap: f64) -> f64 {
        let mut tracks: Vec<(f64, Vec<(f64, [f64; 4], usize)>)> = vec![];
        for &si in &self.legs {
            let st = &self.st[si];
            if self.limb(si).stance.as_deref() != Some("point") || st.side == 0.0 { continue; }
            let jj = &st.rest_j;
            let ankle = *jj.last().unwrap();
            let mut points = vec![jj[jj.len() - 2], ankle, add(ankle, st.sole_local)];
            if let Some(c) = &st.contacts { for o in [c.heel, c.sole, c.toe] { points.push(add(ankle, o)); } }
            let radii = &self.limb(si).radii;
            let radius = radii.iter().rev().take(2).copied().fold(0.0, f64::max);
            let shift = jj[0][2] - ankle[2];
            let b = [points.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min) - radius, points.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max) + radius,
                points.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min) + shift - radius, points.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max) + shift + radius];
            match tracks.iter_mut().find(|t| t.0 == st.side) { Some(t) => t.1.push((jj[0][2], b, si)), None => tracks.push((st.side, vec![(jj[0][2], b, si)])) }
        }
        let mut cap = f64::INFINITY;
        for (_, track) in tracks.iter_mut() {
            track.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            let mut gaps = vec![];
            for i in 0..track.len() {
                let rear = track[i].1;
                for jx in i + 1..track.len() {
                    let front = track[jx].1;
                    if rear[0] <= front[1] && front[0] <= rear[1] { gaps.push((i, jx, front[2] - rear[3])); }
                }
            }
            let mut forward = vec![0.0; track.len()];
            let mut backward = vec![0.0; track.len()];
            for &(i, jx, gap) in &gaps { forward[jx] = f64::max(forward[jx], forward[i] + stride - gap); }
            for &(i, jx, gap) in gaps.iter().rev() { backward[i] = f64::min(backward[i], backward[jx] - stride + gap); }
            let room = 0.5 * stride.min((reach_cap - stride).max(0.0));
            let shifts: Vec<f64> = forward.iter().zip(&backward).map(|(a, b)| clamp((a + b) * 0.5, -room, room)).collect();
            for (row, shift) in track.iter().zip(&shifts) { self.st[row.2].footprint_shift = *shift; }
            for &(i, jx, gap) in &gaps { cap = cap.min((0.02 * self.leg_len).max(gap + shifts[jx] - shifts[i])); }
        }
        cap
    }

    fn stride_cap(&self) -> f64 {
        let mut half = f64::INFINITY;
        for &si in &self.legs {
            let st = &self.st[si];
            let rj = &st.rest_j;
            let hip = sub(rj[0], [0.0, 0.1 * self.leg_len, 0.0]);
            let mut v = sub(*rj.last().unwrap(), hip);
            v[2] = 0.0;
            let r = (if self.humanoid { 0.985 } else { 0.94 }) * st.reach;
            let disc = v[2] * v[2] - (len2(v) - r * r);
            if disc <= 0.0 { half = half.min(0.02); continue; }
            half = half.min(-v[2] + disc.sqrt()).min(v[2] + disc.sqrt());
        }
        2.0 * half.max(0.02) * 0.9
    }

    fn standing_clearance(&self, profile: &str) -> f64 {
        let mut drop = 0f64;
        let speed = if profile == "run" { self.run_speed } else { self.walk_speed };
        let half_stride = speed * self.duty_of(profile) / self.freq(profile) * 0.5;
        for &si in &self.legs {
            let st = &self.st[si];
            let (hip, sole) = (st.rest_j[0], *st.rest_j.last().unwrap());
            let horizontal = hypot2(sole[0] - hip[0], half_stride);
            let reach = (if self.humanoid { 0.985 } else { 0.94 }) * st.reach;
            let vertical = (reach * reach - horizontal * horizontal).max(0.0).sqrt();
            drop = drop.max(hip[1] + st.sole_local[1] - vertical);
            if let Some(ankles) = st.stance_ankles.as_ref().and_then(|a| a.get(if profile == "run" { "run" } else { "walk" })) {
                for (fraction, ankle) in ankles {
                    let fore_aft = ankle[2] + fraction * half_stride;
                    let vertical = (reach * reach - ankle[0] * ankle[0] - fore_aft * fore_aft).max(0.0).sqrt();
                    drop = drop.max(-ankle[1] - vertical);
                }
            }
        }
        drop.min(MAX_PELVIS_DROP * self.leg_len)
    }

    pub fn duty_of(&self, p: &str) -> f64 {
        if p == "crawl" { return 0.75f64.max(self.duty_of("walk")); }
        if p == "walk" {
            if let Some(plan) = &self.walk_plan { return plan.duty; }
        }
        match p { "walk" => if let Some(d) = self.rig.style.duty_walk { return d; }, "run" => if let Some(d) = self.rig.style.duty_run { return d; }, _ => {} }
        let n = self.legs.len();
        if n == 1 { return if p == "walk" { 0.45 } else { 0.35 }; }
        if p == "run" { return if n == 2 { 0.38 } else if n <= 4 { 0.42 } else { 0.45 }; }
        if n == 2 { 0.6 } else if n == 4 { 0.75 } else if n <= 4 { 0.65 } else { 0.55 }
    }

    pub fn freq(&self, p: &str) -> f64 {
        if p == "walk" {
            if let Some(plan) = &self.walk_plan { return plan.frequency; }
        }
        self.natural_freq(p) * self.rig.style.frequency * if p == "run" { 1.0 } else { self.walk_pace }
    }

    pub fn natural_freq(&self, p: &str) -> f64 {
        if p == "crawl" { return 0.67 * self.natural_freq("walk"); }
        // A leg swings like a pendulum, so a longer one steps less often. The
        // recipe's unit counts as a metre unless it says how big the creature is.
        let leg = self.leg_len * self.rig.sized.unwrap_or(1.0);
        if self.humanoid { return 1.0 / ((if p == "run" { 0.77 } else { 1.1 }) * leg.sqrt()); }
        let mut s = (if p == "walk" { 1.1 } else { 1.75 }) * self.step_boost;
        if self.legs.len() == 1 { s *= 0.9; }
        s / leg.sqrt()
    }

    /// Seconds for one wingbeat, tail beat or paddle stroke.
    pub fn ground_at(&self, p: V3) -> V3 { [p[0], 0.0, p[2]] }

    fn reset(&mut self) {
        self.time = 0.0; self.gait_clock = 0.0;
        self.plant_feet();
        self.g = self.rest.iter().map(|&r| X::new(I3,r)).collect();
        self.flag.fill(true);
    }

    pub fn plant_feet(&mut self) {
        for si in self.legs.clone() {
            let home = if self.st[si].knuckle_level.is_some() { self.home(si) } else { add(*self.st[si].rest_j.last().unwrap(), self.st[si].sole_local) };
            let p = self.ground_at(self.world.apply(home));
            let st = &mut self.st[si];
            st.plant = p; st.foot = p; st.swinging = false;
            st.phase = st.offset; st.prev_phase = st.offset; st.stance_t = 0.0;
        }
    }

    pub(crate) fn play(&mut self, name: &str) -> bool {
        if name != "walk" || self.legs.is_empty() { return false; }
        self.move_dir = BACKV;
        self.clip = "walk".into();
        self.profile = "walk".into();
        self.speed = self.walk_speed;
        self.target_speed = self.walk_speed;
        self.apply_profile();
        self.prime();
        true
    }

    pub fn run_weight(&self) -> f64 { smooth(self.run_progress) }

    fn transition_step(&mut self, dt: f64) {
        let target = if self.profile == "run" { 1.0 } else { 0.0 };
        if self.run_progress == target { return; }
        let duration = (0.5 / self.freq("walk")).max((self.run_speed - self.walk_speed).abs() / (3.0 * self.walk_speed.max(0.3)));
        self.run_progress = move_toward(self.run_progress, target, dt / duration);
        let w = self.run_weight();
        self.duty = (1.0 - w) * self.duty_of("walk") + w * self.duty_of("run");
        for si in self.legs.clone() {
            let st = &mut self.st[si];
            let delta = (st.run_offset - st.walk_offset + 0.5).rem_euclid(1.0) - 0.5;
            st.offset = (st.walk_offset + w * delta).rem_euclid(1.0);
        }
    }

    fn apply_profile(&mut self) {
        self.run_progress = if self.profile == "run" { 1.0 } else { 0.0 };
        self.duty = self.duty_of(&self.profile.clone());
        let run = self.profile == "run";
        for si in self.legs.clone() { let st = &mut self.st[si]; st.offset = if run { st.run_offset } else { st.walk_offset }; }
    }

    fn lift_height(&self) -> f64 {
        let lift = if self.profile == "crawl" { self.leg_len * 0.10 }
            else if self.humanoid { self.leg_len * if self.profile == "walk" { 0.11 } else { 0.15 } }
            else { self.leg_len * if self.profile == "walk" { 0.16 } else { 0.18 } };
        let hips: Vec<f64> = self.legs.iter().map(|&si| { let s = &self.st[si]; s.rest_j[0][1] - add(*s.rest_j.last().unwrap(), s.sole_local)[1] }).collect();
        let lift = if hips.is_empty() { lift } else { lift.min(0.35 * hips.iter().copied().fold(f64::INFINITY, f64::min)) };
        lift * self.rig.style.lift
    }

    fn gait_reference(&self) -> (f64, f64) {
        if self.profile == "crawl" { return (self.freq("crawl"), CRAWL_SPEED_FACTOR * self.walk_speed); }
        let w = self.run_weight();
        ((1.0 - w) * self.freq("walk") + w * self.freq("run"), (1.0 - w) * self.walk_speed + w * self.run_speed)
    }

    fn step_freq(&self) -> f64 {
        if let Some(plan) = self.active_walk_plan() {
            if self.move_dir == BACKV && self.turn.abs() < 1e-8 && (self.speed - plan.speed).abs() < 1e-8 {
                return plan.frequency;
            }
        }
        let (f, rf) = self.gait_reference();
        let across = (self.speed * self.move_dir[0]).abs();
        let along = (self.speed * self.move_dir[2]).abs();
        let turning = self.turn.abs() * 0.5 * self.rig.body_len;
        let sidestep = SIDESTEP * across.max(turning);
        let pace = along.max(sidestep);
        let cap = if sidestep > along { SIDESTEP_CAP } else { 1.6 };
        let mut freq = (f * clamp(pace / rf.max(0.01), 0.0, cap)).max(0.6 * f);
        if let Some(width) = self.stance_half_width() {
            if across.max(turning) > 1e-6 {
                let needed = across.max(turning) * self.duty / (2.0 * STANCE_SHARE * width);
                freq = freq.max(needed.min(SIDESTEP_CAP * f));
            }
        }
        freq
    }

    fn ease_step_rate(&mut self, dt: f64) {
        let target = self.step_freq();
        let most = step_rate_ease() * self.freq(&self.profile.clone()) * dt;
        let change = (target.max(1e-6) / self.gait_freq.max(1e-6)).ln();
        self.gait_freq = self.gait_freq.max(1e-6) * clamp(change, -most, most).exp();
    }

    fn turn_for_step_rate(&self, freq: f64) -> f64 {
        let (f, rf) = self.gait_reference();
        if freq >= SIDESTEP_CAP * f - 1e-9 { return f64::INFINITY; }
        let mut turning = freq * rf / (f * SIDESTEP);
        if let Some(width) = self.stance_half_width() { turning = turning.min(freq * 2.0 * STANCE_SHARE * width / self.duty.max(1e-6)); }
        turning / (0.5 * self.rig.body_len).max(1e-6)
    }

    pub fn stance_half_width(&self) -> Option<f64> {
        let width = self.legs.iter().filter(|&&si| self.st[si].side != 0.0).map(|&si| self.st[si].rest_j.last().unwrap()[0].abs()).fold(f64::INFINITY, f64::min);
        let width = if width.is_finite() { width } else { 0.0 };
        if width > 0.02 * self.leg_len { Some(width) } else { None }
    }

    pub fn prime(&mut self) {
        if self.legs.is_empty() { return; }
        self.gait_freq = self.step_freq();
        let stride = self.speed * self.duty / self.gait_freq;
        let fwd = self.world.b.mv(self.move_dir);
        for si in self.legs.clone() {
            let p = (self.gait_clock + self.st[si].offset).rem_euclid(1.0);
            self.st[si].phase = p; self.st[si].prev_phase = p;
            let rest_fp = self.rest_footprint(si, 0.0);
            self.st[si].stance_t = if p < self.duty { p / self.duty } else { 0.0 };
            if p < self.duty {
                self.st[si].swinging = false;
                let plant = self.ground_at(add(rest_fp, scale(fwd, stride * (0.5 - p / self.duty))));
                self.st[si].plant = plant; self.st[si].foot = plant;
            } else {
                let s = (p - self.duty) / (1.0 - self.duty);
                self.st[si].swinging = true;
                self.st[si].swing_dur = (1.0 - self.duty) / self.gait_freq;
                self.st[si].swing_t = s;
                self.st[si].lift_h = self.lift_height();
                let lift = self.ground_at(add(rest_fp, scale(fwd, -0.5 * stride - self.speed * s * self.st[si].swing_dur)));
                self.st[si].lift = lift; self.st[si].plant = lift;
                self.swing_foot(si, s, true);
            }
        }
        self.pose();
    }

    pub fn advance_to(&mut self, t: f64, dt: f64) { while self.time < t - 1e-6 { self.step(dt.min(t - self.time)); } }

    // -------------------------------------------------------------- update
    pub fn moving(&self) -> bool {
        let threshold = if self.active_walk_plan().is_some() { 0.00001 * self.leg_len } else { 0.02 };
        self.speed.abs() > threshold || self.turn.abs() > 0.05
    }

    pub fn step(&mut self, dt: f64) {
        self.time += dt;
        // Deceleration floor in leg lengths, not metres (the Python's 0.3 m/s stopped small bodies in a frame).
        self.speed = move_toward(self.speed, self.target_speed, dt * self.walk_speed.max(0.3 * self.leg_len.min(1.0)) * 3.0);
        self.turn = move_toward(self.turn, self.target_turn, dt * 4.0);
        if !self.legs.is_empty() {
            let most = self.turn_for_step_rate(self.gait_freq * (step_rate_ease() * self.freq(&self.profile.clone()) * dt).exp());
            self.turn = clamp(self.turn, -most, most);
        }
        let posed_world = self.world;
        self.world.b = self.world.b.mul(&rot(UPV, self.turn * dt));
        self.world.o = add(self.world.o, scale(self.world.b.mv(self.move_dir), self.speed * dt));
        self.gait(dt, Some(posed_world));
        self.pose();
    }

    fn out_of_reach(&self, si: usize, posed_world: Option<X>) -> bool {
        let Some(pw) = posed_world else { return false };
        let sole = pw.apply(self.contact(si));
        len(sub(sole, self.st[si].plant)) > CONTACT_SLIP * self.st[si].length
    }

    pub fn contact(&self, si: usize) -> V3 {
        let st = &self.st[si];
        let end = *st.bones.last().unwrap();
        if let Some(k) = st.knuckle_local { return self.g[end].apply(k); }
        match st.pivot {
            Some(p) if len2(p) > 0.0 => add(self.g[end].apply(p), sub(st.sole_local, p)),
            _ => self.g[end].apply(st.sole_local),
        }
    }

    fn gait(&mut self, dt: f64, posed_world: Option<X>) {
        if self.legs.is_empty() { return; }
        let previous_duty = self.duty;
        self.transition_step(dt);
        self.ease_step_rate(dt);
        let mv = self.moving();
        let planned = self.active_walk_plan().is_some_and(|plan| {
            self.move_dir == BACKV && self.turn.abs() < 1e-8 && (self.speed - plan.speed).abs() < 1e-8
        });
        if mv { self.gait_clock += self.gait_freq * dt; }
        let duty = self.duty;
        let changing = mv && previous_duty != duty;
        for si in self.legs.clone() {
            let ph = (self.gait_clock + self.st[si].offset).rem_euclid(1.0);
            let prev = self.st[si].prev_phase;
            self.st[si].phase = ph; self.st[si].prev_phase = ph;
            if changing && self.st[si].swinging && prev >= previous_duty {
                let remaining = (1.0 - self.st[si].swing_t).max(1e-6);
                self.st[si].swing_dur = (1.0 - prev) / (self.gait_freq * remaining);
            }
            let crossed = (prev < previous_duty && ph >= duty) || (ph < prev && (prev < previous_duty || ph >= duty));
            if !self.st[si].swinging {
                let home = self.rest_footprint(si, 0.0);
                let drift = len(sub(self.st[si].plant, home));
                let mut lift = (mv && crossed) || (!mv && drift > 0.12 * self.leg_len && !self.neighbor_swinging(si));
                if mv && !planned && !lift && self.st[si].side != 0.0 && !self.neighbor_swinging(si) {
                    let width = self.stance_half_width();
                    let outward = scale(self.world.b.mv(self.local_lateral(si)), self.st[si].side);
                    lift = width.map_or(false, |w| dot(sub(home, self.st[si].plant), outward) > 0.75 * STANCE_SHARE * w);
                }
                if mv && !planned && !lift && !self.neighbor_swinging(si) { lift = self.out_of_reach(si, posed_world); }
                if lift {
                    let lh = self.lift_height();
                    let st = &mut self.st[si];
                    st.swinging = true;
                    st.swing_dur = if mv { (1.0 - duty) / self.gait_freq } else { 0.22 * self.leg_len.sqrt() };
                    st.swing_t = if mv && crossed && ph >= duty { (ph - duty) / (1.0 - duty) - dt / st.swing_dur } else { 0.0 };
                    st.lift = st.plant;
                    st.lift_h = lh;
                }
            }
            if self.st[si].swinging {
                self.st[si].swing_t += dt / self.st[si].swing_dur;
                let s = if self.st[si].swing_t >= 1.0 - 1e-8 { 1.0 } else { self.st[si].swing_t.max(0.0) };
                let target = self.swing_foot(si, s, mv);
                if s >= 1.0 {
                    let st = &mut self.st[si];
                    st.swinging = false; st.plant = target; st.foot = target;
                }
            } else {
                self.st[si].foot = self.st[si].plant;
            }
            let freq = self.gait_freq;
            let st = &mut self.st[si];
            if st.swinging { st.stance_t = 0.0; }
            else if changing && ph < duty {
                if ph < prev || prev >= previous_duty { st.stance_t = ph / duty; }
                else {
                    let left = (duty - ph) / (previous_duty - prev).max(1e-6);
                    st.stance_t = 1.0 - (1.0 - st.stance_t) * left.min(1.0);
                }
            } else if mv { st.stance_t += dt * freq / duty.max(1e-6); }
        }
    }

    pub fn swing_foot(&mut self, si: usize, progress: f64, moving: bool) -> V3 {
        let mut ahead = (1.0 - self.st[si].swing_t) * self.st[si].swing_dur;
        if moving { ahead += 0.5 * self.duty / self.gait_freq; }
        let target = self.rest_footprint(si, ahead);
        let mut lift_phase = progress;
        if self.st[si].pad_roll_surface.is_some() {
            lift_phase = progress.powi(3) * (10.0 + progress * (-15.0 + 6.0 * progress));
            if self.humanoid && self.st[si].lengths.len() == 2 && matches!(self.profile.as_str(), "walk" | "run") {
                let pickup = (1.0 - self.run_weight()) * (1.0 - smooth((2.0 * progress).min(1.0)));
                lift_phase += pickup * (progress - lift_phase);
            }
        }
        let mut arc_height = (PI * lift_phase).sin();
        if self.st[si].knuckle_level.is_some() { arc_height *= arc_height; }
        let st = &mut self.st[si];
        st.foot = add(lerp3(st.lift, target, smooth(progress)), scale(UPV, st.lift_h * arc_height));
        target
    }

    pub fn gait_bob(&self) -> f64 {
        let planted: Vec<f64> = self.legs.iter().filter(|&&si| !self.st[si].swinging).map(|&si| (PI * clamp(self.st[si].stance_t, 0.0, 1.0)).sin()).collect();
        let l = self.leg_len;
        let bob = |duty: f64| -> f64 {
            if duty >= 0.5 { return if planted.is_empty() { 0.0 } else { 0.05 * l * (planted.iter().sum::<f64>() / planted.len() as f64 - 2.0 / PI) }; }
            if !planted.is_empty() { return -0.05 * l * planted.iter().sum::<f64>().min(1.0); }
            0.05 * l * self.legs.iter().map(|&si| (PI * clamp(self.st[si].swing_t, 0.0, 1.0)).sin()).fold(f64::INFINITY, f64::min)
        };
        let k = self.rig.style.bob;
        if self.run_progress > 0.0 && self.run_progress < 1.0 {
            let w = self.run_weight();
            return k * ((1.0 - w) * bob(self.duty_of("walk")) + w * bob(self.duty_of("run")));
        }
        k * bob(self.duty)
    }

    fn neighbor_swinging(&self, si: usize) -> bool {
        let uid = &self.limb(si).uid;
        if self.legs.iter().any(|&o| o != si && self.st[o].swinging && &self.limb(o).uid == uid) { return true; }
        self.legs.iter().filter(|&&o| self.st[o].swinging).count() >= 1.max(self.legs.len() / 2)
    }

    pub fn rest_footprint(&self, si: usize, ahead: f64) -> V3 {
        let fb = self.world.b.mul(&rot(UPV, self.turn * ahead));
        let fo = add(self.world.o, scale(self.world.b.mv(self.move_dir), self.speed * ahead));
        self.ground_at(add(fb.mv(self.home(si)), fo))
    }

    fn knuckle_wrist_z(st: &St, shoulder_y: f64, ang: f64) -> f64 {
        let (shoulder, elbow, wrist) = (st.rest_j[0], st.rest_j[1], st.rest_j[2]);
        let upper = sub(elbow, shoulder);
        let fore = rot(RIGHTV, ang).mul(&st.knuckle_level.unwrap_or(I3)).mv(sub(wrist, elbow));
        let rise = shoulder_y + st.sole_local[1] + fore[1];
        let across = wrist[0] - shoulder[0] - fore[0];
        let sweep = (len2(upper) - rise * rise - across * across).max(0.0).sqrt();
        let chord = unit(sub(wrist, shoulder));
        let bend = reject(upper, chord);
        fore[2] + sweep.copysign(bend[2])
    }

    pub fn home(&self, si: usize) -> V3 {
        let st = &self.st[si];
        let rj = &st.rest_j;
        let mut home = add(*rj.last().unwrap(), st.sole_local);
        let mut speed = if self.setup_done { self.walk_speed } else { 0.0 };
        let center_sole = st.stance_ankles.is_some() && matches!(self.profile.as_str(), "walk" | "run");
        if center_sole && self.profile == "run" { speed = speed.min(self.run_speed); }
        let weight = if speed != 0.0 { clamp(self.speed.abs() / speed.max(1e-6), 0.0, 1.0) } else { 0.0 };
        let mut centered = rj.last().unwrap()[2] - rj[0][2];
        if st.knuckle_level.is_some() && st.lengths.len() == 2 {
            let settle = if self.profile == "run" { self.run_settle } else { self.walk_settle };
            let hub = self.rest[self.rig.spine[self.rig.hub]];
            let pitch = 0.05 * clamp(self.speed / speed.max(0.01), -1.0, 2.0) * self.move_dir[2];
            let shoulder_y = rj[0][1] - settle - pitch * (rj[0][2] - hub[2]);
            home[2] += Self::knuckle_wrist_z(st, shoulder_y, 0.0) - centered;
            return home;
        }
        if center_sole {
            let run_center = st.sole_local[2];
            let walk_center = self.limb(si).walk_sole_z.unwrap_or(0.0);
            centered += walk_center + self.run_weight() * (run_center - walk_center);
        }
        home[2] -= weight * centered;
        home[2] += weight * st.footprint_shift;
        home
    }

    // -------------------------------------------------------------- tracks
    pub fn track(&self, name: &str) -> f64 {
        let overlay = self.overlay.as_ref().and_then(|o| o.get(name)).map(|k| Self::eval_keys(k, self.cycle_phase())).unwrap_or(0.0);
        if self.action.is_empty() { return overlay; }
        let Some(keys) = self.action_def(&self.action).tracks.get(name) else { return overlay };
        overlay + Self::eval_keys(keys, self.action_t)
    }

    /// True when the current overlay or action authors this track.
    pub fn has_track(&self, name: &str) -> bool {
        self.overlay.as_ref().is_some_and(|o| o.contains_key(name))
            || (!self.action.is_empty() && self.action_def(&self.action).tracks.contains_key(name))
    }

    /// A per-limb authored channel (`KEY.channel` for one limb, `UID.channel`
    /// for every limb of that uid), or None when the clip doesn't author it.
    pub fn limb_track(&self, si: usize, channel: &str) -> Option<f64> {
        let l = self.limb(si);
        [format!("{}.{channel}", l.key), format!("{}.{channel}", l.uid)].into_iter().find(|n| self.has_track(n)).map(|n| self.track(&n))
    }

    /// The authored hand target of a limb and its weight: `KEY.hand` keys are
    /// [t, x, y, z] from the limb root in limb lengths, in its parent's frame,
    /// x outward toward the limb's side, y up, z forward.
    pub fn authored_hand(&self, si: usize) -> Option<(V3, f64)> {
        let (x, y, z) = (self.limb_track(si, "hand.x"), self.limb_track(si, "hand.y"), self.limb_track(si, "hand.z"));
        if x.is_none() && y.is_none() && z.is_none() { return None; }
        let st = &self.st[si];
        let side = if st.side < 0.0 { -1.0 } else { 1.0 };
        let local = scale([side * x.unwrap_or(0.0), y.unwrap_or(0.0), z.unwrap_or(0.0)], st.length);
        let gp = self.g[self.limb(si).parent_bone];
        let weight = clamp(self.limb_track(si, "weight").unwrap_or(1.0), 0.0, 1.0);
        Some((add(self.hip_now(si), gp.b.mv(local)), weight))
    }

    /// An explicit authored set of scalar keys.
    fn action_def(&self, name: &str) -> &Action { &self.custom[name] }

    /// Phase 0..1 through the current loop (gait stride, slither wave or free cycle).
    pub fn cycle_phase(&self) -> f64 {
        self.gait_clock.rem_euclid(1.0)
    }

    fn eval_keys(keys: &[(f64, f64)], t: f64) -> f64 {
        if keys.is_empty() { return 0.0; }
        if t <= keys[0].0 { return keys[0].1; }
        for i in 1..keys.len() {
            if t <= keys[i].0 {
                let (a, b) = (keys[i - 1], keys[i]);
                let f = smooth((t - a.0) / (b.0 - a.0).max(1e-4));
                return a.1 + (b.1 - a.1) * f;
            }
        }
        keys[keys.len() - 1].1
    }


}
