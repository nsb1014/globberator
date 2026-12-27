//! What a change must leave as it was, measured on the finished clip: the same
//! skin, shapes, links and pads that are exported, and not the solver's own idea of
//! them. One pose is held at a time and only what is worst is remembered.
use super::*;

/// What is close enough for something that must stay put, as a share of the tolerance.
pub(super) const STAYS: f64 = 2.0;
/// How far a hand that keeps its direction may turn, in degrees.
const TURNS: f64 = 1.0;

pub(super) struct Kept<'a, 'b> {
    pub case: &'a Case<'a>,
    pub l: &'a Level,
    /// Every pair that is looked after, and what is meant of it.
    pub every: &'a [Two<'b>],
    pub before: &'a Clip,
    pub enough: f64,
    /// The bones that `--keep` names.
    pub locked: &'a [usize],
    /// The most any joint may turn, in degrees, if `--most` says so.
    pub most: Option<f64>,
    /// The limits of the bones that aren't in `case.joints`.
    pub range: &'a [Range],
}

/// The worst a pair became, against what it was at the same time.
#[derive(Clone)]
pub(in super::super) struct Worse { pub pair: usize, pub t: f64, pub what: &'static str, pub was: f64, pub now: f64, pub spots:Option<[Spot;2]> }

/// Skin that folds deeper beside the join of a pair than it did at the same time.
pub(in super::super) struct Folds { pub pair: usize, pub t: f64, pub was: f64, pub now: f64 }

/// A pair that isn't as it was meant.
pub(super) struct Off { pub pair: usize, pub t: f64, pub what: &'static str, pub by: f64, pub depth: f64, pub allowed: f64, pub path: String,
    /// Only in the seat where one is mounted on the other.
    pub seat: bool, /// It folds where they are one skin, so it can't be told.
    pub unsure: bool }

/// Something that had to stay, and how far it went at most.
pub(super) struct Stayed { pub name: String, pub t: f64, pub off: f64, pub most: f64, pub unit: &'static str }

impl Stayed {
    pub fn broken(&self) -> bool { self.off > self.most }
    pub fn row(&self, mm: &dyn Fn(f64) -> f64) -> Value {
        let mut v = json!({"kept": self.name, "time": r(self.t)});
        if self.unit == "m" { v["offM"] = json!(mm(self.off)); v["mostM"] = json!(mm(self.most)); } else { v["offDeg"] = json!(round_dp(self.off, 3)); v["mostDeg"] = json!(round_dp(self.most, 3)); }
        v
    }
}

/// By how much a pair is not what is meant, 0 where it is.
fn over(j: &Judge, m: &Moment) -> f64 {
    let miss = match m.meant.map(|i| j.meant[i]) {
        Some(w) if w.kind == Kind::Clear => w.gap * j.unit - m.r.gap.unwrap_or(if j.depth(m) > 0.0 { 0.0 } else { f64::INFINITY }),
        Some(_) if j.state(m) == State::Apart => m.r.gap.unwrap_or(0.0),
        _ => 0.0,
    };
    (j.depth(m) - j.allowed(m)).max(miss).max(0.0)
}

/// The turn from one to the other, as an axis as long as its degrees.
fn turned(a: Quat, b: Quat) -> V3 {
    let d = quat_mul(b, quat_conj(a));
    let (v, w) = if d[3] < 0.0 { ([-d[0], -d[1], -d[2]], -d[3]) } else { ([d[0], d[1], d[2]], d[3]) };
    scale(norm(v), 2.0 * len(v).atan2(w).to_degrees())
}

fn worst(all: &mut Vec<Stayed>, one: Stayed) {
    match all.iter_mut().find(|x| x.name == one.name && x.unit == one.unit) { Some(x) => { if one.off - one.most > x.off - x.most { *x = one; } } None => all.push(one) }
}

fn look_at(l: &Level, two: &Two, clip: &str, t: f64, pose: &Posed) -> Moment { super::super::look(l, &two.pair, &two.judge, clip, t, pose, two.judge.meant.is_empty()) }

type Pose<'a> = &'a (dyn Fn(f64) -> Posed + Sync);

/// Which pairs of `every` are worse in the second of two skins than in the first, at these times
/// of a clip. Where neither of two parts moved, nothing changed between them. `aside` leaves out
/// a pair at a time that is dealt with elsewhere.
pub(in super::super) fn compare(l: &Level, every: &[Two], enough: f64, clip: &str, [first, then]: [Pose; 2], times: &[f64], aside: &(dyn Fn(usize, f64) -> bool + Sync)) -> (Vec<Worse>, Vec<Folds>) {
    let mesh = &l.mesh;
    let (mut worse, mut folds): (BTreeMap<usize, Worse>, BTreeMap<usize, Folds>) = Default::default();
    for some in times.chunks(16) {
        let seen: Vec<Vec<(usize, Moment, Moment)>> = some.par_iter().map(|&t| {
            let (was, now) = (first(t), then(t));
            let moved: Vec<bool> = was.p.chunks_exact(3).zip(now.p.chunks_exact(3)).map(|(a, b)| (0..3).any(|k| (a[k] - b[k]).abs() as f64 > 0.01 * enough)).collect();
            let mut parts = vec![false; l.parts.len()];
            for (f, c) in mesh.indices.chunks_exact(3).enumerate() { if c.iter().any(|v| moved[*v as usize]) { parts[l.part[f] as usize] = true; } }
            if !parts.contains(&true) { return vec![]; }
            let went = |s: &Side| !s.bones.is_empty() || s.parts.iter().any(|p| parts[*p as usize]);
            now.cross_all(mesh);
            (0..every.len()).filter(|&i| every[i].sides.iter().any(went)).filter_map(|i| {
                let m = look_at(l, &every[i], clip, t, &now);
                if over(&every[i].judge, &m) <= enough && m.r.seat <= enough { return None; }
                Some((i, look_at(l, &every[i], clip, t, &was), m))
            }).collect()
        }).collect();
        for (&t, row) in some.iter().zip(seen) { for (i, a, b) in row {
            let j = &every[i].judge;
            let (was, now) = (over(j, &a), over(j, &b));
            if now - was > enough && !aside(i, t) && worse.get(&i).is_none_or(|w| now - was > w.now - w.was) {
                worse.insert(i, Worse { pair: i, t, what: j.wrong(&b).map_or("overlap", |w| w.0), was, now, spots:b.r.spots });
            }
            if b.r.seat - a.r.seat > enough.max(MILD * j.reach) && folds.get(&i).is_none_or(|f| b.r.seat - a.r.seat > f.now - f.was) {
                folds.insert(i, Folds { pair: i, t, was: a.r.seat, now: b.r.seat });
            }
        } }
    }
    (worse.into_values().collect(), folds.into_values().collect())
}

impl Kept<'_, '_> {
    fn look(&self, i: usize, t: f64, pose: &Posed) -> Moment { look_at(self.l, &self.every[i], &self.before.name, t, pose) }

