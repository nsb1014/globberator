//! Keeps layered pieces in order while a clip plays: on every key, each piece
//! moves toward its own side until it clears the pieces it lies over. One that
//! follows another, like a scale down a back, opens about its root instead.
use super::hold::Pose;
use super::rig::AnimRig;
use gb_core::math::*;
use gb_rig::layer::{clear, Sheet};
use rayon::prelude::*;
use std::collections::BTreeSet;
use serde_json::{json, Map, Value};

/// A layered piece: its shape about its bone.
#[derive(Clone, Debug)]
pub struct Piece { pub bone: usize, pub own: bool, pub over: Vec<usize>, pub gap: f64, pub layer: String, pub sheet: Sheet, pub hinge: Option<V3> }

/// How long a piece takes to make room before two of them meet, in seconds.
const EASE: f64 = 0.1;

pub fn pieces(asset: &gb_rig::Asset) -> Vec<Piece> {
    let lay = &asset.layout;
    lay.layers.pieces.iter().zip(&lay.layer_lifts).filter_map(|(p, at)| {
        let bone = *asset.bone_index.get(&p.bone)?;
        let sheet = Sheet::of(&p.meshes.iter().map(|&m| &lay.meshes[m]).collect::<Vec<_>>())?;
        let rest = asset.bones[bone].rest;
        Some(Piece { bone, own: p.own, over: p.over.clone(), gap: p.gap, layer: p.layer.clone(), hinge: at.hinge,
            sheet: sheet.moved(sheet.up, |v| sub([v[0], v[1] + asset.ground, v[2]], rest)) })
    }).collect()
}

/// The furthest a piece opens about its root, in radians.
const OPEN: f64 = std::f64::consts::FRAC_PI_4;

fn opened(s: &Sheet, root: V3, axis: V3, angle: f64) -> Sheet {
    let q = quat_axis_angle(axis, angle);
    s.moved(quat_rotate(q, s.up), |v| add(root, quat_rotate(q, sub(v, root))))
}

/// The least angle about its root at which `s` is no longer `short` of clear.
fn open(s: &Sheet, root: V3, axis: V3, short: impl Fn(&Sheet) -> f64, gap: f64) -> f64 {
    let reach = s.points.iter().map(|p| len(sub(*p, root))).fold(1e-9, f64::max);
    // No angle clears what touches it right by the root, and that is tucked in.
    let s = &s.beyond(root, 0.3 * reach);
    let short = |angle: f64| short(&opened(s, root, axis, angle));
    let (mut low, mut need) = (0.0, short(0.0));
    if need <= 0.0 { return 0.0; }
    // Whatever touches does so nearer than the far end, so this never opens
    // too far, and following the last step's gain closes in fast.
    let mut next = (need / reach).min(OPEN);
    for _ in 0..8 {
        let left = short(next);
        if left <= 0.02 * gap || next >= OPEN { return next; }
        let gain = ((need - left) / (next - low)).clamp(0.05 * reach, reach);
        (low, need) = (next, left);
        next = (next + left / gain).min(OPEN);
    }
    next
}

/// Preserve a declared trajectory axis rather than project onto an
/// unrelated direction. Find a bounded feasible prefix of the requested
/// correction; the caller reports whatever clearance remains.
fn permitted(amount:f64, valid:impl Fn(f64)->bool)->f64{
    if !valid(0.){return 0.;}
    if valid(amount){return amount;}
    let(mut lo,mut hi)=(0.,amount);
    for _ in 0..20{let mid=(lo+hi)*0.5;if valid(mid){lo=mid;}else{hi=mid;}}
    lo
}

