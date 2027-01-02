//! Optional prescribed-motion loads from a homogeneous fluid. The final posed
//! recipe skin is sampled, not the animator's stock gait or a rigid box. This
//! is a diagnostic, never fed back to poses, the medium or a game export.
use anyhow::{bail, ensure, Context, Result};
use gb_core::{diagnostic::{Diagnostic,pointer},math::*, json as j, Recipe};
use gb_motion::{Channel, Clip};
use gb_physics::{fluid::{self, Load, Medium}, GRAVITY, Wrench};
use gb_rig::{Asset, mass::{masses, Masses}};
use serde_json::{json, Value};
use std::path::Path;

#[derive(Clone, Debug)]
pub struct Args {
    pub clip: String, pub medium: String, pub density: Option<f64>, pub normal: Option<f64>, pub tangent: Option<f64>,
    pub flow: V3, pub in_place: bool, pub velocity: Option<V3>, pub from: Option<f64>, pub to: Option<f64>,
    pub columns: usize, pub voxel: Option<f64>,
}

/// A bounded scan with just three posed skins in memory at a time.
const MAX_WORK: usize = 30_000_000;
const MAX_INTERVALS: usize = 4000;
const MOST_ROWS: usize = 16;

fn affordable(faces: usize, verts: usize, intervals: usize) -> Result<()> {
    let faces = faces.saturating_mul(intervals);
    let verts = verts.saturating_mul(intervals.saturating_mul(2).saturating_add(1));
    if intervals > MAX_INTERVALS || faces > MAX_WORK || verts > MAX_WORK {
        return Err(gb_core::diagnostic::Diagnostic::error("fluid.workLimit", "fluid", "motion fluid",
            format!("fluid load analysis would sample {faces} panels and {verts} skin points over {intervals} intervals"),
            Some(json!({"panelSamples":faces,"skinPointSamples":verts,"intervals":intervals})),json!({"properties":{"panelSamples":{"maximum":MAX_WORK},"skinPointSamples":{"maximum":MAX_WORK},"intervals":{"maximum":MAX_INTERVALS}}})).into());
    }
    Ok(())
}

/// Recorded world journey, or an explicitly substituted straight velocity.
/// Internal pose tracks (including authored pelvis translations) always play.
pub(super) struct Travel<'a> { times: &'a [f32], recorded: Option<Vec<(Quat, V3)>>, velocity: V3, mode: &'static str }
impl<'a> Travel<'a> {
    pub(super) fn read(c: &'a Clip, a: &Args, s: f64) -> Result<Self> {
        ensure!(a.velocity.is_none() || a.in_place, Diagnostic::error("fluid.velocityNeedsInPlace",c.name.clone(),"--velocity","--velocity requires --in-place",a.velocity.map(|v|json!(v)),json!({"when":{"--in-place":false},"absent":true})));
        let has = c.report["travel"].as_array().is_some_and(|r| r.len() >= 2);
        if a.in_place {
            Ok(Self { times: &c.times, recorded: None, velocity: a.velocity.unwrap_or([0.0;3]), mode: "supplied in-place travel" })
        } else if has {
            let rows = gb_motion::loose::journey(c, false).into_iter().map(|(q,p)| (q,scale(p,s))).collect::<Vec<_>>();
            ensure!(rows.len() == c.times.len() && rows.iter().all(|(q,p)| q.iter().chain(p).all(|x| x.is_finite())),
                "clip {} has no measurable recorded journey", c.name);
            Ok(Self {times:&c.times, recorded:Some(rows), velocity:[0.0;3], mode:"recorded clip journey"})
        } else {
            ensure!(c.report["speed"].as_f64().unwrap_or(0.0).abs() <= 1e-9,
                "{} has only a nominal speed, not a recorded world path; --in-place specifies substituted travel and --velocity is its optional m/s vector", c.name);
            Ok(Self {times:&c.times, recorded:None, velocity:[0.0;3], mode:"no recorded journey; local pose only"})
        }
    }
    pub(super) fn at(&self, t: f64) -> (Quat,V3) {
        let Some(v) = &self.recorded else { return (QID,scale(self.velocity,t)); };
        let k = self.times.partition_point(|a| (*a as f64) <= t).clamp(1,self.times.len()-1)-1;
        let (a,b) = (self.times[k] as f64,self.times[k+1] as f64);
        let u = ((t-a)/(b-a)).clamp(0.0,1.0);
        (quat_slerp(v[k].0,v[k+1].0,u), lerp3(v[k].1,v[k+1].1,u))
    }
}

