//! `motion mend`: make a shape that puts right what a pose spoils in the skin, round one
//! joint that bends far or where two parts press together.
//!
//! `gb_motion::mend` works out where the skin should lie in the posed skin. Here that is taken
//! back through the bones to the skin at rest, shared out over as few shapes as it takes, and
//! written as places that anyone can edit. Round a joint they `follow` its bend, in every clip.
//! Two that meet do so in this clip only, as the same bend elsewhere may meet nothing, so their
//! shapes get a track in it. The answer is built from the recipe as it is saved, and measured.
use super::clear::{ranges, whole_name};
use super::*;
use gb_motion::mend::{self, around_joint, meeting, places, settle, steps, wear, Patch, Wear, Without};
use gb_motion::{Clip, Poser};
use gb_rig::Asset;

pub const USAGE: &str = "motion mend RECIPE --clip NAME (--bone BONE | --between A,B) [--out DIR] [--from S] [--to S] [--shapes N] [--form] [--id NAME] [--voxel V]";

pub struct Args { pub clip: String, pub bone: Option<String>, pub between: Option<String>, pub from: Option<f64>, pub to: Option<f64>, pub shapes: usize, /// Only see to the form that shows.
    pub form: bool, pub id: Option<String>, pub voxel: Option<f64> }

/// How many times skin that was pushed into other skin is held and the shape worked out again.
const SPARED: usize = 3;
/// How finely a bend is gone through.
const STEPS: usize = 12;
/// The most places in one shape, and in one that follows the clay, which has more to follow.
const PLACES: usize = 160;
const FORMED: usize = 240;
/// The most poses of two parts that meet.
const POSES: usize = 48;
/// Skin pulled out by more than this is as bad as skin that is pressed flat.
const PULLED: f64 = 1.7;

/// The most times of one clip at which the skin of a new shape is measured.
const TIMES: usize = 160;
/// Skin that lies off the form of the clay by more than this many times what is just seen has lost
/// the form of the joint.
const LOST: f64 = 1.5;
/// The most of the skin that showed that a shape may turn into a crease. It is measured all the
/// same, but past this it says little about what shows.
const AWAY: f64 = 0.1;
/// How often a shape that follows the clay is evened out, or skin that is pulled far comes out in lumps.
const EVEN: usize = 2;

/// A shape, the bend it comes on with, if it does, and its track in the clip that was looked at.
struct Made { at: Vec<[V3; 2]>, reach: f64, off: f64, bend: Option<(V3, f64)>, track: Vec<[f64; 2]> }

/// Where a shape plays: with the bend on both sides, with it on this side, or in this clip only.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Scope { Both, Side, Clip }

/// All that a pose shows of the skin there, in the units of the recipe.
fn told(w: &Wear, unit: f64) -> Value { json!({"pressedTo": round_dp(w.pressed, 3), "pulledTo": round_dp(w.pulled, 3), "intoM": r(w.into * unit), "deepestM": r(w.deepest * unit), "turnedOver": round_dp(w.folded, 4), "volume": round_dp(w.volume, 3)}) }
/// How far the volume may go, and how much deeper skin that is in skin may lie. Where the form of
/// the clay is what is asked, it says how much there is, and what is in a crease is out of sight.
fn room(form: bool) -> (f64, (f64, f64)) { if form { (0.2, (2.0, 0.3)) } else { (0.08, (1.0, 0.0)) } }
/// Whether there is anything to put right.
fn spoiled(w: &Wear, enough: f64) -> bool { w.pressed < 0.5 || w.pulled > PULLED || w.into > enough || w.volume < 0.9 }
/// How bad it is in all. 0 is sound.
fn score(w: &Wear, enough: f64) -> f64 { (0.5 - w.pressed).max(0.0) * 2.0 + (w.pulled / PULLED - 1.0).max(0.0) + w.into / (10.0 * enough) + (0.9 - w.volume).max(0.0) * 2.0 + 20.0 * w.folded }
/// Whether skin has come out in lumps, by how uneven it was and is.
fn lumpy(was: f64, now: f64) -> bool { now > 1.3 * was + 0.1 }
/// In what ways `b` isn't as good as `a`. `room` says how far its volume
/// may go from the whole, and how much deeper it may be in other skin.
fn wrong(a: &Wear, b: &Wear, enough: f64, (room, more): (f64, (f64, f64))) -> Vec<&'static str> {
    [(b.pressed < (0.9 * a.pressed).min(0.5), "it presses skin flatter (pressedTo)"),
        (b.pulled > PULLED.max(1.1 * a.pulled), "it pulls skin out further (pulledTo)"),
        (b.into > a.into + (more.0 * enough).max(more.1 * a.into), INTO),
        (b.folded > a.folded + 1e-3, "it turns skin over (turnedOver)"),
        ((b.volume - 1.0).abs() > room.max((a.volume - 1.0).abs()), "it changes the volume too much (volume)")].into_iter().filter(|x| x.0).map(|x| x.1).collect()
}
const INTO: &str = "it goes further into other skin (intoM)";
fn no_worse(a: &Wear, b: &Wear, enough: f64, room: (f64, (f64, f64))) -> bool { wrong(a, b, enough, room).is_empty() }

fn turn(q: Quat) -> V3 { let q = if q[3] < 0.0 { q.map(|x| -x) } else { q }; let s = len([q[0], q[1], q[2]]); if s < 1e-12 { [0.0; 3] } else { scale([q[0], q[1], q[2]], 2.0 * s.atan2(q[3]) / s) } }

/// The skin at rest where the recipe has it, and the way it faces: the patch, and then what is
/// near it and must not move.
fn flat(asset: &Asset, patch: &Patch, free: &[f64]) -> Vec<(V3, V3)> {
    let skin = |v: usize| { let at = |a: &[f32]| [0, 1, 2].map(|k| a[3 * v + k] as f64); (sub(at(&asset.positions), [0.0, asset.ground, 0.0]), at(&asset.normals)) };
    let mut out: Vec<(V3, V3)> = patch.points.iter().map(|vs| skin(vs[0])).collect();
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for (p, _) in &out { for k in 0..3 { lo[k] = lo[k].min(p[k]); hi[k] = hi[k].max(p[k]); } }
    let more = 0.25 * len(sub(hi, lo));
    out.extend((0..free.len()).filter(|v| free[*v] <= 0.0).map(skin).filter(|(p, _)| (0..3).all(|k| p[k] > lo[k] - more && p[k] < hi[k] + more)));
    out
}

/// A shape for these moves of the patch.
fn written(skin: &[(V3, V3)], mut moves: Vec<V3>, within: f64, bend: Option<(V3, f64)>, track: Vec<[f64; 2]>, most: usize) -> Made {
    moves.resize(skin.len(), [0.0; 3]);
    let (m, off) = places(skin, &moves, within, most);
    Made { at: m.at, reach: m.reach, off, bend, track }
}

impl Made {
    /// As it is saved. One for both sides is written as it is on the left.
    fn value(&self, scope: Scope, bone: Option<&str>, asked: &Value, firm: &[Value]) -> Value {
        let right = scope == Scope::Both && bone.is_some_and(|b| b.ends_with("_R"));
        let side = if right { [-1.0, 1.0, 1.0] } else { [1.0; 3] };
        let rows: Vec<Vec<f64>> = self.at.iter().map(|m| m.iter().flat_map(|v| (0..3).map(|k| round_dp(v[k] * side[k], 5))).collect()).collect();
        let mut v = json!({"mend": asked, "moves": {"reach": self.reach, "at": rows}});
        if !firm.is_empty() { v["protect"] = json!(firm); }
        if scope == Scope::Both { v["pair"] = json!(true); }
        if let (Some((by, from)), Some(bone), true) = (self.bend, bone, scope != Scope::Clip) {
            let by = by.map(|x| round_dp(x.to_degrees(), 3));
            v["follow"] = json!({"bones": [if scope == Scope::Both { plain(bone) } else { bone }], "by": if right { [by[0], -by[1], -by[2]] } else { by }});
            if from > 0.0 { v["follow"]["from"] = json!(round_dp(from, 4)); }
        }
        v
    }
}

/// A bone without its side.
fn plain(bone: &str) -> &str { bone.strip_suffix("_L").or(bone.strip_suffix("_R")).unwrap_or(bone) }
/// The same bone on the other side.
fn other(bone: &str) -> Option<String> { bone.strip_suffix("_L").map(|n| format!("{n}_R")).or(bone.strip_suffix("_R").map(|n| format!("{n}_L"))) }

/// The recipe as a mesh with every clip it has.
struct Whole { whole: Recipe, asset: Asset, clips: Vec<Clip> }
impl Whole { fn clip(&self, name: &str) -> &Clip { self.clips.iter().find(|c| c.name == name).unwrap() } }

fn build(recipe: &Recipe, a: &Args) -> Result<Whole> {
    let whole = recipe.expanded()?.into_owned();
    let asset = gb_rig::assemble(&whole, &gb_rig::AssembleOptions { voxel: a.voxel, ..Default::default() })?;
    let mut clips = gb_motion::build_clips(&asset, &whole, None)?;
    // One that the recipe has and doesn't include can be asked for by name.
    if !clips.iter().any(|c| c.name == a.clip) { clips.extend(gb_motion::build_clips(&asset, &whole, Some(std::slice::from_ref(&a.clip)))?); }
    ensure!(clips.iter().any(|c| c.name == a.clip), "no clip is called {:?}", a.clip);
    Ok(Whole { whole, asset, clips })
}

/// The keys of a clip in this span, half way between them, and its two ends.
fn dense(clip: &Clip, span: (f64, f64)) -> Vec<f64> {
    let mut keys: Vec<f64> = clip.times.iter().map(|t| *t as f64).filter(|t| *t > span.0 + 1e-6 && *t < span.1 - 1e-6).chain([span.0, span.1]).collect();
    keys.sort_by(f64::total_cmp);
    let mut all: Vec<f64> = keys.iter().copied().chain(keys.windows(2).map(|w| 0.5 * (w[0] + w[1]))).collect();
    all.sort_by(f64::total_cmp);
    all
}

