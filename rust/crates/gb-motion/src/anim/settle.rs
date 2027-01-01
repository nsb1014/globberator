//! `settle` ops: move the whole body up or down, and tilt it, until its pads
//! rest on the ground. They run after tracks, springs and other ops, and before
//! holds, so planted feet and carried things are placed on the settled body.
use super::hold::{point, Pose, Shapes};
use super::m3::smooth;
use super::ops::Compiled;
use super::record::Ground;
use super::rig::AnimRig;
use gb_core::math::*;
use gb_rig::Asset;
use serde_json::{json, Value};
use std::sync::Arc;

/// A place on a pad: where it rests, what moves it and how far the pad lifts it.
struct Spot { vertex: usize, rest: V3, on: [(usize, f64); 4], lift: V3 }

/// Every pad's skin, and the clip shapes that move it.
pub struct Rests { all: Vec<(V3, Vec<Spot>)>, shapes: Vec<Vec<[f32; 3]>> }

impl std::fmt::Debug for Rests {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, "Rests({})", self.all.len()) }
}

impl Rests {
    /// The pads, when some clip settles onto them.
    pub fn of(asset: &Asset, motion: &Value) -> Option<Arc<Rests>> {
        let wanted = motion["clips"].as_object().into_iter().flatten().flat_map(|(_, c)| c["ops"].as_array().into_iter().flatten()).any(|o| o["op"] == "settle");
        if !wanted || asset.shapes.is_empty() { return None; }
        let all = gb_rig::pads::shapes(asset).into_iter().map(|(pad, range)| (pad.down, (0..asset.vertex_count()).filter_map(|v| {
            let lift = range.clone().fold([0.0; 3], |d, s| add(d, asset.shapes[s].moves[v].map(|x| x as f64)));
            (lift != [0.0; 3] && pad.share(asset, v) > gb_rig::pads::BEARS).then(|| Spot { vertex: v, rest: [0, 1, 2].map(|k| asset.positions[3 * v + k] as f64), lift,
                on: [0, 1, 2, 3].map(|k| (asset.skin_index[4 * v + k] as usize, asset.skin_weight[4 * v + k] as f64)) })
        }).collect())).collect();
        Some(Arc::new(Rests { all, shapes: asset.shapes[..gb_rig::stretch::authored_target_count(asset)].iter().map(|s| s.moves.clone()).collect() }))
    }
}

/// What one `settle` op rests on.
pub struct Settle { pub rests: Vec<usize>, pub press: f64, pub tilt: bool }

/// The most a body is tilted, either way.
const STEEP: f64 = 60.0;

/// One place as the pose leaves it, and its posed displacement at the
/// requested pad pressure. The lift is a vector in the same frame as
/// the contact point: a settling tilt rotates both.
struct Placed { at: V3, front: bool, lift: V3 }

impl Placed {
    /// Height after rotating about the pivot. Use zero datum to compare
    /// halves or the pivot's world height to obtain actual clearance.
    fn height(&self, q: Quat, middle: V3, datum: f64) -> f64 {
        quat_rotate(q, sub(self.at, middle))[1] + datum + quat_rotate(q, self.lift)[1]
    }
}

