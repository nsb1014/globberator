//! Turns the bars that follow until the pins of a linked loop meet. See
//! `gb_rig::links` for how a recipe says which they are.
use crate::clip::{Channel, Clip, Track};
use crate::skinning::pose_at;
use gb_core::math::*;
use gb_rig::Asset;
use gb_rig::joint_limits::{JointTable,Limit,RotationIntent};
use serde_json::{json, Map, Value};
use std::f64::consts::PI;

#[derive(Clone, Debug)]
struct Free { bone: usize, axis: V3, slides: bool, range: [f64; 2], blocked:Option<String> }

/// One pin: each side's bone, and the pin's place from that bone's head at rest.
type Pin = [(usize, V3); 2];

#[derive(Clone, Debug)]
pub struct Link { name: String, free: Vec<Free>, pins: Vec<Pin> }

#[derive(Clone, Debug, Default)]
pub struct Links { links: Vec<Link>, parents: Vec<Option<usize>>, rest: Vec<V3>, size: f64 }

struct Pose<'a> { q: &'a [Quat], t: &'a [V3], s: &'a [V3] }
struct LinkHistory { ranges:Vec<[f64;2]>, retraced:bool }


impl Links {
    /// Resolve every link's motion authority from the actual assembled
    /// signed contract; the physical layout alone grants no range.
    pub fn with_table(asset:&Asset,table:&JointTable)->Links{
        let rest: Vec<V3> = asset.bones.iter().map(|b| b.rest).collect();
        let links: Vec<Link> = asset.layout.links.iter().map(|l| Link {
            name: l.name.clone(),
            free: l.follow.iter().map(|f| {
                let bone=asset.bone_index[&f.bone];
                let blocked=|why:&str|Free{bone,axis:f.axis,slides:f.slides,range:[0.,0.],blocked:Some(why.into())};
                let row=&table.rows[bone];
                if f.slides {
                    return row.linear_slide.as_ref().map_or_else(||blocked("declare the native linear slide"), |s|Free{
                        bone,axis:s.axis_rest_world,slides:true,range:s.range,blocked:None});
                }
                let turn=|axis:V3,min:f64,max:f64|Free{bone,axis,slides:false,
                    // Full orientation authority is a circular scalar: retain
                    // unwrapped winding in the solver, not in a lone quaternion.
                    range:if max-min>=2.*PI-1e-9{[f64::NEG_INFINITY,f64::INFINITY]}else{[min,max]},
                    blocked:None};
                match row.intent.effective_rotation(){
                    Limit::Hinge{axis,min,max,..} if len(f.axis)<=1e-9||dot(axis,f.axis).abs()>1.-1e-8=>turn(axis,min,max),
                    Limit::Hinge{..}=>blocked("physical link axis is incompatible with the declared hinge axis"),
                    Limit::Free if len(f.axis)>1e-9=>turn(f.axis,-PI,PI),
                    Limit::Swing{axis,twist,..} if len(f.axis)>1e-9&&dot(axis,f.axis).abs()>1.-1e-8=>{
                        // A link that turns about the authored twist axis is
                        // a genuine 1-DOF subset of the declared swing joint.
                        turn(axis,twist[0],twist[1])
                    }
                    Limit::Zero=>match &row.intent.rotation{
                        RotationIntent::Unresolved{reason,..}=>blocked(reason),
                        _=>blocked("declare an explicit hinge or a free joint and link axis"),
                    },
                    Limit::Fixed=>blocked("explicit fixed rotation"),
                    _=>blocked("declare a compatible hinge/twist axis or free rotation and link axis"),
                }
            }).collect(),
            pins: l.pins.iter().map(|p| p.joins.each_ref().map(|j| { let b = asset.bone_index[j]; (b, sub(add(p.at, [0.0, asset.ground, 0.0]), rest[b])) })).collect(),
        }).collect();
        // How long the bars are, to say what is close enough.
        let size = links.iter().flat_map(|l| &l.pins).flatten().map(|p| len(p.1)).fold(0.0, f64::max).max(1e-6);
        Links { links, parents: asset.bones.iter().map(|b| b.parent).collect(), rest, size }
    }

