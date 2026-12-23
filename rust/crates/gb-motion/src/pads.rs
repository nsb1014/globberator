//! Flattens the recipe's pads where a finished clip presses them into the ground.
//!
//! Every key is worked out on its own: each shape along the pad comes on just
//! enough to lift the skin there out of the ground.
use crate::clip::Clip;
use crate::contact::Point;
use crate::skinning::{pose_at, posed_point};
use gb_core::{json, math::*};
use gb_rig::Asset;
use serde_json::{json, Map, Value};

/// A place on a pad, and how far each of the pad's shapes moves it.
struct Spot { point: Point, by: Vec<(usize, V3)>, vertex: usize, asks: bool }

pub struct Pads<'a> { asset: &'a Asset, pads: Vec<(String, std::ops::Range<usize>, Vec<Spot>)> }

/// Passes over a pad's skin. Shapes beside each other share it, so one pass is
/// not the last word.
const PASSES: usize = 12;
/// Skin less than this much a part of the pad is lifted along with it, but
/// never makes it flatten further.
const ASKS: f64 = 0.5;

impl<'a> Pads<'a> {
    pub fn new(asset: &'a Asset) -> Self {
        let pads = gb_rig::pads::shapes(asset).into_iter().map(|(pad, shapes)| {
            let spots = (0..asset.vertex_count()).filter_map(|v| {
                let by: Vec<(usize, V3)> = shapes.clone().enumerate().map(|(k, s)| (k, asset.shapes[s].moves[v].map(|x| x as f64))).filter(|m| m.1 != [0.0; 3]).collect();
                (!by.is_empty()).then(|| Spot { point: Point::of(asset, v, 0.0), by, vertex: v, asks: pad.share(asset, v) > ASKS })
            }).collect();
            (pad.name.clone(), shapes, spots)
        }).collect();
        Pads { asset, pads }
    }

    pub fn apply(&self, clip: &mut Clip) {
        let rest: Vec<V3> = self.asset.bones.iter().map(|b| b.rest).collect();
        let heights = crate::loose::journey(clip, clip.report["loop"].as_bool() != Some(false));
        let grounded = |t: f64| json::on_ground(&clip.report, t);
        let mut report = Map::new();
        let mut add_shapes = vec![];
        for (name, shapes, spots) in &self.pads {
            let mut on = vec![vec![0f32; clip.times.len()]; shapes.len()];
            let (mut most, mut under, mut touching) = ((0.0, 0.0), (0.0, 0.0), 0);
            for (i, &t) in clip.times.iter().enumerate() {
                if !grounded(t as f64) { continue; }
                let (wm, wp) = pose_at(self.asset, Some(clip), t as f64);
                // How high each place is, and how far each shape would raise it.
                let turn = |v: V3, p: &Point| p.on.iter().map(|&(b, w)| w * (wm[b][1] * v[0] + wm[b][4] * v[1] + wm[b][7] * v[2])).sum::<f64>();
                let mut low: Vec<(f64, Vec<(usize, f64)>, bool)> = spots.iter().filter_map(|s| {
                    let shift = clip.shapes.iter().filter(|(_, w)| w[i] != 0.0).fold([0.0; 3], |d, (k, w)| add(d, scale(self.asset.shapes[*k].moves[s.vertex].map(|x| x as f64), w[i] as f64)));
                    let y = posed_point(&Point { rest: add(s.point.rest, shift), ..s.point.clone() }, &wm, &wp, &rest).0[1] + heights[i].1[1];
                    let by: Vec<(usize, f64)> = s.by.iter().map(|(k, d)| (*k, turn(*d, &s.point))).collect();
                    // On a tilted body, skin that moves out can also move down.
                    (y + by.iter().map(|x| x.1.min(0.0)).sum::<f64>() < 0.0).then_some((y, by, s.asks))
                }).collect();
                if low.is_empty() { continue; }
                touching += usize::from(low.iter().any(|p| p.0 < 0.0 && p.2));
                low.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut u = vec![0.0; shapes.len()];
                for _ in 0..PASSES {
                    let mut moved = false;
                    for (y, by, _) in low.iter().filter(|p| p.2) {
                        let short = -(y + by.iter().map(|(k, r)| u[*k] * r).sum::<f64>());
                        if short <= 1e-7 { continue; }
                        // The least change that lifts it, by the shapes with room left.
                        let room: Vec<_> = by.iter().filter(|(k, r)| *r > 0.0 && u[*k] < 1.0).collect();
                        let sum: f64 = room.iter().map(|(_, r)| r * r).sum();
                        if sum < 1e-18 { continue; }
                        for (k, r) in room { u[*k] = f64::min(1.0, u[*k] + short * r / sum); }
                        moved = true;
                    }
                    if !moved { break; }
                }
                let left = low.iter().map(|(y, by, _)| -(y + by.iter().map(|(k, r)| u[*k] * r).sum::<f64>())).fold(0.0, f64::max);
                if left > under.0 { under = (left, t as f64); }
                for (k, x) in u.iter().enumerate() {
                    on[k][i] = *x as f32;
                    if *x > most.0 { most = (*x, t as f64); }
                }
            }
            let mut row = json!({"pressed": round_dp(most.0, 3), "time": round_dp(most.1, 4), "touches": round_dp(touching as f64 / clip.times.len() as f64, 3)});
            if under.0 > 1e-4 { row["stillUnder"] = json!({"by": round_dp(under.0, 5), "time": round_dp(under.1, 4)}); }
            report.insert(name.clone(), row);
            add_shapes.extend(shapes.clone().zip(on).filter(|(_, w)| w.iter().any(|x| *x > 0.0)));
        }
        clip.shapes.extend(add_shapes);
        clip.report["pads"] = Value::Object(report);
    }
}
