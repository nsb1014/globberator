//! Secondary motion: spring follow-through on bone chains (tails, ears, any
//! part with a chain). Each bone's tip is a damped particle on a sphere around
//! its joint. It springs toward the posed (target) direction, feels the
//! joint's acceleration as inertia and the air as drag at the clip's travel
//! speed. The deviation is written back as a local rotation, root to tip, so
//! motion whips down the chain. Clips loop, so the simulation runs several
//! cycles until it settles into the loop.
use crate::contact::Contact;
use crate::pose::Poser;
use crate::skinning::posed_point;
use gb_core::{json as j, math::*, DYNAMICS_FIELDS};
use serde_json::{json, Value};
use std::f64::consts::TAU;

#[derive(Clone, Debug)]
pub struct DynParams {
    /// Natural frequency (Hz) of the tip bone; the root is stiffer by `stiffen`.
    pub freq: f64,
    /// Damping ratio (0.2 lively .. 1 critically damped).
    pub damping: f64,
    /// How strongly joint acceleration swings the chain (1 = physical).
    pub inertia: f64,
    /// Air drag per second against the particle's world velocity (includes travel).
    pub drag: f64,
    /// Root frequency = freq * (1 + stiffen).
    pub stiffen: f64,
    /// Largest deviation from the posed direction, degrees.
    pub max_deg: f64,
    /// Constant downward acceleration in units/s^2 (sag), usually 0: the pose already hangs.
    pub gravity: f64,
}

impl DynParams {
    pub fn tail() -> Self { DynParams { freq: 1.2, damping: 0.75, inertia: 0.6, drag: 1.0, stiffen: 1.0, max_deg: 10.0, gravity: 0.0 } }
    pub fn appendage() -> Self { DynParams { freq: 3.5, damping: 0.5, inertia: 0.8, drag: 0.4, stiffen: 1.0, max_deg: 15.0, gravity: 0.0 } }
    /// Defaults overridden by a recipe object ({freq, damping, inertia, drag, stiffen, maxDeg, gravity}).
    pub fn from(base: DynParams, v: &Value) -> Self {
        let [freq, damping, inertia, drag, stiffen, max_deg, gravity] = DYNAMICS_FIELDS.map(|f| f.key);
        DynParams {
            freq: j::f(v, freq, base.freq).max(0.05), damping: j::f(v, damping, base.damping).max(0.0),
            inertia: j::f(v, inertia, base.inertia), drag: j::f(v, drag, base.drag).max(0.0),
            stiffen: j::f(v, stiffen, base.stiffen).max(0.0), max_deg: j::f(v, max_deg, base.max_deg), gravity: j::f(v, gravity, base.gravity),
        }
    }
    pub fn to_json(&self) -> Value {
        json!({"freq": self.freq, "damping": self.damping, "inertia": self.inertia, "drag": self.drag, "stiffen": self.stiffen, "maxDeg": self.max_deg, "gravity": self.gravity})
    }
}

/// A chain of bones; `ends[k]` is the child joint's offset in bone k's frame.
#[derive(Clone, Debug)]
pub struct Chain { pub name: String, pub bones: Vec<usize>, pub ends: Vec<V3>, pub params: DynParams,
    /// What each bone's skin may not enter. Only chains whose recipe sets
    /// `dynamics` have these, and only those move in clips that don't loop.
    pub contacts: Vec<Contact> }

impl Chain {
    pub fn asked_for(mut self, asset: &gb_rig::Asset) -> Chain {
        // The skin each bone leads, which all the bones after it move too.
        let led = |v: usize| (0..4).max_by(|&a, &b| asset.skin_weight[4 * v + a].total_cmp(&asset.skin_weight[4 * v + b])).map(|k| asset.skin_index[4 * v + k] as usize);
        self.contacts = self.bones.iter().map(|&top| {
            let mut under = vec![false; asset.bones.len()];
            for (i, b) in asset.bones.iter().enumerate() { under[i] = i == top || b.parent.is_some_and(|p| under[p]); }
            Contact::new(asset, |v| led(v).is_some_and(|b| under[b]) as u8 as f64)
        }).collect();
        self
    }
}

