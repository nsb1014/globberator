//! `motion swing`: let chosen parts swing in a clip as solid pieces of their real weight, and write what they do as
//! an ordinary row of `motion.corrections`.
//!
//! The rest of the creature does what the clip says, whatever that costs, so this is not a creature that balances
//! itself. The weights are those of `rig mass`, the joints keep the recipe's limits, and Rapier solves them (see
//! `gb_physics`). Or hands and feet are held where the clip has them, and the body hangs from those and goes where that
//! takes it. Where the clip already has a spring on the part, the answer takes its place.
use super::clear::{ranges_from_table, Range};
use gb_rig::joint_limits::{JointTable,Limit,RotationIntent,hinge_angle,project};
use super::*;
use gb_motion::correct::{self, Curve};
use gb_motion::dynamics::{still_inside, Chain, DynParams};
use gb_motion::{Clip, Poser};
use gb_physics::{Buoyancy, Drive, Link, Room};
use anyhow::anyhow;
use gb_rig::Asset;
use gb_rig::mass::{masses, together, Mass, COLUMNS};

mod hits;
use hits::{After, Hits, On_};

pub struct Args { pub clip: String, pub parts: Vec<String>, pub freq: Option<f64>, pub damping: Option<f64>, pub most: Option<f64>, pub limp: bool,
    /// What stays where the clip has it, while all the rest hangs from it. Then no parts are named.
    pub held: Vec<String>,
    /// How far that may stray, in metres.
    pub within: Option<f64>, pub id: Option<String>, pub voxel: Option<f64>,
    /// What pushes back: parts, `bone:NAME` or `ground`. The room to leave is in metres.
    pub hits: Vec<String>, pub gap: Option<f64>, pub friction: Option<f64>, pub fluid: Option<super::fluid::Args> }

/// The most a joint turns away from the clip unless it is told otherwise, in degrees.
const MOST: f64 = 60.0;
/// About that of skin on dry ground. Fur, mud and water have less.
const FRICTION: f64 = 0.5;
/// How often it is worked out again where the part's swing moves what carries it.
const PASSES: usize = 5;
/// What moves on a piece counts as fixed to it. This share of the piece's reach is enough to say so.
const STIRS: f64 = 0.05;
/// How far the keys that are written may be from what was simulated, in degrees.
const NEAR: f64 = 0.1;
/// The same where a hand is held, as every joint between two hands adds to how far off they are. And for the body's way, as a share
/// of the creature's size.
const NEAR_HELD: f64 = 0.02;
const NEAR_WAY: f64 = 1e-4;
/// How far something held may stray in the saved clip unless it is told otherwise, as a share of the creature's size, and how far it
/// may be turned, in degrees.
const STRAYS: f64 = 0.002;
const TWISTS: f64 = 1.0;

/// The bones that a name means: a limb's, those of a part with a chain, or one bone and its mirror.
pub(super) fn named(asset: &Asset, recipe: &Recipe, name: &str) -> Result<Vec<usize>> {
    let mut out = vec![];
    for part in recipe.parts() {
        let uid = j::s(part, "uid").unwrap_or("");
        let n = j::rows(part["params"].get("chain").unwrap_or(&Value::Null)).len();
        if uid.is_empty() || n < 2 { continue; }
        for side in ["", "_L", "_R"].iter().filter(|s| uid == name || format!("{uid}{s}") == name) { out.extend(gb_parts::prims::chain_bone_names(uid, side, n).iter().filter_map(|b| asset.bone_index.get(b).copied())); }
    }
    if out.is_empty() { out = asset.named(name); }
    ensure!(!out.is_empty(), "--part: nothing is called {name:?}. Give a limb, a part with a chain, or a bone: {}", asset.bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>().join(", "));
    Ok(out)
}

/// The recipe without the springs on these bones, or nothing if they have none, and what those are called.
fn unsprung(asset: &Asset, recipe: &Recipe, bones: &[usize]) -> Result<Option<(Recipe, Vec<String>)>> {
    let chains: Vec<Chain> = gb_motion::dynamic_chains(asset, recipe, &Poser::new(asset))?.into_iter().filter(|c| c.bones.iter().any(|b| bones.contains(b))).collect();
    if chains.is_empty() { return Ok(None); }
    let is = |uid: &Value| chains.iter().any(|c| uid.as_str().is_some_and(|u| ["", "_L", "_R"].iter().any(|s| c.name == format!("{u}{s}"))));
    let mut v = recipe.0.clone();
    for l in v["limbs"].as_array_mut().into_iter().flatten() { if is(&l["uid"]) || chains.iter().any(|c| asset.layout.limbs.iter().any(|(k, e)| *k == c.name && l["uid"] == e.uid.as_str())) { l["dynamics"] = json!(false); } }
    for p in v["parts"].as_array_mut().into_iter().flatten() { if is(&p["uid"]) { if let Some(o) = p["params"].as_object_mut() { o.remove("dynamics"); } } }
    Ok(Some((Recipe::from_value(v)?, chains.into_iter().map(|c| c.name).collect())))
}

/// The bones' own turns and places at a time.
pub(super) fn pose(asset: &Asset, clip: &Clip, t: f64) -> (Poser, Vec<V3>) { let mut p = Poser::new(asset); let mut s = vec![[1.0; 3]; p.len()]; clip.sample(t, &mut p.q, &mut p.t, &mut s); (p, s) }
fn off(a: Quat, b: Quat) -> f64 { len(gb_physics::turn_of(quat_mul(b, quat_conj(a)))).to_degrees() }
fn by(v: V3) -> Quat { let a = len(v); if a < 1e-12 { QID } else { quat_axis_angle(scale(v, 1.0 / a), a) } }

/// The creature's longest side, in recipe units.
fn size(asset: &Asset) -> f64 { let (a, b) = asset.bounds(); (0..3).map(|k| b[k] - a[k]).fold(0.0, f64::max) }
/// An inertia along other axes.
pub(super) fn turned(i: [f64; 6], q: Quat) -> [f64; 6] {
    let [xx, yy, zz, xy, yz, zx] = i;
    let by = |v: V3| { let v = quat_rotate(quat_conj(q), v); quat_rotate(q, [xx * v[0] + xy * v[1] + zx * v[2], xy * v[0] + yy * v[1] + yz * v[2], zx * v[0] + yz * v[1] + zz * v[2]]) };
    let [x, y, z] = [by([1.0, 0.0, 0.0]), by([0.0, 1.0, 0.0]), by([0.0, 0.0, 1.0])];
    [x[0], y[1], z[2], x[1], y[2], z[0]]
}

/// As few keys as follow every frame.
fn keyed(times: &[f64], turns: &[V3], round: bool, near: f64) -> Curve { keys(times, turns, round, near, &|x| round_dp(x.to_degrees(), 3).to_radians(), &|a, b| off(by(a), by(b))) }
fn keys(times: &[f64], turns: &[V3], round: bool, near: f64, write: &dyn Fn(f64) -> f64, off: &dyn Fn(V3, V3) -> f64) -> Curve {
    let n = times.len();
    let write = |k: usize| turns[k].map(write);
    let mut on = vec![0, n - 1];
    loop {
        let c = Curve { times: on.iter().map(|k| round_dp(times[*k], 5)).collect(), keys: on.iter().map(|k| write(if round && *k == n - 1 { 0 } else { *k })).collect(), round };
        let worst = (0..n).filter(|k| !on.contains(k)).map(|k| (off(turns[k], c.at(times[k])), k)).max_by(|a, b| a.0.total_cmp(&b.0));
        match worst { Some((far, k)) if far > near => { let i = on.partition_point(|x| *x < k); on.insert(i, k); } _ => return c }
    }
}