/// Exact chosen interval ends and every existing key between them. A mixed
/// clip's explicitly grounded sub-key spans cannot be missed by sampling.
pub(super) fn times(c: &Clip, from: Option<f64>, to: Option<f64>) -> Result<Vec<f64>> {
    ensure!(c.times.len() >= 2 && c.times.iter().all(|t| t.is_finite()) && c.times.windows(2).all(|w| w[1] > w[0]),
        "clip {} has no increasing sample times", c.name);
    let (start,end) = (c.times[0] as f64,*c.times.last().unwrap() as f64);
    let (a,b) = (from.unwrap_or(start),to.unwrap_or(end));
    ensure!(a.is_finite() && b.is_finite() && a >= start-1e-6 && b <= end+1e-6 && b > a,
        Diagnostic::error("fluid.interval",c.name.clone(),"--from/--to","interval must increase within the clip",Some(json!([a,b])),json!({"items":{"type":"number","minimum":start-1e-6,"maximum":end+1e-6},"increasing":true})));
    let (a,b) = (a.max(start),b.min(end));
    if c.report["grounded"] != json!(false) {
        let spans = j::rows(&c.report["groundTimes"]);
        let meets = spans.is_empty() || spans.iter().any(|s| s.len()==2 && s[0] <= b+1e-9 && s[1] >= a-1e-9);
        ensure!(!meets, Diagnostic::error("fluid.grounded",c.name.clone(),format!("/motion/clips/{}/ground",pointer(&c.name)),"selected interval overlaps ground support",Some(json!({"interval":[a,b],"groundTimes":spans})),json!({"groundOverlap":false})));
    }
    let mut t = vec![a];
    t.extend(c.times.iter().map(|x| *x as f64).filter(|x| *x > a+1e-6 && *x < b-1e-6));
    t.push(b);
    ensure!(t.windows(2).all(|w| w[1]-w[0] >= 1e-6), "fluid velocity needs at least a microsecond per sampled interval");
    Ok(t)
}

struct Frame { skin: Vec<V3>, centres: Option<Vec<V3>>, com: Option<V3> }
fn frame(asset: &Asset, clip: &Clip, t: f64, journey: &Travel<'_>, s: f64, weighed: Option<&Masses>) -> Frame {
    let (q, p) = journey.at(t);
    let world = |x: V3| add(quat_rotate(q,x),p);
    let skin = gb_motion::posed_skin(asset,Some(clip),t).0.chunks_exact(3).map(|x| world(scale([x[0] as f64,x[1] as f64,x[2] as f64],s))).collect();
    let centres: Option<Vec<V3>> = weighed.map(|w| {
        let (m, at) = gb_motion::pose_at(asset,Some(clip),t);
        w.bones.iter().enumerate().map(|(i,b)| {
            let local = sub(b.at,scale(asset.bones[i].rest,s));
            let r = [0,1,2].map(|k| m[i][k]*local[0]+m[i][k+3]*local[1]+m[i][k+6]*local[2]);
            world(add(scale(at[i],s),r))
        }).collect()
    });
    let com = weighed.zip(centres.as_ref()).map(|(w,c)| {
        scale(c.iter().zip(&w.bones).fold([0.0;3],|v,(p,b)| add(v,scale(*p,b.mass))),1.0/w.bones.iter().map(|b|b.mass).sum::<f64>())
    });
    Frame {skin,centres,com}
}