    /// What `clip` makes worse.
    pub fn compare(&self, clip: &Clip, times: &[f64], aside: &(dyn Fn(usize, f64) -> bool + Sync)) -> (Vec<Worse>, Vec<Folds>) {
        compare(self.l, self.every, self.enough, &self.before.name, [&|t| pose(self.case.asset, self.before, t).skin, &|t| pose(self.case.asset, clip, t).skin], times, aside)
    }

    /// The pairs that something is meant of and that aren't so in `clip`, each at its worst.
    pub fn off(&self, clip: &Clip, times: &[f64]) -> Vec<Off> {
        let said: Vec<usize> = (0..self.every.len()).filter(|&i| !self.every[i].judge.meant.is_empty()).collect();
        if said.is_empty() { return vec![]; }
        let mut out: BTreeMap<usize, Off> = BTreeMap::new();
        for some in times.chunks(16) {
            let seen: Vec<Vec<(usize, Moment)>> = some.par_iter().map(|&t| { let p = pose(self.case.asset, clip, t).skin; said.iter().map(|&i| (i, self.look(i, t, &p))).collect() }).collect();
            for (i, m) in seen.into_iter().flatten() {
                let j = &self.every[i].judge;
                let Some(row) = m.meant.map(|k| j.meant[k]) else { continue };
                let one = match j.wrong(&m) {
                    Some((what, by)) => Off { pair: i, t: m.t, what, by, depth: j.depth(&m), allowed: j.allowed(&m), path: row.path.clone(), seat: j.depth(&m) - j.allowed(&m) > self.enough && m.r.depth - j.allowed(&m) <= self.enough, unsure: false },
                    None if j.unsure(&m) => Off { pair: i, t: m.t, what: "a deep fold", by: m.r.seat - j.allowed(&m), depth: m.r.seat, allowed: j.allowed(&m), path: row.path.clone(), seat: false, unsure: true },
                    None => continue,
                };
                // What is known to be wrong comes before what may be.
                if out.get(&i).is_none_or(|o| (!one.unsure, one.by) > (!o.unsure, o.by)) { out.insert(i, one); }
            }
        }
        out.into_values().collect()
    }