    pub fn is_empty(&self) -> bool { self.links.is_empty() }
    /// The bones some link moves.
    pub fn moves(&self, bone: usize) -> bool { self.links.iter().any(|l| l.free.iter().any(|f| f.bone == bone&&f.blocked.is_none())) }

    /// The bars that turn when one of `bones` moves, straight or through another loop.
    pub fn led_by(&self, bones: &[usize]) -> Vec<usize> {
        let mut out: Vec<usize> = vec![];
        // A link comes after those that move its bars.
        for l in &self.links {
            let led = l.pins.iter().flatten().any(|p| std::iter::successors(Some(p.0), |b| self.parents[*b]).any(|b| bones.contains(&b) || out.contains(&b)));
            if led { out.extend(l.free.iter().filter(|f|f.blocked.is_none()).map(|f| f.bone)); }
        }
        out
    }

    fn arm(&self, b: usize) -> V3 { self.parents[b].map_or(self.rest[b], |p| sub(self.rest[b], self.rest[p])) }

    fn place(&self, link: &Link, u: &[f64], i: usize, prior_q:Quat,prior_t:V3) -> (Quat, V3) {
        let f = &link.free[i];
        if f.blocked.is_some(){return (prior_q,prior_t);}
        // Own only the declared scalar link coordinate, never the other
        // local TRS channels that may be independently authored.
        if f.slides { (prior_q, add(self.arm(f.bone), scale(f.axis, u[i]))) } else { (quat_axis_angle(f.axis, u[i]), prior_t) }
    }

    /// Each pin's gap, and how it changes with each free bar.
    fn gaps(&self, link: &Link, pose: &Pose, u: &[f64]) -> (Vec<f64>, Vec<Vec<f64>>) {
        let mut r = vec![0.0; 3 * link.pins.len()];
        let mut jac = vec![vec![0.0; r.len()]; u.len()];
        for (k, pin) in link.pins.iter().enumerate() {
            for (sign, &(bone, offset)) in [1.0, -1.0].iter().zip(pin) {
                // Up from the pin to the root, so that each bone's scale and
                // turn carries everything below it.
                let mut at = offset;
                let mut moved: Vec<(usize, V3)> = vec![];
                let mut next = Some(bone);
                while let Some(b) = next {
                    let free = link.free.iter().position(|f| f.bone == b && f.blocked.is_none());
                    let (q, t) = free.map_or((pose.q[b], pose.t[b]), |i| self.place(link, u, i,pose.q[b],pose.t[b]));
                    let go = |v: V3| quat_rotate(q, [0, 1, 2].map(|c| v[c] * pose.s[b][c]));
                    for (_, d) in &mut moved { *d = go(*d); }
                    at = go(at);
                    if let Some(i) = free.filter(|&i|link.free[i].blocked.is_none()) { moved.push((i, if link.free[i].slides { link.free[i].axis } else { cross(link.free[i].axis, at) })); }
                    at = add(at, t);
                    next = self.parents[b];
                }
                for c in 0..3 { r[3 * k + c] += sign * at[c]; }
                for (i, d) in moved { for c in 0..3 { jac[i][3 * k + c] += sign * d[c]; } }
            }
        }
        (r, jac)
    }