/// Time-weighted signed means and independent maxima, with the signed vector
/// and actual time rather than a componentwise maximum that never occurred.
#[derive(Clone, Copy, Default)]
struct Stats {
    total: Load, seconds: f64,
    force: (f64,f64,V3), torque: (f64,f64,V3), power: (f64,f64),
}
impl Stats {
    fn add(&mut self, f: Load, t: f64, dt: f64) {
        let (n,m) = (len(f.force),len(f.turn));
        if self.seconds==0.0 || n>self.force.0 {self.force=(n,t,f.force);}
        if self.seconds==0.0 || m>self.torque.0 {self.torque=(m,t,f.turn);}
        if self.seconds==0.0 || f.body_power.abs()>self.power.0.abs() {self.power=(f.body_power,t);}
        self.total=self.total.plus(f.by(dt));
        self.seconds+=dt;
    }
    fn mean(&self)->Load { self.total.by(1.0/self.seconds.max(1e-30)) }
    fn report(&self)->Value {
        let f=self.mean();
        json!({"meanN":f.force,"mostN":{"magnitude":self.force.0,"timeS":self.force.1,"vector":self.force.2},
            "meanNm":f.turn,"mostNm":{"magnitude":self.torque.0,"timeS":self.torque.1,"vector":self.torque.2},
            "meanDragN":f.drag,"meanTransverseN":f.transverse,"meanBodyPowerW":f.body_power,
            "peakBodyPowerW":{"value":self.power.0,"timeS":self.power.1},"meanRelativePressurePowerW":f.relative_power,"meanPanelAreaM2":f.area})
    }
}
#[derive(Clone, Copy, Default)]
struct Both { pressure:Stats, buoyancy:Stats }
impl Both {
    fn add(&mut self,p:Load,b:Load,t:f64,dt:f64) {self.pressure.add(p,t,dt);self.buoyancy.add(b,t,dt);}
    fn report(&self,buoyant:bool)->Value {
        json!({"pressure":self.pressure.report(),"buoyancy":buoyant.then(||self.buoyancy.report())})
    }
}

struct Sample { time:f64, dt:f64, pressure:Load, buoyancy:Option<Load>, about:V3, com_velocity:Option<V3>, residual:Option<V3> }
impl Sample {
    fn report(&self)->Value {
        json!({"timeS":self.time,"intervalS":self.dt,"aboutM":self.about,
            "pressureN":self.pressure.force,"pressureNm":self.pressure.turn,"dragN":self.pressure.drag,"transverseN":self.pressure.transverse,
            "bodyPressurePowerW":self.pressure.body_power,"relativePressurePowerW":self.pressure.relative_power,
            "buoyancyN":self.buoyancy.map(|b|b.force),"buoyancyNm":self.buoyancy.map(|b|b.turn),
            "comVelocityMPerS":self.com_velocity,"unaccountedN":self.residual})
    }
}

/// Central difference of the neighboring interval-average COM velocities at their
/// actual midpoint times. No invented endpoint acceleration, including at a loop seam.
fn residual(samples: &mut [Sample], kg:f64)->Option<Value> {
    if samples.len()<3 || kg<=0.0 {return None;}
    let mut mean=[0.0;3];let mut seconds=0.0;let mut most=(0.0,0.0,[0.0;3]);let mut n=0;
    for i in 1..samples.len()-1 {
        let (a,b,c)=(&samples[i-1],&samples[i],&samples[i+1]);
        let (Some(av),Some(cv),Some(buoy))=(a.com_velocity,c.com_velocity,b.buoyancy) else {continue;};
        let acceleration=scale(sub(cv,av),1.0/(c.time-a.time));
        let remaining=sub(scale(add(acceleration,[0.0,GRAVITY,0.0]),kg),add(b.pressure.force,buoy.force));
        if remaining.iter().any(|v|!v.is_finite()) {continue;}
        let (dt,t)=(b.dt,b.time);
        samples[i].residual=Some(remaining);
        let mag=len(remaining);
        if n==0 || mag>most.0 {most=(mag,t,remaining);}
        mean=add(mean,scale(remaining,dt));seconds+=dt;n+=1;
    }
    (n>0).then(||json!({"samples":n,"meanN":scale(mean,1.0/seconds),
        "mostN":{"magnitude":most.0,"timeS":most.1,"vector":most.2},
        "meaning":"additional external force required by estimated COM acceleration after gravity and fluid; no endpoint or torque balance estimate"}))
}

