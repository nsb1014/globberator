//! How far each grip of a finished clip is from what it holds, with every bone and shape as
//! they are exported. Holds are solved earlier, and springs, loops, glides, dents and pads
//! that come after them can move either side.
use super::hold::{point, Pose, World, OFF};
use super::skin::{Patch, Posed, Skin, Spot};
use crate::clip::Clip;
use crate::follow::SKIN;
use gb_core::{json as j, math::*};
use gb_rig::{asset::Felt, Asset};
use serde_json::{json, Value};
use std::sync::Arc;

/// Whether the limb that holds this place is what presses it in there. Of two that press the
/// same skin, it is the one that takes it further in: how deep that one goes, less for how far off.
pub fn presses(f: &Felt, own: &str, at: V3) -> bool {
    f.by.iter().map(|(r, p, deep)| (deep - len(sub(*p, at)), r)).max_by(|a, b| a.0.total_cmp(&b.0)).is_some_and(|n| n.1 == own)
}

/// One hold as the clip ends up.
pub struct Miss {
    hold: usize,
    pub by: f64,
    time: f64,
    length: f64,
    /// How far it was off when it was solved.
    solved: f64,
    /// The shape that came on after it was solved and moves its place the most, and how far.
    shape: Option<(f64, f64, String)>,
    /// How far the skin that it holds gives way under the holder itself, and when.
    dent: (f64, f64),
    /// The clip is a copy: its grips were solved in its source.
    copy: bool,
    /// Why it can't be measured.
    pub lost: Option<String>,
    fixed_anchor: Option<[usize; 3]>,
}

impl Miss {
    /// Shapes that its hold could have known took it off by enough to pose the clip once more.
    pub fn shows(&self) -> bool { self.lost.is_none() && self.shape.is_some() && self.by > self.solved + 0.1 * OFF * self.length }
}

fn bones(asset: &Asset, clip: &Clip, t: f64) -> Vec<World> {
    let mut p = crate::pose::Poser::new(asset);
    let mut s = vec![[1.0; 3]; p.q.len()];
    clip.sample(t, &mut p.q, &mut p.t, &mut s);
    if let Some((q, t)) = crate::loose::authored_root_at(clip, t) { p.q[0] = q; p.t[0] = t; }
    let pose = Pose { q: &p.q, t: &p.t, s: &s };
    let mut out: Vec<World> = Vec::with_capacity(p.q.len());
    for b in 0..p.q.len() { let w = match p.parent[b] { Some(a) if a < b => pose.under(&out[a], b), _ => pose.world(&p.parent, b) }; out.push(w); }
    out
}

/// The two samples on either side of `s`, and how far it is from one to the other.
fn between<T>(rows: &[(f64, T)], s: f64) -> (&T, &T, f64) {
    let n = rows.partition_point(|r| r.0 <= s);
    let (a, b) = (&rows[n.max(1) - 1], &rows[n.min(rows.len() - 1)]);
    (&a.1, &b.1, if b.0 > a.0 { ((s - a.0) / (b.0 - a.0)).clamp(0.0, 1.0) } else { 0.0 })
}

/// The time in the clip that a copy was made from.
pub fn source(clock: &[(f64, f64)], lasts: f64, t: f64) -> f64 {
    if clock.is_empty() { return t; }
    let (a, b, u) = between(clock, t);
    let s = a + (b - a) * u;
    if lasts > 0.0 && !(-1e-9..=lasts + 1e-9).contains(&s) { s.rem_euclid(lasts) } else { s }
}

fn rows<T: serde::de::DeserializeOwned>(v: &Value) -> Vec<T> { serde_json::from_value(v.clone()).unwrap_or_default() }

