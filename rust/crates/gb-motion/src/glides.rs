//! Puts the root of each gliding limb at its place on the body as the body is posed.
//! See `gb_rig::glide` for how a recipe says which they are and where the patch comes from.
use crate::anim::{m3::M3, rig::AnimRig};
use crate::clip::{Channel, Clip, Track, Went};
use gb_core::math::*;
use gb_rig::Asset;
use serde_json::json;

/// How far the skin under a root may turn after the root was set on it, in degrees.
const ASKEW: f64 = 2.0;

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
    /// The way it has gone from its place at rest, as if the skin were flat. The third axis
    /// points against `across`.
    fn over(&self, at: [f32; 2]) -> V3 { self.axes.mv([at[0] as f64, 0.0, -at[1] as f64]) }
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
    /// and the axis it turns about, as long as the turn. `wm` and `wp` are the bones as posed, and `on` the shapes.
    pub fn moves_with(&self, k: usize, at: [f64; 2], wm: &[[f64; 9]], wp: &[V3], on: &On) -> [(V3, V3); 2] {
        let go = |b: usize, v: V3| add(wp[b], [0, 1, 2].map(|r| wm[b][r] * v[0] + wm[b][3 + r] * v[1] + wm[b][6 + r] * v[2]));
        [0, 1].map(|c| {
            let [lo, hi] = self.ways[k].glide.range[c];
            let h = 1e-3 * (hi - lo);
            let x = clamp(at[c], lo + h, (hi - h).max(lo + h));
            let to = |d: f64| { let mut p = at; p[c] = x + d; self.stand(k, p, &go, on) };
            let (Some(a), Some(b), true) = (to(-h), to(h), h > 0.0) else { return ([0.0; 3], [0.0; 3]) };
            let q = b.0.mul(&a.0.t()).to_quat();
            (scale(sub(b.1, a.1), 0.5 / h), scale([q[0], q[1], q[2]], q[3].signum() / h))
        })
    }

    /// Put every root in its place on every key. `put` moves it there, so that it can keep
    /// the end of the limb where it was.
    pub fn apply(&self, amounts: &[Vec<Went>], quats: &mut [Vec<Quat>], trans: &mut [Vec<V3>], scales: &[Vec<V3>], shapes: &[(usize, Vec<f32>)], mut put: impl FnMut(usize, usize, &mut Vec<Quat>, &mut Vec<V3>, (Quat, V3))) -> Vec<(usize, usize)> {
        let mut flat = vec![];
        for (k, way) in self.ways.iter().enumerate() {
            let mut last = (QID, self.parents[way.carrier].map_or(self.rest[way.carrier], |p| sub(self.rest[way.carrier], self.rest[p])));
            for f in 0..quats.len() {
                let on: Vec<(usize, f64)> = shapes.iter().map(|(s, w)| (*s, w[f] as f64)).collect();
                let here = self.place(k, amounts[k][f].at.map(|x| x as f64), &quats[f], &trans[f], &scales[f], &on);
                match here { Some(x) => last = x, None => flat.push((k, f)) }
                put(k, f, &mut quats[f], &mut trans[f], last);
            }
        }
        flat
    }

    /// The turn and place of a bone in the scene.
    pub fn end(&self, bone: usize, q: &[Quat], t: &[V3], s: &[V3]) -> (Quat, V3) { let w = &self.world(q, t, s)[bone]; (w.1, w.2) }

    /// Every key of a clip.
    fn keys(&self, clip: &Clip, times: &[f32]) -> (Vec<Vec<Quat>>, Vec<Vec<V3>>, Vec<Vec<V3>>) {
        let arms: Vec<V3> = (0..self.rest.len()).map(|b| self.arm(b)).collect();
        let n = times.len();
        let (mut quats, mut trans, mut scales) = (vec![vec![QID; arms.len()]; n], vec![arms.clone(); n], vec![vec![[1.0; 3]; arms.len()]; n]);
        for (i, t) in times.iter().enumerate() { clip.sample(*t as f64, &mut quats[i], &mut trans[i], &mut scales[i]); }
        (quats, trans, scales)
    }

    fn arm(&self, b: usize) -> V3 { self.parents[b].map_or(self.rest[b], |p| sub(self.rest[b], self.rest[p])) }

    /// Put the roots back in place in a finished clip, for whatever has moved the body or
    /// the roots since, and the feet that stay where they are meant to be. Report how far
    /// each went. A clip that was made without glides is left alone. `shapes` are the ones
    /// that will be on, if the clip doesn't have them all yet.
    pub fn finish(&self, asset: &Asset, rig: Option<&AnimRig>, clip: &mut Clip, shapes: Option<&[(usize, Vec<f32>)]>) {
        let before = clip.before.take();
        if self.is_empty() || clip.glides.len() != self.ways.len() || clip.times.is_empty() { return; }
        let (mut quats, mut trans, scales) = self.keys(clip, &clip.times);
        // Where the ends are in the clip before its roots were moved. They may be out of reach there already.
        let limbs = rig.map_or_else(|| vec![None; self.ways.len()], |r| crate::anim::glide::limbs(r, &[]));
        let ends: Vec<Vec<(Quat, V3)>> = {
            let was = before.as_ref().map(|b| self.keys(b, &clip.times));
            let (q, t, s) = was.as_ref().map_or((&quats, &trans, &scales), |w| (&w.0, &w.1, &w.2));
            let at: Vec<Option<usize>> = limbs.iter().map(|l| l.as_ref().map(|(_, bones)| bones[crate::anim::hold::end(bones.len())])).collect();
            if at.iter().all(Option::is_none) { vec![] } else { (0..q.len()).map(|f| { let w = self.world(&q[f], &t[f], &s[f]); at.iter().map(|b| b.map_or((QID, [0.0; 3]), |b| (w[b].1, w[b].2))).collect() }).collect() }
        };
        let own = clip.shapes.clone();
        let mut moved = vec![false; self.ways.len()];
        // What the clip before says of where they are meant to be.
        let mut went = clip.glides.clone();
        if let Some(b) = before.as_ref().filter(|b| b.glides.len() == went.len()) { for (g, own) in went.iter_mut().zip(&b.glides) { for (g, o) in g.iter_mut().zip(own) { (g.off, g.turn) = (o.off, o.turn); } } }
        // A limb that was stretched as far as it goes has lost the bend it had. Solved from there
        // each key would bend it another way, so it starts from the bend on either side of that.
        let starts: Vec<Vec<Vec<(usize, Quat)>>> = limbs.iter().enumerate().map(|(k, l)| {
            let n = quats.len();
            let (Some((li, bones)), Some(rig)) = (l, rig) else { return vec![vec![]; n] };
            let far = 1e-3 * crate::anim::glide::length(rig, *li);
            let looped = clip.report["loop"] == true && n > 1;
            // A projected constrained wrist may also retain the point but
            // lose its intended facing. Use a small-angle analogue of the
            // existing relative point tolerance to find valid neighbour
            // seeds for the same pose target.
            let close = |f:usize| {
                let q=quat_normalize(went[k][f].turn.map(f64::from));
                let angular=2.*len([q[0],q[1],q[2]]).atan2(q[3].abs());
                went[k][f].missed()<=far&&angular<=1e-3
            };
            let find = |f: usize, step: isize| (1..n as isize).map(|i| (i as f64, f as isize + step * i)).map(|(i, g)| (i, if looped { g.rem_euclid(n as isize - 1) } else { g }))
                .take_while(|(_, g)| (0..n as isize).contains(g)).find(|(_, g)| close(*g as usize)).map(|(i, g)| (i, g as usize));
            (0..n).map(|f| {
                if close(f) { return vec![]; }
                match (find(f, -1), find(f, 1)) {
                    (Some((i, a)), Some((j, b))) => bones.iter().map(|&x| (x, quat_slerp(quats[a][x], quats[b][x], i / (i + j)))).collect(),
                    (Some((_, a)), None) | (None, Some((_, a))) => bones.iter().map(|&x| (x, quats[a][x])).collect(),
                    (None, None) => vec![],
                }
            }).collect()
        }).collect();
        let flat = self.apply(&clip.glides, &mut quats, &mut trans, &scales, shapes.unwrap_or(&own), |k, f, q, t, to| {
            let b = self.ways[k].carrier;
            let was = (q[b], t[b]);
            (q[b], t[b]) = to;
            let (Some((li, bones)), Some(rig)) = (&limbs[k], rig) else { return };
            let end = bones[crate::anim::hold::end(bones.len())];
            let now = self.end(end, q, t, &scales[f]);
            let (turn, place) = ends[f][k];
            // Nothing moved it, but for rounding, which the file has too and isn't worth another solve.
            if len(sub(now.1, place)) < 1e-5 * crate::anim::glide::length(rig, *li) && (0..4).map(|i| now.0[i] * turn[i]).sum::<f64>().abs() > 1.0 - 5e-7 { return; }
            (q[b], t[b]) = was;
            let original:Vec<Quat>=bones.iter().map(|&i|q[i]).collect();
            for (b, own) in &starts[k][f] { q[*b] = *own; }
            let meant = went[k][f].meant((turn, place));
            let mut off=crate::anim::hold::keep(rig, &self.parents, *li, bones, b, to, Some(meant), q, t, &scales[f]);
            if !starts[k][f].is_empty(){
                // A nearby pose is only a seed, not a new authored target.
                // Keep a competing current-frame solution if that is
                // actually closer at the same intended point and facing.
                let seeded:Vec<Quat>=bones.iter().map(|&i|q[i]).collect();
                let seeded_carrier=(q[b],t[b]);
                (q[b],t[b])=was;
                for (&i,&v) in bones.iter().zip(&original){q[i]=v;}
                let trial=crate::anim::hold::keep(rig,&self.parents,*li,bones,b,to,Some(meant),q,t,&scales[f]);
                let distance=|v:(Quat,V3)|len(v.1);
                let angle=|v:(Quat,V3)|gb_rig::joint_limits::quat_angle(quat_normalize(v.0));
                let tol=1e-4*crate::anim::glide::length(rig,*li);
                if distance(trial)+tol<distance(off) || (distance(trial)<=distance(off).max(tol)&&angle(trial)<angle(off)){
                    off=trial;
                }else{
                    for (&i,&v) in bones.iter().zip(&seeded){q[i]=v;}
                    (q[b],t[b])=seeded_carrier;
                }
            }
            went[k][f].set(off);
            moved[k] = true;
        });
        clip.glides = went;
        clip.tracks.retain(|t| !self.moves(t.bone) || matches!(t.channel, Channel::Scale(_)));
        let turns = |b: usize| -> Vec<[f32; 4]> { let mut was = QID; quats.iter().map(|q| { let q = if (0..4).map(|k| q[b][k] * was[k]).sum::<f64>() < 0.0 { q[b].map(|x| -x) } else { q[b] }; was = q; q.map(|x| x as f32) }).collect() };
        if clip.report["glides"].is_null() { clip.report["glides"] = json!({}); }
        for (k, way) in self.ways.iter().enumerate() {
            let b = way.carrier;
            let turned = turns(b);
            if turned.iter().any(|q| q[3].abs() < 0.9999999) { clip.tracks.push(Track { bone: b, channel: Channel::Rotation(turned) }); }
            if trans.iter().any(|t| len(sub(t[b], self.arm(b))) > 1e-7) { clip.tracks.push(Track { bone: b, channel: Channel::Translation(trans.iter().map(|t| t[b].map(|x| x as f32)).collect()) }); }
            if let (true, Some((_, bones))) = (moved[k], &limbs[k]) { for b in bones {
                clip.tracks.retain(|t| t.bone != *b || !matches!(t.channel, Channel::Rotation(_)));
                clip.tracks.push(Track { bone: *b, channel: Channel::Rotation(turns(*b)) });
            } }
            let row = &mut clip.report["glides"][&asset.bones[way.bone].name];
            for (c, name) in ["along", "across"].iter().enumerate() {
                let [lo, hi] = way.glide.range[c];
                if hi > lo { row[name] = json!(clip.glides[k].iter().fold([f32::INFINITY, f32::NEG_INFINITY], |[a, b], x| [a.min(x.at[c]), b.max(x.at[c])]).map(|x| round_dp(x as f64, 5))); }
            }
            if let (Some((li, _)), Some(rig)) = (&limbs[k], rig) {
                let (f, far) = clip.glides[k].iter().map(Went::missed).enumerate().fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
                if far > crate::anim::hold::OFF * crate::anim::glide::length(rig, *li) { row["endOff"] = json!({"distance": round_dp(far, 5), "time": round_dp(clip.times[f] as f64, 4)}); }
                else if let Some(row) = row.as_object_mut() { row.shift_remove("endOff"); }
                // Keep the existing endOff warning threshold. A precise
                // native point residual is useful even below that warning,
                // especially when an authored joint limit prevents reach.
                row["endPointError"]=json!({"distance":round_dp(far,5),"time":round_dp(clip.times[f] as f64,4),
                    "units":"recipe units","measurement":"native stay solve at baked keys, before later skin effects"});
                let (f,turn)=clip.glides[k].iter().map(|w|{
                    let q=quat_normalize(w.turn.map(f64::from));
                    2.*len([q[0],q[1],q[2]]).atan2(q[3].abs()).to_degrees()
                }).enumerate().fold((0,0.),|a,b|if b.1>a.1{b}else{a});
                row["endTurnError"]=json!({"degrees":round_dp(turn,5),"time":round_dp(clip.times[f] as f64,4),
                    "measurement":"native stay solve at baked keys, before later skin effects"});
            }
            // Two side by side that part or meet have only the skin between them to give.
            let mut close: Option<(f64, usize, usize, f64)> = None;
            for (o, other) in self.ways.iter().enumerate().skip(k + 1) {
                let Some(gap) = asset.report["glides"][&asset.bones[way.bone].name]["beside"][&asset.bones[other.bone].name].as_f64() else { continue };
                let went = |k: usize, f: usize| self.ways[k].over(clip.glides[k][f].at);
                for f in 0..clip.times.len() {
                    let (a, b) = (went(k, f), went(o, f));
                    let needs = 1.6 * len(sub(a, b));
                    if needs > gap && close.is_none_or(|c| needs - gap > c.0 - c.3) { close = Some((needs, f, o, gap)); }
                }
            }
            if let Some((needs, f, o, gap)) = close { row["tooClose"] = json!({"to": asset.bones[self.ways[o].bone].name, "gap": gap, "needs": round_dp(needs, 4), "time": round_dp(clip.times[f] as f64, 4)}); }
            if let Some((_, f)) = flat.iter().find(|x| x.0 == k) { row["squeezedFlat"] = json!(round_dp(clip.times[*f] as f64, 4)); }
        }
    }

    /// Say where the body has moved since, so that a root isn't where the skin under it is:
    /// a pad on the ground, soft skin that is pressed, or a shape that comes on with a joint of the limb itself.
    pub fn check(&self, asset: &Asset, clip: &mut Clip) {
        if self.is_empty() || clip.glides.len() != self.ways.len() || clip.shapes.is_empty() { return; }
        // What the clip's own dents do there as well.
        let mut all = self.clone();
        for w in &mut all.ways { let more: Vec<_> = clip.dents.iter().map(|d| gb_rig::glide::moved(&w.glide.near, d)).collect(); w.glide.shapes.extend(more); }
        let (quats, trans, scales) = self.keys(clip, &clip.times);
        let height = asset.bones.iter().map(|b| b.rest[1]).fold(0.0, f64::max);
        for (k, way) in all.ways.iter().enumerate() {
            let enough = 2e-3 * height.max(1e-6);
            let time = |f: usize| round_dp(clip.times[f] as f64, 4);
            // How far off the root is there, and how far it faces another way than the skin.
            let mut worst: Option<(f64, usize, f64, f64)> = None;
            let mut flat = None;
            for f in 0..quats.len() {
                let on: Vec<(usize, f64)> = clip.shapes.iter().map(|(s, w)| (*s, w[f] as f64)).collect();
                let g = clip.glides[k][f];
                let Some((q, t)) = all.place(k, g.at.map(|x| x as f64), &quats[f], &trans[f], &scales[f], &on) else { flat.get_or_insert(f); continue };
                let far = len(sub(t, trans[f][way.carrier]));
                let d = quat_mul(quat_conj(quats[f][way.carrier]), q);
                let turned = 2.0 * len([d[0], d[1], d[2]]).atan2(d[3].abs()).to_degrees();
                let bad = (far / enough).max(turned / ASKEW);
                if bad > 1.0 && worst.is_none_or(|w| bad > w.0) { worst = Some((bad, f, far, turned)); }
            }
            let row = &clip.report["glides"][&asset.bones[way.bone].name];
            let flat = flat.filter(|_| row["squeezedFlat"].is_null()).map(time);
            let moved = worst.map(|(_, f, far, turned)| json!({"distance": round_dp(far, 5), "degrees": round_dp(turned, 2), "time": time(f)}));
            let row = &mut clip.report["glides"][&asset.bones[way.bone].name];
            if let Some(m) = moved { row["skinMovedAfter"] = m; }
            if let Some(t) = flat { row["squeezedFlat"] = json!(t); }
        }
    }
}

/// `clip.glides` for a clip of `n` keys in which nothing glides.
pub fn still(asset: &Asset, n: usize) -> Vec<Vec<Went>> { vec![vec![Went::to([0.0; 2]); n]; asset.layout.glides.len()] }
