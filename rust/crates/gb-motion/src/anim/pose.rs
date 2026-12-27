//! Explicit body and limb pose controls; mechanical support transfer and carried bind transforms.
use super::animator::*;
use super::m3::*;
use gb_core::math::*;
use gb_rig::joint_limits::Limit;
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

impl Animator {
    pub fn rest_rel(&self, i: usize) -> V3 {
        let p = self.parents[i];
        if p >= 0 { sub(self.rest[i], self.rest[p as usize]) } else { self.rest[i] }
    }
    pub fn carry(&self, i: usize, r: Option<M3>) -> X {
        let p = self.parents[i];
        let gp = if p >= 0 {
            let p=p as usize;
            if self.flag[p] {self.g[p]} else {self.carry(p,self.pending_tip_rotation(p))}
        } else { X::default() };
        let basis = match r { Some(r) => gp.b.mul(&r), None => gp.b };
        // The planner walks the rear spine backwards from the hub. In
        // the exported skeleton this rib is the *parent* of its planner
        // parent, and therefore owns the bind offset. Using gp.b here
        // would make the actual forward joint translate as it turns.
        let reverse = p >= 0 && self.rig.joint_intents.rows[p as usize].parent == Some(i);
        let o = if reverse { add(gp.o,basis.mv(self.rest_rel(i))) } else { gp.apply(self.rest_rel(i)) };
        X::new(basis,o)
    }
    pub fn set(&mut self, i: usize, x: X) { self.g[i] = x; self.flag[i] = true; }

    pub fn pose_chain(&mut self, si: usize, rotations: &[Option<M3>], root_shift: Option<V3>) {
        let pb = self.limb(si).parent_bone;
        let gp = self.g[pb];
        let bones = self.st[si].bones.clone();
        for (k, &bone) in bones.iter().enumerate() {
            let mut posed = self.carry(bone, rotations.get(k).copied().flatten());
            if k == 0 { if let Some(s) = root_shift {
                // Optional procedural rim compensation is not an authored
                // joint translation. Respect the actual declared local box.
                let intent=&self.rig.joint_intents.rows[bone].intent.translation;
                let mut allowed=ZERO;
                for (axis,range) in intent.frame_rest_world.iter().zip(intent.range){
                    allowed=add(allowed,scale(*axis,clamp(dot(*axis,s),range[0],range[1])));
                }
                posed.o=add(posed.o,gp.b.mv(allowed));
            } }
            if k > 0 && k < bones.len() - 1
                && !matches!(self.rig.joint_intents.rows[bone].intent.effective_rotation(),Limit::Hinge{..}) {
                // An actual signed hinge already turns about its own
                // declared axis; geometric span correction must not add
                // a second, off-axis turn.

                let previous = self.g[bones[k - 1]].o;
                let rj = &self.st[si].rest_j;
                let outgoing = posed.b.mv(sub(rj[k + 1], rj[k]));
                if let Some(c) = self.limit_bend(si, k, sub(posed.o, previous), outgoing, &gp) { posed.b = c.mul(&posed.b); }
            }
            self.set(bone, posed);
        }
        self.pose_joint_support(si);
    }

    pub fn pose_joint_support(&mut self, si: usize) {
        let bones = self.st[si].bones.clone();
        let sup = self.limb(si).joint_support.clone();
        for (k, &bone) in sup.iter().enumerate() {
            let k = k + 1;
            let m = mix(&self.g[bones[k - 1]].b, &self.g[bones[k]].b, 0.5);
            let o = self.g[bones[k]].o;
            self.set(bone, X::new(m, o));
        }
    }

    /// The turn about joint `k`'s authored axis that brings its bend to `bend`.
    fn hinge_to(&self, si: usize, k: usize, bend: f64) -> Option<M3> {
        let axis = (*self.limb(si).hinges.get(k - 1)?)?;
        let rj = &self.st[si].rest_j;
        if k + 1 >= rj.len() { return None; }
        Some(rot(axis, bend - bend_about(axis, sub(rj[k], rj[k - 1]), sub(rj[k + 1], rj[k]))))
    }

