//! Shapes that come on as joints turn, in a finished clip: skin that bunches
//! on the inside of a bend, whatever bent it.
use crate::clip::{Channel, Clip};
use gb_core::math::*;
use gb_rig::Asset;
use serde_json::json;

/// The turn as an axis times an angle in radians, the short way round.
fn turn(q: Quat) -> V3 {
    let q = if q[3] < 0.0 { q.map(|x| -x) } else { q };
    let v = [q[0], q[1], q[2]];
    let s = len(v);
    if s < 1e-12 { return [0.0; 3]; }
    scale(v, 2.0 * s.atan2(q[3]) / s)
}

/// Add each following shape's share to what the clip already does with it.
pub fn apply(asset: &Asset, clip: &mut Clip) {
    for (k, shape) in asset.layout.shapes.iter().enumerate() {
        let Some(f) = &shape.follow else { continue };
        let bones: Vec<usize> = f.bones.iter().filter_map(|b| asset.bone_index.get(b).copied()).collect();
        let mut on: Vec<f32> = (0..clip.times.len()).map(|i| {
            let all = clip.tracks.iter().filter(|t| bones.contains(&t.bone)).fold([0.0; 3], |sum, t| match &t.channel {
                Channel::Rotation(q) => add(sum, turn(q[i].map(|x| x as f64))),
                _ => sum,
            });
            (dot(all, f.by) / dot(f.by, f.by)).clamp(0.0, 1.0) as f32
        }).collect();
        // Less than this is only the tail of a spring.
        if on.iter().all(|x| *x < 1e-3) { continue; }
        if let Some(i) = clip.shapes.iter().position(|s| s.0 == k) {
            for (a, b) in on.iter_mut().zip(&clip.shapes[i].1) { *a = (*a + b).min(1.0); }
            clip.shapes.remove(i);
        }
        let range = on.iter().fold([1f32, 0.0], |[a, b], x| [a.min(*x), b.max(*x)]);
        if !clip.report["shapes"].is_object() { clip.report["shapes"] = json!({}); }
        clip.report["shapes"][shape.name.as_str()] = json!(range.map(|x| round_dp(x as f64, 3)));
        clip.shapes.push((k, on));
    }
}