    /// Move `u` until the pins meet, or come as close as the bars allow.
    fn close(&self, link: &Link, pose: &Pose, u: &mut [f64]) {
        let cost = |r: &[f64]| r.iter().map(|x| x * x).sum::<f64>();
        // Angles and distances in one scale.
        let unit: Vec<f64> = link.free.iter().map(|f| if f.slides { self.size } else { 1.0 }).collect();
        let (mut r, mut jac) = self.gaps(link, pose, u);
        let mut damp = 1e-6;
        for _ in 0..60 {
            if cost(&r).sqrt() < 1e-10 * self.size { break; }
            let n = u.len();
            let col = |i: usize, c: usize| jac[i][c] * unit[i] / self.size;
            let mut a: Vec<Vec<f64>> = (0..n).map(|i| (0..n).map(|k| (0..r.len()).map(|c| col(i, c) * col(k, c)).sum::<f64>() + if i == k { damp } else { 0.0 })
                .chain([-(0..r.len()).map(|c| col(i, c) * r[c] / self.size).sum::<f64>()]).collect()).collect();
            let step = solve(&mut a);
            // Small steps stay with the way the bars are already bent.
            let most = step.iter().fold(0.0f64, |m, x| m.max(x.abs()));
            let short = (0.2 / most.max(1e-300)).min(1.0);
            let next: Vec<f64> = (0..n).map(|i| clamp(u[i] + step[i] * short * unit[i], link.free[i].range[0], link.free[i].range[1])).collect();
            let (nr, nj) = self.gaps(link, pose, &next);
            if cost(&nr) < cost(&r) {
                let done = next.iter().zip(u.iter()).all(|(a, b)| (a - b).abs() < 1e-14);
                u.copy_from_slice(&next);
                (r, jac) = (nr, nj);
                damp = (damp * 0.1).max(1e-12);
                if done { break; }
            } else {
                damp = (damp * 10.0).max(1e-9);
                if damp > 1e6 { break; }
            }
        }
    }

    /// A genuinely time-reversed driver path has exactly the same pin
    /// constraints on the way back. Reuse the solved first-half scalar path
    /// rather than choosing another branch through an unreachable/singular
    /// pose. Check actual pin ancestors and all non-owned TRS channels;
    /// unrelated motion is immaterial, explicit driver winding is not.
    fn retraces(&self,link:&Link,q:&[Vec<Quat>],t:&[Vec<V3>],s:&[Vec<V3>])->bool{
        let n=q.len();
        if n<3{return false;}
        let relevant:std::collections::BTreeSet<usize>=link.pins.iter().flatten().flat_map(|p|std::iter::successors(Some(p.0),|b|self.parents[*b])).collect();
        relevant.into_iter().all(|b|{
            let own=link.free.iter().find(|f|f.bone==b&&f.blocked.is_none());
            (0..n/2).all(|i|{
                let j=n-1-i;
                let sign=if quat_dot(q[i][b],q[j][b])<0.{-1.}else{1.};
                let rotation=own.is_some_and(|f|!f.slides)||(0..4).all(|k|(q[i][b][k]-sign*q[j][b][k]).abs()<1e-7);
                let translation=own.is_some_and(|f|f.slides)||len(sub(t[i][b],t[j][b]))<1e-8*self.size;
                rotation&&translation&&(0..3).all(|k|(s[i][b][k]-s[j][b][k]).abs()<1e-8)
            })
        })
    }

