use gb_core::math::*;
use serde_json::Value;

#[derive(Clone, Debug)]
pub enum Channel { Rotation(Vec<[f32; 4]>), Translation(Vec<[f32; 3]>), Scale(Vec<[f32; 3]>) }

#[derive(Clone, Debug)]
pub struct Track { pub bone: usize, pub channel: Channel }

/// Where a glide is at one key.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Went {
    /// How far it has gone, along and across.
    pub at: [f32; 2],
    /// From where the end of its limb is to where it is meant to be, in the scene: how far,
    /// and the turn. Not just a length, so that a later change that brings it back within
    /// reach also brings it back to its own place.
    pub off: [f32; 3], pub turn: [f32; 4],
}
impl Went {
    pub fn to(at: [f32; 2]) -> Went { Went { at, off: [0.0; 3], turn: [0.0, 0.0, 0.0, 1.0] } }
    fn mix(&self, b: &Went, s: f64) -> Went {
        let l = |a: f32, b: f32| a + (b - a) * s as f32;
        Went { at: [0, 1].map(|k| l(self.at[k], b.at[k])), off: [0, 1, 2].map(|k| l(self.off[k], b.off[k])),
            turn: quat_slerp(self.turn.map(|x| x as f64), b.turn.map(|x| x as f64), s).map(|x| x as f32) }
    }
    /// Where the end that is at this place and turn is meant to be.
    pub fn meant(&self, (turn, at): (Quat, V3)) -> (Quat, V3) { (quat_normalize(quat_mul(self.turn.map(|x| x as f64), turn)), add(at, self.off.map(|x| x as f64))) }
    pub fn set(&mut self, (turn, off): (Quat, V3)) { self.off = off.map(|x| x as f32); self.turn = turn.map(|x| x as f32); }
    pub fn missed(&self) -> f64 { len(self.off.map(|x| x as f64)) }
}

/// A baked clip: shared key times, per-bone tracks, and its report.
#[derive(Clone, Debug)]
pub struct Clip { pub name: String, pub duration: f64, pub times: Vec<f32>, pub tracks: Vec<Track>, pub report: Value,
    /// How far each of the asset's shapes is on, by its index, at each key.
    pub shapes: Vec<(usize, Vec<f32>)>,
    /// Where each of the asset's glides is, at each key.
    /// Empty in a clip that was made without them.
    pub glides: Vec<Vec<Went>>,
    /// The clip before `motion.corrections` moved the root of a limb, but with their turns of
    /// the limb itself. It says where the limb's end is meant to be.
    pub before: Option<Box<Clip>>,
    /// Shapes that the clip itself brings: how its soft skin is pressed. They count on from
    /// the asset's own until `adopt` gives them to it.
    pub dents: Vec<std::sync::Arc<gb_rig::asset::Shape>>,
    /// For each area of soft skin, by its name, what pressed it: the region, the place at rest and how deep.
    pub pressed: Vec<(String, Vec<(String, V3, f64)>)>,
    /// Exact dense triangles of resolved, measured fixed skin holds. Internal LOD preservation only.
    pub skin_anchor_triangles: Vec<[usize; 3]>,
    /// Authored settle compression per pad id and baked key. Internal
    /// preferred pressure; actual floor contact still determines final weights.
    pub settle_pressure: Vec<(String, Vec<f32>)> }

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
    pub fn glided(&self, t: f64) -> Vec<Went> {
        let (i, j, s) = self.between(t);
        self.glides.iter().map(|g| g[i].mix(&g[j], s)).collect()
    }

    /// The keys on either side of time t, and how far it is from one to the other.
    pub(crate) fn between(&self, t: f64) -> (usize, usize, f64) {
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
        let i=self.times.partition_point(|x|*x as f64<=t).saturating_sub(1).min(n.saturating_sub(2));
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