pub fn command(path: &Path, a: &Args, out: Option<&Path>) -> Result<Value> {
    let began = std::time::Instant::now();
    if a.fluid.is_some() {
        ensure!(a.held.is_empty(), "--held and fluid swing (--medium) cannot be combined");
        ensure!(a.hits.is_empty(), "fluid swing does not combine external fluid loads with --hits yet; analyze them separately with motion fluid");
    }
    ensure!(path.extension().is_none_or(|e| e != "glb"), "motion swing changes a recipe, and {} is an exported file. Give it the recipe that made this", path.display());
    let source = Recipe::load(path)?;
    let mut given = source.0.clone();
    let id = a.id.clone().unwrap_or_else(|| if a.held.is_empty() { format!("{}-swing-{}", a.clip, a.parts.join("-")) } else { format!("{}-held-{}", a.clip, a.held.join("-")) });
    // An answer to the same question is replaced, not swung again.
    correct::read(&source)?;
    let mut rows: Vec<Value> = j::arr(source.get("motion"), "corrections").to_vec();
    let had = rows.iter().position(|r| r["id"] == id.as_str()).map(|i| rows.remove(i)).is_some();
    if had { given["motion"]["corrections"] = json!(rows); }
    let recipe = Recipe::from_value(given.clone())?.expanded()?.into_owned();
    let asset = gb_rig::assemble(&recipe, &gb_rig::AssembleOptions { voxel: a.voxel, ..Default::default() })?;
    let s = gb_game::resolve_scale(&asset, &recipe, None)?.meters_per_unit;
    let name = |b: usize| asset.bones[b].name.as_str();
    let r = round_dp;

    // The pieces: each named bone, with all that hangs on it and isn't named itself.
    let columns = a.fluid.as_ref().map_or(COLUMNS, |f| f.columns);
    ensure!((20..=400).contains(&columns), "--columns is 20 to 400");
    let weights = masses(&asset, &recipe, s, columns)?;
    // A body that is held swings with every bone that weighs something.
    let hangs = !a.held.is_empty();
    let parts = if hangs { "the body".to_string() } else { a.parts.join(", ") };
    // Skin that can't be weighed counts as nothing, and would be left out without a word.
    if hangs { for b in 0..asset.bones.len() { weights.known(&asset, b).map_err(|why| anyhow!("{why}, and all of the body has to be weighed for --held. globberator rig mass {} shows where. Close its skin, or give the part a mass", path.display()))?; } }
    let mut bones: Vec<usize> = if hangs { (0..asset.bones.len()).filter(|b| weights.bones[*b].mass != 0.0).collect() } else { vec![] };
    for p in &a.parts { bones.extend(named(&asset, &recipe, p)?); }
    bones.sort_unstable();
    bones.dedup();
    let up = |b: usize| std::iter::successors(asset.bones[b].parent, |&b| asset.bones[b].parent);
    let under = |b: usize| (0..asset.bones.len()).filter(|x| std::iter::once(*x).chain(up(*x)).find(|y| bones.contains(y)) == Some(b)).collect::<Vec<_>>();
    ensure!(bones.len() <= 2 * gb_physics::PIECES, "{parts} has {} bones, and up to {} can swing together. {}", bones.len(), gb_physics::PIECES, if hangs { "Swing its parts one by one with --part" } else { "Name fewer" });
    if let Some(b) = bones.iter().find(|b| asset.bones[**b].parent.is_none()) { bail!("--part: {} carries the whole creature, and something has to carry what swings", name(*b)); }
    let heavy: Vec<usize> = bones.iter().copied().filter(|b| under(*b).iter().any(|x| weights.bones[*x].mass != 0.0)).collect();
    // A bone with no skin weighs nothing. Skin that can't be weighed is another matter.
    for x in bones.iter().flat_map(|b| under(*b)) { weights.known(&asset, x).map_err(|why| anyhow!("{why}. globberator rig mass {} shows where. Mend its skin, or name parts that this doesn't hang on", path.display()))?; }
    // A tip has no weight of its own, and nothing hangs on it.
    let at = |b: usize| heavy.iter().position(|h| *h == b);
    if let Some(b) = bones.iter().find(|b| at(**b).is_none() && heavy.iter().any(|h| up(*h).any(|u| u == **b))) { bail!("{} has no weight, and heavier bones hang on it. Give it skin of its own, or name only the bones below it", name(*b)); }
    ensure!(!heavy.is_empty(), "nothing in {} has a weight. globberator rig mass {} says why", parts, path.display());
    for b in &heavy {
        if let Some(u) = up(*b).find(|u| at(*u).is_some()) { let p = asset.bones[*b].parent.unwrap(); ensure!(p == u, "{} is between {} and {}, which swing. Name it too", name(p), name(u), name(*b)); }
    }

    // What is held: a limb by its last bone that weighs something.
    let mut held: Vec<usize> = vec![];
    for h in &a.held {
        ensure!(!h.contains('@'), "--held: {h}. Here something is held for the whole clip, so write only {}. For a part of it, make a clip of that part", h.split('@').next().unwrap());
        let all: Vec<usize> = named(&asset, &recipe, h).map_err(|e| anyhow!("{}", e.to_string().replacen("--part", "--held", 1)))?.into_iter().filter(|b| at(*b).is_some()).collect();
        ensure!(!all.is_empty(), "--held: nothing in {h} has a weight, so nothing can hang from it. Name the bone next to it that has skin");
        held.extend(all.iter().filter(|b| !all.iter().any(|x| asset.bones[*x].parent == Some(**b))).filter_map(|b| at(*b)));
    }
    held.sort_unstable();
    held.dedup();
    if hangs {
        let tops: Vec<&str> = heavy.iter().filter(|b| !up(**b).any(|u| at(u).is_some())).map(|b| name(*b)).collect();
        ensure!(tops.len() == 1, "--held: {} have nothing with a weight that joins them, so one can't hang from the other. Give {} skin of its own", tops.join(" and "), name(asset.bones[heavy[0]].parent.unwrap()));
    }

    // What the clip asks of them. A spring they already have would be in it twice, so their pose is taken without it.
    let only = std::slice::from_ref(&a.clip);
    let one = |c: Vec<Clip>| c.into_iter().next().with_context(|| format!("no clip is called {:?}", a.clip));
    let take = |r: &Recipe| -> Result<Clip> { one(gb_motion::posed_clips(&asset, r, Some(only))?) };
    let finish = |r: &Recipe| -> Result<Clip> { one(gb_motion::build_clips(&asset, r, Some(only))?) };
    let posed = take(&recipe)?;
    let bare = unsprung(&asset, &recipe, &bones)?;
    let clean = match &bare { Some((r, _)) => take(r)?, None => posed.clone() };
    let before = finish(&recipe)?;
    if a.fluid.is_some() {
        free_for_fluid(&before)?;
    }
    let looped = posed.report["loop"] != json!(false);
    let n = posed.times.len();
    let d = *posed.times.last().unwrap() as f64;
    ensure!(n > 2 && d > 0.0, "{} has no motion to swing with", a.clip);
    let times: Vec<f64> = (0..n).map(|f| d * f as f64 / (n - 1) as f64).collect();
    let fps = (n - 1) as f64 / d;
    let joint_table=JointTable::new(&asset,&recipe)?;
    let range=ranges_from_table(&joint_table);
    // A whole limp body without limits would fold up in ways that none does.
    let most = a.most.or((!a.limp || hangs).then_some(MOST)).unwrap_or(180.0);
    let (freq, damping) = (if a.limp { 0.0 } else { a.freq.unwrap_or(2.0) }, a.damping.unwrap_or(0.3));
    // Each piece in one lump, as it is when the clip begins.
    let (start, _) = pose(&asset, &clean, 0.0);
    let (sq, sp) = start.world_all();
    // A clip may keep a joint a little off its place at rest, as a spine does that is bent.
    let joint = |b: usize| { let rest = sub(asset.bones[b].rest, asset.bones[asset.bones[b].parent.unwrap()].rest); if len(sub(start.t[b], rest)) > 1e-6 * size(&asset) { start.t[b] } else { rest } };
    let mut links: Vec<Link> = vec![];
    let mut lumps: Vec<Vec<(usize, Mass)>> = vec![];
    for b in &heavy {
        let mut own = vec![];
        for x in under(*b).into_iter().filter(|x| weights.bones[*x].mass != 0.0) {
            let m = weights.body(&asset, x, s).map_err(|why| anyhow!("{why}. globberator rig mass {} says more", path.display()))?;
            if lumps.len() < links.len() + 1 { lumps.push(vec![]); }
            lumps[links.len()].push((x, m));
            let q = quat_mul(quat_conj(sq[*b]), sq[x]);
            own.push(Mass { at: add(scale(quat_rotate(quat_conj(sq[*b]), sub(sp[x], sp[*b])), s), quat_rotate(q, m.at)), turn: turned(m.turn, q), ..m });
        }
        let m = together(&own);
        let on = asset.bones[*b].parent.and_then(at);
        let (axis, one) = match &range[*b] { Range::Turn(crate::reach::Limit::Hinge { axis, .. }) => (Some(*axis), true), Range::Turn(crate::reach::Limit::Swing { axis, .. }) => (Some(*axis), false), _ => (None, false) };
        links.push(Link { on, joint: on.map_or([0.0; 3], |_| scale(joint(*b), s)), mass: m.mass, centre: m.at, inertia: m.turn, freq, damping, axis, hinge: one });
    }
    // The optional fluid path uses the finished reference skin with the
    // selected springs taken out; not a second, coupled fluid iteration.
    let fluid = a.fluid.as_ref();
    let reference = fluid.map(|_| match &bare { Some((r,_)) => finish(r), None => Ok(before.clone()) }).transpose()?;
    let grouping = fluid.map(|_| super::fluid::Grouping {
        links: heavy.iter().zip(&links).map(|(bone, link)| (*bone, link.centre)).collect(),
        // A skin influence below a massless selected tip still belongs to
        // the nearest real dynamic link: no pressure is silently discarded.
        owner: (0..asset.bones.len()).map(|b| std::iter::once(b).chain(up(b)).find_map(at)).collect()
    });
    let mut fluid_before = match (fluid,&reference,&grouping) {
        (Some(f),Some(c),Some(g)) => {
            free_for_fluid(c)?;
            // Swing uses a uniform frame clock. Don't remap irregular keys
            // or accidentally average them into a different wrench trace.
            ensure!(c.times.len()==times.len() && c.times.iter().zip(&times).all(|(a,b)|(*a as f64-*b).abs()<1e-5),
                "fluid swing needs an evenly sampled reference clip; rebake it at a fixed fps");
            let travel=super::fluid::Travel::read(c,f,s)?;
            if looped {
                ensure!(off(travel.at(times[0]).0,travel.at(times[n-1]).0)<1e-5,
                    "fluid swing cannot repeat a rotating world lap in a uniform current. Use an explicitly in-place motion or a clip that plays once");
            }
            let loaded=super::fluid::analyze(path,&asset,c,&weights,s,f,Some(g))?;
            ensure!(loaded.wrenches.len()+1==n,"fluid swing needs one wrench interval per swing frame");
            Some(loaded)
        }
        _=>None
    };
    // Match the disjoint rest volumes used by the actual fluid analysis.
    // A bone's mass centre is also its volume centre, since density is
    // uniform inside that bone's measured part. Across a rigid lump this
    // is not necessarily true: density or explicit masses can differ.
    let buoyancy: Vec<Buoyancy> = if let (Some(g),Some(scan))=(&grouping,&fluid_before) {
        let rho=scan.report["medium"]["density"].as_f64().context("fluid density")?;
        let mut volume=vec![0.0;links.len()];
        let mut centres=vec![[0.0;3];links.len()];
        for (x,i) in g.owner.iter().enumerate().filter_map(|(x,i)|i.map(|i|(x,i))) {
            let v=weights.volume[x].0;
            if v==0.0 {continue;}
            let b=heavy[i];
            let local=sub(weights.bones[x].at,scale(asset.bones[x].rest,s));
            let q=quat_mul(quat_conj(sq[b]),sq[x]);
            let at=add(scale(quat_rotate(quat_conj(sq[b]),sub(sp[x],sp[b])),s),quat_rotate(q,local));
            volume[i]+=v;
            centres[i]=add(centres[i],scale(at,v));
        }
        volume.into_iter().zip(centres).map(|(v,c)|{
            ensure!(v>0.0&&v.is_finite(), "fluid swing needs a closed displaced volume for every piece");
            let b=Buoyancy{force:rho*gb_physics::GRAVITY*v,centre:scale(c,1.0/v)};
            ensure!(b.force.is_finite()&&b.centre.iter().all(|x|x.is_finite()),"fluid swing has a nonfinite buoyancy centre or force");
            Ok(b)
        }).collect::<Result<_>>()?
    } else {vec![]};
    // Where the clip takes the whole creature, in metres. A loop that goes straight on at one speed says nothing, and throws nothing.
    let mut way: Vec<(Quat, V3)> = if let (Some(f),Some(c))=(fluid,&reference) {
        let travel=super::fluid::Travel::read(c,f,s)?;
        times.iter().map(|t|travel.at(*t)).collect()
    } else {
        gb_motion::loose::journey(&posed, false).into_iter().map(|(q, p)| (q, scale(p, s))).collect()
    };
    let travels = way.iter().any(|(q, p)| off(way[0].0, *q) > 0.01 || len(sub(*p, way[0].1)) > 1e-6);
    let speed = posed.report["speed"].as_f64().unwrap_or(0.0);
    let hits = if a.hits.is_empty() { None } else { Some(Hits::new(&a.hits, &On_ { asset: &asset, recipe: &recipe, source: &source, heavy: &heavy, links: &links, start: (&sq, &sp), s })?) };
    // Only while the clip says that it is on the ground.
    let spans: Vec<(f64, f64)> = j::rows(&before.report["groundTimes"]).into_iter().filter(|s| s.len() == 2).map(|s| (s[0], s[1])).collect();
    let ground: Vec<[f64; 2]> = if !hits.as_ref().is_some_and(|h| h.ground) || before.report["grounded"] == json!(false) { vec![] } else if spans.is_empty() { vec![[0.0, d]] } else { spans.iter().map(|s| [s.0, s.1]).collect() };
    if hits.as_ref().is_some_and(|h| h.ground) {
        ensure!(!ground.is_empty(), "--hits: {} is off the ground, as its own ground setting says, so there is none to hit. Leave ground out, or set motion.clips.{}.ground", a.clip, a.clip);
        ensure!(way.iter().all(|w| w.1[1].abs() < 0.002 * size(&asset) * s), "--hits: {} climbs or falls, and the ground here is level. Leave ground out", a.clip);
        // On a treadmill the ground slides back under it, which rubs.
        if looped && !travels { for (w, t) in way.iter_mut().zip(&times) { w.1 = [0.0, 0.0, speed * s * t]; } }
    }
    let begins = if looped { [0.0; 3] } else { let v = scale(sub(way[1].1, way[0].1), fps); if fluid.is_some() { v } else { [v[0], 0.0, v[2]] } };
    let lap = { let ((a, b), (c, d)) = (way[0], way[n - 1]); let q = quat_mul(c, quat_conj(a)); (q, sub(d, quat_rotate(q, b))) };
    if let Some(c)=&reference {
        if looped {
            ensure!(off(lap.0,QID)<1e-5, "fluid swing cannot repeat a rotating world lap in a uniform current. Use an explicitly in-place motion or a clip that plays once");
            let a=gb_motion::posed_skin(&asset,Some(c),times[0]).0;
            let b=gb_motion::posed_skin(&asset,Some(c),times[n-1]).0;
            let seam=a.chunks_exact(3).zip(b.chunks_exact(3)).map(|(a,b)|len(sub([a[0] as f64,a[1] as f64,a[2] as f64],[b[0] as f64,b[1] as f64,b[2] as f64]))).fold(0.0,f64::max);
            ensure!(seam<1e-4*size(&asset).max(1e-9),"fluid swing requires a repeating local skin and world orientation; the reference has a visible loop seam");
        }
    }
    let aims: Vec<Vec<Quat>> = heavy.iter().map(|b| times.iter().map(|t| pose(&asset, &clean, *t).0.q[*b]).collect()).collect();
    let room: Vec<Vec<Room>> = heavy.iter().zip(&aims).map(|(b, aims)| aims.iter().map(|aim| {
        // A clean prior is held to the actual declared bounds. Neither
        // hanging the body nor a pre-existing numerical excess adds room.
        match &range[*b] {
            Range::Turn(Limit::Zero|Limit::Fixed) => Room{most:0.,hinge:[0.,0.],cone:None},
            Range::Turn(Limit::Swing{cone,twist,..})=>Room{most:most.to_radians(),cone:Some((*cone,*twist)),..Default::default()},
            Range::Turn(Limit::Hinge{axis,min,max,..})=>{
                let angle=hinge_angle(*aim,*axis,*min,*max,None);
                Room{most:most.to_radians(),hinge:[*min-angle,*max-angle],cone:None}
            }
            _=>Room{most:most.to_radians(),..Default::default()},
        }
    }).collect()).collect();
    // The body's way comes from a finished clip, with all that moves what carries them: springs on the bones above, roots that
    // glide, closed loops. A root may glide with the part's own swing, so the answer is looked at and worked out again from there.
    let carried = |c: &Clip| -> Vec<Vec<(Quat, V3)>> {
        let posed: Vec<(Vec<Quat>, Vec<V3>)> = times.iter().map(|t| pose(&asset, c, *t).0.world_all()).collect();
        let along = |turns: usize, at: usize| -> Vec<(Quat, V3)> { posed.iter().zip(&way).map(|((q, p), (turn, to))| (quat_mul(*turn, q[turns]), add(quat_rotate(*turn, scale(p[at], s)), *to))).collect() };
        heavy.iter().zip(&links).map(|(b, l)| if l.on.is_some() { vec![] } else { along(asset.bones[*b].parent.unwrap(), *b) })
            // And then what it can hit.
            .chain(hits.iter().flat_map(|h| &h.movers).map(|b| along(*b, *b))).collect()
    };
    for t in &times {
        let (p, scales) = pose(&asset, &before, *t);
        if let Some(b) = heavy.iter().flat_map(|h| std::iter::once(*h).chain(up(*h))).find(|b| scales[*b].iter().any(|x| (x - 1.0).abs() > 1e-3)) { bail!("{} scales {}, and the weight of something that changes size isn't known", a.clip, name(b)); }
        for (b, l) in heavy.iter().zip(&links) {
            if l.on.is_none() { continue; }
            let slid = len(sub(p.t[*b], joint(*b)));
            if slid * s > 0.002 * size(&asset) * s { bail!("{} slides along {} in {}, and a joint that slides can't swing yet. Name only {} and what is above it, or only {} and what is below", name(*b), name(asset.bones[*b].parent.unwrap()), a.clip, name(asset.bones[*b].parent.unwrap()), name(*b)); }
        }
    }
    let posed_q: Vec<Vec<Quat>> = times.iter().map(|t| pose(&asset, &posed, *t).0.q).collect();
    let mut body = carried(&before);
    // What is held is where the clip has it, however the body moves.
    let hands: Vec<(usize, Vec<(Quat, V3)>)> = held.iter().map(|&i| {
        let b = heavy[i];
        (i, times.iter().zip(&way).map(|(t, (turn, to))| { let (q, p) = pose(&asset, &before, *t).0.world_all(); (quat_mul(*turn, q[b]), add(quat_rotate(*turn, scale(p[b], s)), *to)) }).collect())
    }).collect();
    let mut passes = 0;
    let (swung, curves, went, next_recipe, clip, off_way, limit_projection) = loop {
        passes += 1;
        let touch = hits.as_ref().map(|h| h.touch(body[heavy.len()..].to_vec(), ground.clone(), a.gap.unwrap_or(0.0), a.friction.unwrap_or(FRICTION))).unwrap_or_default();
        let drive = Drive { body: body[..heavy.len()].to_vec(), aim: aims.clone(), room: room.clone(), fps, round: looped, lap, start: begins, held: hands.clone(), touch,
            fluid: fluid_before.as_ref().map_or_else(Vec::new,|a|a.wrenches.clone()), buoyancy: buoyancy.clone() };
        let mut swung = gb_physics::swing(&links, &drive, gb_physics::RATE).map_err(|why| anyhow!("{}: {why}", a.clip))?;
        // Reconstruct the physical solve in the same signed quaternion chart
        // used by the final bake. Report any numerical projection explicitly.
        let mut projection: f64=0.;
        for (i,b) in heavy.iter().enumerate(){
            let limit=joint_table.rows[*b].intent.effective_rotation();
            for q in &mut swung.turns[i]{
                let hint=if let Limit::Hinge{axis,min,max,..}=&limit{hinge_angle(*q,*axis,*min,*max,None)}else{0.};
                let (next,_,_)=project(&limit,*q,hint);
                projection=projection.max(off(*q,next));
                *q=next;
            }
        }
        // As turns on top of the clip as it is now, with any spring it has.
        let mut curves: Vec<(usize, Curve)> = heavy.iter().enumerate().map(|(i, b)| {
            let mut turns: Vec<V3> = vec![];
            for f in 0..n {
                let v = gb_physics::turn_of(quat_mul(swung.turns[i][f], quat_conj(posed_q[f][*b])));
                // The long way round, if that goes on from the frame before.
                let long = if len(v) > 1e-9 { scale(v, 1.0 - std::f64::consts::TAU / len(v)) } else { v };
                turns.push(match turns.last() { Some(l) if len(sub(long, *l)) < len(sub(v, *l)) => long, _ => v });
            }
            let near=if matches!(range[*b],Range::Turn(_)){0.01}else if hangs{NEAR_HELD}else{NEAR};
            (*b,keyed(&times,&turns,looped,near))
        }).collect();
        curves.retain(|(_, c)| c.keys.iter().any(|k| len(*k) > 1e-9));
        // Where the body has to be for what is held to stay in its place, now that the joints are turned.
        let went = held.first().map(|_| {
            let top = heavy[0];
            let far: Vec<V3> = times.iter().enumerate().map(|(f, t)| {
                let mut p = pose(&asset, &posed, *t).0;
                for (b, c) in &curves { p.q[*b] = quat_mul(by(c.at(*t)), p.q[*b]); }
                let (q, at) = p.world_all();
                let was = pose(&asset, &before, times[f]).0.world_all().1;
                let d = scale(held.iter().fold([0.0; 3], |d, i| add(d, sub(was[heavy[*i]], at[heavy[*i]]))), 1.0 / held.len() as f64);
                quat_rotate(quat_conj(q[asset.bones[top].parent.unwrap()]), d)
            }).collect();
            (top, keys(&times, &far, looped, NEAR_WAY * size(&asset), &|x| round_dp(x, 6), &|a, b| len(sub(a, b))))
        }).filter(|_| !curves.is_empty()).filter(|(_, c)| c.keys.iter().any(|k| len(*k) > 0.0));
        let mut next = given.clone();
        if !curves.is_empty() {
            let mut rows = rows.clone();
            rows.push(json!({"id": id, "clip": a.clip, "bones": curves.iter().map(|(b, c)| (name(*b).to_string(), json!(c.times.iter().zip(&c.keys).map(|(t, k)| { let k = k.map(|x| round_dp(x.to_degrees(), 3)); json!([t, k[0], k[1], k[2]]) }).collect::<Vec<_>>()))).collect::<serde_json::Map<_, _>>()}));
            if let Some((b, c)) = &went { rows.last_mut().unwrap()["moves"] = json!({name(*b): c.times.iter().zip(&c.keys).map(|(t, k)| json!([t, k[0], k[1], k[2]])).collect::<Vec<_>>()}); }
            next["motion"]["corrections"] = json!(rows);
        }
        // From here on it is the recipe that is saved that counts, read and posed afresh.
        let clip = finish(&Recipe::from_value(next.clone())?.expanded()?.into_owned())?;
        let to = carried(&clip);
        // Where a body hangs is what was worked out, and what it is turned from is all that it takes from the clip.
        let far = body.iter().flatten().zip(to.iter().flatten()).fold((0f64, 0f64), |m, (a, b)| (m.0.max(off(a.0, b.0)), if hangs { 0.0 } else { m.1.max(len(sub(a.1, b.1))) }));
        if far.0 < 0.2 && far.1 < 0.002 * size(&asset) * s { break (swung, curves, went, next, clip, far,projection); }
        ensure!(passes < PASSES, "what carries {parts} moves with it, and after {PASSES} tries it is still {} m and {} degrees from where it was taken to be. Name what carries it as well, or swing less with a lower --most", round_sig(far.1, 3), r(far.0, 2));
        body = to;
    };
    given = next_recipe;

    let mut report = json!({"recipe": path.display().to_string(), "clip": a.clip, "id": id, "units": {"mass": "kg", "time": "s", "turn": "deg", "force": "N"}});
    report["actualJointProjectionDegrees"]=json!(limit_projection);
    report["set"] = if a.limp { { let mut v = json!({"limp": true, "damping": damping}); if hangs { v["most"] = json!(r(most, 2)); } v } } else { json!({"freq": freq, "damping": damping, "most": r(most, 2)}) };
    // The saved clip against the limits that the recipe gives and the most it was let go, at each frame and between every two.
    let after: Vec<Poser> = times.iter().map(|t| pose(&asset, &clip, *t).0).collect();
    let (mut over, mut looks) = ((0f64, 0usize, 0f64), 0);
    let wrong = heavy.iter().enumerate().flat_map(|(i, b)| after.iter().enumerate().map(move |(f, p)| (i, f, p.q[*b]))).map(|(i, f, q)| off(swung.turns[i][f], q)).fold(0.0, f64::max);
    ensure!(wrong < 0.5, "something else in the recipe turns {} after this, by {} degrees: a closed loop of bars, or a correction. Name a part that isn't in it", parts, r(wrong, 1));
    let mut limit_at = vec![0usize; heavy.len()];
    for t in (0..2 * n - 1).map(|k| if k % 2 == 0 { times[k / 2] } else { 0.5 * (times[k / 2] + times[k / 2 + 1]) }) {
        looks += 1;
        let (now, aim) = (pose(&asset, &clip, t).0, pose(&asset, &clean, t).0);
        for (i, b) in heavy.iter().enumerate() {
            let actual=gb_motion::intent::rotation_excess(&joint_table.rows[*b].intent,now.q[*b])
                .context("saved swing has invalid local rotation")?;
            ensure!(actual.passes(),"{} would go {:.6} degrees past its declared joint limit at {:.3}s; revise the range or swing",name(*b),actual.amount,t);
            let components=range[*b].past(now.q[*b]);
            let correction=off(aim.q[*b],now.q[*b])-most;
            let past=components.iter().copied().chain([correction]).fold(f64::NEG_INFINITY,f64::max);
            if past>over.0{over=(past,*b,t);}
            // Off-axis hinge error is a residual, not proximity to either
            // signed flexion boundary. Zero off-axis error is healthy.
            let boundary=if matches!(range[*b],Range::Turn(Limit::Hinge{..})){
                &components[..2]
            }else{&components[..]};
            if boundary.iter().copied().chain([correction]).any(|x|x> -0.3){limit_at[i]+=1;}
        }
    }
    ensure!(over.0 <= 0.05, "{} would go {} degrees past its limit at {} s. Raise --damping or --freq", name(over.1), r(over.0, 1), r(over.2, 3));
    let whole: Vec<(Vec<Quat>, Vec<V3>)> = after.iter().map(|p| p.world_all()).collect();
    let mut fixed: Vec<&str> = vec![];
    report["pieces"] = json!(heavy.iter().enumerate().map(|(i, b)| {
        let (far, f) = (0..n).map(|f| (off(aims[i][f], after[f].q[*b]), f)).fold((0.0, 0), |m, x| if x.0 > m.0 { x } else { m });
        let mut row = json!({"bone": name(*b), "kg": round_sig(links[i].mass, 4), "mostDeg": r(far, 2), "time": r(times[f], 4)});
        match &joint_table.rows[*b].intent.rotation {
            RotationIntent::Undeclared => { row["rotationIntent"] = json!("undeclared"); }
            RotationIntent::Unresolved { .. } => { row["rotationIntent"] = json!("unresolved"); }
            RotationIntent::Declared { .. } => {}
        }
        if limit_at[i] > 0 { row["atLimit"] = json!(r(limit_at[i] as f64 / looks as f64, 3)); }
        if links[i].hinge { row["hinge"] = json!(true); }
        // How far the weight on it moves by itself in the saved clip, each part of it by its share, against how far out it reaches.
        let spots = |q: &[Quat], p: &[V3]| lumps[i].iter().map(|(x, m)| quat_rotate(quat_conj(q[*b]), add(scale(sub(p[*x], p[*b]), s), quat_rotate(q[*x], m.at)))).collect::<Vec<_>>();
        let first = spots(&sq, &sp);
        let reach = first.iter().map(|p| len(*p)).fold(1e-9, f64::max);
        let (moves, f) = whole.iter().enumerate().map(|(f, (q, p))| (spots(q, p).iter().zip(&first).zip(&lumps[i]).map(|((a, b), (_, m))| m.mass * len(sub(*a, *b))).sum::<f64>() / links[i].mass / reach, f)).fold((0.0, 0), |m, x| if x.0 > m.0 { x } else { m });
        if moves > STIRS {
            let stirs: Vec<&str> = under(*b).into_iter().filter(|x| x != b && after.iter().any(|p| off(p.q[*x], start.q[*x]) > 1.0 || len(sub(p.t[*x], start.t[*x])) > 0.002 * size(&asset))).map(name).collect();
            row["takenAsFixed"] = json!({"bones": stirs, "movesShare": r(moves, 3), "time": r(times[f], 4)});
            fixed.extend(stirs);
        }
        row
    }).collect::<Vec<_>>());
    let whole: f64 = links.iter().map(|l| l.mass).sum();
    report["pull"] = json!({"most": round_sig(swung.pull.0, 4), "time": r(swung.pull.1, 4), "timesItsWeight": r(swung.pull.0 / (whole * gb_physics::GRAVITY), 2)});
    if hangs {
        // The same from the saved keys: how the weights go there, by three frames at a time.
        let round = |f: isize| -> V3 {
            let at = |k: usize| { let (q, p) = after[k].world_all(); let (turn, to) = way[k]; scale((0..heavy.len()).fold([0.0; 3], |c, i| add(c, scale(add(to, quat_rotate(turn, add(scale(p[heavy[i]], s), quat_rotate(q[heavy[i]], links[i].centre)))), links[i].mass))), 1.0 / links.iter().map(|l| l.mass).sum::<f64>()) };
            let last = (n - 1) as isize;
            if f < 0 { quat_rotate(quat_conj(lap.0), sub(at((f + last) as usize), lap.1)) } else if f > last { add(quat_rotate(lap.0, at((f - last) as usize)), lap.1) } else { at(f as usize) }
        };
        let path: Vec<V3> = (-1..=n as isize).map(|f| if looped || (0..n as isize).contains(&f) { round(f) } else { [f64::NAN; 3] }).collect();
        let (most, f) = (0..n).map(|f| (len(add(scale(add(sub(path[f + 2], path[f + 1]), sub(path[f], path[f + 1])), fps * fps), [0.0, gb_physics::GRAVITY, 0.0])), f)).filter(|x| x.0.is_finite()).fold((0.0, 0), |m, x| if x.0 > m.0 { x } else { m });
        report["pull"]["savedMost"] = json!(round_sig(most * links.iter().map(|l| l.mass).sum::<f64>(), 4));
        report["pull"]["savedTime"] = json!(r(times[f], 4));
        report["pull"]["note"] = json!("on all that is held, together. most is of the simulation, before its turns were put back in their limits and written as keys, and savedMost is of the saved clip");
    }
    if let (Some(f),Some(g),Some(old))=(fluid,&grouping,fluid_before.take()) {
        // Validate real rebuilt candidate before saving. This is a second
        // measurement, not another solve or proof of fluid convergence.
        free_for_fluid(&clip)?;
        ensure!(fixed.is_empty(),"fluid swing has moving descendants treated as rigid: {}. Name them in --part too, or use motion fluid to diagnose only",fixed.join(", "));
        let now=super::fluid::analyze(path,&asset,&clip,&weights,s,f,Some(g))?;
        let expected=old.wrenches.iter().flatten().fold([0.0;3],|p,w|add(p,scale(w.force,1.0/fps)));
        let delta = |p:&Value,q:&Value| {
            let (a,b)=(j::nums(p),j::nums(q));
            if a.len()==3&&b.len()==3 {json!([b[0]-a[0],b[1]-a[1],b[2]-a[2]])}else{Value::Null}
        };
        let changed=json!({
            "meanFluidN":delta(&old.report["meanFluidN"],&now.report["meanFluidN"]),
            "meanUnaccountedN":delta(&old.report["unaccounted"]["meanN"],&now.report["unaccounted"]["meanN"]),
            "meanSelectedFluidN":delta(&old.report["grouped"]["selectedAboutBodyCom"]["meanN"],&now.report["grouped"]["selectedAboutBodyCom"]["meanN"])
        });
        let mut moved=(0.0,0.0,0usize);
        for t in (0..2*n-1).map(|k|if k%2==0{times[k/2]}else{0.5*(times[k/2]+times[k/2+1])}) {
            let a=gb_motion::posed_skin(&asset,Some(&before),t).0;
            let b=gb_motion::posed_skin(&asset,Some(&clip),t).0;
            for (i,(a,b)) in a.chunks_exact(3).zip(b.chunks_exact(3)).enumerate() {
                let length=len(sub([a[0] as f64,a[1] as f64,a[2] as f64],[b[0] as f64,b[1] as f64,b[2] as f64]))*s;
                if length>moved.0 {moved=(length,t,i);}
            }
        }
        report["fluid"]=json!({"mode":"one-way frozen reference-path wrenches, not fluid feedback",
            "reference":old.compact(),"candidate":now.compact(),"candidateMinusReference":changed,
            "appliedSelectedImpulseNs":swung.fluid_impulse,"expectedSelectedImpulseNs":expected,
            "impulseAccountingErrorNs":len(sub(swung.fluid_impulse,expected)),
            "trackingBuoyancy":{"mode":if a.limp {"limp; zero feed-forward"}else{"powered; effective weight in upright reference"},
                "links":heavy.iter().zip(links.iter().zip(&buoyancy)).map(|(bone,(l,b))|json!({
                    "bone":name(*bone),"gravityN":l.mass*gb_physics::GRAVITY,"buoyancyN":b.force,
                    "effectiveWeightN":l.mass*gb_physics::GRAVITY-b.force,"massCentreLocalM":l.centre,"buoyancyCentreLocalM":b.centre
                })).collect::<Vec<_>>(),
                "note":"Buoyancy modifies only powered tracking's nominal gravity counter-torque, about each joint including its selected descendants. The actual fluid wrench remains applied once. Distinct centres can give a couple even at neutral total density; limp gets no compensation."},
            "savedSkin":{"maxDisplacementM":moved.0,"timeS":moved.1,"vertex":moved.2,"looks":2*n-1,"note":"actual posed dense skin vs original clip, not LOD or strain acceptance"},
            "correctionId":id,"note":"Only selected rigid links receive prescribed fluid impulse. Pull excludes this impulse; prescribed carrier load is reported but carrier dynamics are not solved. Candidate loads are a new measurement and were not used to solve it. The first wrench is frozen for one-shot pre-settling."
        });
        report["pull"]["meaning"]=json!("carrier force after subtracting external fluid and contact impulse, not total thrust");
    }
    if let Some((_, had)) = &bare { report["insteadOf"] = json!(had); }
    report["body"] = json!({"goes": if travels { "along the clip's own path" } else if looped && speed > 0.0 { "straight on at one speed" } else { "nowhere" }, "withinM": round_sig(off_way.1, 2), "withinDeg": r(off_way.0, 2)});
    let mut next: Vec<String> = vec![];
    if hangs {
        // In the saved clip, at each frame and halfway to the next.
        let within = a.within.unwrap_or(STRAYS * size(&asset) * s);
        let looks: Vec<f64> = (0..2 * n - 1).map(|k| if k % 2 == 0 { times[k / 2] } else { 0.5 * (times[k / 2] + times[k / 2 + 1]) }).collect();
        // The skin that each leads. Its bone stays, but skin near the joint bends with what is above it.
        let lead: Vec<usize> = (0..asset.vertex_count()).map(|v| asset.skin_index[4 * v + (0..4).max_by(|a, c| asset.skin_weight[4 * v + a].total_cmp(&asset.skin_weight[4 * v + c]).then(c.cmp(a))).unwrap()] as usize).collect();
        let own: Vec<Vec<usize>> = held.iter().map(|i| (0..lead.len()).filter(|v| lead[*v] == heavy[*i]).collect()).collect();
        // For each time and each that is held: how far it strays, how far it is turned, and how far its skin goes.
        let seen: Vec<Vec<[f64; 3]>> = looks.par_iter().map(|t| {
            let ((q, p), (q0, p0)) = (pose(&asset, &clip, *t).0.world_all(), pose(&asset, &before, *t).0.world_all());
            let (x, y) = (gb_motion::posed_skin(&asset, Some(&clip), *t).0, gb_motion::posed_skin(&asset, Some(&before), *t).0);
            held.iter().zip(&own).map(|(i, own)| {
                let b = heavy[*i];
                let skin = own.iter().map(|v| (0..3).map(|c| (x[3 * v + c] - y[3 * v + c]) as f64).map(|d| d * d).sum::<f64>().sqrt()).fold(0.0, f64::max);
                [len(sub(p[b], p0[b])) * s, off(q[b], q0[b]), skin * s]
            }).collect()
        }).collect();
        let strays: Vec<Value> = held.iter().enumerate().map(|(h, &i)| {
            let b = heavy[i];
            let [far, turned, skin] = [0, 1, 2].map(|a| (0..looks.len()).map(|k| (seen[k][h][a], looks[k])).fold((0.0, 0.0), |m, x| if x.0 > m.0 { x } else { m }));
            // The file blends from one frame to the next, which cuts the corners of a quick clip.
            let at_frames = (0..looks.len()).step_by(2).all(|k| seen[k][h][0] <= within && seen[k][h][1] <= TWISTS);
            ensure!(far.0 <= within && turned.0 <= TWISTS, "{} would be {} m from where the clip has it at {} s, and turned {} degrees at {} s. It may be {} m and {TWISTS} degrees. {}{}", name(b), round_sig(far.0, 3), r(far.1, 3), round_sig(turned.0, 3), r(turned.1, 3), round_sig(within, 3), if at_frames { "At the frames it is, but not between them: raise motion.fps" } else { "The joints don't reach, or two hands pull apart: raise --most, hold fewer, mend the clip" }, if a.within.is_some() { ", or allow more with --within" } else { "" });
            Ok(json!({"bone": name(b), "straysM": round_sig(far.0, 2), "time": r(far.1, 4), "straysDeg": r(turned.0, 2), "turnTime": r(turned.1, 4), "skinMovesM": round_sig(skin.0, 2), "skinTime": r(skin.1, 4)}))
        }).collect::<Result<_>>()?;
        report["heldWithin"] = json!({"m": round_sig(within, 3), "deg": TWISTS});
        report["held"] = json!(strays);
        if let Some((b, c)) = &went {
            let (far, t) = times.iter().map(|t| (len(c.at(*t)) * s, *t)).fold((0.0, 0.0), |m, x| if x.0 > m.0 { x } else { m });
            report["bodyMoves"] = json!({"bone": name(*b), "mostM": round_sig(far, 3), "time": r(t, 4)});
        }
    }
    if !fixed.is_empty() { next.push(format!("The clip moves bones that were weighed as if fixed to a swinging piece: {}. Name them in --part as well, so that they swing too.", fixed.join(", "))); }
    if looped {
        report["roundsToRepeat"] = json!(swung.rounds);
        if hits.is_some() || hangs || fluid.is_some() {
            report["loop"] = json!({"settled": swung.settled, "lastRoundsApartDeg": r(swung.apart.to_degrees(), 2), "fasterAtEndDegPerS": r(swung.faster.to_degrees(), 1), "closedByDeg": r(swung.closed.to_degrees(), 2)});
            if hangs {
                // Where the saved clip ends against where it begins.
                let (a, b) = (after[0].world_all(), after[n - 1].world_all());
                report["loop"]["fasterAtEndMPerS"] = json!(round_sig(swung.ahead, 2));
                report["loop"]["savedSeam"] = json!({"m": round_sig(heavy.iter().map(|b_| len(sub(a.1[*b_], b.1[*b_]))).fold(0.0, f64::max) * s, 2), "deg": r(heavy.iter().map(|b_| off(a.0[*b_], b.0[*b_])).fold(0.0, f64::max), 3)});
            }
            if !swung.settled { report["loop"]["note"] = json!("It never quite repeats, as contact throws it a little otherwise each round. The end was turned to meet the start, so its pushes are those of one round and not of a steady loop."); }
        }
    } else {
        if !swung.still { next.push("It was still swinging when the clip began. Raise --damping.".into()); }
        if swung.left > 0.2 { report["stillMovingDegPerS"] = json!(r(swung.left.to_degrees(), 1)); next.push("The clip ends before it comes to rest. Make the clip longer, or raise --damping.".into()); }
    }
    report["changed"] = json!(!curves.is_empty());
    let saved = json!({"withinDeg": r(wrong, 2), "pastLimitDeg": r(over.0.max(0.0), 2), "looks": looks, "solverPutBackDeg": r(swung.over.to_degrees(), 3)});
    // What lies on something may carry a load and not move at all.
    let tell = |h: &Hits| h.report(&On_ { asset: &asset, recipe: &recipe, source: &source, heavy: &heavy, links: &links, start: (&sq, &sp), s }, &After { before: &before, clip: &clip, times: &times, moved: !curves.is_empty(), spans: &spans }, &swung.hits, a.gap.unwrap_or(0.0), a.friction.unwrap_or(FRICTION), out);
    let no_range: Vec<_> = heavy.iter().filter(|&&b| matches!(&joint_table.rows[b].intent.rotation, RotationIntent::Undeclared | RotationIntent::Unresolved { .. })).map(|&b| name(b)).collect();
    if !no_range.is_empty() {
        next.push(format!("No resolved rotation range is declared for {}, so the effective allowed range is zero. Per-bone rotation ranges are declared in rig.constraints.BONE; see globberator describe --field rig.constraints.", no_range.join(", ")));
    }
    if curves.is_empty() {
        if no_range.is_empty() { next.push("The clip doesn't throw it, so there is nothing to change.".into()); }
        if had { report["removed"] = json!(id); }
        if fluid.is_some() { report["saved"] = saved.clone(); }
        if let Some(h) = &hits {
            report["saved"] = saved;
            let (told, more) = tell(h)?;
            report["hits"] = told;
            if let Some(m) = more { next.push(m); }
        }
        if had { if let Some(dir) = out { super::clear::save(dir, &given, &mut report)?; } }
    } else {
        report["keys"] = json!(curves.iter().map(|c| c.1.keys.len()).sum::<usize>());
        report["saved"] = saved;
        if let Some(h) = &hits {
            let (told, more) = tell(h)?;
            report["hits"] = told;
            if let Some(m) = more { next.push(m); }
        }
        let (contact, more) = glance(&asset, &Seen { heavy: &heavy, links: &links, before: &before, clip: &clip, after, times: &times, s, up: &|b| up(b).collect(), hits: hits.as_ref(), hangs });
        report["contact"] = contact;
        if let Some(m) = more { next.push(m); }
        if let Some(dir) = out { super::clear::save(dir, &given, &mut report)?; } else { next.push("Add --out DIR to save the changed recipe.".into()); }
    }
    if !next.is_empty() { report["next"] = json!(next.join(" ")); }
    report["note"] = json!(if hangs { "What is held stays where the clip has it, however hard that pulls or pushes. motion balance on the saved recipe says how hard for each. Weights are estimates, and freq is a choice, not a measurement." } else { "The rest of the creature moves as the clip says, however hard that would be. Weights are estimates, and freq is a choice, not a measurement." });
    report["seconds"] = json!(r(began.elapsed().as_secs_f64(), 2));
    if let Some(dir) = out { gb_core::file_access::create_dir_all(dir)?; gb_core::file_access::write(dir.join("report.json"), serde_json::to_string_pretty(&report)?)?; }
    Ok(report)
}