/// Measure every firm hold: where each firm stretch starts and ends, at its keys and half way
/// between them. `felt` is what came on after the holds were solved.
pub fn measure(asset: &Asset, clip: &Clip, skin: Option<&Arc<Skin>>, felt: &[Felt]) -> Vec<Miss> {
    let rest: Vec<V3> = asset.bones.iter().map(|b| b.rest).collect();
    let parents: Vec<Option<usize>> = asset.bones.iter().map(|b| b.parent).collect();
    let mut posed: std::collections::HashMap<u64, Vec<World>> = Default::default();
    let mut out = vec![];
    for (hold, h) in j::arr(&clip.report, "holds").iter().enumerate() {
        let own = &h[SKIN];
        if own.is_null() || j::arr(h, "firmKeys").is_empty() { continue; }
        let length = own["length"].as_f64().unwrap_or(1.0);
        let mut miss = Miss { hold, by: 0.0, time: 0.0, length, solved: h["maxError"].as_f64().unwrap_or(0.0), shape: None, dent: (0.0, 0.0), copy: !own["clock"].is_null(), lost: None, fixed_anchor: None };
        let clock: Vec<(f64, f64)> = rows(&own["clock"]);
        let lasts = own["lasts"].as_f64().unwrap_or(0.0);
        let path: Vec<(f64, [(usize, f64); 3])> = rows(&own["path"]);
        let aim: Vec<(f64, V3)> = rows(&own["aim"]);
        let (Some(end), Some(grip)) = (h["by"].as_str().and_then(|b| asset.bone_index.get(b).copied()), j::v3(&own["grip"])) else { miss.lost = Some("its bone has no partner on the other side".into()); out.push(miss); continue };
        let to = own["to"].as_str().map(|b| asset.bone_index.get(b).copied());
        if path.is_empty() && (aim.is_empty() || to == Some(None)) { miss.lost = Some("what it holds has no partner on the other side".into()); out.push(miss); continue; }
        // The skin that it is on, and where. In a mirror image that is the nearest skin to the place opposite.
        let on = if path.is_empty() { None } else {
            let name = h["holds"].as_str().and_then(|s| s.strip_prefix("skin")).unwrap_or("").trim_start_matches(':');
            let mirror = own["mirror"] == true;
            let found = skin.and_then(|s| Patch::new(s, name, &[], &parents, own["gap"].as_f64().unwrap_or(0.0)).ok()).and_then(|patch| {
                let spot = |c: &[(usize, f64); 3]| -> Option<Spot> {
                    let s = patch.named(*c);
                    if !mirror { return Some(s); }
                    let there = [-s.place[0], s.place[1], s.place[2]];
                    Some(patch.nearest(there)).filter(|n| len(sub(n.place, there)) < 0.5 * OFF * length)
                };
                let way: Option<Vec<(f64, Spot)>> = path.iter().map(|p| Some((p.0, spot(&p.1)?))).collect();
                Some((spot(&rows::<(usize, f64)>(&own["from"]).try_into().ok()?)?, way?, patch))
            });
            if found.is_none() { miss.lost = Some("its two sides are not a mirror image there".into()); out.push(miss); continue; }
            found
        };
        // Its own dent is what it does to the skin, and not something that takes the skin away from it.
        let name = own["own"].as_str().unwrap_or("");
        let ours: Vec<usize> = on.as_ref().map_or(vec![], |(from, _, _)| felt.iter().filter(|f| presses(f, name, from.place)).map(|f| f.shape).collect());
        let mut times = vec![];
        for s in rows::<[f64; 2]>(&own["spans"]) {
            times.extend(s);
            let within = |t: &f64| *t > s[0] + 1e-9 && *t < s[1] - 1e-9;
            times.extend(clip.times.iter().map(|t| *t as f64).filter(within));
            times.extend(clip.times.windows(2).map(|w| 0.5 * (w[0] as f64 + w[1] as f64)).filter(within));
        }
        // Only fixed material holds with a measured firm interval. The resolved way already
        // handles copy/mirror correspondence; never pin a moving path or a lost source.
        if !times.is_empty() {
            if let Some((_, way, _)) = &on {
                if way.len() == 1 {
                    let ids = way[0].1.corners.map(|c| c.0);
                    if ids.iter().all(|&v| v < asset.vertex_count()) && ids[0] != ids[1] && ids[0] != ids[2] && ids[1] != ids[2] {
                        miss.fixed_anchor = Some(ids);
                    }
                }
            }
        }
        for t in times {
            let world = posed.entry(t.to_bits()).or_insert_with(|| bones(asset, clip, t));
            let hand = point(&world[end], grip);
            let s = source(&clock, lasts, t);
            let goal = |bones: Vec<World>, all: bool| -> V3 {
                let Some((from, way, patch)) = &on else {
                    let (a, b, u) = between(&aim, s);
                    let p = lerp3(*a, *b, u);
                    return to.flatten().map_or(p, |b| point(&bones[b], p));
                };
                let shapes = clip.shape_weights(t, asset.shapes.len() + clip.dents.len());
                let more = shapes.iter().enumerate().filter(|(k, w)| **w != 0.0 && (all || !ours.contains(k))).map(|(k, w)| (&clip.shape(asset, k).moves[..], *w)).collect();
                let at = Posed { bones, rest: &rest, shapes: vec![], more };
                let (a, b, u) = between(way, s);
                let p = patch.posed(a, from, &at).0;
                if u == 0.0 { p } else { lerp3(p, patch.posed(b, from, &at).0, u) }
            };
            let meant = goal(world.clone(), false);
            let by = len(sub(hand, meant));
            if by > miss.by { (miss.by, miss.time) = (by, t); }
            if !ours.is_empty() { let d = len(sub(goal(world.clone(), true), meant)); if d > miss.dent.0 { miss.dent = (d, t); } }
        }
        // What to name, if it is the skin that went.
        if let Some((_, way, _)) = &on {
            for f in felt.iter().filter(|f| !ours.contains(&f.shape)) {
                for (i, t) in clip.times.iter().map(|t| *t as f64).enumerate().filter(|(_, t)| rows::<[f64; 2]>(&own["spans"]).iter().any(|s| *t >= s[0] - 1e-6 && *t <= s[1] + 1e-6)) {
                    let shape = clip.shape(asset, f.shape);
                    let spot = between(way, source(&clock, lasts, t)).0;
                    let by = f.on[i].abs() as f64 * len(spot.corners.iter().fold([0.0; 3], |d, (v, w)| add(d, scale(shape.moves[*v].map(|x| x as f64), *w))));
                    if by > miss.shape.as_ref().map_or(1e-9, |s| s.0) { miss.shape = Some((by, t, shape.name.clone())); }
                }
            }
        }
        out.push(miss);
    }
    out
}