    pub fn hinge_delta(&self, si: usize, joint: usize, amount: f64, axis: V3) -> M3 {
        let jj = &self.st[si].rest_j;
        if joint < jj.len() - 1 {
            if let Some(Some(hinge)) = self.limb(si).hinges.get(joint - 1) {
                let bend = bend_about(*hinge, sub(jj[joint], jj[joint - 1]), sub(jj[joint + 1], jj[joint]));
                let (low, high) = self.limb(si).joint_limits.get(joint - 1).copied().flatten().map_or((-2.3, 2.3), |(a, b)| (a.to_radians(), b.to_radians()));
                return rot(*hinge, clamp(amount, (low - bend).min(0.0), (high - bend).max(0.0)));
            }
            let incoming = unit(sub(jj[joint], jj[joint - 1]));
            let outgoing = unit(sub(jj[joint + 1], jj[joint]));
            let hinge = cross(incoming, outgoing);
            if len2(hinge) > 1e-8 {
                let bend = angle(incoming, outgoing);
                return rot(hinge, clamp(amount, -0.65 * bend, (2.3 - bend).max(0.0)));
            }
        }
        rot(axis, amount)
    }

    /// Local rotations bending each inner joint to its bend in `state`.
    pub fn state_rotations(&self, si: usize, state: &str) -> Option<Vec<Option<M3>>> {
        let l = self.limb(si);
        let bends = l.states.get(state)?;
        let n = self.st[si].bones.len();
        if bends.iter().all(|b| b.is_none()) { return None; }
        let rj = &self.st[si].rest_j;
        let mut out = vec![None; n];
        for (k0, bend) in bends.iter().enumerate() {
            let k = k0 + 1;
            let Some(bend) = bend else { continue };
            if k >= rj.len() - 1 { continue; }
            if let Some(turn) = self.hinge_to(si, k, bend.to_radians()) { out[k] = Some(turn); continue; }
            let (incoming, outgoing) = (sub(rj[k], rj[k - 1]), sub(rj[k + 1], rj[k]));
            let mut axis = cross(incoming, outgoing);
            if len2(axis) < 1e-12 {
                match self.st[si].bend_ref.get(k - 1).copied().flatten() { Some(a) => axis = a, None => continue }
            }
            out[k] = Some(rot(unit(axis), bend.to_radians() - angle(incoming, outgoing)));
        }
        Some(out)
    }

    /// A moving part may hang from an authored socket or a tip hinge whose
    /// frame has not yet been visited this frame. Resolve its actual parent
    /// pose, never the stale transform left in g from the preceding frame.
    fn pending_tip_rotation(&self,bone:usize)->Option<M3>{
        for limb in &self.rig.limbs{
            if let Some(h)=limb.jaws.iter().find(|h|h.bone==bone){
                let amount=self.hinge_open(&h.role);
                let f=limb.tip_hinge_frame;
                return Some(f.mul(&rot(h.axis,h.angle.to_radians()*amount)).mul(&f.inv()));
            }
        }
        None
    }

    pub fn carry_unposed(&mut self) {
        // The tip root is an extra child of the terminal. Carry it before
        // posing its hinge, in skeleton order, after the limb has been solved.
        let mut tip_rotations = HashMap::new();
        for limb in &self.rig.limbs {
            let f = limb.tip_hinge_frame;
            for h in &limb.jaws {
                let amount = self.hinge_open(&h.role);
                tip_rotations.insert(h.bone, f.mul(&rot(h.axis, h.angle.to_radians() * amount)).mul(&f.inv()));
            }
        }
        for i in self.joint_order.clone() {
            if !self.flag[i] { let x = self.carry(i, tip_rotations.get(&i).copied()); self.set(i, x); }
        }
    }