/// This first fluid bake is explicitly isolated from grounded support and
/// authored firm contacts. Unknown/mixed held behavior must not be ignored.
fn free_for_fluid(c:&Clip)->Result<()> {
    super::fluid::times(c,None,None)?;
    ensure!(j::arr(&c.report,"holds").is_empty() && j::arr(&c.report,"typedContacts").is_empty() &&
        j::arr(&c.report["ops"],"ops").iter().all(|o|!matches!(o["op"].as_str(),Some("hold"|"plant"|"lock"|"balance"))),
        "fluid swing does not solve held, planted, locked or balanced motion yet; use motion fluid to measure, not bake it");
    Ok(())
}

/// The times to look at the ground: those given that lie in a span when it is there, and each span's ends and three between them,
/// as a span may be shorter than a frame. None if no span is in the clip.
fn on_ground(spans: &[(f64, f64)], times: &[f64]) -> Vec<f64> {
    let d = *times.last().unwrap();
    let mut out: Vec<f64> = times.iter().copied().filter(|t| spans.is_empty() || spans.iter().any(|s| *t >= s.0 - 1e-6 && *t <= s.1 + 1e-6)).collect();
    for s in spans.iter().filter(|s| s.0 <= d && s.1 >= 0.0) { let (a, b) = (s.0.max(0.0), s.1.min(d)); out.extend((0..5).map(|k| a + (b - a) * k as f64 / 4.0)); }
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    out
}

