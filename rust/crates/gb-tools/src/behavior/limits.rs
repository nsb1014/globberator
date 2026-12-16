//! Test the final joint centers independently of the recorder and IK solver.
//! Only explicit limb limits are requirements. Family hints and ROM probes
//! do not impose new constraints on legacy clips.
use super::{Chain, JointTransform};
use gb_core::{math::*, Recipe};
use serde_json::{json, Value};

const TOLERANCE_DEG: f64 = 0.1;

// When the bend plane is ambiguous, reject only if neither sign is legal.
// This covers straight rest chains and keeps axial twists out of flexion.
fn violation(angle: f64, low: f64, high: f64) -> f64 {
    (low - angle).max(angle - high).max(0.)
}

pub(super) fn measure(
    recipe: &Recipe,
    chains: &[Chain],
    rest: &[JointTransform],
    poses: &[Vec<JointTransform>],
    duration: f64,
    clip: &str,
) -> Vec<Value> {
    let mut rows = vec![];
    for (index, limb) in recipe.limbs().iter().enumerate() {
        let (Some(uid), Some(bounds)) = (limb["uid"].as_str(), limb["bendLimits"].as_array())
        else {
            continue;
        };
        for chain in chains.iter().filter(|c| c.uid == uid) {
            for (i, (triple, bound)) in chain.indices.windows(3).zip(bounds).enumerate() {
                let (Some(low), Some(high)) = (bound[0].as_f64(), bound[1].as_f64()) else {
                    continue;
                };
                let (a, b, c) = (triple[0], triple[1], triple[2]);
                let spans = |p: &[JointTransform]| {
                    (
                        norm(sub(p[b].position, p[a].position)),
                        norm(sub(p[c].position, p[b].position)),
                    )
                };
                let (u, v) = spans(rest);
                let axis = cross(u, v);
                let mut worst = (0., 0, 0.);
                let mut min = 180_f64;
                let mut max = -180_f64;
                for (frame, pose) in poses.iter().enumerate() {
                    let (u, v) = spans(pose);
                    let normal = cross(u, v);
                    let magnitude = len(normal).atan2(dot(u, v)).to_degrees();
                    let basis = pose[a].basis.map(norm);
                    let carried = add(
                        add(scale(basis[0], axis[0]), scale(basis[1], axis[1])),
                        scale(basis[2], axis[2]),
                    );
                    let sign = dot(carried, normal);
                    let negative = if sign.abs() < 1e-7 {
                        violation(-magnitude, low, high) < violation(magnitude, low, high)
                    } else {
                        sign < 0.
                    };
                    let angle = if negative { -magnitude } else { magnitude };
                    min = min.min(angle);
                    max = max.max(angle);
                    let delta = violation(angle, low, high);
                    if delta > worst.0 {
                        worst = (delta, frame, angle)
                    }
                }
                let phase = worst.1 as f64 / (poses.len() - 1) as f64;
                let mut row = json!({"bone":rest[b].name,"chain":chain.key,"clip":clip,
                    "path":format!("/limbs/{index}/bendLimits/{i}"),"units":"deg",
                    "range":[min,max],"limits":[low,high],"tolerance":TOLERANCE_DEG,"maxExcess":worst.0,
                    "blocking":worst.0>TOLERANCE_DEG});
                if worst.0 > TOLERANCE_DEG {
                    row.as_object_mut().unwrap().extend(json!({"class":"structural","code":"motion.jointLimit",
                        "frame":worst.1,"phase":phase,"time":duration*phase,"value":worst.2,"severity":"error",
                        "next":"Review the baked bend, overlay and authored limits on this joint."}).as_object().unwrap().clone());
                }
                rows.push(row);
            }
        }
    }
    rows
}
