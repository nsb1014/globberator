//! Glides on a clip as it is recorded, while the limbs can still be solved.
use super::rig::AnimRig;
use crate::clip::Went;
use gb_core::math::*;
use serde_json::{json, Value};

/// Keep every glide in its range, put the roots there, and bring back the ends that stay.
/// Says where a glide was asked for too much. Where an end is meant to be goes with the amounts.
#[allow(clippy::too_many_arguments)]
pub fn apply(rig: &AnimRig, parents: &[Option<usize>], duration: f64, looped: bool, went: &mut [Vec<[f64; 2]>], quats: &mut [Vec<Quat>], trans: &mut [Vec<V3>], scales: &[Vec<V3>], shapes: &[(usize, Vec<f32>)]) -> (Value, Vec<Vec<Went>>) {
    if rig.glides.is_empty() { return (Value::Null, vec![]); }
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
    let mut at: Vec<Vec<Went>> = went.iter().map(|g| g.iter().map(|x| Went::to(x.map(|x| x as f32))).collect()).collect();
    settle(rig, parents, &limbs(rig, &[]), &mut at, quats, trans, scales, shapes);
    if looped { super::record::close_local(quats, trans); }
    (rows, at)
}

/// For each glide whose limb keeps its end in place, the limb and the bones that can bring
/// the end back: its own, from the root on. So does a limb that one of `grips` holds with.
pub fn limbs(rig: &AnimRig, grips: &[usize]) -> Vec<Option<(usize, Vec<usize>)>> {
    rig.glides.ways.iter().map(|w| {
        let (li, bones) = rig.limbs.iter().enumerate().find_map(|(i, l)| l.bones.iter().position(|b| *b == w.bone).map(|k| (i, l.bones[k..].to_vec())).or_else(|| (l.parent_bone == w.bone).then(|| (i, l.bones.clone()))))?;
        (bones.len() > 1 && (w.stay.unwrap_or(rig.limbs[li].role == "leg") || bones.iter().any(|b| grips.contains(b)))).then_some((li, bones))
    }).collect()
}

/// Actual held endpoint chosen by the same native stay solver. A missing
/// row means this glide deliberately carries its end freely.
pub fn endpoints(rig:&AnimRig,grips:&[usize])->Vec<Option<usize>>{
    limbs(rig,grips).into_iter().map(|v|v.map(|(_,bones)|bones[super::hold::end(bones.len())])).collect()
}

/// How long the limb is that hangs from each glide.
pub fn length(rig: &AnimRig, li: usize) -> f64 { rig.limbs[li].joints.windows(2).map(|w| len(sub(w[1], w[0]))).sum() }

/// How much each bone goes along when its root is carried off: all of it at the root, and
/// none at a foot that stays. None for bones that no such limb has.
pub fn takes(rig: &AnimRig, parents: &[Option<usize>], rest: &[V3]) -> Vec<Option<f64>> {
    let mut out = vec![None; parents.len()];
    for (_, bones) in limbs(rig, &[]).into_iter().flatten() {
        let end = super::hold::end(bones.len());
        let whole: f64 = bones[..=end].windows(2).map(|w| len(sub(rest[w[1]], rest[w[0]]))).sum::<f64>().max(1e-9);
        let (mut at, mut share) = (0.0, vec![0.0; bones.len()]);
        for k in 0..end { let l = len(sub(rest[bones[k + 1]], rest[bones[k]])); share[k] = 1.0 - (at + 0.5 * l) / whole; at += l; }
        for (b, x) in out.iter_mut().enumerate() { if let Some(i) = std::iter::successors(Some(b), |&b| parents[b]).find_map(|b| bones.iter().position(|o| *o == b)) { *x = Some(share[i]); } }
    }
    out
}

/// Put the roots where they go and leave the ends of `limbs` where they are, or bring them
/// to where they were meant to be.
#[allow(clippy::too_many_arguments)]
pub fn settle(rig: &AnimRig, parents: &[Option<usize>], limbs: &[Option<(usize, Vec<usize>)>], at: &mut [Vec<Went>], quats: &mut [Vec<Quat>], trans: &mut [Vec<V3>], scales: &[Vec<V3>], shapes: &[(usize, Vec<f32>)]) {
    let mut more = vec![];
    rig.glides.apply(at, quats, trans, scales, shapes, |k, f, q, t, to| {
        let b = rig.glides.ways[k].carrier;
        let Some((li, bones)) = &limbs[k] else { (q[b], t[b]) = to; return };
        // Nothing has moved the root, so there is nothing to bring back.
        if (0..4).all(|i| (q[b][i] - to.0[i]).abs() < 1e-9) && len(sub(t[b], to.1)) < 1e-9 { return; }
        let meant = at[k][f].meant(rig.glides.end(bones[super::hold::end(bones.len())], q, t, &scales[f]));
        more.push((k, f, super::hold::keep(rig, parents, *li, bones, b, to, Some(meant), q, t, &scales[f])));
    });
    for (k, f, off) in more { at[k][f].set(off); }
}