/// Every area that the recipe keeps as it is, for whatever reason. A mend keeps them too.
fn protected(recipe: &Value) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    let under = |k: &str| recipe[k].as_object().into_iter().flat_map(|o| o.values()).collect::<Vec<_>>();
    for owner in [&recipe["sculpt"]].into_iter().chain(["soft", "pads", "loose", "shapes"].into_iter().flat_map(under)) {
        for p in owner["protect"].as_array().into_iter().flatten() { if !out.contains(p) { out.push(p.clone()); } }
    }
    out
}

/// Less free where the recipe protects the skin, and where an eye, a claw or a plate sits on
/// it, or skin would come off its seat. Those parts keep their own shape.
fn hold(asset: &Asset, free: &mut [f64], enough: f64) {
    let lay = &asset.layout;
    let firm: Vec<_> = lay.soft.iter().flat_map(|s| &s.firm).chain(lay.pads.iter().flat_map(|p| &p.firm)).chain(lay.loose.iter().flat_map(|l| &l.firm))
        .chain(lay.shapes.iter().flat_map(|s| s.ops.iter().flat_map(|o| &o.protect).chain(s.moves.iter().flat_map(|m| &m.firm)))).chain(lay.sculpt.iter().flat_map(|o| &o.op.protect)).collect();
    let clay = asset.mesh_start.first().copied().unwrap_or(asset.vertex_count());
    let parts: Vec<u32> = asset.indices.chunks_exact(3).filter(|f| f.iter().any(|v| *v as usize >= clay)).flatten().copied().collect();
    let parts = (!parts.is_empty()).then(|| gb_core::bvh::Bvh::new(&asset.positions, &parts));
    let (near, far) = (2.0 * enough, 15.0 * enough);
    free.par_iter_mut().enumerate().filter(|x| *x.1 > 0.0).for_each(|(v, free)| {
        if v >= clay { *free = 0.0; return; }
        let at = [0, 1, 2].map(|k| asset.positions[3 * v + k] as f64);
        if let Some(h) = parts.as_ref().and_then(|p| p.closest(at, far, |_, _| true)) { *free *= smoothstep(near, far, h.t); }
        let p = asset.rests.get(v).copied().unwrap_or(sub(at, [0.0, asset.ground, 0.0]));
        for (m, band) in &firm { *free *= 1.0 - gb_clay::sculpt::weight(m.distance(p), *band); }
    });
}

/// Whether a shape's name is one that this id gives.
fn numbered(name: &str, id: &str) -> bool { name == id || name.strip_prefix(id).and_then(|n| n.strip_prefix('_')).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) }

/// Take out what an earlier run wrote for the same question, and say which those were. A shape
/// says itself that it was made here and for what. Any other of the same name is left alone.
fn without(given: &mut Value, ids: &[String], asked: &Value, most: usize) -> Result<Vec<String>> {
    let Some(shapes) = given.get_mut("shapes").and_then(Value::as_object_mut) else { return Ok(vec![]) };
    let same = |v: &Value| v["mend"] == *asked || v["pair"] == true && v["mend"]["clip"] == asked["clip"] && v["mend"]["bone"].as_str().and_then(other).is_some_and(|b| asked["bone"] == b.as_str());
    let own: Vec<String> = shapes.iter().filter(|(k, v)| ids.iter().any(|id| numbered(k, id)) && same(v)).map(|x| x.0.clone()).collect();
    shapes.retain(|k, _| !own.contains(k));
    for id in ids { for n in std::iter::once(id.clone()).chain((1..=most).map(|k| format!("{id}_{k}"))) {
        let Some(v) = shapes.get(&n) else { continue };
        let of = &v["mend"];
        if of.is_object() { bail!("/shapes/{n} was made for {} in {}, so it isn't replaced. Name this one with --id", of["bone"].as_str().or(of["between"].as_str()).unwrap_or("something else"), of["clip"].as_str().unwrap_or("another clip")); }
        bail!("/shapes/{n} was not made by motion mend, so it isn't replaced. Name this one with --id");
    } }
    if shapes.is_empty() { given.as_object_mut().unwrap().remove("shapes"); }
    Ok(own)
}

/// Take tracks of shapes out of the clips, of all of them or but one.
fn untrack(given: &mut Value, clip: Option<&str>, gone: &dyn Fn(&str) -> bool) {
    for (_, c) in given.pointer_mut("/motion/clips").and_then(Value::as_object_mut).into_iter().flatten().filter(|c| clip.is_none_or(|n| n == c.0)) {
        if let Some(t) = c.get_mut("tracks").and_then(Value::as_object_mut) { t.retain(|k, _| !k.strip_prefix("shape:").is_some_and(gone)); }
    }
}

/// The skin that a new shape is for, on one side.
struct Site { bone: Option<usize>, by: V3, patch: Patch, /// How deep it is in other skin as built.
    seat: Vec<f64> }

/// How the skin of a site is at a time, without the new shapes and with them.
struct Seen { t: f64, was: Wear, now: Wear, share: f64 }

/// Two builds of a recipe, without the new shapes and with them.
struct Compared<'a> { was: &'a Whole, now: &'a Whole, new: Vec<usize>, limit: f64, enough: f64, form: bool }

impl Compared<'_> {
    /// How much of the new shapes there is at most at this time.
    fn on(&self, clip: &Clip, t: f64) -> f64 { let w = clip.shape_weights(t, self.now.asset.shapes.len()); self.new.iter().map(|k| w[*k].abs()).fold(0.0, f64::max) }

    /// Whether the skin is anywhere else than without the new shapes. Soft skin and pads are
    /// worked out after them, so a dent can let go otherwise once they are off again.
    fn moves(&self, clip: &str, t: f64) -> bool {
        let (was, now) = (mend::Posed::new(&self.was.asset, Some(self.was.clip(clip)), t).skin, mend::Posed::new(&self.now.asset, Some(self.now.clip(clip)), t).skin);
        was.iter().zip(&now).any(|(a, b)| (a - b).abs() as f64 > 0.05 * self.enough)
    }

    /// The times of a clip at which the new shapes change the skin: all of them, or as many as
    /// `TIMES` with the one at which they are most on.
    fn when(&self, clip: &str) -> (Vec<f64>, usize) {
        let (name, clip) = (clip, self.now.clip(clip));
        let on: Vec<(f64, f64)> = dense(clip, (0.0, clip.duration)).into_par_iter().map(|t| (t, self.on(clip, t))).filter(|x| x.1 > 1e-3 || self.moves(name, x.0)).collect();
        let Some(top) = (0..on.len()).max_by(|a, b| on[*a].1.total_cmp(&on[*b].1).then(b.cmp(a))) else { return (vec![], 0) };
        let every = on.len().div_ceil(TIMES);
        ((0..on.len()).filter(|i| i % every == top % every).map(|i| on[i].0).collect(), on.len())
    }

    fn look(&self, s: &Site, clip: &str, t: f64) -> Seen {
        let asset = &self.was.asset;
        let (a, b) = (self.was.clip(clip), self.now.clip(clip));
        let (was, now) = (mend::Posed::new(asset, Some(a), t), mend::Posed::new(&self.now.asset, Some(b), t));
        let mut p = Poser::new(asset);
        let mut size = vec![[1.0; 3]; p.len()];
        a.sample(t, &mut p.q, &mut p.t, &mut size);
        // What other joints do to this skin is not for this shape to put right.
        let (without, share) = match s.bone {
            None => (Without { faces: vec![false; s.patch.faces.len()], points: s.seat.clone() }, 1.0),
            Some(b) => {
                let share = dot(turn(p.q[b]), s.by) / dot(s.by, s.by);
                p.q[b] = [0.0, 0.0, 0.0, 1.0];
                let (q, at) = p.world_all();
                (Without::new(&s.patch, asset, &mend::Posed::on(asset, asset.positions.clone(), q.into_iter().map(quat_to_mat3).collect(), at).skin), share)
            }
        };
        let joint = s.bone.map(|b| (asset.bones[b].rest, was.at[b]));
        let of = |x: &mend::Posed| wear(&s.patch, &mend::Posed { flat: was.flat.clone(), skin: x.skin.clone(), maps: vec![], at: vec![] }, &s.patch.take(&x.skin), joint, &without, self.form);
        Seen { t, was: of(&was), now: of(&now), share }
    }

    /// The skin that is moved into other skin in a clip, which it wasn't in as far before: at a
    /// time that is known for it, and through all of it.
    fn pushed(&self, f: &Found, clip: &str, known: Option<f64>) -> Vec<usize> {
        let Some(known) = known else { return vec![] };
        let (a, b) = (self.was.clip(clip), self.now.clip(clip));
        // Everything can be in the way of the new skin, and not only what it was made for.
        let all = Patch::new(&self.was.asset, &f.free, |_, _| true);
        let when = self.when(clip).0;
        let some: Vec<f64> = when.iter().copied().step_by(when.len().div_ceil(24)).chain([known]).collect();
        let mut out: Vec<usize> = some.into_par_iter().flat_map_iter(|t| {
            let (was, now) = (mend::Posed::new(&self.was.asset, Some(a), t).skin, mend::Posed::new(&self.now.asset, Some(b), t).skin);
            let (was, now) = (all.sits(&was), all.sits(&now));
            (0..was.len()).filter(|p| now[*p] > was[*p] + 0.5 * self.enough).flat_map(|p| all.points[p].iter().copied()).collect::<Vec<_>>()
        }).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Turn a final validator's actual triangle/face witness into new
    /// protected source-side vertices. Only a corner which the candidate
    /// actively displaced can cause a retry; its stationary collider is
    /// not sacrificed to make the check pass. Mirrored correction kernels
    /// map back to the source side by rest position.
    fn witness_vertices(&self,f:&Found,scope:Scope,clip:&str,t:f64,vertices:impl IntoIterator<Item=usize>)->Vec<usize>{
        let a=&self.was.asset;let b=&self.now.asset;
        if a.indices!=b.indices||a.positions!=b.positions{return vec![];}
        let (pa,_)=gb_motion::posed_skin(a,Some(self.was.clip(clip)),t);
        let (pb,_)=gb_motion::posed_skin(b,Some(self.now.clip(clip)),t);
        let weights=self.now.clip(clip).shape_weights(t,b.shapes.len());
        let twin=f.site.bone.and_then(|i|other(&a.bones[i].name));
        let pos=|v:usize|[0,1,2].map(|k|a.positions[3*v+k] as f64);
        let mut out=vec![];
        for v in vertices {
            if v>=a.vertex_count()||!(0..3).any(|k|(pa[3*v+k]-pb[3*v+k]).abs() as f64>0.01*self.enough){continue;}
            let(mut own,mut mirrored)=([0.;3],[0.;3]);
            for &k in &self.new{
                let d=scale(b.shapes[k].moves[v].map(f64::from),weights[k]);
                if scope==Scope::Both&&twin.is_some()&&twin.as_deref()==b.layout.shapes[k].mends.as_deref(){mirrored=add(mirrored,d);}
                else{own=add(own,d);}
            }
            if len(add(own,mirrored))<=1e-12{continue;}
            if len(own)>1e-12{out.push(v);}
            if len(mirrored)>1e-12{
                let p=pos(v);let target=[-p[0],p[1],p[2]];
                if let Some(j)=(0..a.vertex_count()).filter(|j|f.free[*j]>0.).map(|j|(j,len(sub(pos(j),target))))
                    .filter(|x|x.1<=4.*self.enough).min_by(|a,b|a.1.total_cmp(&b.1).then(a.0.cmp(&b.0))).map(|x|x.0){out.push(j);}
            }
        }
        out.sort_unstable();out.dedup();out
    }

    fn witness_corners(&self,f:&Found,scope:Scope,l:&Level,clip:&str,t:f64,spots:[Spot;2])->Vec<usize>{
        if l.mesh.indices!=self.was.asset.indices{return vec![];}
        let vertices=spots.iter().filter_map(|s|l.mesh.indices.get(3*s.face..3*s.face+3)).flatten().map(|&v|v as usize);
        self.witness_vertices(f,scope,clip,t,vertices)
    }

    fn fold_witness(&self,f:&Found,scope:Scope,s:&Site,clip:&str,t:f64)->Vec<usize>{
        let asset=&self.was.asset;
        let (a,b)=(self.was.clip(clip),self.now.clip(clip));
        let (was,now)=(mend::Posed::new(asset,Some(a),t),mend::Posed::new(&self.now.asset,Some(b),t));
        let mut p=Poser::new(asset);let mut size=vec![[1.;3];p.len()];
        a.sample(t,&mut p.q,&mut p.t,&mut size);
        let Some(j)=s.bone else{return vec![];};p.q[j]=QID;
        let (q,at)=p.world_all();
        let without=Without::new(&s.patch,asset,&mend::Posed::on(asset,asset.positions.clone(),q.into_iter().map(quat_to_mat3).collect(),at).skin);
        let vertices=mend::new_fold_vertices(&s.patch,&was.flat,&was.skin,&now.skin,&without);
        self.witness_vertices(f,scope,clip,t,vertices)
    }

    /// Whether it does harm. Past the bend up to which it holds it stays on, and need only not
    /// make things worse than they are there. `elsewhere` is not where it was worked out: the
    /// skin of the other side is cut a little otherwise, and may touch twice as deep.
    fn harms(&self, l: &Seen, elsewhere: bool) -> bool {
        if l.share <= self.limit + 0.02 { !no_worse(&l.was, &l.now, if elsewhere { 2.0 } else { 1.0 } * self.enough, room(self.form)) } else { l.now.pressed < 0.9 * l.was.pressed || l.now.into > l.was.into + { let more = room(self.form).1; (more.0 * self.enough).max(more.1 * l.was.into) } || l.now.folded > l.was.folded + 5e-3 }
    }
}

