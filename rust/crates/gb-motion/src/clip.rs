use gb_core::math::*;
use serde_json::Value;

#[derive(Clone, Debug)]
pub enum Channel { Rotation(Vec<[f32; 4]>), Translation(Vec<[f32; 3]>), Scale(Vec<[f32; 3]>) }

#[derive(Clone, Debug)]
pub struct Track { pub bone: usize, pub channel: Channel }

/// A baked clip: shared key times, per-bone tracks, and its report.
#[derive(Clone, Debug)]
pub struct Clip { pub name: String, pub duration: f64, pub times: Vec<f32>, pub tracks: Vec<Track>, pub report: Value,
    /// How far each of the asset's shapes is on, by its index, at each key.
    pub shapes: Vec<(usize, Vec<f32>)>,
    /// How far each of the asset's glides has gone, along and across, and how far that pulled
    /// the end of its limb off its place, at each key.
    /// Empty in a clip that was made without them.
    pub glides: Vec<Vec<[f32; 3]>>,
    /// The clip before `motion.corrections` moved the root of a limb, but with their turns of
    /// the limb itself. It says where the limb's end is meant to be.
    pub before: Option<Box<Clip>>,
    /// Shapes that the clip itself brings: how its soft skin is pressed. They count on from
    /// the asset's own until `adopt` gives them to it.
    pub dents: Vec<std::sync::Arc<gb_rig::asset::Shape>> }

impl Clip {
    /// How far each of `count` shapes is on at time t.
    pub fn shape_weights(&self, t: f64, count: usize) -> Vec<f64> {
        let mut out = vec![0.0; count];
        let (i, j, s) = self.between(t);
        for (k, w) in self.shapes.iter().filter(|s| s.0 < count) { out[*k] = w[i] as f64 + (w[j] - w[i]) as f64 * s; }
        out
    }

    /// A shape by its index in `shapes`, be it the asset's or the clip's own.
    pub fn shape<'a>(&'a self, asset: &'a gb_rig::Asset, k: usize) -> &'a gb_rig::asset::Shape { asset.shapes.get(k).unwrap_or_else(|| &self.dents[k - asset.shapes.len()]) }

    /// How far each glide has gone at time t.
    pub fn glided(&self, t: f64) -> Vec<[f32; 3]> {
        let (i, j, s) = self.between(t);
        self.glides.iter().map(|g| [0, 1, 2].map(|k| g[i][k] + (g[j][k] - g[i][k]) * s as f32)).collect()
    }

    /// The keys on either side of time t, and how far it is from one to the other.
    fn between(&self, t: f64) -> (usize, usize, f64) {
        let last = self.times.len() - 1;
        let i = self.times.partition_point(|&k| k as f64 <= t).clamp(1, last.max(1)) - 1;
        let j = (i + 1).min(last);
        let (a, b) = (self.times[i] as f64, self.times[j] as f64);
        (i, j, if b > a { clamp((t - a) / (b - a), 0.0, 1.0) } else { 0.0 })
    }

    /// Linear sample of every track at time t (clamped), slerp for rotations.
    pub fn sample(&self, t: f64, q: &mut [Quat], p: &mut [V3], sc: &mut [V3]) {
        let n = self.times.len();
        let t = clamp(t, 0.0, self.times[n - 1] as f64);
        let mut i = 0;
        while i + 1 < n - 1 && self.times[i + 1] as f64 <= t { i += 1; }
        let (a, b) = (self.times[i] as f64, self.times[(i + 1).min(n - 1)] as f64);
        let s = if b > a { (t - a) / (b - a) } else { 0.0 };
        let j = (i + 1).min(n - 1);
        for tr in &self.tracks {
            match &tr.channel {
                Channel::Rotation(v) => {
                    let qa = v[i].map(|x| x as f64);
                    let qb = v[j].map(|x| x as f64);
                    q[tr.bone] = quat_slerp(qa, qb, s);
                }
                Channel::Translation(v) => {
                    let pa = v[i].map(|x| x as f64);
                    let pb = v[j].map(|x| x as f64);
                    p[tr.bone] = lerp3(pa, pb, s);
                }
                Channel::Scale(v) => {
                    let pa = v[i].map(|x| x as f64);
                    let pb = v[j].map(|x| x as f64);
                    sc[tr.bone] = lerp3(pa, pb, s);
                }
            }
        }
    }
}