/// How a chain swung.
pub struct Swing { pub chain: String,
    /// Degrees from the clip's own pose, at most.
    pub peak: f64,
    /// How far its skin is left inside the body, and at which frame.
    pub inside: Option<(f64, usize)> }

impl Swing {
    pub fn row(&self, fps: f64) -> Value {
        let mut row = json!({"chain": self.chain, "peakDeg": round_dp(self.peak, 2)});
        if let Some((by, frame)) = self.inside { row["stillInside"] = json!({"by": round_dp(by, 5), "time": round_dp(frame as f64 / fps, 4)}); }
        row
    }
}

/// Each bone was pushed out alone, as if its skin were stiff, and then kept to
/// its largest angle. Look again at the whole chain as it bends.
pub fn still_inside(ch: &Chain, poser: &Poser, trans: &[Vec<V3>], before: &[Vec<Quat>], after: &[Vec<Quat>]) -> Option<(f64, usize)> {
    // The first bone's contact covers all the skin the chain carries.
    let c = ch.contacts.first().filter(|c| !c.moving.is_empty())?;
    let mut p = poser.clone();
    let mut worst: Option<(f64, usize)> = None;
    for i in 0..after.len() {
        if ch.bones.iter().all(|&b| before[i][b] == after[i][b]) { continue; }
        let [a, b] = [before, after].map(|q| { p.q.clone_from(&q[i]); p.t.clone_from(&trans[i]); p.world_all() }).map(|(q, p)| (q.iter().map(|q| quat_to_mat3(*q)).collect::<Vec<_>>(), p));
        let [at, now] = [&a, &b].map(|(m, p)| c.moving.iter().map(|x| posed_point(x, m, p, &poser.rest).0).collect::<Vec<V3>>());
        let far = at.iter().zip(&now).map(|(a, b)| len(sub(*a, *b))).fold(0.0, f64::max);
        if far < 1e-6 { continue; }
        if let Some((_, out)) = c.around(&at, far, &a.0, &a.1, &poser.rest, |_| [0.0; 3]).deepest(|k| now[k]) {
            if len(out) > c.enough() && worst.is_none_or(|w| len(out) > w.0) { worst = Some((len(out), i)); }
        }
    }
    worst
}

/// Apply follow-through to cyclic frames (`quats[i]` local rotations, `root_t[i]`
/// the root bone's translation; frame n duplicates frame 0). `travel` is the
/// creature's forward speed (+z), for drag. Returns how each chain swung.
pub fn simulate(poser: &Poser, root: usize, quats: &mut [Vec<Quat>], root_t: &[V3], chains: &[Chain], fps: f64, travel: f64) -> Vec<Swing> {
    let trans: Vec<Vec<V3>> = root_t.iter().map(|t| { let mut v = poser.rest_local.clone(); v[root] = *t; v }).collect();
    simulate_frames(poser, quats, &trans, chains, fps, travel, None)
}