/// Write what was found into a copy of the recipe.
fn write_in(given: &mut Value, a: &Args, f: &Found, scope: Scope, names: &[String], asked: &Value, firm: &[Value]) {
    if given.get("shapes").is_none() { given["shapes"] = json!({}); }
    for (n, m) in names.iter().zip(&f.made) { given["shapes"][n] = m.value(scope, a.bone.as_deref(), asked, firm); }
    if scope != Scope::Clip { return; }
    if !given["motion"]["clips"].is_object() { given["motion"]["clips"] = json!({}); }
    let spec = &mut given["motion"]["clips"][a.clip.as_str()];
    if !spec.is_object() { *spec = json!({}); }
    // Authored track times are seconds.
    if spec.get("tracks").is_none() { spec["tracks"] = json!({}); }
    for (n, m) in names.iter().zip(&f.made) { spec["tracks"][format!("shape:{n}")] = json!(m.track.iter().map(|[t, w]| json!([round_dp(*t, 5), round_dp(*w, 4)])).collect::<Vec<_>>()); }
}

pub fn command(path: &Path, a: &Args, out: Option<&Path>) -> Result<Value> {
    let began = std::time::Instant::now();
    ensure!(path.extension().is_none_or(|e| e != "glb"), "motion mend changes a recipe, and {} is an exported file. Give it the recipe that made this", path.display());
    ensure!(a.bone.is_some() != a.between.is_some(), "{USAGE}\nName the joint that bends, or the two parts that press together");
    let source = Recipe::load(path)?;
    ensure!(a.between.is_none() || source.get("motion")["clips"][&a.clip].get("blend").is_none(),
        "clip-specific correction cannot add tracks to a blend: mend its declared sources or author an independent clip");
    let what = a.bone.clone().unwrap_or_else(|| a.between.clone().unwrap());
    let asked = json!({"clip": a.clip, (if a.bone.is_some() { "bone" } else { "between" }): what});
    // A shape for both sides has the name of the joint without its side.
    let named = |what: &str| format!("mend_{}", what.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect::<String>());
    let ids: Vec<String> = match &a.id { Some(id) => vec![id.clone()], None if a.bone.is_some() && plain(&what) != what => vec![named(plain(&what)), named(&what)], None => vec![named(&what)] };
    ensure!(ids.iter().all(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')), "--id is letters, digits and _");
    let mut clean = source.0.clone();
    let gone = without(&mut clean, &ids, &asked, a.shapes)?;
    untrack(&mut clean, Some(&a.clip), &|n| gone.iter().any(|g| g == n));
    // Another clip may have a track of an earlier shape, which is read again when there is a new one.
    let mut bare = clean.clone();
    untrack(&mut bare, None, &|n| gone.iter().any(|g| g == n));
    let base = Recipe::from_value(bare)?;
    let was = build(&base, a)?;
    let (asset, recipe, clip) = (&was.asset, &was.whole, was.clip(&a.clip));
    let unit = gb_game::resolve_scale(asset, recipe, None)?.meters_per_unit;
    let height = { let (lo, hi) = asset.bounds(); hi[1] - lo[1] };
    let enough = 2e-3 * height;
    let span = (a.from.unwrap_or(0.0).max(0.0), a.to.unwrap_or(clip.duration).min(clip.duration));
    ensure!(span.0 < span.1, "{} is {:.3} s long, which leaves nothing between --from and --to", a.clip, clip.duration);
    let times = dense(clip, span);
    let mut start = json!({"recipe": path, "clip": a.clip, "id": ids[0], "fits": false});
    let case = Case { a, asset, clip, recipe, times: &times, enough, unit, all: Default::default() };
    let firm = protected(&source.0);
    let bad = |w: &Wear| score(w, enough);

    // Every pair of parts is measured as motion touch does, in every clip that has the shape.
    let shown = Shown { from: From::Clay(Box::new(asset.clone()), vec![]), built: Built { carriers: Default::default(), rows: rows(&base), onto: Some(onto(&asset.layout, recipe).into_iter().map(|p| (asset.regions[p[0]].clone(), asset.regions[p[1]].clone())).collect()) }, bones: asset.bones.iter().map(|b| Bone { name: b.name.clone(), parent: b.parent }).collect(), unit: 1.0 };
    let l = shown.level(0)?;
    let names: Vec<String> = was.clips.iter().map(|c| c.name.clone()).collect();
    let (mut meant, _) = held(recipe, &names);
    meant.extend(Meant::read(recipe)?);
    let said: Said = meant.iter().map(|m| Ok((m, pairs(&l, &m.between[0], &m.between[1]).with_context(|| format!("{}/between", m.path))?))).collect::<Result<_>>()?;
    let mut every: Option<Vec<Two>> = None;

    // A shape that does harm at a deep bend may be right up to a lesser one.
    let mut most = STEPS;
    // Skin that a try pushed into other skin, which the next one holds.
    let (mut spared, mut tries): (Vec<usize>, usize) = (vec![], 0);
    let (mut report, given, now, f, worst) = 'work: loop {
        let mut report = start.clone();
        let Some(f) = (match &a.bone { Some(b) => case.bend(b, most, &spared, &mut report)?, None => case.meet(a.between.as_ref().unwrap(), &base, &spared, &mut report)? }) else { report["seconds"] = json!(round_dp(began.elapsed().as_secs_f64(), 2)); return Ok(report); };
        // The same joint of the other side is put right with it, if the two are alike.
        let scopes: &[Scope] = if a.between.is_some() { &[Scope::Clip] } else if f.twin.is_some() { &[Scope::Both, Scope::Side, Scope::Clip] } else { &[Scope::Side, Scope::Clip] };
        for &scope in scopes {
            // As it is saved, built again and measured in every clip.
            let id = if scope == Scope::Both { &ids[0] } else { &ids[ids.len() - 1] };
            let names: Vec<String> = (0..f.made.len()).map(|k| if f.made.len() == 1 { id.clone() } else { format!("{id}_{}", k + 1) }).collect();
            let mut given = clean.clone();
            untrack(&mut given, None, &|n| gone.iter().any(|g| g == n) && !names.iter().any(|m| m == n));
            ensure!(scope != Scope::Clip || given["motion"]["clips"][&a.clip].get("copy").is_none(),
                "clip-specific correction cannot add tracks to a copy: mend its declared source or author an independent clip");
            ensure!(scope != Scope::Clip || given["motion"]["clips"][&a.clip].get("blend").is_none(),
                "clip-specific correction cannot add tracks to a blend: mend its declared sources or author an independent clip");
            write_in(&mut given, a, &f, scope, &names, &asked, &firm);
            let now = build(&Recipe::from_value(given.clone())?, a)?;
            let new: Vec<usize> = now.asset.layout.shapes.iter().enumerate().filter(|(_, s)| names.iter().any(|n| s.name == *n || other(&s.name).is_some() && plain(&s.name) == n)).map(|x| x.0).collect();
            let two = Compared { was: &was, now: &now, new, limit: f.limit, enough, form: f.form };
            let mut sites: Vec<&Site> = vec![&f.site];
            if scope == Scope::Both { sites.extend(&f.twin); }

            // In this clip, where it was asked for: is the skin better, and nowhere worse?
            let (when, _) = two.when(&a.clip);
            let looks: Vec<Seen> = when.par_iter().map(|t| two.look(&f.site, &a.clip, *t)).collect();
            let asked_for: Vec<&Seen> = looks.iter().filter(|l| l.t >= span.0 - 1e-6 && l.t <= span.1 + 1e-6).collect();
            let mut within: Vec<&Seen> = asked_for.iter().copied().filter(|l| l.share <= f.limit + 0.02).collect();
            // A pose that is held is never bent less. The shape is all on there, so it has to help there.
            let past = within.is_empty() && !asked_for.is_empty();
            if past {
                within = asked_for;
                let deg = |x: f64| json!(round_dp(x * len(f.site.by).to_degrees(), 1));
                let (lo, hi) = within.iter().fold((f64::MAX, f64::MIN), |x, l| (x.0.min(l.share), x.1.max(l.share)));
                report["holdsTo"]["clip"] = json!([deg(lo), deg(hi)]);
                report["holdsTo"]["look"] = json!("The clip never bends it less than the shape holds to. So it is measured as it is held there, with the whole shape on.");
            }
            let Some(worst) = within.iter().max_by(|a, b| bad(&a.was).total_cmp(&bad(&b.was)).then(a.share.total_cmp(&b.share))) else { bail!("the shape for {what} isn't on at any time that was looked at in {}. Look at a longer part with --from and --to", a.clip) };
            // What this joint's skin is still in is the doing of others too, and is told of below.
            let left = |l: &Seen| if a.bone.is_some() { l.was.into.min(l.now.into) / (10.0 * enough) } else { 0.0 };
            let (sum_was, sum_now) = within.iter().fold((0.0, 0.0), |s, l| (s.0 + bad(&l.was) - left(l), s.1 + bad(&l.now) - left(l)));
            let astray = looks.iter().filter(|l| two.harms(l, false)).max_by(|a, b| bad(&a.now).total_cmp(&bad(&b.now)));
            let met = a.bone.is_some() || within.iter().all(|l| l.now.into <= enough.max(0.5 * l.was.into));
            // How far it moves any skin but that of its joints, all on.
            let own = |v: usize| f.free[v] > 0.0 || scope == Scope::Both && f.other[v] > 0.0;
            let far = (0..f.free.len()).filter(|v| !own(*v)).map(|v| two.new.iter().map(|k| now.asset.shapes[*k].moves.get(v).map_or(0.0, |m| len(m.map(|x| x as f64)))).sum()).fold(0.0, f64::max);
            // How far what shows is off the clay at the furthest bend it is for, in both builds. A shape
            // that plays in this clip only is there by what the clip gives at that time.
            let end = within.iter().max_by(|a, b| a.share.total_cmp(&b.share)).unwrap();
            let (at, on): (f64, Vec<(usize, f64)>) = if scope == Scope::Clip { let w = now.clip(&a.clip).shape_weights(end.t, now.asset.shapes.len()); (end.share, two.new.iter().map(|k| (*k, w[*k])).collect()) } else { (if past { end.share } else { f.limit }, vec![]) };
            let off = f.clay.as_ref().zip(f.site.bone).map(|(c, b)| {
                let by = scale(f.site.by, at);
                let by = quat_axis_angle(norm(by), len(by));
                let bent = c.bent(sub(asset.bones[b].rest, [0.0, asset.ground, 0.0]), by);
                let skin = |w: &Whole, on: &[(usize, f64)]| f.site.patch.take(&alone(&w.asset, a.bone.as_ref().unwrap(), b, by, on).skin);
                let (was, now) = (skin(&was, &[]), skin(&now, &on));
                (bent.off(&f.site.patch, &was, &now, asset.ground), [f.site.patch.uneven(&was), f.site.patch.uneven(&now)])
            });
            let lumps = f.form && off.is_some_and(|o| lumpy(o.1[0], o.1[1]));
            let (off, uneven) = (off.map(|o| o.0), off.map(|o| o.1));
            let kept = f.form && off.flatten().is_some_and(|o| o.away <= AWAY && o.now <= 0.65 * o.was);
            // A shape that is far from what was asked is another shape, and only good by luck.
            let close = f.made.iter().all(|m| m.off <= (0.35 * f.most).max(enough));
            // Past where it was worked out, sounder skin alone may be luck: the form has to be nearer as well.
            let good = !lumps && met && close && astray.is_none() && (kept || sum_now < 0.6 * sum_was && !(past && f.form)) && far <= enough + 0.1 * f.most;

            report["time"] = json!(r(worst.t));
            report["before"] = told(&worst.was, unit);
            report["after"] = told(&worst.now, unit);
            if let Some(l) = looks.iter().filter(|l| l.share > f.limit + 0.02).max_by(|a, b| a.share.total_cmp(&b.share)) { report["pastIt"] = json!({"time": r(l.t), "before": told(&l.was, unit), "after": told(&l.now, unit)}); }
            if let Some(o) = off {
                let deg = round_dp(at * len(f.site.by).to_degrees(), 1);
                report["offClay"] = match o {
                    Some(o) => json!({"beforeM": r(o.was * unit), "afterM": r(o.now * unit), "deg": deg, "turnedAway": round_dp(o.away, 3)}),
                    None => json!({"deg": deg, "unknown": "none of this skin shows there"}),
                };
            }
            if let Some(u) = uneven.filter(|_| f.form) { report["offClay"]["unevenDeg"] = json!(u.map(|x| round_dp(x, 1))); }
            if f.form { report["leaves"] = json!({"share": round_dp(f.hidden, 2), "look": "This much of the skin round the joint lies in the crease, or where limb and body are one, and is left to the bones. The shape gives the rest the form of the clay."}); }
            else if off.flatten().is_some_and(|o| o.now > LOST * enough) { report["formToo"] = json!("The skin is sounder with this shape, but what shows is still off the form it was built with (offClay). To give it that instead, run this again with --form."); }
            report["shapes"] = json!(names.iter().zip(&f.made).map(|(n, m)| { let v = &given["shapes"][n]; let mut row = json!({"shape": n, "places": m.at.len(), "reachM": r(m.reach * unit), "offM": r(m.off * unit)}); if v.get("follow").is_some() { row["follow"] = v["follow"].clone(); } else { row["keys"] = json!(m.track.len()); } row }).collect::<Vec<_>>());
            report["mostM"] = json!(r(f.most * unit));
            report["plays"] = json!(match scope { Scope::Both => "in every clip that bends it, on both sides", Scope::Side => "in every clip that bends it", Scope::Clip => "in this clip only" });

            // Anywhere else it plays, and between any two parts: does it do harm?
            let (mut harm, mut deeper): (Option<Value>, Vec<Value>) = (None, vec![]);
            let mut witness_vertices=vec![];
            let mut here = !good;
            let mut checked = vec![json!({"clip": a.clip, "times": looks.len(), "from": r(when[0]), "to": r(when[when.len() - 1])})];
            if let Some(l) = astray.filter(|_| !good) { harm = Some(json!({"clip": a.clip, "time": r(l.t), "before": told(&l.was, unit), "after": told(&l.now, unit)})); }
            if good {
                let every = every.get_or_insert_with(|| {
                    let patches = Patches::default();
                    let (sides, _) = super::clear::every_two(&l, said.iter().flat_map(|s| &s.1));
                    sides.into_par_iter().filter_map(|s| { let pair = pair_up(&l, &patches, &s, None).ok()?; let judge = judge(&s, Some(&pair), &said, 1.0, enough); Some(Two { sides: s, pair, judge }) }).collect()
                });
                for name in std::iter::once(&a.clip).chain(was.clips.iter().map(|c| &c.name).filter(|n| **n != a.clip)) {
                    let (when, of) = two.when(name);
                    if when.is_empty() { continue; }
                    if *name != a.clip { checked.push(json!({"clip": name, "times": when.len(), "from": r(when[0]), "to": r(when[when.len() - 1])})); }
                    if when.len() < of { checked.last_mut().unwrap()["of"] = json!(of); }
                    let skin = |w: &Whole, t: f64| { let (p, n) = gb_motion::posed_skin(&w.asset, Some(w.clip(name)), t); Posed::new(p, n) };
                    let (worse, folds) = super::clear::kept::compare(&l, every, enough, name, [&|t| skin(&was, t), &|t| skin(&now, t)], &when, &|_, _| false);
                    let pair = |i: usize| json!([every[i].sides[0].name, every[i].sides[1].name]);
                    if let Some(w) = worse.iter().max_by(|a, b| (a.now - a.was).total_cmp(&(b.now - b.was))) {
                        harm = Some(json!({"clip": name, "time": r(w.t), "between": pair(w.pair), "wrong": w.what, "beforeM": r(w.was * unit), "afterM": r(w.now * unit)}));
                        if tries<SPARED && *name==a.clip {
                            if let Some(spots)=w.spots {witness_vertices=two.witness_corners(&f,scope,&l,name,w.t,spots);}

                        }
                    }
                    // Where two are one skin, how deep a fold is can't be told well, so it is only said.
                    deeper.extend(folds.iter().map(|w| json!({"clip": name, "time": r(w.t), "between": pair(w.pair), "beforeM": r(w.was * unit), "afterM": r(w.now * unit)})));
                    for (k, s) in sites.iter().enumerate() {
                        if harm.is_some() || k == 0 && *name == a.clip { continue; }
                        let seen: Vec<Seen> = when.par_iter().map(|t| two.look(s, name, *t)).collect();
                        if let Some(l) = seen.iter().filter(|l| two.harms(l, true)).max_by(|a, b| bad(&a.now).total_cmp(&bad(&b.now))) {
                            harm = Some(json!({"clip": name, "time": r(l.t), "bone": asset.bones[s.bone.unwrap()].name, "before": told(&l.was, unit), "after": told(&l.now, unit)}));
                            if tries<SPARED&&*name==a.clip&&scope==Scope::Both&&k==1&&l.now.folded>l.was.folded+1e-3 {
                                witness_vertices=two.fold_witness(&f,scope,s,name,l.t);
                            }
                        }
                        // On this side it would do the same however the shape is told where to play.
                        here |= harm.is_some() && *name == a.clip && k == 0;
                    }
                    if harm.is_some() { break; }
                }
            }
            report["checked"] = json!({"clips": checked, "elsewhereM": r(far * unit)});
            // One that is written and not included isn't built, so nothing is known of it.
            let left: Vec<&String> = given["motion"]["clips"].as_object().into_iter().flatten().map(|x| x.0).filter(|n| !was.clips.iter().any(|c| c.name == **n)).collect();
            if !left.is_empty() { report["checked"]["not"] = json!(left); }
            if good && harm.is_none() {
                report["id"] = json!(id);
                if !deeper.is_empty() { report["foldsDeeper"] = json!({"pairs": deeper, "next": "Their skin folds deeper beside their join. Look there in the pictures, and take out the places round it if it shows."}); }
                if let Some(l) = within.iter().filter(|l| l.now.into > 2.0 * enough).max_by(|a, b| a.now.into.total_cmp(&b.now.into)) {
                    report["stillInto"] = json!({"byM": r(l.now.into * unit), "time": r(l.t), "look": if a.bone.is_some() { "Other joints press this skin into other skin in this clip. See motion touch, then motion clear, or motion mend with --between" } else { "The rest is too much for a shape. Turn the joints a little with motion clear" }});
                }
                report["fits"] = json!(true);
                report["next"] = json!(if out.is_some() { "Look at the pictures, then draw the clip with try. The shape is in the candidate's shapes: move, remove or add places, or change how it comes on." } else { "Add --out DIR to save this as a copy of the recipe with pictures of both." });
                let worst = worst.t;
                break 'work (report, given, now, f, worst);
            }
            report["worseAt"] = json!(harm);
            if good && tries < SPARED {
                let mut deeper = two.pushed(&f, &a.clip, harm.as_ref().filter(|h| h["clip"] == a.clip.as_str()).and_then(|h| h["time"].as_f64()));
                deeper.extend(witness_vertices);
                deeper.sort_unstable();deeper.dedup();deeper.retain(|v|!spared.contains(v));
                if !deeper.is_empty() { tries += 1; spared.extend(deeper); continue 'work; }
            }
            if here || scope == Scope::Clip {
                let because = if !close { "the shapes come too far from what is needed (offM, of mostM)" } else if !met { "the parts still go into each other by more than half as far" } else if far > enough + 0.1 * f.most { "it moves other skin (elsewhereM)" } else if lumps { "it leaves the skin lumpy (unevenDeg)" } else if past { "the shape could only be worked out for a smaller bend (holdsTo) than the clip ever has (clip), and does too little for the form there" } else { "it puts too little right" };
                if a.bone.is_some() && f.held > STEPS / 3 + 1 {
                    // Why the furthest bend that was tried wouldn't do, for when a lesser one is all there is.
                    if !report["stopped"].is_null() { start["stopped"] = report["stopped"].clone(); } else if start["stopped"].is_null() {
                        start["stopped"] = json!({"deg": round_dp(f.limit * len(f.site.by).to_degrees(), 1), "because": [harm.as_ref().map_or(because, |_| "the whole shape does harm (worseAt)")], "before": report["before"], "after": report["after"], "offClay": report["offClay"]});
                        if harm.is_some() { start["stopped"]["worseAt"] = json!(harm); }
                        if !report["leaves"].is_null() { start["stopped"]["leaves"] = report["leaves"]["share"].clone(); }
                    }
                    most = f.held - 2;
                    continue 'work;
                }
                report["plays"] = json!("nowhere");
                if harm.is_none() { report["because"] = json!(because); }
                report["next"] = json!(format!("No shape of at most {} places puts this right{}, so nothing was written. {} Allow more steps with --shapes, look at a shorter part with --from and --to, or draw a shape by hand: globberator describe --field shapes.", if f.form { FORMED } else { PLACES }, if good { " without harm elsewhere (worseAt)" } else { "" }, f.instead));
                report["seconds"] = json!(round_dp(began.elapsed().as_secs_f64(), 2));
                return Ok(report);
            }
            report["narrowed"] = json!({"from": if scope == Scope::Both { "both sides" } else { "every clip" }, "because": harm, "next": "It does harm there, so it is kept from there. To have it there too, put that clip or that side right first and run this again."});
            report.as_object_mut().unwrap().remove("worseAt");
        }
        unreachable!("the last scope returns or goes on");
    };
    let (next, played) = (&now.asset, now.clip(&a.clip));
    let (fits, half) = (true, f.half);
    if let (true, Some(dir)) = (fits, out) {
        gb_core::file_access::create_dir_all(dir)?;
        let write = |name: &str, v: &Value| -> Result<std::path::PathBuf> { let p = dir.join(name); gb_core::file_access::write(&p, crate::jsfmt::pretty(v) + "\n")?; Ok(p) };
        report["candidate"] = json!(write("recipe.json", &given)?);
        let mut ops = vec![json!({"op": "set", "path": "shapes", "value": given["shapes"]})];
        for (name, spec) in given["motion"]["clips"].as_object().into_iter().flatten().filter(|(n, c)| source.0["motion"]["clips"][n.as_str()] != **c) { ops.push(json!({"op": "set", "path": format!("motion.clips.{name}"), "value": spec})); }
        report["ops"] = json!(write("ops.json", &json!(ops))?);
        let cam = crate::render::joint_camera(asset, &f.look)?;
        let draw = |asset: &Asset, clip: &Clip, t: f64| -> Result<Image> { let src = crate::render::Source::Asset { asset: asset.clone(), clips: vec![clip.clone()], scenes:Default::default(),mpu:1. }; crate::render::render_at(&src, &cam, Some(&a.clip), t, &crate::render::RenderArgs { width: 700, height: 600, ..Default::default() }) };
        let mut tiles = vec![];
        for t in [half, worst] { for (name, a, c) in [("before", asset, clip), ("after", next, played)] { tiles.push((format!("{name} {t:.3}s"), draw(a, c, t)?)); } }
        let sheet = dir.join("mend.png");
        contact_sheet(&tiles, 2, None)?.save(&sheet)?;
        report["sheet"] = json!(sheet);
        write("mend.json", &report)?;
    }
    report["seconds"] = json!(round_dp(began.elapsed().as_secs_f64(), 2));
    Ok(report)
}

/// What was worked out, before it is built.
struct Found { held: usize, made: Vec<Made>, site: Site, /// The same on the other side, if it is alike.
    twin: Option<Site>, free: Vec<f64>, other: Vec<f64>, /// The share of the bend up to which it holds.
    limit: f64, half: f64, most: f64, look: String, /// The clay it was cut from, where that can be bent, whether the shape is for what shows
    /// alone, and how much of the skin doesn't.
    clay: Option<mend::Clay>, form: bool, hidden: f64, instead: &'static str }

struct Case<'a> { a: &'a Args, asset: &'a Asset, clip: &'a Clip, recipe: &'a Recipe, times: &'a [f64], enough: f64, unit: f64, /// How many steps can be put right for all of the skin, once that is known.
    all: std::sync::OnceLock<usize> }

/// What the skin round a joint needs at each step of its bend, for as long as it can be put right;
/// how each step was and is; how far the skin that shows was off its form; and how little
/// of a move the bones leave.
struct Gone { needs: Vec<Vec<V3>>, seen: Vec<(Wear, Wear)>, lost: Vec<f64>, left: f64,
    /// The first step that can't, and why.
    stop: Option<Stop> }

/// A step of a bend that no shape was found for: what the best one does there, and what was wrong with it.
struct Stop { step: usize, was: Wear, now: Wear, off: Option<mend::Off>, uneven: [f64; 2], why: Vec<&'static str> }

/// The skin with this joint alone turned. A shape on a joint comes on with it in every clip, so it
/// must not answer to how the others stand in one. What comes on with it already is there by as
/// much as it would be now.
/// `on` are shapes that play in a clip, with how much of each there is.
fn alone(asset: &Asset, name: &str, b: usize, by: Quat, on: &[(usize, f64)]) -> mend::Posed {
    let mut p = Poser::new(asset);
    p.q[b] = by;
    let (q, at) = p.world_all();
    let mut flat = asset.positions.clone();
    for (s, l) in asset.shapes.iter().zip(&asset.layout.shapes) {
        let Some(f) = l.follow.as_ref().filter(|f| f.bones.iter().any(|n| n == name)) else { continue };
        let w = ((dot(turn(by), f.by) / dot(f.by, f.by) - f.from) / (1.0 - f.from)).clamp(0.0, 1.0) as f32;
        if w != 0.0 { for (p, d) in flat.iter_mut().zip(s.moves.iter().flatten()) { *p += d * w; } }
    }
    for (k, w) in on { for (p, d) in flat.iter_mut().zip(asset.shapes[*k].moves.iter().flatten()) { *p += d * *w as f32; } }
    mend::Posed::on(asset, flat, q.into_iter().map(quat_to_mat3).collect(), at)
}

impl Case<'_> {
    fn pose(&self, t: f64) -> Poser { let mut p = Poser::new(self.asset); let mut s = vec![[1.0; 3]; p.len()]; self.clip.sample(t, &mut p.q, &mut p.t, &mut s); p }

    /// Hold some of the skin, and less and less of what is round it.
    fn spare(&self, free: &mut [f64], held: &[usize]) {
        if held.is_empty() { return; }
        let reach = 20.0 * self.enough;
        for (f, d) in free.iter_mut().zip(mend::along(self.asset, held, reach)) { *f *= smoothstep(0.0, reach, d); }
    }

    /// How far what shows of this skin is off its form with the joint bent, and only what shows of it,
    /// with or without what is `buried` in other skin.
    fn open(&self, free: &[f64], patch: &Patch, clay: &mend::Clay, name: &str, b: usize, by: Quat, buried: bool) -> (Option<f64>, Vec<f64>) {
        let ground = self.asset.ground;
        let bent = clay.bent(sub(self.asset.bones[b].rest, [0.0, ground, 0.0]), by);
        let skin = alone(self.asset, name, b, by, &[]).skin;
        let at = patch.take(&skin);
        let mut open = vec![0.0; free.len()];
        // Nor does skin show that has gone into other skin, as an arm that hangs into the side.
        let sunk = if buried { vec![0.0; patch.points.len()] } else { Patch::new(self.asset, free, |_, _| true).sits(&skin) };
        let much: Vec<f64> = bent.shows(patch, &at, ground).into_iter().zip(sunk).map(|(s, d)| s * (1.0 - smoothstep(self.enough, 4.0 * self.enough, d))).collect();
        for (vs, s) in patch.points.iter().zip(patch.faded(&much)) { for v in vs { open[*v] = free[*v] * s; } }
        (bent.off(patch, &at, &at, ground).map(|o| o.was), open)
    }

    /// What the skin round `b` needs as that joint alone bends, a step at a time for as long as it
    /// can be put right. With `form`, all that counts is that what shows keeps the form of the clay.
    fn gone_through(&self, name: &str, b: usize, whole: Quat, most: usize, patch: &Patch, clay: Option<&mend::Clay>, form: bool) -> Gone {
        let asset = self.asset;
        let without = Without { faces: vec![false; patch.faces.len()], points: patch.sits(&asset.positions) };
        let (mut carry, mut needs, mut seen) = (vec![[0.0; 3]; patch.points.len()], vec![vec![[0.0; 3]; patch.points.len()]], vec![]);
        let mut lost = vec![];
        let mut left: f64 = 1.0;
        let (mut held, mut stop) = (0, None);
        for k in 1..=most {
            let x = k as f64 / STEPS as f64;
            let by = quat_slerp([0.0, 0.0, 0.0, 1.0], whole, x);
            let pose = alone(asset, name, b, by, &[]);
            let joint = Some((asset.bones[b].rest, pose.at[b]));
            let moved = |carry: &[V3]| { let mut flat = pose.flat.clone(); for (vs, d) in patch.points.iter().zip(carry) { for v in vs { for k in 0..3 { flat[3 * v + k] += d[k] as f32; } } } patch.take(&pose.on_bones(asset, &flat)) };
            let was = patch.take(&pose.skin);
            let bent = clay.map(|c| c.bent(sub(asset.bones[b].rest, [0.0, asset.ground, 0.0]), by));
            let to = settle(patch, &pose, joint, &without.points, bent.as_ref().map(|c| (c, asset.ground)), form, moved(&carry));
            let back: Vec<(V3, f64)> = (0..to.len()).map(|i| pose.back(asset, patch.points[i][0], sub(to[i], was[i]))).collect();
            let next: Vec<V3> = patch.even(back.iter().map(|b| b.0).collect(), if clay.is_some() { EVEN } else { 0 });
            let got = moved(&next);
            let (before, after) = (wear(patch, &pose, &was, joint, &without, form), wear(patch, &pose, &got, joint, &without, form));
            let off = bent.as_ref().and_then(|c| c.off(patch, &was, &got, asset.ground));
            let better = if form { off.is_some_and(|o| o.away <= AWAY && o.now <= (0.6 * o.was).max(0.5 * self.enough)) } else { !spoiled(&before, self.enough) || score(&after, self.enough) <= 0.6 * score(&before, self.enough) };
            let mut why = wrong(&before, &after, self.enough, room(form));
            if form && lumpy(patch.uneven(&was), patch.uneven(&got)) { why.push("it leaves the skin lumpy (unevenDeg)"); }
            let sound = why.is_empty();
            if !better { why.push(match off { _ if !form => "it puts too little right", None => "none of the skin shows there", Some(o) if o.away > AWAY => "it turns skin that shows into the crease (turnedAway)", _ => "what shows comes too little nearer to the clay (offClay)" }); }
            if !sound || !better {
                if stop.is_none() { stop = Some(Stop { step: k, was: before, now: after, off, uneven: [patch.uneven(&was), patch.uneven(&got)], why }); }
                // One that is only no nearer the clay does no harm on the way to a bend at which it is.
                if !sound || !form { break; }
            } else { held = k; if form { stop = None; } }
            left = back.iter().zip(&patch.free).filter(|x| *x.1 > 0.5).map(|b| b.0.1).fold(left, f64::min);
            carry = next;
            needs.push(carry.clone());
            seen.push((before, after));
            lost.push(off.map_or(0.0, |o| o.was));
        }
        needs.truncate(held + 1);
        seen.truncate(held);
        lost.truncate(held);
        Gone { needs, seen, lost, left, stop }
    }

    /// The skin round a joint, from a little of its worst bend to all of it.
    fn bend(&self, name: &str, most: usize, spared: &[usize], report: &mut Value) -> Result<Option<Found>> {
        let (a, asset) = (self.a, self.asset);
        let b = *asset.bone_index.get(name).with_context(|| format!("no bone is called {name:?}. There are {}", asset.bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>().join(", ")))?;
        ensure!(asset.bones[b].parent.is_some(), "{name} is the root, which has no joint above it");
        report["bone"] = json!(name);
        let turns: Vec<V3> = self.times.iter().map(|t| turn(self.pose(*t).q[b])).collect();
        let far = (0..turns.len()).max_by(|x, y| len(turns[*x]).total_cmp(&len(turns[*y])).then(y.cmp(x))).unwrap();
        let (t, by) = (self.times[far], turns[far]);
        report["bends"] = json!({"deg": round_dp(len(by).to_degrees(), 2), "time": r(t)});
        ensure!(len(by) >= 5f64.to_radians(), "{name} turns {:.1} degrees at most in {}, which spoils no skin. Name the joint that bends, or the time with --from and --to", len(by).to_degrees(), a.clip);
        let past = ranges(self.recipe, asset)?[b].past(self.pose(t).q[b]).into_iter().fold(0.0, f64::max);
        if past > 0.5 { report["first"] = json!(format!("{name} is bent {past:.1} degrees past its limit at {t:.3}s. Put the clip right first: a shape would only hide it.")); }
        let (mut free, two) = around_joint(asset, b);
        hold(asset, &mut free, self.enough);
        let area = free.clone();
        self.spare(&mut free, spared);
        let whole = self.pose(t).q[b];
        let share = |v: &V3| dot(*v, by) / dot(by, by);
        // Up to where it holds, and evenly through the bend.
        let looks = |limit: f64| -> Vec<usize> {
            let mut l: Vec<usize> = (1..=24).filter_map(|k| { let x = limit * k as f64 / 24.0; (0..turns.len()).filter(|i| share(&turns[*i]) <= limit + 0.02).min_by(|p, q| (share(&turns[*p]) - x).abs().total_cmp(&(share(&turns[*q]) - x).abs())) }).collect();
            l.sort_unstable();
            l.dedup();
            l
        };
        let mut held = false;
        // Once for all of the skin, and if that can't be put right through the whole bend, for what
        // shows alone. The crease of a limb that comes down on the body is out of sight.
        let mut work = |mut free: Vec<f64>, form: bool| -> Result<(Patch, Gone, Vec<f64>, Option<mend::Clay>)> { let mut again = 0; loop {
            let own: Vec<bool> = two.iter().map(|x| *x > 0.5).collect();
            let patch = Patch::new(asset, &free, move |a, b| own[a] && own[b]);
            ensure!(patch.points.len() > 8, "no skin bends at {name}: every place near it goes with one bone, is protected, or carries a part");
            let clay = mend::Clay::new(asset, &patch, b);
            // Fewer steps for all of the skin come out the same, so they aren't gone through again.
            let most = if form { most } else if self.all.get().is_some_and(|n| *n < most) { 0 } else { most };
            let gone = self.gone_through(name, b, whole, most, &patch, clay.as_ref().filter(|_| form), form);
            again += 1;
            if again > 3 || gone.seen.is_empty() { return Ok((patch, gone, free, clay)); }
            let Gone { needs, seen, .. } = &gone;
            // In the clip this skin may lie against something that isn't there when the joint bends
            // alone. What the shape would push further into it is held, and it is worked out again.
            let all = Patch::new(asset, &free, |_, _| true);
            let deeper: Vec<usize> = looks(seen.len() as f64 / STEPS as f64).into_par_iter().flat_map_iter(|i| {
                let pose = mend::Posed::new(asset, Some(self.clip), self.times[i]);
                let x = (share(&turns[i]).max(0.0) * STEPS as f64).min(seen.len() as f64);
                let k = (x as usize).min(seen.len() - 1);
                let mut flat = pose.flat.clone();
                for (p, vs) in patch.points.iter().enumerate() { let d = lerp3(needs[k][p], needs[k + 1][p], x - k as f64); for v in vs { for c in 0..3 { flat[3 * v + c] += d[c] as f32; } } }
                let (was, now) = (all.depths(&pose.skin, &patch.take(&pose.skin)), all.depths(&pose.skin, &patch.take(&pose.on_bones(asset, &flat))));
                (0..was.len()).filter(|p| now[*p] > was[*p].max(self.enough) + 0.5 * self.enough).flat_map(|p| patch.points[p].iter().copied()).collect::<Vec<_>>()
            }).collect();
            if deeper.is_empty() { return Ok((patch, gone, free, clay)); }
            held = true;
            self.spare(&mut free, &deeper);
        } };
        let (mut patch, mut gone, mut clay);
        let (mut form, mut hidden, mut found, mut stuck) = (false, 0.0, None, None);
        if a.form { let _ = self.all.set(0); }
        (patch, gone, free, clay) = work(free, false)?;
        let whole_skin = self.all.get().copied().unwrap_or(gone.seen.len());
        ensure!(!a.form || clay.is_some(), "--form goes by the clay with {name} bent, and the clay there can't be bent in stiff pieces: one shape goes through this joint, or the skin round it is on more than one surface. Leave --form out");
        if let Some(c) = clay.as_ref().filter(|_| whole_skin < most) {
            let (off, open) = self.open(&free, &patch, c, name, b, whole, false);
            ensure!(!a.form || off.is_some(), "none of the skin round {name} shows at its furthest bend: it all lies in the crease, or where limb and body are one. Turn the limb less, or leave --form out");
            let off = off.unwrap_or(0.0);
            if a.form && off <= LOST * self.enough {
                report["next"] = json!(format!("What shows of the skin round {name} is within {} m of the form of the clay at its furthest bend, so there is nothing to put right.", r(off * self.unit)));
                return Ok(None);
            }
            if off > LOST * self.enough {
let all = free.iter().sum::<f64>().max(1e-9);
                let share = |open: &[f64]| 1.0 - open.iter().sum::<f64>() / all;
                let mut best = whole_skin;
                // Deep in a fold the skin that is left out can tie down too much of the rest. Then all
                // of it is tried, and what holds further is taken.
                let rest = self.open(&free, &patch, c, name, b, whole, true).1;
                for (k, open) in [open, rest].into_iter().enumerate() {
                    if best >= most { break; }
                    let out = share(&open);
                    if let Ok(mut other) = work(open, true) { if other.1.seen.len() <= best { stuck = stuck.or(other.1.stop.take()); } else { best = other.1.seen.len(); found = Some((other, out, k == 1)); } }
                }
            }
        }
        let mut buried = false;
        if let Some((other, out, all)) = found { (patch, gone, free, clay) = other; (form, hidden, buried) = (true, out, all); let _ = self.all.set(whole_skin); }
        let Gone { needs, seen, lost, left, stop } = gone;
        if held || !spared.is_empty() { report["heldBack"] = json!("Some of this skin lies against other skin in this clip, so the shape is held back there."); }
        let good = seen.len();
        if good < STEPS && report["stopped"].is_null() { if let Some(s) = stop.or(stuck) {
            report["stopped"] = json!({"deg": round_dp(len(by).to_degrees() * s.step as f64 / STEPS as f64, 1), "because": s.why, "before": told(&s.was, self.unit), "after": told(&s.now, self.unit)});
            if let Some(o) = s.off { report["stopped"]["offClay"] = json!({"beforeM": r(o.was * self.unit), "afterM": r(o.now * self.unit), "turnedAway": round_dp(o.away, 3), "unevenDeg": s.uneven.map(|x| round_dp(x, 1))}); }
            if form { report["stopped"]["leaves"] = json!(round_dp(hidden, 2)); }
        } }
        let bent = |k: usize| scale(by, k as f64 / STEPS as f64);
        if let Some((w, _)) = seen.last().filter(|_| good == STEPS) { if !spoiled(w, self.enough) && lost[good - 1] <= LOST * self.enough { report["before"] = told(w, self.unit); report["next"] = json!(format!("The skin round {name} is sound at its furthest bend, so there is nothing to put right.")); return Ok(None); } }
        if good < STEPS { report["holdsTo"] = json!({"deg": round_dp(len(bent(good)).to_degrees(), 1), "of": round_dp(len(by).to_degrees(), 1)}); }
        if good < STEPS / 3 || !spoiled(&seen[good - 1].0, self.enough) && lost[good - 1] <= LOST * self.enough {
            let far = len(bent(good)).to_degrees();
            let because = report["stopped"]["because"].as_array().map_or("unknown".into(), |w| w.iter().filter_map(|w| w.as_str()).collect::<Vec<_>>().join(", and "));
            report["next"] = json!(format!("Past {far:.0} degrees no acceptable shape was found for {name}. What was wrong with the best one: {because}. One drawn by hand may still do it: globberator describe --field shapes. Or bend it less, share the bend with the joints beside it, make the limb thinner there or its blend wider, or set the joint nearer the middle of the bend."));
            return Ok(None);
        }
        if left < 0.2 { report["flattened"] = json!({"left": round_dp(left, 3), "look": "the bones all but flatten some of this skin, so a small move at rest is a large one here. A wider weight blend is a better cure"}); }
        let most = needs.iter().flatten().map(|v| len(*v)).fold(0.0, f64::max);
        let (knots, off) = steps(&needs, (0.12 * most).max(0.5 * self.enough), a.shapes);
        report["betweenM"] = json!(r(off * self.unit));
        // Both sides are given it if the skin of the other is this one's mirror image.
        // All the skin round that joint, and not only what of it the shape is judged by.
        let mut beyond = vec![0.0; free.len()];
        let mut twin = None;
        if let Some((n, o)) = other(name).and_then(|n| { let b = *asset.bone_index.get(&n)?; Some((n, b)) }) {
            let mut there = around_joint(asset, o).0;
            hold(asset, &mut there, self.enough);
            beyond = there.clone();
            if form {
                let own = Patch::new(asset, &there, |_, _| true);
                if let Some(c) = mend::Clay::new(asset, &own, o) { there = self.open(&there, &own, &c, &n, o, [whole[0], -whole[1], -whole[2], whole[3]], buried).1; }
            }
            let (p, q) = (asset.bones[b].rest, asset.bones[o].rest);
            let apart = len(sub([-p[0], p[1], p[2]], q));
            let within = 4.0 * self.enough;
            // One that has a shape of its own on this bend would have two.
            let shaped = |n: &str| asset.layout.shapes.iter().filter(|s| s.follow.as_ref().is_some_and(|f| f.bones.iter().any(|b| b == n))).count();
            let odd = if apart > within || shaped(name) != shaped(&n) { Some(q) } else { mend::unlike(asset, &patch, &there, &needs[needs.len() - 1].iter().map(|v| len(*v)).collect::<Vec<_>>(), within) };
            match odd {
                Some(at) => report["otherSide"] = json!({"bone": n, "at": at.map(r), "look": format!("{n} isn't the mirror image of {name} there, so it gets no shape. Run this again with --bone {n}")}),
                None => { let own = around_joint(asset, o).1; twin = Some(Site { bone: Some(o), by: [by[0], -by[1], -by[2]], patch: Patch::new(asset, &there, move |a, b| own[a] > 0.5 && own[b] > 0.5), seat: vec![] }); }
            }
        }
        let skin = flat(asset, &patch, &free);
        let made = knots.windows(2).enumerate().map(|(i, w)| {
            let goal: Vec<V3> = (0..needs[0].len()).map(|p| if i == 0 { needs[w[1]][p] } else { sub(needs[w[1]][p], needs[w[0]][p]) }).collect();
            let (whole, from) = (bent(w[1]), w[0] as f64 / w[1] as f64);
            // What it does with the bend, for one that is to play in this clip only.
            let track: Vec<[f64; 2]> = self.clip.times.iter().map(|t| { let t = *t as f64; [t, ((dot(turn(self.pose(t).q[b]), whole) / dot(whole, whole) - from) / (1.0 - from)).clamp(0.0, 1.0)] }).collect();
            written(&skin, goal, (0.08 * most).max(0.5 * self.enough), Some((whole, from)), thin(&track), if form { FORMED } else { PLACES })
        }).collect();
        let limit = good as f64 / STEPS as f64;
        let half = (0..turns.len()).min_by(|p, q| (share(&turns[*p]) - 0.5 * limit).abs().total_cmp(&(share(&turns[*q]) - 0.5 * limit).abs())).map(|i| self.times[i]).unwrap();
        Ok(Some(Found { held: good, made, site: Site { bone: Some(b), by, patch, seat: vec![] }, twin, free: area, other: beyond, limit, half, most, look: name.into(), clay, form, hidden, instead: "Bend the joint less, or share the bend with the ones beside it." }))
    }

    /// The skin of two parts where they press together in this clip.
    fn meet(&self, names: &str, base: &Recipe, spared: &[usize], report: &mut Value) -> Result<Option<Found>> {
        let (a, asset) = (self.a, self.asset);
        let (x, y) = names.split_once(',').with_context(|| format!("--between is two parts, A,B: got {names:?}"))?;
        let shown = Shown { from: From::Clay(Box::new(asset.clone()), vec![self.clip.clone()]), built: Built { carriers: Default::default(), rows: rows(base), onto: Some(onto(&asset.layout, self.recipe).into_iter().map(|p| (asset.regions[p[0]].clone(), asset.regions[p[1]].clone())).collect()) }, bones: asset.bones.iter().map(|b| Bone { name: b.name.clone(), parent: b.parent }).collect(), unit: 1.0 };
        let l = shown.level(0)?;
        let found = pairs(&l, x.trim(), y.trim())?;
        ensure!(found.len() == 1, "{names} is {} pairs. Mend one at a time: {}", found.len(), found.iter().map(|p| format!("{},{}", whole_name(&p[0]), whole_name(&p[1]))).collect::<Vec<_>>().join(" or "));
        let [one, two] = &found[0];
        report["between"] = json!([whole_name(one), whole_name(two)]);
        let of = |v: usize| { let lead = lead(&l.joints[v], &l.weights[v]) as u32; let has = |s: &Side| s.parts.contains(&asset.region[v]) || s.bones.contains(&lead); if has(one) { 1u8 } else if has(two) { 2 } else { 0 } };
        let side: Vec<u8> = (0..asset.vertex_count()).map(of).collect();
        // Between two keys too, and at both ends of the part that was asked about.
        let keys = self.times;
        // Where any skin of one is in the other, a few poses at a time.
        let deep: Vec<(Vec<usize>, f64)> = meeting(asset, self.clip, keys, &side, 0.5 * self.enough);
        let bad: Vec<usize> = (0..keys.len()).filter(|i| deep[*i].1 > self.enough).collect();
        let Some(&worst) = bad.iter().max_by(|x, y| deep[**x].1.total_cmp(&deep[**y].1)) else { report["next"] = json!("They don't go into each other then, so there is nothing to put right."); return Ok(None) };
        let deepest = deep[worst].1;
        let mut from: Vec<usize> = bad.iter().flat_map(|i| deep[*i].0.iter().copied()).collect();
        from.sort_unstable();
        from.dedup();
        let reach = (4.0 * deepest).max(8.0 * self.enough);
        let mut free: Vec<f64> = mend::along(asset, &from, reach).into_iter().zip(&side).map(|(d, s)| if *s == 0 { 0.0 } else { 1.0 - smoothstep(0.1 * reach, reach, d) }).collect();
        hold(asset, &mut free, self.enough);
        let area = free.clone();
        self.spare(&mut free, spared);
        if !spared.is_empty() { report["heldBack"] = json!("Some of this skin would be pushed into other skin, so the shape is held back there."); }
        ensure!(!spared.is_empty() || free.iter().any(|f| *f > 0.5), "all of the skin where they meet is protected or carries a part, so no shape may move it. Turn the joints with motion clear");
        let sides = side.clone();
        let patch = Patch::new(asset, &free, move |a, b| sides[a] != 0 && sides[b] != 0 && sides[a] != sides[b]);
        let every = bad.len().div_ceil(POSES);
        let mut some: Vec<usize> = bad.iter().copied().step_by(every).chain([worst]).collect();
        some.sort_unstable();
        some.dedup();
        let seat = patch.seat(asset);
        let needs: Vec<Vec<f32>> = some.par_iter().map(|i| {
            let pose = mend::Posed::new(asset, Some(self.clip), keys[*i]);
            let was = patch.take(&pose.skin);
            let to = settle(&patch, &pose, None, &seat, None, false, was.clone());
            (0..to.len()).flat_map(|i| pose.back(asset, patch.points[i][0], sub(to[i], was[i])).0).map(|x| x as f32).collect()
        }).collect();
        let most = needs.iter().flat_map(|n| n.chunks_exact(3)).map(|v| len([v[0] as f64, v[1] as f64, v[2] as f64])).fold(0.0, f64::max);
        let rows: Vec<Vec<(u32, f32)>> = needs.iter().map(|n| n.iter().enumerate().filter(|x| *x.1 != 0.0).map(|(i, x)| (i as u32, *x)).collect()).collect();
        let (picked, mix) = mend::basis(&rows.iter().collect::<Vec<_>>(), needs[0].len(), (0.12 * most).max(0.5 * self.enough), a.shapes);
        // Every time at which they press, as stretches of the clip out to the keys round them: a
        // track is only as good between two keys as it is at both.
        let around = |t: f64| -> (f64, f64) { let k = &self.clip.times; let i = k.partition_point(|x| (*x as f64) < t - 1e-6); (k[if (k[i.min(k.len() - 1)] as f64) > t + 1e-6 { i.saturating_sub(1) } else { i.min(k.len() - 1) }] as f64, k[i.min(k.len() - 1)] as f64) };
        let mut pressed: Vec<(f64, f64)> = vec![];
        for (n, i) in bad.iter().enumerate() { let (a, b) = around(keys[*i]); match pressed.last_mut() { Some(p) if n > 0 && bad[n - 1] + 1 == *i || p.1 >= a => p.1 = b.max(p.1), _ => pressed.push((a, b)) } }
        let skin = flat(asset, &patch, &free);
        let made = picked.iter().map(|k| &needs[*k]).enumerate().map(|(k, p)| {
            // A shape is all on where it is needed most.
            let top = mix.iter().map(|w| w[k]).fold(1e-9, f64::max);
            let goal: Vec<V3> = p.chunks_exact(3).map(|v| [v[0] as f64 * top, v[1] as f64 * top, v[2] as f64 * top]).collect();
            let given: Vec<(f64, f64)> = some.iter().zip(&mix).map(|(i, w)| (keys[*i], (w[k] / top).min(1.0))).collect();
            let track: Vec<[f64; 2]> = self.clip.times.iter().map(|t| { let t = *t as f64; [t, eased(t, &given, &pressed, self.clip)] }).collect();
            written(&skin, goal, (0.08 * most).max(0.5 * self.enough), None, thin(&track), PLACES)
        }).collect();
        let spot = *deep[worst].0.first().unwrap();
        let look = l.names[lead(&l.joints[spot], &l.weights[spot])].clone();
        Ok(Some(Found { held: 0, made, site: Site { bone: None, by: [0.0; 3], patch, seat }, twin: None, other: vec![0.0; free.len()], free: area, limit: 1.0, half: keys[bad[0]], most, look, clay: None, form: false, hidden: 0.0, instead: "Turn the joints a little first with motion clear, or let the skin of one give with soft." }))
    }
}

/// Seconds in which a shape comes on before two parts meet, and goes off after. All at once it
/// would jump, since the skin about there is put right with it.
const EASE: f64 = 0.25;

/// How much of a shape there is at a time, from what each pose that presses needs.
fn eased(t: f64, given: &[(f64, f64)], pressed: &[(f64, f64)], clip: &Clip) -> f64 {
    let at = |t: f64| -> f64 {
        let i = given.partition_point(|g| g.0 <= t);
        if i == 0 { return given[0].1; }
        if i == given.len() { return given[i - 1].1; }
        lerp(given[i - 1].1, given[i].1, (t - given[i - 1].0) / (given[i].0 - given[i - 1].0))
    };
    let ease = EASE.min(0.25 * clip.duration);
    let turns: &[f64] = if clip.report["loop"] != json!(false) { &[-1.0, 0.0, 1.0] } else { &[0.0] };
    pressed.iter().flat_map(|p| turns.iter().map(move |k| (p.0 + k * clip.duration, p.1 + k * clip.duration, k * clip.duration))).map(|(a, b, by)| {
        if t >= a && t <= b { return at(t - by); }
        let (far, end) = if t < a { (a - t, a) } else { (t - b, b) };
        (1.0 - far / ease).max(0.0) * at(end - by)
    }).fold(0.0, f64::max)
}

/// The keys that matter, so that a track can be read.
fn thin(rows: &[[f64; 2]]) -> Vec<[f64; 2]> {
    if rows.len() < 3 { return rows.to_vec(); }
    let (a, b) = (rows[0], rows[rows.len() - 1]);
    let off = |r: &[f64; 2]| (r[1] - lerp(a[1], b[1], (r[0] - a[0]) / (b[0] - a[0]))).abs();
    let (k, d) = rows.iter().enumerate().skip(1).take(rows.len() - 2).map(|(k, r)| (k, off(r))).max_by(|x, y| x.1.total_cmp(&y.1)).unwrap();
    if d < 0.02 { return vec![a, b]; }
    let mut out = thin(&rows[..=k]);
    out.pop();
    out.extend(thin(&rows[k..]));
    out
}

// BEGIN RESULT FACTS
pub(crate) fn result_facts(command: &str) -> &'static [(&'static str, &'static str)] {
    match command {
        "motion mend" => &[
            ("because", "Rejection/stop explanation; no acceptable correction for measured criteria, not proof no authored solution exists."),
            ("betweenM", "Maximum fit error between authored corrective-shape knots (m)."),
            ("deepestM", "Deepest single measured penetration (m), including held skin."),
            ("elsewhereM", "Maximum unintended movement outside selected repair region (m)."),
            ("flattened", "Remaining movement authority fraction: combined weights nearly flatten mapped skin, so small rest edits can become large posed changes."),
            ("foldsDeeper", "Worsened folds next to joins after candidate repair."),
            ("formToo", "Corrective result has improved deformation measures but visible contour remains off reconstructed clay (offClay)."),
            ("heldBack", "Some skin was excluded from correction to preserve contact or avoid new penetration."),
            ("holdsTo", "Bend magnitude where correction saturates, and maximum requested bend, in degrees; clip field may show held angular interval."),
            ("intoM", "Measured penetration depth (m); --form excludes worst hundredth and held skin."),
            ("narrowed", "Scope restricted from all clips or both sides because wider application harms another case."),
            ("offClay", "Distances from reconstructed clay before/after fit (m), pose angle (degrees), facing evidence."),
            ("offM", "Fit approximation error for generated corrective shape (m)."),
            ("otherSide", "Opposite bone lacks matching mirrored skin, no mirrored correction generated; point is recipe coordinates."),
            ("pastIt", "Worst sampled bend beyond saturation, with time (s) and before/after deformation measures."),
            ("pressedTo", "Area fraction retained by most compressed skin, dimensionless; 1 unchanged."),
            ("pulledTo", "Maximum relative stretch, dimensionless; 1 unchanged."),
            ("stillInto", "Remaining overlap after corrective shape, measured depth (m) and time (s)."),
            ("stopped", "First bend with no acceptable fit, degrees and rejection/deformation measurements."),
            ("turnedAway", "Fraction of skin facing into crease relative to reconstructed contour."),
            ("turnedOver", "Fraction of skin folded over, dimensionless."),
            ("unevenDeg", "Worst tenth of local normal-angle variation, degrees."),
            ("worseAt", "Sampled case where candidate produces harmful deformation, reason for rejection."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
