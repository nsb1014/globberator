//! Glides on a clip as it is recorded, while the limbs can still be solved.
use super::rig::AnimRig;
use gb_core::math::*;
use serde_json::{json, Value};

/// Keep every glide in its range, put the roots there, and bring back the ends that stay.
/// Says where a glide was asked for too much, and where an end could not stay.
#[allow(clippy::too_many_arguments)]
pub fn apply(rig: &AnimRig, parents: &[Option<usize>], duration: f64, looped: bool, went: &mut [Vec<[f64; 2]>], quats: &mut [Vec<Quat>], trans: &mut [Vec<V3>], scales: &[Vec<V3>], shapes: &[(usize, Vec<f32>)]) -> Value {
    if rig.glides.is_empty() { return Value::Null; }
    let frames = quats.len() - 1;
    let time = |f: usize| round_dp(duration * f as f64 / frames as f64, 4);
    let mut rows = json!({});
    for (way, at) in rig.glides.ways.iter().zip(went.iter_mut()) {
        let range = rig.glides.of(way.bone).unwrap().1;
        let mut past = (0.0, 0);
        for (f, x) in at.iter_mut().enumerate() { for k in 0..2 {
            let to = clamp(x[k], range[k][0], range[k][1]);
            if (x[k] - to).abs() > f64::max(past.0, 1e-9) { past = ((x[k] - to).abs(), f); }
            x[k] = to;
        } }
        if looped { at[frames] = at[0]; }
        rows[&rig.names[way.bone]] = json!({});
        if past.0 > 0.0 { rows[&rig.names[way.bone]]["cutShort"] = json!({"by": round_dp(past.0, 5), "time": time(past.1)}); }
    }
    // The bones that can bring an end back: the limb's own, from the root on.
    let limbs: Vec<Option<(usize, Vec<usize>)>> = rig.glides.ways.iter().map(|w| {
        let (li, bones) = rig.limbs.iter().enumerate().find_map(|(i, l)| l.bones.iter().position(|b| *b == w.bone).map(|k| (i, l.bones[k..].to_vec())).or_else(|| (l.parent_bone == w.bone).then(|| (i, l.bones.clone()))))?;
        (bones.len() > 1 && w.stay.unwrap_or(rig.limbs[li].role == "leg")).then_some((li, bones))
    }).collect();
    let mut off = vec![(0.0, 0); limbs.len()];
    let at: Vec<Vec<[f32; 2]>> = went.iter().map(|g| g.iter().map(|x| x.map(|x| x as f32)).collect()).collect();
    rig.glides.apply(&at, quats, trans, scales, shapes, |k, f, q, t, to| {
        let b = rig.glides.ways[k].carrier;
        let Some((li, bones)) = &limbs[k] else { (q[b], t[b]) = to; return };
        let left = super::hold::keep(rig, parents, *li, bones, b, to, q, t, &scales[f]);
        if left > off[k].0 { off[k] = (left, f); }
    });
    for ((w, l), (far, f)) in rig.glides.ways.iter().zip(&limbs).zip(off) {
        let Some((li, _)) = l else { continue };
        let length: f64 = rig.limbs[*li].joints.windows(2).map(|w| len(sub(w[1], w[0]))).sum();
        if far > super::hold::OFF * length { rows[&rig.names[w.bone]]["endOff"] = json!({"distance": round_dp(far, 5), "time": time(f)}); }
    }
    if looped { quats[frames] = quats[0].clone(); trans[frames] = trans[0].clone(); }
    rows
}