/// Put what was measured in the report.
pub fn tell(clip: &mut Clip, all: &[Miss]) {
    // This is the final solve (including any second skin-follow pass). Do not inherit stale pins.
    clip.skin_anchor_triangles = all.iter().filter(|m| m.lost.is_none()).filter_map(|m| m.fixed_anchor).collect();
    clip.skin_anchor_triangles.sort_unstable();
    clip.skin_anchor_triangles.dedup();
    let Some(rows) = clip.report["holds"].as_array_mut() else { return };
    for m in all {
        let h = &mut rows[m.hold];
        if let Some(why) = &m.lost {
            let h = h.as_object_mut().unwrap();
            for k in ["maxError", "maxErrorOfLength", "worstAt", "code", "reason"] { h.shift_remove(k); }
            h.insert("reached".into(), Value::Null);
            h.insert("unmeasured".into(), json!(why));
            continue;
        }
        let was = h["reached"] == true;
        let reached = m.by <= OFF * m.length;
        h["maxError"] = json!(round_dp(m.by, 6));
        h["maxErrorOfLength"] = json!(round_dp(m.by / m.length, 5));
        h["worstAt"] = json!(round_dp(m.time, 4));
        h["reached"] = json!(reached);
        if m.dent.0 > 0.1 * OFF * m.length { h["pressesIn"] = json!({"by": round_dp(m.dent.0, 5), "time": round_dp(m.dent.1, 4)}); }
        if reached { let h = h.as_object_mut().unwrap(); h.shift_remove("code"); h.shift_remove("reason"); }
        else if was {
            if let Some((by, t, shape)) = m.shape.as_ref().filter(|s| s.0 > 0.25 * m.by) {
                h["skinFollows"] = json!({"by": round_dp(*by, 5), "time": round_dp(*t, 4), "shape": shape});
                h["code"] = json!("motion.holdSkinFollows");
                h["reason"] = json!(if m.copy { format!("shape {shape} moves the skin under the grip at another moment than in the clip that this copies, because skin gives way in seconds and the copy has other times; give the hold a clip of its own, or keep nearer to the speed of the source") } else { format!("shape {shape} still moves the skin under the grip after the hold is solved twice, because the hold changes what moves it; hold a place it leaves alone") });
            } else {
                h["code"] = json!("motion.holdOutOfReach");
                h["reason"] = json!("a glide or a link that comes after the hold moves it off; hold something that they leave alone");
            }
        }
    }
    for h in rows { if let Some(h) = h.as_object_mut() { h.shift_remove(SKIN); } }
}