/// Lift or open the pieces on every key, except on the `fixed` bones, which
/// something holds or is held by. Returns each layer's largest moves, and when.
pub fn apply(rig: &AnimRig, parents: &[Option<usize>], fixed: &BTreeSet<usize>, duration: f64, looped: bool, quats: &mut [Vec<Quat>], trans: &mut [Vec<V3>], scales: &[Vec<V3>]) -> Map<String, Value> {
    let mut out = Map::new();
    if rig.layers.is_empty() { return out; }
    let keys = trans.len();
    let ease = ((EASE * (keys - 1) as f64 / duration).round() as isize).max(1);
    let stands = |p: &Piece, pose: Pose| {
        let w = pose.world(parents, p.bone);
        p.sheet.moved(norm(quat_rotate(w.1, p.sheet.up)), |v| add(w.2, add(add(scale(w.0[0], v[0]), scale(w.0[1], v[1])), scale(w.0[2], v[2]))))
    };
    // Every piece as it stands on each key, before any lift.
    let mut at: Vec<Vec<Sheet>> = (0..keys).into_par_iter().map(|f| rig.layers.iter().map(|p| stands(p, Pose { q: &quats[f], t: &trans[f], s: &scales[f] })).collect()).collect();
    // The pieces mounted on each piece, which go where it goes.
    let on: Vec<Vec<usize>> = rig.layers.iter().enumerate().map(|(i, p)| (0..rig.layers.len()).filter(|&j| {
        let mut b = Some(rig.layers[j].bone);
        while b.is_some_and(|k| k != p.bone) { b = parents[b.unwrap()]; }
        j != i && b.is_some()
    }).collect()).collect();
    // Two pieces that start to overlap would jump. Make room beforehand,
    // and smoothly, without ever moving less than each key needs.
    let smooth = |need: &[f64]| -> Vec<f64> {
        let read = |v: &[f64], f: isize| {
            let n = keys as isize;
            v[if looped { f.rem_euclid(n - 1) } else { f.clamp(0, n - 1) } as usize]
        };
        let wide: Vec<f64> = (0..keys as isize).map(|f| (f - ease..=f + ease).map(|g| read(need, g)).fold(0.0, f64::max)).collect();
        (0..keys as isize).map(|f| (f - ease..=f + ease).map(|g| read(&wide, g)).sum::<f64>() / (2 * ease + 1) as f64).collect()
    };
    let mut note = |layer: &str, name: &str, need: &[f64], unit: f64| {
        let (f, most) = need.iter().copied().enumerate().fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
        let row = out.entry(layer).or_insert(json!({}));
        if most * unit > row[name]["by"].as_f64().unwrap_or(0.0) {
            row[name] = json!({"by": round_dp(most * unit, 5), "time": round_dp(duration * f as f64 / (keys - 1) as f64, 4)});
        }
    };
    let mut still: Vec<(String, String)> = vec![];
    for (i, p) in rig.layers.iter().enumerate() {
        if !p.own || p.over.is_empty() { continue; }
        if fixed.contains(&p.bone) {
            still.push((p.layer.clone(), rig.names[p.bone].clone()));
            continue;
        }
        // A piece that follows the ones in its row opens to clear them, and
        // lifts to clear any others.
        let (row, rest): (Vec<usize>, Vec<usize>) = p.over.iter().partition(|&&j| p.hinge.is_some() && rig.layers[j].layer == p.layer);
        if let Some(hinge) = p.hinge.filter(|_| !row.is_empty()) {
            let at_root: Vec<(V3, V3)> = (0..keys).map(|f| {
                let w = Pose { q: &quats[f], t: &trans[f], s: &scales[f] }.world(parents, p.bone);
                (w.2, norm(quat_rotate(w.1, hinge)))
            }).collect();
            let need: Vec<f64> = at.par_iter().zip(&at_root).map(|(all, h)| open(&all[i], h.0, h.1, |s| clear(s, row.iter().map(|&j| &all[j]), p.gap), p.gap)).collect();
            let(mut used,mut limited,mut left)=(vec![0.;keys],vec![0.;keys],vec![0.;keys]);
            let intent=&rig.joint_intents.rows[p.bone].intent;
            for (f, requested) in smooth(&need).into_iter().enumerate().filter(|x| x.1 > 0.0) {
                let (root, axis) = at_root[f];
                let local_axis = {
                    let pose = Pose { q: &quats[f], t: &trans[f], s: &scales[f] };
                    parents[p.bone].map_or(axis, |b| norm(quat_rotate(quat_conj(pose.world(parents,b).1),axis)))
                };
                let prior=quats[f][p.bone];
                let turn=|by|quat_normalize(quat_mul(quat_axis_angle(local_axis,by),prior));
                let by=if matches!(intent.effective_rotation(),gb_rig::joint_limits::Limit::Zero|gb_rig::joint_limits::Limit::Fixed){0.}
                    else{permitted(requested,|by|crate::intent::rotation_excess(intent,turn(by)).is_some_and(|e|e.amount<=0.1*e.tolerance))};
                used[f]=by;
                if by>0.{
                    quats[f][p.bone]=turn(by);
                    at[f][i]=stands(p,Pose{q:&quats[f],t:&trans[f],s:&scales[f]});
                    for &j in &on[i] { at[f][j] = stands(&rig.layers[j], Pose { q: &quats[f], t: &trans[f], s: &scales[f] }); }
                }
                if requested-by>1e-8{
                    limited[f]=requested-by;
                    let reach=at[f][i].points.iter().map(|v|len(sub(*v,root))).fold(1e-9,f64::max);
                    left[f]=clear(&at[f][i].beyond(root,0.3*reach),row.iter().map(|&j|&at[f][j]),p.gap).max(0.);
                }
            }
            note(&p.layer,"opens",&used,180.0/std::f64::consts::PI);
            note(&p.layer,"openingLimitedDegrees",&limited,180.0/std::f64::consts::PI);
            note(&p.layer,"openingClearanceResidual",&left,1.0);
        }
        if rest.is_empty() { continue; }
        let need: Vec<f64> = at.par_iter().map(|s| clear(&s[i], rest.iter().map(|&j| &s[j]), p.gap)).collect();
        let(mut used,mut limited,mut left)=(vec![0.;keys],vec![0.;keys],vec![0.;keys]);
        let joint=&rig.joint_intents.rows[p.bone];
        let bind=parents[p.bone].map_or(rig.rest[p.bone],|b|sub(rig.rest[p.bone],rig.rest[b]));
        for (f, requested) in smooth(&need).into_iter().enumerate().filter(|x| x.1 > 0.0) {
            let up=at[f][i].up;
            let step = {
                let pose = Pose { q: &quats[f], t: &trans[f], s: &scales[f] };
                parents[p.bone].map_or(up, |b| super::hold::turned(&pose.world(parents, b), up))
            };
            let prior=trans[f][p.bone];
            let moved=|by|add(prior,scale(step,by));
            let by=if joint.linear_slide.is_some()||joint.surface_glide.is_some()||joint.intent.translation.source.is_none(){0.}
                else{permitted(requested,|by|crate::intent::translation_excess(&joint.intent,None,sub(moved(by),bind)).is_some_and(|e|e.amount<=0.1*e.tolerance))};
            used[f]=by;
            if by>0.{
                trans[f][p.bone]=moved(by);
                at[f][i]=stands(p,Pose{q:&quats[f],t:&trans[f],s:&scales[f]});
                for &j in &on[i] { at[f][j] = stands(&rig.layers[j], Pose { q: &quats[f], t: &trans[f], s: &scales[f] }); }
            }
            if requested-by>1e-8{limited[f]=requested-by;left[f]=clear(&at[f][i],rest.iter().map(|&j|&at[f][j]),p.gap).max(0.);}
        }
        note(&p.layer,"lifts",&used,1.0);
        note(&p.layer,"liftLimited",&limited,1.0);
        note(&p.layer,"liftClearanceResidual",&left,1.0);
    }
    for (layer, bone) in still {
        let row = out.entry(layer).or_insert(json!({}));
        if row["held"].is_null() { row["held"] = json!([]); }
        row["held"].as_array_mut().unwrap().push(json!(bone));
    }
    out.retain(|_, row| row.as_object().is_some_and(|r| !r.is_empty()));
    out
}