    /// How far the skin that stood on the ground went, and how much deeper anything goes into it.
    /// `floor` tells when there is one, and `stands` lists the corners of each part that stand there then.
    pub fn ground(&self, clip: &Clip, times: &[f64], floor: &(dyn Fn(f64) -> bool + Sync), stands: &(dyn Fn(f64, &Posed) -> BTreeMap<u32, Vec<usize>> + Sync)) -> Vec<Stayed> {
        let most = STAYS * self.enough;
        let mut out = vec![];
        let seen: Vec<Vec<Stayed>> = times.par_iter().filter(|t| floor(**t)).map(|&t| {
            let (was, now) = (pose(self.case.asset, self.before, t).skin, pose(self.case.asset, clip, t).skin);
            let mut row: Vec<Stayed> = stands(t, &was).into_iter().map(|(region, vs)| Stayed { name: format!("the plant of {}", self.case.asset.regions[region as usize]), t, most, unit: "m",
                off: vs.into_iter().map(|v| len(sub(corner(&now.p, v), corner(&was.p, v)))).fold(0.0, f64::max) }).collect();
            let low = |p: &Posed| p.p.iter().skip(1).step_by(3).fold(0.0f32, |a, y| a.min(*y)) as f64;
            row.push(Stayed { name: "the ground".into(), t, off: (low(&was) - low(&now)).max(0.0), most, unit: "m" });
            row
        }).collect();
        for s in seen.into_iter().flatten() { worst(&mut out, s); }
        out
    }

    /// How far each firm grip went on what it holds: a bone, the scene, or the posed skin itself.
    pub fn grips(&self, clip: &Clip, times: &[f64], grips: &[gb_motion::Grip]) -> Vec<Stayed> {
        let asset = self.case.asset;
        let bone = |n: &str| asset.bone_index.get(n).copied();
        let mut out = vec![];
        for g in grips {
            let Some(by) = bone(&g.by) else { continue };
            let when: Vec<f64> = times.iter().copied().filter(|t| g.firm.iter().any(|f| *t >= f[0] - 1e-6 && *t <= f[1] + 1e-6)).collect();
            let name = format!("the hold {}", g.id);
            let seen: Vec<(f64, f64, f64)> = when.par_iter().map(|&t| {
                let two = [pose(asset, self.before, t), pose(asset, clip, t)];
                // Where the grip is, and which way its bone faces, as what it holds sees them.
                let [a, b] = two.map(|p| {
                    let at = add(p.wp[by], mv(&p.wm[by], g.grip));
                    let (from, axes) = match (g.spot(t), bone(&g.holds)) {
                        (Some(s), _) => {
                            let at = |p: &[f32]| s.iter().fold([0.0; 3], |x, (v, share)| add(x, scale(corner(p, *v), *share)));
                            let n = norm(at(&p.skin.n));
                            let side = sub(corner(&p.skin.p, s[1].0), corner(&p.skin.p, s[0].0));
                            let x = norm(sub(side, scale(n, dot(side, n))));
                            (at(&p.skin.p), [x, n, cross(x, n)])
                        }
                        (None, Some(b)) => (p.wp[b], [0, 1, 2].map(|k| norm(mv(&p.wm[b], [0, 1, 2].map(|c| (c == k) as u8 as f64))))),
                        (None, None) => ([0.0; 3], [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]),
                    };
                    let see = |v: V3| axes.map(|a| dot(a, v));
                    (see(sub(at, from)), [0, 1].map(|k| see(norm(mv(&p.wm[by], [0, 1, 2].map(|c| (c == k) as u8 as f64))))))
                });
                let turned = (0..2).map(|k| dot(a.1[k], b.1[k]).clamp(-1.0, 1.0).acos().to_degrees()).fold(0.0, f64::max);
                (t, len(sub(a.0, b.0)), turned)
            }).collect();
            for (t, off, turned) in seen {
                worst(&mut out, Stayed { name: name.clone(), t, off, most: STAYS * self.enough, unit: "m" });
                if g.turn { worst(&mut out, Stayed { name: name.clone(), t, off: turned, most: TURNS, unit: "deg" }); }
            }
        }
        out
    }