/// Nearest selected ancestor owns each bone's skin load exactly once. A
/// missing owner is a prescribed carrier, not another dynamic piece.
pub(super) struct Grouping {
    pub links: Vec<(usize, V3)>, // selected root bone, fixed rigid COM in its rest axes
    pub owner: Vec<Option<usize>>,
}
pub(super) struct Analysis {
    pub report: Value,
    samples: Vec<Sample>,
    /// Per sampled interval, per rigid link, in world axes and about the
    /// reference link COM. Only available when the grouping is requested.
    pub wrenches: Vec<Vec<Wrench>>,
}
impl Analysis {
    pub fn compact(mut self) -> Value {
        for (rows, more) in [("bones", "moreBones"), ("regions", "moreRegions")] {
            let n = self.report[rows].as_array().map_or(0, Vec::len);
            if n > MOST_ROWS {
                self.report[rows].as_array_mut().unwrap().truncate(MOST_ROWS);
                self.report[more] = json!(n - MOST_ROWS);
            }
        }
        self.report
    }
}
fn medium(a: &Args) -> Result<Medium> {
    let density=match a.medium.as_str() {"water"=>1000.0,"air"=>1.225,_=>bail!("--medium is water or air")};
    let medium=Medium{density:a.density.unwrap_or(density),flow:a.flow,normal:a.normal.unwrap_or(1.0),tangent:a.tangent.unwrap_or(0.01)};
    ensure!((0.0..=1e9).contains(&medium.density),Diagnostic::error("fluid.density","fluid","--density","density outside supported range",Some(json!(medium.density)),json!({"type":"number","minimum":0,"maximum":1e9})));
    for (flag,value) in [("--normal",medium.normal),("--tangent",medium.tangent)] {
        ensure!((0.0..=100.0).contains(&value),Diagnostic::error("fluid.coefficient","fluid",flag,"coefficient outside supported range",Some(json!(value)),json!({"type":"number","minimum":0,"maximum":100})));
    }
    ensure!(a.flow.iter().chain(a.velocity.iter().flatten()).all(|x|x.is_finite()&&x.abs()<=1e5),"--flow and --velocity are finite X,Y,Z metres per second (up to 100000 per component)");
    ensure!((20..=400).contains(&a.columns),"--columns is 20 to 400");
    Ok(medium)
}

pub fn command(path:&Path,a:&Args,out:Option<&Path>)->Result<Value> {
    let began=std::time::Instant::now();
    ensure!(path.extension().is_none_or(|e|e!="glb"),"motion fluid needs a recipe, not an exported GLB");
    medium(a)?;
    if let Some(o)=out {ensure!(o!=path && gb_core::file_access::canonicalize(o).ok().zip(gb_core::file_access::canonicalize(path).ok()).is_none_or(|(a,b)|a!=b),Diagnostic::error("fluid.outputAlias","fluid","--out","output must not replace source recipe",Some(json!(o.display().to_string())),json!({"not":{"const":path.display().to_string()},"distinctResolvedPath":true})));}
    let recipe=Recipe::load(path)?.expanded()?.into_owned();
    let asset=gb_rig::assemble(&recipe,&gb_rig::AssembleOptions{voxel:a.voxel,..Default::default()})?;
    let s=gb_game::resolve_scale(&asset,&recipe,None)?.meters_per_unit;
    ensure!(s.is_finite()&&s>0.0,"the recipe has no valid metre scale");
    let clip=gb_motion::build_clips(&asset,&recipe,Some(std::slice::from_ref(&a.clip)))?.into_iter().find(|c|c.name==a.clip).with_context(||format!("no clip {}",a.clip))?;
    let t=times(&clip,a.from,a.to)?;
    affordable(asset.indices.len()/3,asset.vertex_count(),t.len()-1)?;
    Travel::read(&clip,a,s)?;
    let weights=masses(&asset,&recipe,s,a.columns)?;
    let mut scanned=analyze(path,&asset,&clip,&weights,s,a,None)?;
    scanned.report["seconds"]=json!(began.elapsed().as_secs_f64());
    if let Some(path)=out {
        if let Some(dir)=path.parent().filter(|p|!p.as_os_str().is_empty()) {gb_core::file_access::create_dir_all(dir)?;}
        scanned.report["samples"]=json!(scanned.samples.iter().map(Sample::report).collect::<Vec<_>>());
        gb_core::file_access::write_data(path,serde_json::to_string_pretty(&scanned.report)?)?;
        scanned.report.as_object_mut().unwrap().remove("samples");
        scanned.report["report"]=json!(path);
    }
    Ok(scanned.compact())
}