struct Seen<'a> { heavy: &'a [usize], links: &'a [Link], before: &'a Clip, clip: &'a Clip, after: Vec<Poser>, times: &'a [f64], s: f64, up: &'a (dyn Fn(usize) -> Vec<usize> + Sync), hits: Option<&'a Hits>, hangs: bool }

/// Nothing pushes back unless it is named, so a quick look at where it goes into the body or the ground. It is no measurement, and says so.
fn glance(asset: &Asset, x: &Seen) -> (Value, Option<String>) {
    let name = |b: usize| asset.bones[b].name.as_str();
    // What was named is measured for itself.
    if x.hits.is_some_and(|h| h.ground) { return (json!({"how": "only what --hits names was measured, under hits. Measure the rest with motion touch"}), None); }
    let mut out = json!({"how": "a quick look at the full mesh at each frame, and not a measurement: small touches and the smaller detail levels can be missed. Measure the candidate with motion touch, and the ground with motion audit"});
    let trans: Vec<Vec<V3>> = x.after.iter().map(|p| p.t.clone()).collect();
    let quats: Vec<Vec<Quat>> = x.after.iter().map(|p| p.q.clone()).collect();
    let was: Vec<Vec<Quat>> = x.times.iter().map(|t| pose(asset, x.before, *t).0.q).collect();
    let mut inside = vec![];
    if x.hits.is_some() { out["body"] = json!("only what --hits names was measured, under hits. Measure the rest with motion touch"); }
    for top in (0..x.links.len()).filter(|i| x.links[*i].on.is_none() && x.hits.is_none() && !x.hangs) {
        let tree: Vec<usize> = (0..x.links.len()).filter(|i| std::iter::successors(Some(*i), |i| x.links[*i].on).any(|x| x == top)).map(|i| x.heavy[i]).collect();
        let c = Chain { name: name(x.heavy[top]).into(), bones: tree, ends: vec![], params: DynParams::appendage(), contacts: vec![] }.asked_for(asset);
        if let Some((far, f)) = still_inside(&c, &Poser::new(asset), &trans, &was, &quats) { inside.push(json!({"from": c.name, "byM": round_sig(far * x.s, 3), "time": round_dp(x.times[f], 4)})); }
    }
    if x.hangs { out["body"] = json!("not looked at, as all of it moves. Measure it with motion touch"); }
    let mut next = vec![];
    if !inside.is_empty() { out["goesInside"] = json!(inside); next.push("It seems to go into the body, which only pushes back where --hits names it."); }
    // Only while the clip says that it is on the ground.
    let spans: Vec<(f64, f64)> = j::rows(&x.clip.report["groundTimes"]).into_iter().filter(|s| s.len() == 2).map(|s| (s[0], s[1])).collect();
    if x.clip.report["grounded"] == json!(false) { out["ground"] = json!("not looked at, as this clip is off the ground"); } else {
        let times = on_ground(&spans, x.times);
        out["ground"] = if spans.is_empty() { json!("looked at for the whole clip") } else { json!({"lookedAt": spans}) };
        // All skin that any of them moves, near their roots too.
        let led: Vec<usize> = (0..asset.vertex_count()).filter(|&v| (0..4).any(|k| asset.skin_weight[4 * v + k] > 0.0 && { let b = asset.skin_index[4 * v + k] as usize; std::iter::once(b).chain((x.up)(b)).any(|b| x.heavy.contains(&b)) })).collect();
        let low = |c: &Clip| times.par_iter().map(|t| { let p = gb_motion::posed_skin(asset, Some(c), *t).0; (led.iter().map(|v| p[3 * v + 1] as f64).fold(f64::INFINITY, f64::min), *t) }).reduce(|| (f64::INFINITY, 0.0), |a, b| if b.0 < a.0 { b } else { a });
        let (was, now) = (low(x.before), low(x.clip));
        if now.0 < was.0.min(0.0) - 1e-3 * size(asset) { out["belowGround"] = json!({"byM": round_sig(-now.0 * x.s, 3), "time": round_dp(now.1, 4)}); next.push("It goes below the ground, which only pushes back with --hits ground."); }
    }
    let next = (!next.is_empty()).then(|| if x.hangs { "It goes below the ground, which doesn't push back on a body that is held. Hold it higher, or raise --freq.".into() } else { format!("{} Name what it goes into with --hits, raise --freq, or measure it with motion touch and then use motion clear with an --id of its own.", next.join(" ")) });
    (out, next)
}