/// Settle every frame that an op covers, `dy` being how far the clip's own
/// travel has raised it. Nothing moves while the clip is off the ground. One report row for each op.
#[allow(clippy::too_many_arguments)]
pub fn apply(rig: &AnimRig, parents: &[Option<usize>], ops: &Compiled, ground: &Ground, duration: f64, looped: bool, quats: &mut [Vec<Quat>], trans: &mut [Vec<V3>], scales: &[Vec<V3>], shapes: &Shapes, dy: &[f64]) -> (Vec<Value>,Vec<(String,Vec<f32>)>) {
    let Some(rests) = &rig.rests else { return (vec![],vec![]) };
    let frames = quats.len() - 1;
    let period = if ops.phase { 1.0 } else { duration };
    let mut out = vec![];
    // One pressure request per named pad, even when the pad is paired.
    // The physical solver below retains the final contact inequalities.
    let mut pressure=std::collections::BTreeMap::<String,Vec<f32>>::new();
    for op in &ops.ops {
        let Some(s) = &op.settle else { continue };
        let spots: Vec<&Spot> = s.rests.iter().flat_map(|&r| &rests.all[r].1).collect();
        if spots.is_empty() { continue; }
        // Its front and rear halves, along the body.
        let places: Vec<V3> = spots.iter().map(|x| x.rest).collect();
        let long = gb_rig::pads::longest(&places, scale(rests.all[s.rests[0]].0, -1.0));
        let half = places.iter().map(|p| dot(*p, long)).sum::<f64>() / places.len() as f64;
        // The body is what hangs from the scene root and moves the pads.
        let mut top = spots[0].on.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0;
        while let Some(p) = parents[top].filter(|&p| parents[p].is_some()) { top = p; }
        let mut rests_at_all = false;
        let (mut moved, mut tilted) = ((0f64, 0.0), (0f64, 0.0));
        for f in 0..=frames {
            let t = period * f as f64 / frames as f64;
            let on = ground.holds(t, op.ramp, looped, period);
            let w = op.resting(t, ops.phase, looped, period).min(op.weight * if op.linear { on } else { smooth(on) });
            if w <= 0.0 { continue; }
            rests_at_all = true;
            for &idx in &s.rests {
                let id=&rig.pads[idx];
                let row=pressure.entry(id.clone()).or_insert_with(||vec![0.;frames+1]);
                row[f]=row[f].max((w*s.press).clamp(0.,1.) as f32);
            }
            let pose = Pose { q: &quats[f], t: &trans[f], s: &scales[f] };
            let bones: Vec<_> = (0..parents.len()).map(|b| pose.world(parents, b)).collect();
            let placed: Vec<Placed> = spots.iter().map(|x| {
                let rest = shapes.iter().fold(x.rest, |p, (k, on)| add(p, scale(rests.shapes[*k][x.vertex].map(|c| c as f64), on[f] as f64)));
                let go = |p: V3| x.on.iter().filter(|o| o.1 > 0.0).fold([0.0; 3], |q, &(b, w)| add(q, scale(point(&bones[b], sub(p, rig.rest[b])), w)));
                let at = go(rest);
                Placed { lift: scale(sub(go(add(rest, x.lift)), at), s.press), at: [at[0], at[1] + dy[f], at[2]], front: dot(x.rest, long) > half }
            }).collect();
            let mean = |keep: &dyn Fn(&Placed) -> bool| { let on: Vec<&Placed> = placed.iter().filter(|p| keep(p)).collect(); scale(on.iter().fold([0.0; 3], |a, p| add(a, p.at)), 1.0 / on.len().max(1) as f64) };
            let middle = mean(&|_| true);
            let (mut whole, mut turn, mut angle) = (QID, QID, 0.0);
            if s.tilt {
                let way = sub(mean(&|p| p.front), mean(&|p| !p.front));
                let axis = [way[2], 0.0, -way[0]];
                if len(axis) > 1e-6 {
                    let axis = norm(axis);
                    // How much lower the front would rest than the rear, tilted by `a`.
                    let gap = |a: f64| {
                        let q = quat_axis_angle(axis, a);
                        let low = |front: bool| placed.iter().filter(|p| p.front == front).map(|p| p.height(q, middle, 0.0)).fold(f64::INFINITY, f64::min);
                        low(true) - low(false)
                    };
                    // Turning about this axis lowers the front.
                    let (mut lo, mut hi) = (-STEEP.to_radians(), STEEP.to_radians());
                    for _ in 0..40 { let m = 0.5 * (lo + hi); if gap(m) > 0.0 { lo = m } else { hi = m } }
                    angle = 0.5 * (lo + hi);
                    (whole, turn) = (quat_axis_angle(axis, angle), quat_axis_angle(axis, w * angle));
                }
            }
            let full = placed.iter().map(|p| p.height(whole, middle, middle[1])).fold(f64::INFINITY, f64::min);
            let down = [0.0, -w * full, 0.0];
            // The top bone's parent is the scene root, which stays where it is.
            let q0 = quats[f][0];
            let (root, home) = (quat_conj(q0), trans[f][0]);
            let there = add(quat_rotate(q0, trans[f][top]), home);
            let c = [middle[0], middle[1] - dy[f], middle[2]];
            let to = add(add(quat_rotate(turn, sub(there, c)), c), down);
            trans[f][top] = quat_rotate(root, sub(to, home));
            quats[f][top] = quat_normalize(quat_mul(root, quat_mul(turn, quat_mul(q0, quats[f][top]))));
            let (d, a) = (-w * full, (w * angle).to_degrees());
            let at = t / period * duration;
            if d.abs() > moved.0.abs() { moved = (d, at); }
            if a.abs() > tilted.0.abs() { tilted = (a, at); }
        }
        if looped { super::record::close_local(quats, trans); }
        let mut row = json!({"id": op.id, "moves": round_dp(moved.0, 5), "time": round_dp(moved.1, 4)});
        if s.tilt { row["tiltDeg"] = json!(round_dp(tilted.0, 2)); row["tiltAt"] = json!(round_dp(tilted.1, 4)); }
        if !rests_at_all { row["offTheGround"] = json!(true); }
        out.push(row);
    }
    if looped {for row in pressure.values_mut(){row[frames]=row[0];}}
    (out,pressure.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settle_rotates_the_pressed_point_and_its_lift_together() {
        let p = Placed { at: [0.2, 0.25, -0.4], front: false, lift: [0.0, 0.04, 0.03] };
        let middle = [0.1, 0.3, 0.1];
        let q = quat_axis_angle([1.,0.,0.], 30f64.to_radians());
        // Independently rotate the fully pressed point about the pivot.
        let v = sub(add(p.at, p.lift), middle);
        let expected = v[1] * 30f64.to_radians().cos() - v[2] * 30f64.to_radians().sin();
        assert!((p.height(q, middle, 0.0) - expected).abs() < 1e-12);
        let pretilt_scalar = quat_rotate(q, sub(p.at, middle))[1] + p.lift[1];
        assert!((pretilt_scalar - expected).abs() > 0.01);
        assert!((p.height(q, middle, middle[1]) - (expected + middle[1])).abs() < 1e-12);
        // Without a tilt, the old scalar-height calculation is unchanged.
        assert!((p.height(QID, middle, 0.0) - (p.at[1] - middle[1] + p.lift[1])).abs() < 1e-12);
    }
}