/// As `simulate`, with every bone's local translation given per frame. A clip
/// that doesn't loop gives its `way` instead of a speed: the turn and place of
/// the whole body per frame. It starts at rest and is left to settle.
pub fn simulate_frames(poser: &Poser, quats: &mut [Vec<Quat>], trans: &[Vec<V3>], chains: &[Chain], fps: f64, travel: f64, way: Option<&[(Quat, V3)]>) -> Vec<Swing> {
    let once = way.is_some();
    let n = if once { quats.len() } else { quats.len() - 1 };
    let mut peaks = vec![];
    if n < 2 { return peaks; }
    let dt = 1.0 / fps;
    let mut p = poser.clone();
    let mut world = |quats: &[Vec<Quat>], i: usize| -> (Vec<Quat>, Vec<V3>) {
        p.q.clone_from(&quats[i]);
        p.t.clone_from(&trans[i]);
        let (mut wq, mut wp) = p.world_all();
        if let Some((turn, to)) = way.map(|w| w[i]) {
            for q in &mut wq { *q = quat_mul(turn, *q); }
            for p in &mut wp { *p = add(quat_rotate(turn, *p), to); }
        }
        (wq, wp)
    };
    for ch in chains {
        let mut peak = 0f64;
        let before = ch.contacts.iter().any(|c| !c.moving.is_empty()).then(|| quats.to_vec());
        let nb = ch.bones.len();
        for (k, &b) in ch.bones.iter().enumerate() {
            let end = ch.ends[k];
            let l = len(end);
            if l < 1e-9 { continue; }
            let parent = poser.parent[b];
            // Posed target and joint motion for this bone (parents already simulated).
            let mut qp = vec![QID; n];
            let mut jp = vec![[0.0; 3]; n];
            let mut xt = vec![[0.0; 3]; n];
            let contact = ch.contacts.get(k).filter(|c| !c.moving.is_empty());
            let mut near = vec![];
            for i in 0..n {
                let (wq, wp) = world(quats, i);
                qp[i] = parent.map_or(QID, |pp| wq[pp]);
                jp[i] = wp[b];
                xt[i] = quat_rotate(quat_mul(qp[i], quats[i][b]), end);
                if let Some(c) = contact {
                    // This bone's skin from its joint, and the body around it.
                    let arms: Vec<V3> = c.moving.iter().map(|m| quat_rotate(wq[b], sub(m.rest, poser.rest[b]))).collect();
                    let skin: Vec<V3> = arms.iter().map(|a| add(wp[b], *a)).collect();
                    let far = arms.iter().map(|a| len(*a)).fold(0.0, f64::max) * (ch.params.max_deg * D2R).min(2.0);
                    let wm: Vec<[f64; 9]> = wq.iter().map(|q| quat_to_mat3(*q)).collect();
                    near.push((c.around(&skin, far, &wm, &wp, &poser.rest, |_| [0.0; 3]), arms));
                }
            }
            // Turn the bone until none of its skin is too deep in the body.
            let push_out = |x: &mut V3, v: &mut V3, i: usize| {
                let Some((around, arms)) = near.get(i) else { return };
                for _ in 0..6 {
                    let (from, to) = (norm(xt[i]), norm(*x));
                    let axis = cross(from, to);
                    let by = if len(axis) < 1e-12 { QID } else { quat_axis_angle(norm(axis), dot(from, to).clamp(-1.0, 1.0).acos()) };
                    let Some((k, out)) = around.deepest(|k| add(jp[i], quat_rotate(by, arms[k]))) else { return };
                    let d = norm(out);
                    *x = scale(norm(add(*x, scale(out, l / len(arms[k]).max(0.1 * l)))), l);
                    *v = sub(*v, scale(d, dot(*v, d).min(0.0)));
                }
            };
            let (after, before) = (|i: usize| if once { (i + 1).min(n - 1) } else { (i + 1) % n }, |i: usize| if once { i.saturating_sub(1) } else { (i + n - 1) % n });
            let vel = |a: &[V3], i: usize| scale(sub(a[after(i)], a[before(i)]), 0.5 / dt);
            let acc = |a: &[V3], i: usize| scale(add(sub(a[after(i)], scale(a[i], 2.0)), a[before(i)]), 1.0 / (dt * dt));
            let frac = if nb > 1 { k as f64 / (nb - 1) as f64 } else { 1.0 };
            let w = TAU * ch.params.freq * (1.0 + ch.params.stiffen * (1.0 - frac));
            let z = ch.params.damping;
            let air = [0.0, 0.0, travel];
            let (mut x, mut v) = (xt[0], [0.0; 3]);
            let mut out = vec![[0.0; 3]; n];
            let subs = 8;
            let h = dt / subs as f64;
            let settle = if once { (2.0 * fps) as usize } else { 0 };
            for cycle in if once { 7..8 } else { 0..8 } {
                // A clip that plays once first hangs still in its first pose.
                for f in 0..n + settle {
                    let i = f.saturating_sub(settle);
                    let still = f < settle;
                    let (vt, aj, vj) = if still { ([0.0; 3], [0.0; 3], [0.0; 3]) } else { (vel(&xt, i), acc(&jp, i), vel(&jp, i)) };
                    if once { push_out(&mut x, &mut v, i); out[i] = x; }
                    for _ in 0..subs {
                        let spring = scale(sub(xt[i], x), w * w);
                        let damp = scale(sub(v, vt), -2.0 * z * w);
                        let inertia = scale(aj, -ch.params.inertia);
                        let drag = scale(add(add(v, vj), air), -ch.params.drag);
                        let a = add(add(add(spring, damp), add(inertia, drag)), [0.0, -ch.params.gravity, 0.0]);
                        v = add(v, scale(a, h));
                        x = add(x, scale(v, h));
                        // Stay on the sphere: keep the bone length.
                        let d = norm(x);
                        x = scale(d, l);
                        v = sub(v, scale(d, dot(v, d)));
                    }
                    if once { continue; }
                    push_out(&mut x, &mut v, i);
                    if cycle == 7 { out[i] = x; }
                }
            }
            for i in 0..n {
                let (dt_, dx) = (norm(xt[i]), norm(out[i]));
                let mut ang = dot(dt_, dx).clamp(-1.0, 1.0).acos();
                let axis = cross(dt_, dx);
                if len(axis) < 1e-12 || ang < 1e-9 { continue; }
                ang = ang.min(ch.params.max_deg * D2R);
                peak = peak.max(ang / D2R);
                let qdev = quat_axis_angle(norm(axis), ang);
                let qw = quat_mul(qdev, quat_mul(qp[i], quats[i][b]));
                quats[i][b] = quat_mul(quat_conj(qp[i]), qw);
            }
            if !once { quats[n][b] = quats[0][b]; }
        }
        let inside = before.and_then(|b| still_inside(ch, poser, trans, &b, quats));
        peaks.push(Swing { chain: ch.name.clone(), peak, inside });
    }
    peaks
}

