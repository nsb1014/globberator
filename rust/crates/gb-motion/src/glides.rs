//! Puts the root of each gliding limb at its place on the body as the body is posed.
//! See `gb_rig::glide` for how a recipe says which they are and where the patch comes from.
use crate::anim::m3::M3;
use crate::clip::{Channel, Clip, Track};
use gb_core::math::*;
use gb_rig::Asset;
use serde_json::json;

/// How far on one shape is, by its index.
pub type On = [(usize, f64)];

#[derive(Clone, Debug)]
pub struct Way {
    glide: gb_rig::glide::Glide,
    /// The bone that glides, and the limb it carries.
    pub carrier: usize, pub bone: usize,
    /// Whether the limb's end stays where the clip has it. None for legs only.
    pub stay: Option<bool>,
    /// The places from each of the bones that hold them.
    holds: Vec<Vec<(usize, V3, f64)>>,
    axes: M3, arm: V3,
}

#[derive(Clone, Debug, Default)]
pub struct Glides { pub ways: Vec<Way>, parents: Vec<Option<usize>>, rest: Vec<V3> }

/// A bone's axes with scale, its turn and its place.
type World = (M3, Quat, V3);

impl Way {
    /// How far it may go, along and across.
    pub fn range(&self) -> [[f64; 2]; 2] { self.glide.range }
    pub fn fixed(&self) -> bool { self.glide.range.iter().all(|r| r[1] <= r[0]) }
}

impl Glides {
    pub fn new(asset: &Asset) -> Glides {
        let rest: Vec<V3> = asset.bones.iter().map(|b| b.rest).collect();
        let ways = asset.layout.glides.iter().map(|g| {
            let places: Vec<V3> = g.places.iter().map(|p| add(*p, [0.0, asset.ground, 0.0])).collect();
            let f = g.frame(&places, 0.0, 0.0).expect("the layout checked the patch");
            let (carrier, bone) = (asset.bone_index[&g.carrier], asset.bone_index[&g.bone]);
            let axes = M3::from_cols(f.axes[0], f.axes[1], f.axes[2]);
            let holds = g.holds.iter().zip(&places).map(|(h, p)| h.iter().map(|(n, w)| { let b = asset.bone_index[n]; (b, sub(*p, rest[b]), *w) }).collect()).collect();
            Way { glide: g.clone(), carrier, bone, stay: g.stay, holds, axes, arm: axes.t().mv(sub(rest[carrier], f.at)) }
        }).collect();
        Glides { ways, parents: asset.bones.iter().map(|b| b.parent).collect(), rest }
    }

    pub fn is_empty(&self) -> bool { self.ways.is_empty() }
    /// Whether a glide places this bone.
    pub fn moves(&self, bone: usize) -> bool { self.ways.iter().any(|w| w.carrier == bone) }
    /// How far the limb that starts at this bone may go, along and across.
    pub fn of(&self, bone: usize) -> Option<(usize, [[f64; 2]; 2])> { self.ways.iter().position(|w| w.bone == bone).map(|i| (i, self.ways[i].glide.range)) }

    fn world(&self, q: &[Quat], t: &[V3], s: &[V3]) -> Vec<World> {
        let mut out: Vec<World> = Vec::with_capacity(q.len());
        for b in 0..q.len() {
            let own = M3::from_quat(q[b]).mul(&M3::diag(s[b][0], s[b][1], s[b][2]));
            out.push(match self.parents[b] { None => (own, q[b], t[b]), Some(p) => { let (m, r, o) = &out[p]; (m.mul(&own), quat_normalize(quat_mul(*r, q[b])), add(m.mv(t[b]), *o)) } });
        }
        out
    }

    /// The turn and place in its parent that put way `k` at (along, across) on the body
    /// in this pose. None where the body is squeezed flat there.
    pub fn place(&self, k: usize, at: [f64; 2], q: &[Quat], t: &[V3], s: &[V3], on: &On) -> Option<(Quat, V3)> {
        let way = &self.ways[k];
        let world = self.world(q, t, s);
        let (turn, to) = self.stand(k, at, &|b, v| add(world[b].0.mv(v), world[b].2), on)?;
        let (m, r, o) = &world[self.parents[way.carrier]?];
        (m.det().abs() > 1e-12).then(|| (quat_normalize(quat_mul(quat_conj(*r), turn.to_quat())), m.inv().mv(sub(to, *o))))
    }

    /// The turn and place in the scene, where `go` says where a bone takes a place that is
    /// so far from its head at rest.
    fn stand(&self, k: usize, at: [f64; 2], go: &dyn Fn(usize, V3) -> V3, on: &On) -> Option<(M3, V3)> {
        let way = &self.ways[k];
        let shapes: Vec<(&Vec<V3>, f64)> = on.iter().filter(|x| x.1 != 0.0).filter_map(|(i, w)| Some((way.glide.shapes.get(*i)?, *w))).collect();
        let places: Vec<V3> = way.holds.iter().enumerate().map(|(i, h)| {
            let moved = shapes.iter().fold([0.0; 3], |m, (s, w)| add(m, scale(s[i], *w)));
            h.iter().fold([0.0; 3], |p, (b, off, w)| add(p, scale(go(*b, add(*off, moved)), *w)))
        }).collect();
        let [u, v] = [0, 1].map(|k| clamp(at[k], way.glide.range[k][0], way.glide.range[k][1]));
        let f = way.glide.frame(&places, u, v)?;
        let axes = M3::from_cols(f.axes[0], f.axes[1], f.axes[2]);
        Some((axes.mul(&way.axes.t()), add(f.at, axes.mv(way.arm))))
    }