/// Common bounded posed-panel sampler; neither standalone diagnosis nor
/// selected-chain bake uses mean/peak loads as a time trace.
pub(super) fn analyze(path:&Path,asset:&Asset,clip:&Clip,weights:&Masses,s:f64,a:&Args,grouping:Option<&Grouping>)->Result<Analysis> {
    let began=std::time::Instant::now();
    let medium=medium(a)?;
    let t=times(clip,a.from,a.to)?;
    affordable(asset.indices.len()/3,asset.vertex_count(),t.len()-1)?;
    ensure!(!asset.indices.is_empty()&&asset.vertex_count()>0,"fluid loads need a nonempty skin");
    let travel=Travel::read(clip,a,s)?;
    if let Some(g)=grouping {
        ensure!(g.owner.len()==asset.bones.len()&&g.owner.iter().flatten().all(|x|*x<g.links.len())&&g.links.iter().all(|(i,c)|*i<asset.bones.len()&&c.iter().all(|x|x.is_finite())),
            "invalid fluid rigid-link grouping");
    }
    let kg=weights.bones.iter().map(|b|b.mass).sum::<f64>();
    let volume=weights.volume.iter().map(|v|v.0).sum::<f64>();
    ensure!(kg.is_finite()&&volume.is_finite(),"nonfinite rest mass or volume");
    let mut why=vec![];
    if kg<=0.0||volume<=0.0 {why.push("no closed positive rest volume/mass was measured".to_string());}
    if !weights.open.is_empty() {why.push(format!("open skin: {}",weights.open.iter().map(|o|o.0.as_str()).collect::<Vec<_>>().join(", ")));}
    if !weights.doubts.is_empty() {why.push("some closed skins have uncertain crossings or skin pairing".into());}
    if weights.bones.iter().enumerate().any(|(i,_)|weights.known(&asset,i).is_err()) {why.push("some bone masses are not known".into());}
    if clip.tracks.iter().any(|tr|matches!(&tr.channel,Channel::Scale(v) if v.iter().flatten().any(|v|(*v-1.0).abs()>1e-5))) {
        why.push("animated bone scales change volume; only rigid rest-volume buoyancy is supported".into());
    }
    let reliable=why.is_empty();
    if let Some(g)=grouping {
        let spread=if volume>0.0 {weights.volume.iter().map(|(v,e)|v*e).sum::<f64>()/volume}else{1.0};
        ensure!(spread.is_finite() && spread<=0.05,"fluid swing volume columns disagree by {:.1}%; limit is 5%",100.0*spread);
        ensure!(reliable, "fluid swing needs reliable rest mass and displacement: {}", why.join("; "));
        for (i,(bone,_)) in g.links.iter().enumerate() {
            let (v,e)=g.owner.iter().zip(&weights.volume).filter(|(o,_)|**o==Some(i)).fold((0.0,0.0),|(v,e),(_,w)|(v+w.0,e+w.0*w.1));
            ensure!(v>0.0 && (e/v).is_finite() && e/v<=0.05,
                "fluid swing needs a reliable closed volume for {}; volume {:.6}m³, relative column disagreement {:.3}% (requires positive volume and <= 5%)",asset.bones[*bone].name,v,100.0*e/v);
        }
    }
    let weighed=reliable.then_some(weights);
    let mut total=Both::default();
    let mut bones=vec![Both::default();asset.bones.len()];
    let mut regions=vec![Stats::default();asset.regions.len()];
    let mut samples=Vec::with_capacity(t.len()-1);
    let group_count=grouping.map_or(0,|g|g.links.len());
    let mut wrenches=Vec::new();
    let mut link_stats=vec![Stats::default();group_count];
    let mut selected=Stats::default();
    let mut carrier=Stats::default();
    let mut partition_error=0.0f64;
    let mut moment_error=0.0f64;
    let mut left=frame(&asset,&clip,t[0],&travel,s,weighed);
    for w in t.windows(2) {
        let dt=w[1]-w[0];let at=(w[0]+w[1])*0.5;
        let right=frame(&asset,&clip,w[1],&travel,s,weighed);
        let mid=frame(&asset,&clip,at,&travel,s,weighed);
        let about=mid.com.unwrap_or_else(||scale(mid.skin.iter().fold([0.0;3],|p,x|add(p,*x)),1.0/mid.skin.len() as f64));
        let mut push=Load::default();let mut on=vec![Load::default();asset.bones.len()];let mut where_=vec![Load::default();asset.regions.len()];
        for face in asset.indices.chunks_exact(3) {
            let ids=[face[0] as usize,face[1] as usize,face[2] as usize];
            let v=scale(ids.iter().fold([0.0;3],|p,i|add(p,sub(right.skin[*i],left.skin[*i]))),1.0/(3.0*dt));
            let f=fluid::panel(ids.map(|i|mid.skin[i]),v,medium,about);
            push=push.plus(f);
            // Split a triangle's one load by the mean of its vertex weights, not once for each bone or region that touches it.
            let sum=ids.iter().flat_map(|i|(0..4).map(move|k|4*(*i)+k)).map(|i|asset.skin_weight[i] as f64).sum::<f64>();
            if grouping.is_some() {ensure!(sum>0.0&&sum.is_finite(),"unassigned skin panel in fluid swing at {at} s");}
            if sum>0.0 {
                for i in ids { for k in 4*i..4*i+4 {
                    let b=asset.skin_index[k] as usize;
                    on[b]=on[b].plus(f.by(asset.skin_weight[k] as f64/sum));
                } }
            }
            for i in ids {let r=asset.region[i] as usize;where_[r]=where_[r].plus(f.by(1.0/3.0));}
        }
        let mut buoy=Load::default();let mut by=vec![Load::default();asset.bones.len()];
        if let (Some(a),Some(b),Some(c))=(&left.centres,&mid.centres,&right.centres) {
            for i in 0..asset.bones.len() {
                let f=fluid::buoyancy(medium.density,weights.volume[i].0,b[i],scale(sub(c[i],a[i]),1.0/dt),about);
                by[i]=f;buoy=buoy.plus(f);
            }
        }
        ensure!(push.finite()&&buoy.finite()&&on.iter().chain(&where_).chain(&by).all(|f|f.finite()),"nonfinite fluid load at {at} s");
        total.add(push,buoy,at,dt);
        if let Some(g)=grouping {
            let (q,p)=travel.at(at);
            let (m,position)=gb_motion::pose_at(asset,Some(clip),at);
            let link_com:Vec<V3>=g.links.iter().map(|(i,centre)| {
                let rotated=[0,1,2].map(|k|m[*i][k]*centre[0]+m[*i][k+3]*centre[1]+m[*i][k+6]*centre[2]);
                add(quat_rotate(q,add(scale(position[*i],s),rotated)),p)
            }).collect();
            // Both skin influences and rest-volume loads are disjoint in
            // this list. Do not duplicate a descendant on multiple links.
            let mut links=vec![Load::default();group_count];
            let mut other=Load::default();
            for (owner,load) in g.owner.iter().zip(on.iter().zip(&by).map(|(p,b)|p.plus(*b))) {
                if let Some(i)=owner {links[*i]=links[*i].plus(load);} else {other=other.plus(load);}
            }
            let own=links.iter().fold(Load::default(),|l,x|l.plus(*x));
            let force_error=len(sub(add(own.force,other.force),add(push.force,buoy.force)));
            let torque_error=len(sub(add(own.turn,other.turn),add(push.turn,buoy.turn)));
            ensure!(force_error<=1e-8*(len(own.force)+len(other.force)+len(push.force)+len(buoy.force)).max(1.0) &&
                torque_error<=1e-8*(len(own.turn)+len(other.turn)+len(push.turn)+len(buoy.turn)).max(1.0),
                "fluid swing cannot account for all loads at {at} s: force residual {force_error}N, torque residual {torque_error}Nm");
            partition_error=partition_error.max(force_error);
            moment_error=moment_error.max(torque_error);
            selected.add(own,at,dt);
            carrier.add(other,at,dt);
            let row=links.into_iter().zip(link_com).zip(&mut link_stats).map(|((mut load,com),stats)|{
                let wrench=Wrench{force:load.force,moment:load.turn}.about(about,com);
                load.turn=wrench.moment;
                stats.add(load,at,dt);
                wrench
            }).collect::<Vec<_>>();
            ensure!(row.iter().all(|w|w.finite()),"nonfinite grouped COM wrench at {at} s");
            wrenches.push(row);
        }
        for ((b,p),f) in bones.iter_mut().zip(on).zip(by) {b.add(p,f,at,dt);}
        for (r,f) in regions.iter_mut().zip(where_) {r.add(f,at,dt);}
        let com_velocity=left.com.zip(right.com).map(|(a,b)|scale(sub(b,a),1.0/dt));
        samples.push(Sample{time:at,dt,pressure:push,buoyancy:reliable.then_some(buoy),about,com_velocity,residual:None});
        left=right;
    }
    let remaining=if reliable {residual(&mut samples,kg)} else {None};
    let mut bone_rows=bones.iter().enumerate().filter(|(i,b)|b.pressure.mean().area>0.0||weights.volume[*i].0>0.0)
        .map(|(i,b)|{let mut r=b.report(reliable);r["bone"]=json!(asset.bones[i].name);r["restVolumeM3"]=json!(weights.volume[i].0);
            (b.pressure.force.0.max(b.buoyancy.force.0),r)}).collect::<Vec<_>>();
    let mut region_rows=regions.iter().enumerate().filter(|(_,r)|r.mean().area>0.0)
        .map(|(i,r)|{let mut v=r.report();v["region"]=json!(asset.regions[i]);(r.force.0,v)}).collect::<Vec<_>>();
    bone_rows.sort_by(|a,b|b.0.total_cmp(&a.0));region_rows.sort_by(|a,b|b.0.total_cmp(&a.0));
    let mean_fluid=total.pressure.mean().plus(total.buoyancy.mean());
    let mut report=json!({"recipe":path,"clip":a.clip,"units":{"distance":"m","time":"s","force":"N","torque":"Nm","power":"W","density":"kg/m3","area":"m2","volume":"m3"},
        "medium":{"name":a.medium,"density":medium.density,"flowMPerS":medium.flow,"normal":medium.normal,"tangent":medium.tangent},
        "travel":{"mode":travel.mode,"suppliedVelocityMPerS":a.velocity,"nominalSpeedIgnoredMPerS":clip.report["speed"].as_f64().map(|v|v*s),
            "note":"the final local pose always plays; recorded journey is an optional world transform, not stock speed added to it"},
        "interval":{"fromS":t[0],"toS":t[t.len()-1],"samples":samples.len(),"rule":"actual posed skin at interval midpoints, velocities from both actual endpoint poses"},
        "mass":{"estimatedKg":kg,"estimatedClosedRestVolumeM3":volume,"volumeCellM":weights.cell,"columns":a.columns,
            "weightedVolumeSpread":if volume>0.0 {weights.volume.iter().map(|(v,e)|v*e).sum::<f64>()/volume}else{0.0},
            "buoyancyAvailable":reliable,"whyUnavailable":why},
        "metersPerUnit":s,"torqueAbout":if reliable {"instantaneous estimated COM, world axes"}else{"instantaneous vertex-average position, world axes (mass/volume incomplete)"},
        "pressure":total.pressure.report(),"buoyancy":reliable.then(||total.buoyancy.report()),
        "meanFluidN":reliable.then_some(mean_fluid.force),"meanFluidNm":reliable.then_some(mean_fluid.turn),
        "meanUpwardWeightShare":if reliable {Some(mean_fluid.force[1]/(kg*GRAVITY))}else{None},
        "unaccounted":remaining,"bones":bone_rows.iter().map(|v|&v.1).collect::<Vec<_>>(),"regions":region_rows.iter().map(|v|&v.1).collect::<Vec<_>>(),
        "note":"Analysis only: two-sided independent panel pressure and tangential drag; transverse is a local reaction, not measured aerodynamic lift. Occlusion, wake, added mass, free surface, propulsion control and fluid feedback are not modeled. Buoyancy uses disjoint closed REST volumes moved with their bones; actual pose-dependent shape volume is not measured. Signed world vectors; per-region pressure shares and per-bone pressure plus buoyancy shares are separate, not double loads. A missing volume is not zero buoyancy. Nothing in the recipe or clip changes.",
        "seconds":began.elapsed().as_secs_f64()});
    if let Some(g)=grouping {
        report["grouped"]=json!({
            "selectedAboutBodyCom":selected.report(),
            "prescribedCarrierAboutBodyCom":carrier.report(),
            "links":g.links.iter().enumerate().map(|(i,(b,_))|{
                let mut row=link_stats[i].report();
                row["bone"]=json!(asset.bones[*b].name);
                row["members"]=json!(g.owner.iter().enumerate().filter(|(_,o)|**o==Some(i)).map(|(b,_)|asset.bones[b].name.as_str()).collect::<Vec<_>>());
                row
            }).collect::<Vec<_>>(),
            "maxForcePartitionErrorN":partition_error,
            "maxMomentPartitionErrorNm":moment_error,
            "note":"Selected and prescribed carrier groups partition every pressure and buoyancy wrench about body COM. Link moments are shifted to that link's reference rigid COM; its force is applied at the simulated COM. Prescribed carrier loads are reported, not solved."
        });
    }
    Ok(Analysis{report,samples,wrenches})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn work_is_bounded_before_sampling() {
        assert!(affordable(100_000,50_000,50).is_ok());
        let err = affordable(2_000_000,500_000,100).unwrap_err();
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("fluid.workLimit","motion fluid"));
        assert_eq!(d.received,Some(json!({"panelSamples":200_000_000,"skinPointSamples":100_500_000,"intervals":100})));
        assert_eq!(d.allowed,json!({"properties":{"panelSamples":{"maximum":30_000_000},"skinPointSamples":{"maximum":30_000_000},"intervals":{"maximum":4000}}}));
        let err=affordable(usize::MAX,usize::MAX,usize::MAX).unwrap_err();
        let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!(d.code,"fluid.workLimit");
        assert_eq!(d.received,Some(json!({"panelSamples":usize::MAX,"skinPointSamples":usize::MAX,"intervals":usize::MAX})));
    }
}

// BEGIN RESULT FACTS
pub(crate) fn result_facts(command: &str) -> &'static [(&'static str, &'static str)] {
    match command {
        "motion fluid" => &[
            ("meanUpwardWeightShare", "Estimated mean upward fluid force divided by gravity weight, dimensionless; null without reliable mass/volume."),
            ("unaccounted", "Extra signed translational force (N) needed after gravity and estimated fluid force; derived from adjacent-interval COM velocities, absent if mass/volume or interval evidence incomplete; not torque balance."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