// BEGIN RESULT FACTS
pub(crate) fn result_facts(command: &str) -> &'static [(&'static str, &'static str)] {
    match command {
        "motion swing" => &[
            ("apartWhilePushedM", "Min/max actual skin gap while proxy applies push (m)."),
            ("appliedSelectedImpulseNs", "Prescribed fluid impulse applied to selected rigid links (N·s), vector."),
            ("atLimit", "Fraction of simulated samples at joint departure/authority cap."),
            ("bodyMoves", "Maximum displacement of carrier bone versus authored clip (m), time (s)."),
            ("closedByDeg", "Loop closure correction magnitude in degrees after last simulated lap; not proof of periodic equilibrium."),
            ("insteadOf", "Existing selected springs replaced by this clip's baked correction."),
            ("itsOwn", "Same-part selected and other bone pieces in a measured skin pair."),
            ("met", "False when no proxy hit/push occurred."),
            ("mostFrameN", "Peak frame-averaged normal contact force (N), excludes friction."),
            ("passThroughAsBuried", "Proxy separation unavailable because pieces begin deeply overlapped."),
            ("passThroughAsJoined", "Pair is joined at rest and does not get separate contact proxy."),
            ("passThroughAsThin", "Contact proxy unavailable for thin/small geometry."),
            ("roundsToRepeat", "Number of simulated repetition rounds used for loop convergence."),
            ("savedMost", "Peak held-body pull estimated from rebuilt saved key trajectory (N), distinct from simulator peak."),
            ("savedSkin", "Maximum dense posed skin displacement between original and rebuilt clip (m) at frame/midpoint samples, no LOD clearance/strain verdict."),
            ("skinMovesM", "Maximum local skin movement near pinned joint (m), not held bone drift."),
            ("solverPutBackDeg", "Largest simulated joint movement removed by the authored limit solver, degrees."),
            ("takenAsFixed", "Animated descendants modeled as fixed masses; lists bones, relative movement as fraction of reach, and time (s)."),
            ("trackingBuoyancy", "Powered reference tracking uses effective gravity weight adjusted by buoyancy (N) at distinct centers (local m); limp has zero feed-forward; prescribed fluid wrench applied once."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