    /// How the root goes with a little more along and a little more across: how it moves,
    /// and the axis it turns about, as long as the turn. `wm` and `wp` are the bones as posed.
    pub fn moves_with(&self, k: usize, at: [f64; 2], wm: &[[f64; 9]], wp: &[V3]) -> [(V3, V3); 2] {
        let go = |b: usize, v: V3| add(wp[b], [0, 1, 2].map(|r| wm[b][r] * v[0] + wm[b][3 + r] * v[1] + wm[b][6 + r] * v[2]));
        [0, 1].map(|c| {
            let [lo, hi] = self.ways[k].glide.range[c];
            let h = 1e-3 * (hi - lo);
            let x = clamp(at[c], lo + h, (hi - h).max(lo + h));
            let to = |d: f64| { let mut p = at; p[c] = x + d; self.stand(k, p, &go, &[]) };
            let (Some(a), Some(b), true) = (to(-h), to(h), h > 0.0) else { return ([0.0; 3], [0.0; 3]) };
            let q = b.0.mul(&a.0.t()).to_quat();
            (scale(sub(b.1, a.1), 0.5 / h), scale([q[0], q[1], q[2]], q[3].signum() / h))
        })
    }

    /// Put every root in its place on every key. `put` moves it there, so that it can keep
    /// the end of the limb where it was.
    pub fn apply(&self, amounts: &[Vec<[f32; 2]>], quats: &mut [Vec<Quat>], trans: &mut [Vec<V3>], scales: &[Vec<V3>], shapes: &[(usize, Vec<f32>)], mut put: impl FnMut(usize, usize, &mut Vec<Quat>, &mut Vec<V3>, (Quat, V3))) -> Vec<(usize, usize)> {
        let mut flat = vec![];
        for (k, way) in self.ways.iter().enumerate() {
            let mut last = (QID, self.parents[way.carrier].map_or(self.rest[way.carrier], |p| sub(self.rest[way.carrier], self.rest[p])));
            for f in 0..quats.len() {
                let on: Vec<(usize, f64)> = shapes.iter().map(|(s, w)| (*s, w[f] as f64)).collect();
                let here = self.place(k, amounts[k][f].map(f64::from), &quats[f], &trans[f], &scales[f], &on);
                match here { Some(x) => last = x, None => flat.push((k, f)) }
                put(k, f, &mut quats[f], &mut trans[f], last);
            }
        }
        flat
    }

    /// Put the roots back in place in a finished clip, for whatever has moved the body
    /// since, and report how far each went. A clip that was made without them is left alone.
    pub fn finish(&self, asset: &Asset, clip: &mut Clip) {
        if self.is_empty() || clip.glides.len() != self.ways.len() || clip.times.is_empty() { return; }
        let arms: Vec<V3> = (0..self.rest.len()).map(|b| self.parents[b].map_or(self.rest[b], |p| sub(self.rest[b], self.rest[p]))).collect();
        let n = clip.times.len();
        let (mut quats, mut trans, mut scales) = (vec![vec![QID; arms.len()]; n], vec![arms.clone(); n], vec![vec![[1.0; 3]; arms.len()]; n]);
        for (i, t) in clip.times.iter().enumerate() { clip.sample(*t as f64, &mut quats[i], &mut trans[i], &mut scales[i]); }
        let flat = self.apply(&clip.glides, &mut quats, &mut trans, &scales, &clip.shapes, |k, _, q, t, to| (q[self.ways[k].carrier], t[self.ways[k].carrier]) = to);
        clip.tracks.retain(|t| !self.moves(t.bone) || matches!(t.channel, Channel::Scale(_)));
        if clip.report["glides"].is_null() { clip.report["glides"] = json!({}); }
        for (k, way) in self.ways.iter().enumerate() {
            let b = way.carrier;
            let mut was = QID;
            let turns: Vec<[f32; 4]> = quats.iter().map(|q| { let q = if (0..4).map(|k| q[b][k] * was[k]).sum::<f64>() < 0.0 { q[b].map(|x| -x) } else { q[b] }; was = q; q.map(|x| x as f32) }).collect();
            if turns.iter().any(|q| q[3].abs() < 0.9999999) { clip.tracks.push(Track { bone: b, channel: Channel::Rotation(turns) }); }
            if trans.iter().any(|t| len(sub(t[b], arms[b])) > 1e-7) { clip.tracks.push(Track { bone: b, channel: Channel::Translation(trans.iter().map(|t| t[b].map(|x| x as f32)).collect()) }); }
            let row = &mut clip.report["glides"][&asset.bones[way.bone].name];
            for (c, name) in ["along", "across"].iter().enumerate() {
                let [lo, hi] = way.glide.range[c];
                if hi > lo { row[name] = json!(clip.glides[k].iter().fold([f32::INFINITY, f32::NEG_INFINITY], |[a, b], x| [a.min(x[c]), b.max(x[c])]).map(|x| round_dp(x as f64, 5))); }
            }
            if let Some((_, f)) = flat.iter().find(|x| x.0 == k) { row["squeezedFlat"] = json!(round_dp(clip.times[*f] as f64, 4)); }
        }
    }
}

/// `clip.glides` for a clip of `n` keys in which nothing glides.
pub fn still(asset: &Asset, n: usize) -> Vec<Vec<[f32; 2]>> { vec![vec![[0.0; 2]; n]; asset.layout.glides.len()] }