    /// Load transfer in travel space. Stance pressure fades at contact
    /// changes so changing support sets cannot step the root discontinuously.
    fn support_transfer(&self, order: &[usize], inv: &X, moving: f64) -> V3 {
        let Some(plan) = self.active_walk_plan() else { return ZERO; };
        let predicted = plan.phase_transfer(self.gait_clock);
        if self.move_dir == BACKV && self.turn.abs() < 1e-8 && (self.speed - plan.speed).abs() < 1e-8 {
            return predicted;
        }
        let (mut total, mut support) = (0.0, ZERO);
        for &i in order {
            if !self.legs.contains(&i) { continue; }
            let st = &self.st[i];
            if st.swinging { continue; }
            let weight = (PI * clamp(st.stance_t, 0.0, 1.0)).sin().powi(2);
            support = add(support, scale(inv.apply(st.foot), weight));
            total += weight;
        }
        let delta = sub(scale(support, 1.0 / total.max(1e-8)), plan.mass_center);
        let stride_gain = clamp(self.speed / self.walk_speed.max(1e-6), -1.0, 1.0);
        let fore_aft = predicted[2] * stride_gain;
        let feedforward = add(scale(self.move_dir, fore_aft), scale(RIGHTV, predicted[0]));
        let gain = smoothstep(0.0, 0.6, total) * moving.min(1.0);
        let l = self.leg_len;
        let shift = |d: f64, cap: f64| gain * cap * l * (d / (cap * l)).tanh();
        [shift(0.25 * feedforward[0] + 0.13 * delta[0], 0.043), 0.0,
         shift(0.16 * feedforward[2] + 0.045 * delta[2], 0.026)]
    }