#[cfg(test)]
mod field_fact_tests {
    use super::*;

    #[test]
    fn shared_spring_facts_match_reading_defaults_and_overrides() {
        let tail = json!({"freq":1.2,"damping":0.75,"inertia":0.6,"drag":1.0,"stiffen":1.0,"maxDeg":10.0,"gravity":0.0});
        let appendage = json!({"freq":3.5,"damping":0.5,"inertia":0.8,"drag":0.4,"stiffen":1.0,"maxDeg":15.0,"gravity":0.0});
        assert_eq!(DynParams::tail().to_json(), tail);
        assert_eq!(DynParams::appendage().to_json(), appendage);
        for base in [DynParams::tail(), DynParams::appendage()] {
            let examples = Value::Object(DYNAMICS_FIELDS.iter().map(|f| (
                f.key.to_owned(), serde_json::from_str::<Value>(f.example.unwrap()).unwrap()
            )).collect());
            let read = DynParams::from(base.clone(), &examples).to_json();
            for f in DYNAMICS_FIELDS {
                assert_eq!(read[f.key].as_f64(), examples[f.key].as_f64(), "{}", f.key);
            }
            let global = DynParams::from(base.clone(), &json!({"freq":8.0,"drag":2.0}));
            let local = DynParams::from(global, &json!({"drag":0.1})).to_json();
            assert_eq!(local["freq"], json!(8.0));
            assert_eq!(local["drag"], json!(0.1));
            assert_eq!(local["maxDeg"], base.to_json()["maxDeg"]);
            for disabled in [Value::Null, json!(false), json!({})] {
                assert_eq!(DynParams::from(base.clone(), &disabled).to_json(), base.to_json());
            }
        }
        let actual = DynParams::from(DynParams::tail(), &json!({
            "freq":-1.0, "damping":-2.0, "inertia":-3.0, "drag":-4.0,
            "stiffen":-5.0, "maxDeg":-6.0, "gravity":-7.0
        })).to_json();
        assert_eq!(actual, json!({"freq":0.05,"damping":0.0,"inertia":-3.0,
            "drag":0.0,"stiffen":0.0,"maxDeg":-6.0,"gravity":-7.0}));
    }
}
