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

/// Where a hold's report row keeps the skin it was solved on, until `apply`.
pub(crate) const SKIN: &str = "_skin";

/// One hold as it was solved, to measure its grip on a clip that has changed since.
pub struct Grip { pub id: String, pub by: String, /// A bone, `scene`, or some skin.
    pub holds: String, /// In the axes of the bone it grips with.
    pub grip: V3, pub turn: bool, /// When it is firm, in seconds.
    pub firm: Vec<[f64; 2]>, path: Vec<(f64, [(usize, f64); 3])> }

impl Grip {
    /// The place on the skin that is held at `t`, as shares of three corners.
    pub fn spot(&self, t: f64) -> Option<[(usize, f64); 3]> { self.path.iter().min_by(|a, b| (a.0 - t).abs().total_cmp(&(b.0 - t).abs())).map(|p| p.1) }
}

/// The holds of a clip that isn't finished yet, and those that can't be measured, with why.
pub fn grips(clip: &Clip) -> (Vec<Grip>, Vec<(String, String)>) {
    let (mut out, mut not) = (vec![], vec![]);
    for h in clip.report["holds"].as_array().into_iter().flatten() {
        let text = |k: &str| h[k].as_str().unwrap_or("").to_string();
        let own = &h[SKIN];
        let path: Vec<(f64, [(usize, f64); 3])> = serde_json::from_value(own["path"].clone()).unwrap_or_default();
        let firm: Vec<[f64; 2]> = serde_json::from_value(h["firmKeys"].clone()).unwrap_or_default();
        let Some(grip) = gb_core::json::v3(&own["grip"]).filter(|_| !firm.is_empty()) else { not.push((text("id"), "it is never firm".into())); continue };
        if let Some(why) = own["lost"].as_str() { not.push((text("id"), why.to_string())); continue; }
        out.push(Grip { id: text("id"), by: text("by"), holds: text("holds"), grip, turn: own["turn"] == true, firm, path });
    }
    (out, not)
}

/// Add each following shape's share to what the clip already does with it.
pub fn apply(asset: &Asset, clip: &mut Clip) {
    let mut lifted: Vec<(usize, Vec<f32>)> = vec![];
    for (k, shape) in asset.layout.shapes.iter().enumerate() {
        let Some(f) = &shape.follow else { continue };
        let bones: Vec<usize> = f.bones.iter().filter_map(|b| asset.bone_index.get(b).copied()).collect();
        let mut on: Vec<f32> = (0..clip.times.len()).map(|i| {
            let all = clip.tracks.iter().filter(|t| bones.contains(&t.bone)).fold([0.0; 3], |sum, t| match &t.channel {
                Channel::Rotation(q) => add(sum, turn(q[i].map(|x| x as f64))),
                _ => sum,
            });
            ((dot(all, f.by) / dot(f.by, f.by) - f.from) / (1.0 - f.from)).clamp(0.0, 1.0) as f32
        }).collect();
        // Less than this is only the tail of a spring.
        if on.iter().all(|x| *x < 1e-3) { continue; }
        if let Some(i) = clip.shapes.iter().position(|s| s.0 == k) {
            let own = &clip.shapes[i].1;
            lifted.push((k, on.iter().zip(own).map(|(a, b)| (a + b).min(1.0) - b).collect()));
            for (a, b) in on.iter_mut().zip(&clip.shapes[i].1) { *a = (*a + b).min(1.0); }
            clip.shapes.remove(i);
        } else { lifted.push((k, on.clone())); }
        let range = on.iter().fold([1f32, 0.0], |[a, b], x| [a.min(*x), b.max(*x)]);
        if !clip.report["shapes"].is_object() { clip.report["shapes"] = json!({}); }
        clip.report["shapes"][shape.name.as_str()] = json!(range.map(|x| round_dp(x as f64, 3)));
        clip.shapes.push((k, on));
    }
    held(asset, clip, &lifted);
}

/// Holds were solved on the skin before it followed anything. Say how far each
/// grip is from it now.
fn held(asset: &Asset, clip: &mut Clip, lifted: &[(usize, Vec<f32>)]) {
    for h in clip.report["holds"].as_array_mut().into_iter().flatten() {
        let Some(skin) = h.as_object_mut().and_then(|h| h.shift_remove(SKIN)) else { continue };
        let spots: Vec<[(usize, f64); 3]> = serde_json::from_value(skin["spots"].clone()).unwrap_or_default();
        let firm: Vec<[f64; 2]> = serde_json::from_value(h["firmKeys"].clone()).unwrap_or_default();
        let mut most = (0.0, 0.0, 0);
        for (i, t) in clip.times.iter().map(|t| *t as f64).enumerate().filter(|(_, t)| firm.iter().any(|f| *t >= f[0] - 1e-6 && *t <= f[1] + 1e-6)) {
            for spot in &spots {
                let moves: Vec<(usize, V3)> = lifted.iter().map(|(k, on)| (*k, spot.iter().fold([0.0; 3], |d, (v, share)| add(d, scale(asset.shapes[*k].moves[*v].map(|x| x as f64), share * on[i] as f64))))).collect();
                let by = len(moves.iter().fold([0.0; 3], |d, m| add(d, m.1)));
                if by > most.0 { most = (by, t, moves.iter().max_by(|a, b| len(a.1).total_cmp(&len(b.1))).unwrap().0); }
            }
        }
        if most.0 <= crate::anim::hold::OFF * skin["length"].as_f64().unwrap_or(0.0) { continue; }
        let name = &asset.layout.shapes[most.2].name;
        h["skinFollows"] = json!({"by": round_dp(most.0, 5), "time": round_dp(most.1, 4), "shape": name});
        h["reached"] = json!(false);
        h["code"] = json!("motion.holdSkinFollows");
        h["reason"] = json!(format!("shape {name} follows a bend and moves the skin under the grip after the hold is solved; hold a place it leaves alone, or drop its follow and turn it on with a shape track in this clip"));
    }
}