    /// A native surface glide whose end is meant to stay is a keep just
    /// like an explicit grip. Measure the same actual end used by the
    /// solver; an existing miss may improve but must not grow. No extra
    /// delivery gate: the editable clear candidate reports its true break.
    pub fn native_ends(&self,clip:&Clip,times:&[f64])->Vec<Stayed>{
        let ends:Vec<_>=self.case.glide_ends.iter().enumerate().filter_map(|(k,b)|b.map(|b|(k,b))).collect();
        if ends.is_empty(){return vec![];}
        let asset=self.case.asset;
        let mut out=vec![];
        for &t in times{
            let sample=|c:&Clip|{
                let mut p=Poser::new(asset);let mut s=vec![[1.;3];p.len()];
                c.sample(t,&mut p.q,&mut p.t,&mut s);(p,s)
            };
            let (a,sa)=sample(self.before);let (b,sb)=sample(clip);
            let prior=self.before.glided(t);
            for &(k,end) in &ends{
                let before=self.case.glides.end(end,&a.q,&a.t,&sa);
                let now=self.case.glides.end(end,&b.q,&b.t,&sb);
                let want=prior.get(k).map_or(before,|w|w.meant(before));
                let name=format!("the stayed glide end {}",asset.bones[end].name);
                worst(&mut out,Stayed{name:name.clone(),t,off:(len(sub(now.1,want.1))-len(sub(before.1,want.1))).max(0.),most:STAYS*self.enough,unit:"m"});
                worst(&mut out,Stayed{name,t,off:(len(turned(want.0,now.0))-len(turned(want.0,before.0))).max(0.),most:TURNS,unit:"deg"});
            }
        }
        out
    }

    /// How far each joint of the finished clip is past its limit, beyond what the clip already was, and past the most it may turn.
    pub fn limits(&self, clip: &Clip, times: &[f64]) -> Vec<Stayed> {
        let turns = |c: &Clip, t: f64| { let mut p = Poser::new(self.case.asset); let mut s = vec![[1.0; 3]; p.len()]; c.sample(t, &mut p.q, &mut p.t, &mut s); p.q };
        let mut out = vec![];
        for &t in times {
            let (was, now) = (turns(self.before, t), turns(clip, t));
            for j in &self.case.joints {
                if let Some((k, _)) = j.glide {
                    // What it is sent past its range is cut off, so only the most counts.
                    let [a, b] = [self.before, clip].map(|c| c.glided(t).get(k).map_or([0.0; 2], |x| x.at));
                    let by = ((b[0] - a[0]) as f64).hypot((b[1] - a[1]) as f64);
                    worst(&mut out, Stayed { name: format!("the most that {} may go", j.name), t, off: by, most: j.most + STAYS * self.enough, unit: "m" });
                    continue;
                }
                let (a, b) = (was[j.bone], now[j.bone]);
                let past = j.range.past(a).iter().zip(j.range.past(b)).map(|(a, b)| b - a.max(0.0)).fold(0.0, f64::max);
                worst(&mut out, Stayed { name: format!("the limit of {}", j.name), t, off: past, most: STAYS * LIMIT, unit: "deg" });
                // One that also turns to keep its foot in place is only held to what it was told.
                let brings = self.case.takes[j.bone].is_some();
                let by = turned(a, b);
                if !brings || j.told.0 { worst(&mut out, Stayed { name: format!("the most that {} may turn", j.name), t, off: len(by), most: j.most.to_degrees() + STAYS * LIMIT, unit: "deg" }); }
                if brings && j.told.1 {
                    let astray = j.axes.iter().fold(by, |v, x| sub(v, scale(*x, dot(v, *x))));
                    worst(&mut out, Stayed { name: format!("the axes that {} may turn about", j.name), t, off: len(astray), most: TURNS, unit: "deg" });
                }
            }
            // A foot that is brought back turns joints that nobody named.
            for b in (0..now.len()).filter(|&b| !self.case.glides.moves(b) && !self.case.joints.iter().any(|j| j.bone == b)) {
                let by = len(turned(was[b], now[b]));
                let name = &self.case.asset.bones[b].name;
                if self.locked.contains(&b) { worst(&mut out, Stayed { name: format!("the lock on {name}"), t, off: by, most: STAYS * LIMIT, unit: "deg" }); }
                if by <= STAYS * LIMIT { continue; }
                if let Some(most) = self.most { worst(&mut out, Stayed { name: format!("the most that {name} may turn"), t, off: by, most: most + STAYS * LIMIT, unit: "deg" }); }
                let past = self.range[b].past(was[b]).iter().zip(self.range[b].past(now[b])).map(|(a, b)| b - a.max(0.0)).fold(0.0, f64::max);
                worst(&mut out, Stayed { name: format!("the limit of {name}"), t, off: past, most: STAYS * LIMIT, unit: "deg" });
            }
        }
        out
    }
}