    /// Close every loop on every key. The bars are followed from rest to the
    /// first key and on from key to key, so they keep the bend they were built with.
    pub fn apply(&self, quats: &mut [Vec<Quat>], trans: &mut [Vec<V3>], scales: &[Vec<V3>]) {
        self.apply_inner(quats,trans,scales,false);
    }
    /// Capture actual solved scalar coordinates only for reporting; the
    /// public pose path does not allocate a temporal history.
    fn apply_inner(&self,quats:&mut[Vec<Quat>],trans:&mut[Vec<V3>],scales:&[Vec<V3>],report:bool)->Vec<LinkHistory>{
        let mut history=vec![];
        for link in &self.links {
            let retraced=self.retraces(link,quats,trans,scales);
            let mut solved:Vec<Vec<f64>>=vec![];
            let mut ranges=if report{vec![[f64::INFINITY,f64::NEG_INFINITY];link.free.len()]}else{vec![]};
            let mut u:Vec<f64> = link.free.iter().map(|f|clamp(0.,f.range[0],f.range[1])).collect();
            let rest: Vec<V3> = (0..self.rest.len()).map(|b| self.arm(b)).collect();
            let mut was = (vec![QID; rest.len()], rest, vec![[1.0; 3]; self.rest.len()]);
            let mut pace = vec![0.0; u.len()];
            for f in 0..quats.len() {
                if retraced&&f>=(quats.len()+1)/2{
                    u.clone_from_slice(&solved[quats.len()-1-f]);
                }else{
                let steps = if f == 0 { 24 } else { 4 };
                // The last pace is for a different share of a key.
                if f == 1 { pace.fill(0.0); }
                for s in 1..=steps {
                    let before = u.clone();
                    // On at the same pace, which carries bars that line up straight through.
                    for (i, free) in link.free.iter().enumerate() { u[i] = clamp(u[i] + pace[i], free.range[0], free.range[1]); }
                    let x = s as f64 / steps as f64;
                    let q: Vec<Quat> = was.0.iter().zip(&quats[f]).map(|(a, b)| quat_slerp(*a, *b, x)).collect();
                    let t: Vec<V3> = was.1.iter().zip(&trans[f]).map(|(a, b)| lerp3(*a, *b, x)).collect();
                    let s: Vec<V3> = was.2.iter().zip(&scales[f]).map(|(a, b)| lerp3(*a, *b, x)).collect();
                    self.close(link, &Pose { q: &q, t: &t, s: &s }, &mut u);
                    for i in 0..u.len() { pace[i] = u[i] - before[i]; }
                }
                    if retraced{solved.push(u.clone());}
                }
                was = (quats[f].clone(), trans[f].clone(), scales[f].clone());
                for (i, free) in link.free.iter().enumerate().filter(|(_,f)|f.blocked.is_none()) {
                    let (q,t)=(quats[f][free.bone],trans[f][free.bone]);
                    (quats[f][free.bone], trans[f][free.bone]) = self.place(link, &u, i,q,t);
                    if report{ranges[i][0]=ranges[i][0].min(u[i]);ranges[i][1]=ranges[i][1].max(u[i]);}
                }
            }
            if report{history.push(LinkHistory{ranges,retraced});}
        }
        history
    }