    pub fn pose(&mut self) {
        self.missing_ik_rotation.clear();
        let coordinated = self.active_walk_plan().is_some() && self.legs.len() >= 3 && self.moving()
            && self.action.is_empty() && self.track("jump") <= 0.0;
        let previous = (coordinated && self.correction.active).then(|| self.g.clone());
        self.correction = super::clearance::CorrectionFrame {
            active: coordinated,
            time: self.time,
            elapsed: if previous.is_some() { self.time - self.correction.time } else { 0.1 },
            swivels: if previous.is_some() { std::mem::take(&mut self.correction.swivels) } else { vec![] },
            ..Default::default()
        };
        let n = self.rest.len();
        self.flag = vec![false; n];
        self.set(0, X::default());
        let inv = self.world.inv();
        let moving = clamp(self.speed.abs() / self.walk_speed.max(0.01), 0.0, 1.5);
        let spine = self.rig.spine.clone();
        let hub = self.rig.hub;
        let hub_bone = spine[hub];
        let mut off = ZERO;
        let (mut pitch, mut roll, mut many) = (0.0, 0.0, 0.0);
        let legs = self.legs.clone();
        let order = if coordinated { self.clearance_order() } else { Vec::new() };
        let crouch = self.track("crouch") * self.leg_len.max(self.rig.body_h);
        let jump = self.track("jump") * (self.leg_len * 0.6).max(self.rig.body_h * 0.8);
        let sole_lift = 0.85 * jump;
        if !legs.is_empty() {
            let (mut swinging, mut lateral) = (0, 0.0);
            for &si in &legs {
                if self.st[si].swinging { swinging += 1; lateral -= self.st[si].side * (PI * self.st[si].swing_t).sin(); }
            }
            let _ = swinging;
            if legs.len() == 1 {
                let s0 = &self.st[legs[0]];
                if s0.swinging { off[1] += (PI * clamp(s0.swing_t, 0.0, 1.0)).sin() * self.leg_len * 0.25; }
            } else if self.moving() {
                off[1] += self.gait_bob();
            }
            if legs.len() == 2 {
                let width = self.stance_half_width().unwrap_or(0.1 * self.leg_len);
                let shift = lateral * (0.32 * width).min(2f64.to_radians().tan() * self.leg_len);
                off[0] += shift;
                roll += 0.75 * shift / self.leg_len.max(1e-6);
            }
            // With many legs down the load hardly shifts from step to step, but the
            // body still rides over each set of feet and rocks from side to side.
            if legs.len() >= 5 && !coordinated {
                let (clock, k) = (TAU * self.gait_clock, self.rig.style.bob * moving.min(1.0));
                off[1] += 0.03 * k * self.leg_len * (2.0 * clock).sin();
                off[0] += 0.02 * k * self.leg_len * clock.sin();
                roll += 0.02 * k * clock.cos();
                many = 0.02 * k * (clock + 0.6).sin();
            }
            let pace = 0.05 * clamp(self.speed / self.walk_speed.max(0.01), -1.0, 2.0);
            pitch += pace * self.move_dir[2];
            roll -= pace * self.move_dir[0];
            roll += -self.turn * 0.06;
        }
        off[1] += -crouch + jump;
        let transfer = if coordinated { self.support_transfer(&order, &inv, moving) } else { ZERO };
        let sway = transfer[0] / self.leg_len;
        let surge = transfer[2] / self.leg_len;
        off = add(off, transfer);
        roll += 0.72 * sway;
        pitch -= 0.65 * surge;
        // Authored body tracks (custom actions and loop overlays).
        pitch += self.track("body_pitch").to_radians();
        roll += self.track("body_roll").to_radians();
        off[1] += self.track("body_lift") * self.leg_len.max(self.rig.body_h);
        let hb = euler(pitch, many + (0.25 * self.track("head_yaw")).to_radians(), roll);
        let pivot = self.rest[hub_bone];
        if !legs.is_empty() && !self.authored_rest_pose {
            let grounded = clamp(1.0 - jump / (0.1 * self.leg_len).max(1e-6), 0.0, 1.0);
            let w = self.run_weight();
            let walk = self.walk_settle * clamp(self.speed.abs() / self.walk_speed.max(1e-6), 0.0, 1.0);
            let run = self.run_settle * clamp(self.speed.abs() / self.run_speed.max(1e-6), 0.0, 1.0);
            let gait = (1.0 - w) * walk + w * run;
            off[1] -= (if self.humanoid { 0.0 } else { self.walk_settle }).max(gait) * grounded;
        }
        self.set(hub_bone, X::new(hb, add(pivot, off)));
        self.bob_vel = off[1] - self.prev_bob;
        self.prev_bob = off[1];
        // neck / head
        let ns = spine.len();
        let front = ns - 1 - hub;
        let look_yaw = self.track("head_yaw").to_radians();
        let head_pitch = self.track("head_pitch").to_radians();
        let tilt = self.track("head_tilt").to_radians();
        let fm = front.max(1) as f64;
        // Spine arch (a hump, degrees in total) and lateral bend (a C curve), spread over the spine.
        let per = 1.0 / (ns.max(2) - 1) as f64;
        let flex = if self.rig.rigid_trunk { 0.0 } else { 1.0 };
        let (arch, bend) = ((self.track("spine_arch").to_radians() + flex * 0.8 * surge) * per, (self.track("spine_bend").to_radians() - flex * 1.65 * sway) * per);
        let shape = |front: bool| -> M3 { let sg = if front { 1.0 } else { -1.0 }; rot(UPV, sg * bend).mul(&rot(RIGHTV, sg * arch)) };
        let look_weights: Vec<f64> = (hub + 1..ns).map(|i| ((i - hub) as f64 / fm).powi(3)).collect();
        let look_total = { let t: f64 = look_weights.iter().sum(); if t == 0.0 { 1.0 } else { t } };
        // Spine twist: a turn about the spine's own axis, spread over the
        // trunk ahead of the hub; the head turns back so the gaze holds.
        let twist = self.track("spine_twist").to_radians();
        let trunk_n = (ns - 1).saturating_sub(hub + 1).max(1) as f64;
        let twist_at = |a: &Self, i: usize| -> M3 {
            if twist == 0.0 { return I3; }
            let axis = unit(sub(a.rest[spine[i]], a.rest[spine[i - 1]]));
            if i == ns - 1 && ns - 1 > hub + 1 { rot(axis, -twist) } else { rot(axis, twist / trunk_n) }
        };
        let head_only = coordinated && self.rig.rigid_trunk;
        for i in hub + 1..ns {
            let share = if head_only { f64::from(u8::from(i == ns - 1)) } else { 1.0 / fm };
            let look_share = if head_only { share } else { look_weights[i - hub - 1] / look_total };
            let head = (head_pitch * share, tilt * share);
            let q = twist_at(self, i).mul(&shape(true)).mul(&euler(head.0, look_yaw * look_share, head.1));
            let x = self.carry(spine[i], Some(q));
            self.set(spine[i], x);
        }
        for i in (0..hub).rev() {
            let q = shape(false);
            let x = self.carry(spine[i], Some(q));
            self.set(spine[i], x);
        }
        // limbs
        let mut targets = if coordinated { vec![None; self.st.len()] } else { Vec::new() };
        if coordinated {
            for &si in &legs { targets[si] = Some(add(inv.apply(self.st[si].foot), scale(UPV, sole_lift.max(0.0)))); }
        }
        let shift = if coordinated { self.center_reachable_supports(&order, &targets) } else { ZERO };
        for &si in &legs {
            let target = if coordinated { targets[si].unwrap() } else if self.authored_rest_pose {
                let st = &self.st[si];
                let point = st.knuckle_local.unwrap_or(st.sole_local);
                let gp = self.g[self.limb(si).parent_bone];
                let carried = add(self.rest_end(si), gp.b.mv(point));
                let swivel = self.limb_track(si,"swivel").is_some_and(|v|v.abs()>1e-9);
                // No hidden IK on an unchanged support or an airborne limb.
                let rest = add(*st.rest_j.last().unwrap(), point);
                let goal = if self.authored_ground_pose { add(rest, scale(UPV,sole_lift.max(0.))) } else { carried };
                if !swivel && len2(sub(carried,goal)) < 1e-14 { continue; }
                goal
            } else {
                let mut target = inv.apply(self.st[si].foot);
                if sole_lift > 0.0 { target = add(target, scale(UPV, sole_lift)); }
                target
            };
            self.solve(si, target, true, false);
        }
        if coordinated {
            let height_adjustment = self.refine_planted_supports(&order, &targets, shift);
            self.bob_vel += height_adjustment;
            self.prev_bob += height_adjustment;
        }
        // Unrelated limbs are carried in their actual bind frame. Only
        // explicit endpoint, swivel and pose controls request IK.
        let arms = self.arms.clone();
        for (ai, &si) in arms.iter().enumerate() {
            let explicit = self.authored_hand(si).is_some_and(|(_,w)|w>1e-9)
                || ["swivel","hand_pitch","hand_yaw","hand_roll"].iter().any(|c| self.limb_track(si,c).is_some_and(|v|v.abs()>1e-9))
                || ["arms_up","reach","hand_to_mouth"].iter().any(|c| self.track(c).abs()>1e-9);
            if !explicit { continue; }
            let mut t = self.arm_target(si, ai);
            if let Some((goal, w)) = self.authored_hand(si) { t = self.swing_toward(si, t, goal, w); }
            self.solve(si, t, false, false);
        }
        let apps = self.apps.clone();
        for &si in &apps {
            let role = self.limb(si).role.clone();
            if role == "tail" && self.track("tail_lift").abs()>1e-9 {
                let bones = self.st[si].bones.clone();
                let lift = self.track("tail_lift").to_radians() / bones.len().max(1) as f64;
                for bone in bones {
                    let x = self.carry(bone, Some(rot(RIGHTV, lift)));
                    self.set(bone, x);
                }
            } else {
                let explicit = self.authored_hand(si).is_some_and(|(_,w)|w>1e-9)
                    || ["swivel","hand_pitch","hand_yaw","hand_roll"].iter().any(|c| self.limb_track(si,c).is_some_and(|v|v.abs()>1e-9));
                if !explicit { continue; }
                let mut t = self.rest_end(si);
                if let Some((goal,w)) = self.authored_hand(si) { t=self.swing_toward(si,t,goal,w); }
                self.solve(si,t,false,false);
            }
        }
        if coordinated {
            // Collision queries need actual carried transforms on every
            // limb; after correcting supports re-carry incidental children.
            let authored_flags = self.flag.clone();
            self.carry_unposed();
            self.avoid_limb_interference(&order, &targets, previous.as_deref());
            for (flag, authored) in self.flag.iter_mut().zip(authored_flags) { *flag &= authored; }
        }
        for pi in self.part_order.clone() { self.pose_part(pi); }
        self.carry_unposed();
    }

    fn pose_part(&mut self, pi: usize) {
        let p = self.rig.parts[pi].clone();
        let (b, f, fi) = (p.bone, p.frame, p.frame_inv);
        let x = self.carry(b, None);
        self.set(b, x);
        for jw in &p.jaws {
            let open = self.hinge_open(&jw.role);
            let x = self.carry(jw.bone, Some(f.mul(&rot(jw.axis, jw.angle.to_radians() * open)).mul(&fi)));
            self.set(jw.bone, x);
        }
    }

    fn hinge_open(&self, role: &str) -> f64 {
        match role {
            "jaw" => self.track("mouth"),
            "digit" => self.track("finger_curl"),
            "grip" => self.track("grasp"),
            _ => 0.0,
        }
    }
}
