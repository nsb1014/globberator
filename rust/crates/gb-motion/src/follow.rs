//! Shapes that come on as joints turn, in a finished clip: skin that bunches
//! on the inside of a bend, whatever bent it.
use crate::clip::{Channel, Clip};
use gb_core::math::*;
use gb_rig::{asset::Felt, Asset};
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
            for (a, b) in on.iter_mut().zip(&clip.shapes[i].1) { *a = (*a + b).min(1.0); }
            clip.shapes.remove(i);
        }
        let range = on.iter().fold([1f32, 0.0], |[a, b], x| [a.min(*x), b.max(*x)]);
        if !clip.report["shapes"].is_object() { clip.report["shapes"] = json!({}); }
        clip.report["shapes"][shape.name.as_str()] = json!(range.map(|x| round_dp(x as f64, 3)));
        clip.shapes.push((k, on));
    }
}

/// The shapes of a finished clip that came on after its holds were solved, when it had `before`.
pub(crate) fn felt(asset: &Asset, clip: &Clip, before: &[(usize, Vec<f32>)]) -> Vec<Felt> {
    clip.shapes.iter().filter_map(|(k, on)| {
        let on: Vec<f32> = match before.iter().find(|b| b.0 == *k) { Some(b) => on.iter().zip(&b.1).map(|(x, y)| x - y).collect(), None => on.clone() };
        on.iter().any(|x| *x != 0.0).then(|| Felt { shape: *k, on, by: crate::soft::pressed_by(asset, &clip.shape(asset, *k).name) })
    }).collect()
}

/// How far a finished clip leaves the skin from where a hold took it to be.
pub(crate) struct Off { hold: usize, by: f64, time: f64, shape: String, length: f64 }

impl Off {
    pub fn counts(&self) -> bool { self.by > crate::anim::hold::OFF * self.length }
    /// Enough to pose the clip once more.
    pub fn shows(&self) -> bool { self.by > 0.1 * crate::anim::hold::OFF * self.length }
}

/// Every hold on skin, against the skin with everything on. `known` is what they went by.
pub(crate) fn off(asset: &Asset, clip: &Clip, now: &[Felt], known: Option<&Asset>) -> Vec<Off> {
    let was = known.and_then(|a| Some((a, a.felt.get(&clip.name)?)));
    clip.report["holds"].as_array().into_iter().flatten().enumerate().filter_map(|(hold, h)| {
        let skin = &h[SKIN];
        let path: Vec<(f64, [(usize, f64); 3])> = serde_json::from_value(skin["path"].clone()).unwrap_or_default();
        let firm: Vec<[f64; 2]> = serde_json::from_value(h["firmKeys"].clone()).unwrap_or_default();
        let own = skin["own"].as_str().unwrap_or("");
        let mut out = Off { hold, by: 0.0, time: 0.0, shape: String::new(), length: skin["length"].as_f64().unwrap_or(0.0) };
        for (i, t) in clip.times.iter().map(|t| *t as f64).enumerate().filter(|(_, t)| firm.iter().any(|f| *t >= f[0] - 1e-6 && *t <= f[1] + 1e-6)) {
            let spot = path.iter().min_by(|a, b| (a.0 - t).abs().total_cmp(&(b.0 - t).abs()))?.1;
            let moved = |all: &[Felt], shape: &dyn Fn(usize) -> V3| -> Vec<(usize, V3)> { all.iter().filter(|f| !f.by.iter().any(|b| b == own)).map(|f| (f.shape, scale(shape(f.shape), f.on.get(i).copied().unwrap_or(0.0) as f64))).collect() };
            let at = |s: &gb_rig::asset::Shape| spot.iter().fold([0.0; 3], |d, (v, share)| add(d, scale(s.moves[*v].map(|x| x as f64), *share)));
            let after = moved(now, &|k| at(clip.shape(asset, k)));
            let before = was.map(|(a, f)| moved(f, &|k| at(&a.shapes[k]))).unwrap_or_default();
            let sum = |all: &[(usize, V3)]| all.iter().fold([0.0; 3], |d, m| add(d, m.1));
            let by = len(sub(sum(&after), sum(&before)));
            if by > out.by { (out.by, out.time, out.shape) = (by, t, after.iter().max_by(|a, b| len(a.1).total_cmp(&len(b.1))).map_or(String::new(), |m| clip.shape(asset, m.0).name.clone())); }
        }
        Some(out)
    }).collect()
}

/// Say in the report how far each grip still is from the skin as it ends up.
pub(crate) fn tell(clip: &mut Clip, off: &[Off]) {
    let Some(rows) = clip.report["holds"].as_array_mut() else { return };
    for o in off.iter().filter(|o| o.counts()) {
        let h = &mut rows[o.hold];
        h["skinFollows"] = json!({"by": round_dp(o.by, 5), "time": round_dp(o.time, 4), "shape": o.shape});
        h["reached"] = json!(false);
        h["code"] = json!("motion.holdSkinFollows");
        h["reason"] = json!(format!("shape {} still moves the skin under the grip after the hold is solved twice, because the hold changes what moves it; hold a place it leaves alone", o.shape));
    }
    for h in rows { if let Some(h) = h.as_object_mut() { h.shift_remove(SKIN); } }
}