    /// Close the loops of a finished clip, and report how the bars moved.
    pub fn finish(&self, asset: &Asset, clip: &mut Clip) {
        let looped = clip.report["loop"].as_bool() != Some(false);
        if self.links.is_empty() || clip.times.is_empty() { return; }
        let arms: Vec<V3> = (0..self.rest.len()).map(|b| self.arm(b)).collect();
        let (mut quats, mut trans) = (vec![vec![QID; arms.len()]; clip.times.len()], vec![arms.clone(); clip.times.len()]);
        let mut scales = vec![vec![[1.0; 3]; arms.len()]; clip.times.len()];
        for (i, t) in clip.times.iter().enumerate() {
            clip.sample(*t as f64, &mut quats[i], &mut trans[i], &mut scales[i]);
        }
        let history=self.apply_inner(&mut quats,&mut trans,&scales,true);
        let free: Vec<&Free> = self.links.iter().flat_map(|l| &l.free).filter(|f|f.blocked.is_none()).collect();
        clip.tracks.retain(|t| !free.iter().any(|f| f.bone==t.bone&&
            if f.slides{matches!(t.channel,Channel::Translation(_))}else{matches!(t.channel,Channel::Rotation(_))}));
        for f in &free {
            clip.tracks.push(Track { bone: f.bone, channel: if f.slides {
                Channel::Translation(trans.iter().map(|t| t[f.bone].map(|x| x as f32)).collect())
            } else {
                Channel::Rotation(quats.iter().map(|q| q[f.bone].map(|x| x as f32)).collect())
            }});
        }
        // Between the keys too, where the player blends.
        let when: Vec<f64> = clip.times.windows(2).flat_map(|w| [w[0] as f64, 0.5 * (w[0] + w[1]) as f64]).chain(clip.times.last().map(|t| *t as f64)).collect();
        let poses: Vec<_> = when.iter().map(|t| pose_at(asset, Some(clip), *t)).collect();
        let slack = asset.report["voxel"].as_f64().unwrap_or(0.008).min(0.01 * self.size);
        let mut report = Map::new();
        for (link,history) in self.links.iter().zip(&history) {
            let coordinates=&history.ranges;
            let gap = |(wm, wp): &(Vec<[f64; 9]>, Vec<V3>)| link.pins.iter().map(|p| {
                let [a, b] = p.map(|(b, o)| add(wp[b], [0, 1, 2].map(|r| wm[b][r] * o[0] + wm[b][3 + r] * o[1] + wm[b][6 + r] * o[2])));
                len(sub(a, b))
            }).fold(0.0, f64::max);
            let (worst, time) = poses.iter().zip(&when).map(|(p, t)| (gap(p), *t)).fold((0.0, 0.0), |a, b| if b.0 > a.0 { b } else { a });
            let moved: Map<String, Value> = link.free.iter().filter(|f|f.blocked.is_none()).map(|f| {
                let went = |i: usize| if f.slides { dot(sub(trans[i][f.bone], arms[f.bone]), f.axis) } else {
                    let q = quats[i][f.bone];
                    let a = 2.0 * dot([q[0], q[1], q[2]], f.axis).atan2(q[3]).to_degrees();
                    if a > 180.0 { a - 360.0 } else if a < -180.0 { a + 360.0 } else { a }
                };
                let (lo, hi) = (0..quats.len()).map(went).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
                let dp = if f.slides { 5 } else { 2 };
                (asset.bones[f.bone].name.clone(), json!([round_dp(lo, dp), round_dp(hi, dp)]))
            }).collect();
            let coordinate_range:Map<String,Value>=link.free.iter().zip(coordinates).filter(|(f,_)|f.blocked.is_none()).map(|(f,range)|{
                let (range,units)=if f.slides{(*range,"recipe units")}else{(range.map(f64::to_degrees),"degrees, unwrapped solver coordinate")};
                (asset.bones[f.bone].name.clone(),json!({"range":range,"units":units}))
            }).collect();
            let mut row = json!({"moves":moved,"solverCoordinateRange":coordinate_range,"gap":round_dp(worst,6)});
            if history.retraced{row["driverRetraced"]=json!(true);}
            let on_keys = poses.iter().step_by(2).map(gap).fold(0.0, f64::max);
            // Together on the keys, but the clip turns too far from one to the next.
            if worst > slack && on_keys <= slack { row["betweenKeys"] = json!(true); }
            if worst > slack {
                row["open"] = json!(true); row["time"] = json!(round_dp(time, 4));
                let blocked:Map<String,Value>=link.free.iter().filter_map(|f|f.blocked.as_ref().map(|why|(asset.bones[f.bone].name.clone(),json!(why)))).collect();
                if !blocked.is_empty(){row["blockedFollowers"]=Value::Object(blocked);}
            }
            // Round a loop, the driving bars end where they began. These may not.
            let ends = |bone: usize| (2.0 * quat_dot(quats[0][bone], quats[quats.len() - 1][bone]).abs().min(1.0).acos()).to_degrees();
            let driven = |b: usize| !self.moves(b);
            if looped && (0..arms.len()).filter(|b| driven(*b)).all(|b| ends(b) < 0.5) && link.free.iter().any(|f| !f.slides && ends(f.bone) > 2.0) { row["flipped"] = json!(true); }
            report.insert(link.name.clone(), row);
        }
        clip.report["links"] = Value::Object(report);
    }
}

fn quat_dot(a: Quat, b: Quat) -> f64 { (0..4).map(|k| a[k] * b[k]).sum() }

/// Gaussian elimination on rows of [A | b].
fn solve(a: &mut [Vec<f64>]) -> Vec<f64> {
    let n = a.len();
    for i in 0..n {
        let p = (i..n).max_by(|&x, &y| a[x][i].abs().total_cmp(&a[y][i].abs())).unwrap();
        a.swap(i, p);
        if a[i][i].abs() < 1e-300 { continue; }
        for r in i + 1..n {
            let k = a[r][i] / a[i][i];
            for c in i..=n { let x = a[i][c]; a[r][c] -= k * x; }
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let s: f64 = (i + 1..n).map(|c| a[i][c] * x[c]).sum();
        x[i] = if a[i][i].abs() < 1e-300 { 0.0 } else { (a[i][n] - s) / a[i][i] };
    }
    x
}
