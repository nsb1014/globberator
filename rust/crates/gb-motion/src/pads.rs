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

/// A place on one pad or more, how far each of their shapes moves it, and the
/// pads that it presses on.
struct Spot { point: Point, by: Vec<(usize, V3)>, vertex: usize, asks: Vec<usize> }

pub struct Pads<'a> {
    asset: &'a Asset,
    /// Each pad's name and its shapes.
    pads: Vec<(String, std::ops::Range<usize>)>,
    pad_ids:Vec<String>,
    /// The first pad's first shape. Spots count from it.
    first: usize,
    spots: Vec<Spot>,
}

/// Passes over a pad's skin. Shapes beside each other share it, so one pass is
/// not the last word.
const PASSES: usize = 12;
/// Skin less than this much a part of the pad is lifted along with it, but
/// never makes it flatten further.
const ASKS: f64 = 0.5;

impl<'a> Pads<'a> {
    pub fn new(asset: &'a Asset) -> Self {
        let pads = gb_rig::pads::shapes(asset);
        let first = pads.first().map_or(0, |p| p.1.start);
        let spots = (0..asset.vertex_count()).filter_map(|v| {
            let by: Vec<(usize, V3)> = pads.iter().flat_map(|p| p.1.clone()).map(|s| (s - first, asset.shapes[s].moves[v].map(|x| x as f64))).filter(|m| m.1 != [0.0; 3]).collect();
            (!by.is_empty()).then(|| Spot { point: Point::of(asset, v, 0.0), vertex: v,
                asks: (0..pads.len()).filter(|&k| pads[k].0.share(asset, v) > ASKS && by.iter().any(|(s, _)| pads[k].1.contains(&(s + first)))).collect(), by })
        }).collect();
        let pad_ids=pads.iter().map(|(pad,_)|pad.id.clone()).collect();
        Pads { asset, first, spots, pad_ids, pads: pads.into_iter().map(|(pad, shapes)| (pad.name.clone(), shapes)).collect() }
    }

    pub fn apply(&self, clip: &mut Clip) {
        let rest: Vec<V3> = self.asset.bones.iter().map(|b| b.rest).collect();
        let heights = crate::loose::journey(clip, clip.report["loop"].as_bool() != Some(false) && clip.report["authoredRootMotion"] != true);
        let grounded = |t: f64| json::on_ground(&clip.report, t);
        // All pads at once, so that skin they share is lifted only as far as it needs.
        let shapes = self.pads.iter().map(|p| p.1.len()).sum();
        let mut on = vec![vec![0f32; clip.times.len()]; shapes];
        // For each pad, the most a shape is on, how far skin stays under and how
        // many keys touch.
        let mut seen = vec![((0.0, 0.0), (0.0, 0.0), 0); self.pads.len()];
        for (i, &t) in clip.times.iter().enumerate() {
            if !grounded(t as f64) { continue; }
            let (wm, wp) = pose_at(self.asset, Some(clip), t as f64);
            // How high each place is, and how far each shape would raise it.
            let turn = |v: V3, p: &Point| p.on.iter().map(|&(b, w)| w * (wm[b][1] * v[0] + wm[b][4] * v[1] + wm[b][7] * v[2])).sum::<f64>();
            let mut low: Vec<(f64, Vec<(usize, f64)>, &Spot)> = self.spots.iter().filter_map(|s| {
                let shift = clip.shapes.iter().filter(|(_, w)| w[i] != 0.0).fold([0.0; 3], |d, (k, w)| add(d, scale(clip.shape(self.asset, *k).moves[s.vertex].map(|x| x as f64), w[i] as f64)));
                let y = posed_point(&Point { rest: add(s.point.rest, shift), ..s.point.clone() }, &wm, &wp, &rest).0[1] + heights[i].1[1];
                let by: Vec<(usize, f64)> = s.by.iter().map(|(k, d)| (*k, turn(*d, &s.point))).collect();
                // On a tilted body, skin that moves out can also move down.
                (y + by.iter().map(|x| x.1.min(0.0)).sum::<f64>() < 0.0).then_some((y, by, s))
            }).collect();
            if low.is_empty() { continue; }
            low.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut u = vec![0.0; shapes];
            // Settle computed the carrier position using a uniform
            // requested pad compression. Starting instead from zero can
            // over-lift overlapping bases and leave one end floating.
            // Start from that preference, bounded by the *actual* depth
            // required under this final pose, never pressing an airborne pad.
            // The same non-penetration iterations then correct residuals.
            if !clip.settle_pressure.is_empty(){
                for (pad,(_,range)) in self.pads.iter().enumerate(){
                    let Some((_,w))=clip.settle_pressure.iter().find(|(id,_)| id==&self.pad_ids[pad]) else{continue;};
                    let press=w.get(i).copied().unwrap_or(0.) as f64;
                    if press<=0.{continue;}
                    let mine=range.start-self.first..range.end-self.first;
                    let needed=low.iter().filter(|p|p.2.asks.contains(&pad)).filter_map(|(y,by,_)|{
                        let lift=by.iter().filter(|(k,_)|mine.contains(k)).map(|(_,v)|v).sum::<f64>();
                        let short=-(y+by.iter().map(|(k,r)|u[*k]*r).sum::<f64>());
                        (lift>1e-12&&short>0.).then_some(short/lift)
                    }).fold(0.,f64::max);
                    for k in mine{u[k]=press.min(needed).clamp(0.,1.);}
                }
            }
            for _ in 0..PASSES {
                let mut moved = false;
                for (y, by, _) in low.iter().filter(|p| !p.2.asks.is_empty()) {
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
            for (pad, ((_, shapes), (most, under, touching))) in self.pads.iter().zip(&mut seen).enumerate() {
                let mine = shapes.start - self.first..shapes.end - self.first;
                *touching += usize::from(low.iter().any(|p| p.0 < 0.0 && p.2.asks.contains(&pad)));
                let left = low.iter().filter(|(_, by, _)| by.iter().any(|(k, _)| mine.contains(k))).map(|(y, by, _)| -(y + by.iter().map(|(k, r)| u[*k] * r).sum::<f64>())).fold(0.0, f64::max);
                if left > under.0 { *under = (left, t as f64); }
                for k in mine { if u[k] > most.0 { *most = (u[k], t as f64); } }
            }
            for (k, x) in u.iter().enumerate() { on[k][i] = *x as f32; }
        }
        let mut report = Map::new();
        for ((name, _), (most, under, touching)) in self.pads.iter().zip(&seen) {
            let mut row = json!({"pressed": round_dp(most.0, 3), "time": round_dp(most.1, 4), "touches": round_dp(*touching as f64 / clip.times.len() as f64, 3)});
            if under.0 > 1e-4 { row["stillUnder"] = json!({"by": round_dp(under.0, 5), "time": round_dp(under.1, 4)}); }
            report.insert(name.clone(), row);
        }
        clip.shapes.extend(on.into_iter().enumerate().filter(|(_, w)| w.iter().any(|x| *x > 0.0)).map(|(k, w)| (k + self.first, w)));
        clip.report["pads"] = Value::Object(report);
    }
}
