//! The declared joint-motion contract is checked on the actual local baked
//! channels. It is not a naturalness gate, a species rule or an automatic
//! clamp. The scene root's separate authored journey is exported afterwards.
use anyhow::{ensure,Result};
use gb_core::{math::*,Recipe};
use gb_rig::{Asset,joint_limits::{JointTable,JointRow,JointIntent,LinearSlide,NativeLoose,Limit,RotationIntent}};
use crate::{Clip,Channel};
use std::collections::BTreeMap;

const TURN_TOL_DEG:f64=0.05;
const ZERO_TURN_DEG:f64=0.0001;
const DELTA_TOL:f64=1e-6;
const SCALE_TOL:f64=1e-6;

/// Shared numeric assessment for baked and reimported actual local TRS.
#[derive(Clone,Copy,Debug)]
pub struct Excess { pub amount:f64, pub tolerance:f64 }
impl Excess { pub fn passes(self)->bool { self.amount <= self.tolerance } }
fn box_excess<const N:usize>(v:[f64;N],bounds:[[f64;2];N])->f64{
    (0..N).map(|i|(bounds[i][0]-v[i]).max(v[i]-bounds[i][1])).fold(0.,f64::max)
}
pub fn rotation_excess(intent:&JointIntent,q:Quat)->Option<Excess>{
    if !q.iter().all(|v|v.is_finite())||q.iter().map(|v|v*v).sum::<f64>()<=1e-12{return None;}
    let limit=intent.effective_rotation();
    Some(Excess{amount:limit.past(q).max(0.),
        tolerance:if matches!(limit,Limit::Zero|Limit::Fixed){ZERO_TURN_DEG}else{TURN_TOL_DEG}})
}
pub fn translation_excess(intent:&JointIntent,slide:Option<&LinearSlide>,d:V3)->Option<Excess>{
    if !d.iter().all(|v|v.is_finite()){return None;}
    let amount=if let Some(slide)=slide{
        let along=dot(slide.axis_rest_world,d);
        len(sub(d,scale(slide.axis_rest_world,along))).max(box_excess([along],[slide.range]))
    }else{box_excess(intent.translation.frame_rest_world.map(|a|dot(a,d)),intent.translation.range)};
    Some(Excess{amount,tolerance:DELTA_TOL})
}
/// The parent linear transform has already been applied to the local
/// delta (rotation alone preserves radius, anisotropic scale does not).
pub fn loose_excess(spec:&NativeLoose,world_delta:V3)->Option<Excess>{
    if !world_delta.iter().all(|v|v.is_finite()){return None;}
    Some(Excess{amount:(spec.share*len(world_delta)-spec.max_skin).max(0.),tolerance:DELTA_TOL})
}
pub fn scale_excess(intent:&JointIntent,s:V3)->Option<Excess>{
    if !s.iter().all(|v|v.is_finite()&&*v>0.){return None;}
    Some(Excess{amount:box_excess(s,intent.scale.range),tolerance:SCALE_TOL})
}

/// A real unprojected solver request on an unavailable, rather than
/// intentionally constrained, rotation DOF. Use the existing zero tolerance.
pub(crate) fn missing_rotation_request(intent:&JointIntent,q:Quat)->Option<f64>{
    if matches!(intent.rotation,RotationIntent::Declared{..}) { return None; }
    rotation_excess(intent,q).filter(|e|!e.passes()).map(|e|e.amount)
}

pub(crate) fn rotation_path(row:&JointRow)->String{
    match &row.intent.rotation{
        RotationIntent::Declared{source,..}|RotationIntent::Unresolved{source,..}=>source.clone(),
        RotationIntent::Undeclared=>format!("/rig/constraints/{}",gb_core::diagnostic::pointer(&row.name)),
    }
}
pub(crate) fn zero_rotation(row:&JointRow)->bool{
    matches!(row.intent.effective_rotation(),Limit::Zero|Limit::Fixed)
}
fn reason(row:&JointRow)->&str{
    match &row.intent.rotation{
        RotationIntent::Undeclared=>"undeclared (zero allowed rotation)",
        RotationIntent::Unresolved{reason,..}=>reason,
        RotationIntent::Declared{limit:Limit::Fixed,..}=>"explicit fixed rotation",
        RotationIntent::Declared{..}=>"declared rotation range",
    }
}
pub(crate) fn requested_rotation(row:&JointRow,q:Quat,clip:&str,t:f64)->Result<()>{
    if zero_rotation(row){
        ensure!(q.iter().all(|v|v.is_finite())&&Limit::Zero.past(q)<=ZERO_TURN_DEG,
            "motion.jointIntent {}: clip {clip} explicitly requests rotation of {} at {t:.6}s, but {}; declare an appropriate range/reference in rig.constraints.BONE for that resolved bone or remove the request",
            rotation_path(row),row.name,reason(row));
    }
    Ok(())
}
pub(crate) fn requested_translation(row:&JointRow,delta:V3,native_slide:bool,clip:&str,t:f64)->Result<()>{
    if row.native_loose.is_some(){
        ensure!(!native_slide&&delta.iter().all(|v|v.is_finite()),"motion.jointIntent: invalid native loose spring target for {}",row.name);
        // Measured on the composed actual host frame before simulation.
        return Ok(());
    }
    if native_slide{return Ok(());} // native scalar range was validated at parse; final axis/range below
    let frame=row.intent.translation.frame_rest_world;
    let d=frame.map(|axis|dot(axis,delta));
    let range=row.intent.translation.range;
    ensure!(d.iter().all(|v|v.is_finite())&&(0..3).all(|k|range[k]!=[0.,0.]||d[k].abs()<=DELTA_TOL),
        "motion.jointIntent {}: clip {clip} explicitly requests translation {:?} of {} at {t:.6}s on a zero-range coordinate; {}",
        row.intent.translation.source.as_deref().map(str::to_owned).unwrap_or_else(||format!("/rig/constraints/{}",gb_core::diagnostic::pointer(&row.name))),
        d,row.name,if row.intent.translation.source.is_some(){"revise the declared translation ranges or the motion"}else{"declare its translation ranges or use its native slide/glide"});
    Ok(())
}
fn final_rotation(row:&JointRow,q:Quat,clip:&str,t:f64,surface:bool)->Result<()>{
    ensure!(q.iter().all(|v|v.is_finite())&&q.iter().map(|v|v*v).sum::<f64>()>1e-12,
        "motion.jointIntent: clip {clip} has an invalid quaternion on {} at {t:.6}s",row.name);
    if surface{return Ok(());} // range/provenance of derived carrier is checked separately
    let check=rotation_excess(&row.intent,q).unwrap();
    let excess=check.amount;
    ensure!(check.passes(),
        "motion.jointIntent {}: clip {clip} rotates {} at {t:.6}s beyond {} by {excess:.6} degrees; declare a sound hinge/swing/free reference or revise motion",
        rotation_path(row),row.name,reason(row));
    Ok(())
}
fn final_translation(row:&JointRow,d:V3,clip:&str,t:f64,surface:bool)->Result<()>{
    ensure!(d.iter().all(|v|v.is_finite()),"motion.jointIntent: clip {clip} has invalid translation on {} at {t:.6}s",row.name);
    if surface||row.native_loose.is_some(){return Ok(());}
    let check=translation_excess(&row.intent,row.linear_slide.as_ref(),d).unwrap();
    if let Some(slide)=&row.linear_slide{
        let along=dot(slide.axis_rest_world,d);
        let off=len(sub(d,scale(slide.axis_rest_world,along)));
        ensure!(check.passes(),
            "motion.jointIntent {}: clip {clip} moves {} at {t:.6}s outside its native linear slide [{},{}] (along {along:.6}, off-axis {off:.6} recipe units)",
            slide.source,row.name,slide.range[0],slide.range[1]);
        return Ok(());
    }
    let d=row.intent.translation.frame_rest_world.map(|axis|dot(axis,d));
    let range=row.intent.translation.range;
    ensure!(check.passes(),
        "motion.jointIntent {}: clip {clip} translates {} at {t:.6}s by {:?}, outside {:?} recipe-local units",
        row.intent.translation.source.as_deref().map(str::to_owned).unwrap_or_else(||format!("/rig/constraints/{}",gb_core::diagnostic::pointer(&row.name))),row.name,d,range);
    Ok(())
}
fn final_scale(row:&JointRow,s:V3,clip:&str,t:f64)->Result<()>{
    let r=row.intent.scale.range;
    ensure!(scale_excess(&row.intent,s).is_some_and(Excess::passes),
        "motion.jointIntent {}: clip {clip} scales {} at {t:.6}s by {:?}, outside {:?} local bind factors",
        row.intent.scale.source.as_deref().map(str::to_owned).unwrap_or_else(||format!("/rig/constraints/{}",gb_core::diagnostic::pointer(&row.name))),row.name,s,r);
    Ok(())
}

/// Check actual shared-clock local TRS tracks, including omitted bind
/// channels. Translation boxes/slides and scales are convex; keys suffice.
/// Spherical rotation interpolation also checks actual adjacent midpoints.
pub fn require_baked(asset:&Asset,recipe:&Recipe,clips:&[Clip])->Result<()>{
    if clips.is_empty(){return Ok(());}
    let table=JointTable::new(asset,recipe)?;
    require_baked_table(asset,&table,clips)
}
/// Evaluate actual skin-equivalent displacement, including moving/scaled
/// hosts, with no posed mesh or independent solver. This also checks the
/// artist's spring target before the native simulator can replace it.
pub(crate) fn require_loose(asset:&Asset,table:&JointTable,clip:&Clip)->Result<()>{
    let native:Vec<_>=table.rows.iter().enumerate().filter_map(|(i,r)|r.native_loose.as_ref().map(|l|(i,r.parent.unwrap(),l))).collect();
    if native.is_empty(){return Ok(());}
    let rest:Vec<_>=asset.bones.iter().map(|b|b.parent.map_or(b.rest,|p|sub(b.rest,asset.bones[p].rest)).map(|v|v as f32 as f64)).collect();
    let check=|spec:&NativeLoose,world:V3,t:f64|->Result<()>{
        ensure!(loose_excess(spec,world).is_some_and(Excess::passes),
            "motion.jointIntent {}: clip {} native loose carrier {} at {t:.6}s has skin-equivalent displacement {:.6} > {:.6} recipe units",
            spec.source,clip.name,spec.carrier,spec.share*len(world),spec.max_skin);
        Ok(())
    };
    // With unit scales, rotations preserve radius and linear translation
    // stays in the convex sphere between keys. No FK or clock lookup.
    let scaled=clip.tracks.iter().any(|t|matches!(&t.channel,Channel::Scale(v) if v.iter().any(|v|*v!=[1.;3])));
    if !scaled{
        for &(i,_,spec) in &native{
            for tr in clip.tracks.iter().filter(|t|t.bone==i){
                if let Channel::Translation(v)=&tr.channel{
                    for (&t,v) in clip.times.iter().zip(v){check(spec,sub(v.map(f64::from),rest[i]),t as f64)?;}
                }
            }
        }
        return Ok(());
    }
    // Actual scale composition needs one FK per key/midpoint; no meshes,
    // no duplicate clock scan. Bound work for unusually large inputs.
    ensure!(clip.times.len().saturating_mul(2).saturating_mul(asset.bones.len()+clip.tracks.len())<=8_000_000,
        "motion.jointIntent: native loose scaled-host sampling exceeds bounded work");
    let times=clip.times.iter().map(|t|*t as f64).chain(clip.times.windows(2).map(|w|(w[0] as f64+w[1] as f64)*0.5));
    for t in times{
        let (wm,wp)=crate::skinning::pose_at(asset,Some(clip),t);
        for &(i,host,spec) in &native{
            let d=rest[i];let m=wm[host];
            let bind=[0,1,2].map(|r|m[r]*d[0]+m[r+3]*d[1]+m[r+6]*d[2]);
            check(spec,sub(sub(wp[i],wp[host]),bind),t)?;
        }
    }
    Ok(())
}
/// Aggregate only missing/unresolved authority found by the existing
/// baked-channel validation. Declared bounds, malformed data and the early
/// pre-overwrite request checks still refuse immediately. One peak per
/// actual clip/joint/channel, with no additional sampling or mesh work.
#[derive(Default)]
struct MissingBaked(BTreeMap<(usize,usize,u8),(f64,String)>);
impl MissingBaked {
    fn note(&mut self,key:(usize,usize,u8),ex:Excess,describe:impl FnOnce()->String){
        if ex.passes(){return;}
        if self.0.get(&key).is_none_or(|(amount,_)|ex.amount>*amount){
            self.0.insert(key,(ex.amount,describe()));
        }
    }
    fn rotation(&mut self,key:(usize,usize,u8),row:&JointRow,q:Quat,clip:&str,t:f64,surface:bool)->Result<()>{
        if !surface&&!matches!(row.intent.rotation,RotationIntent::Declared{..}){
            if let Some(ex)=rotation_excess(&row.intent,q){
                self.note(key,ex,||format!("{}: clip {clip} rotates {} at {t:.6}s beyond {} by {:.6} degrees; declare a sound hinge/swing/free reference or revise motion",rotation_path(row),row.name,reason(row),ex.amount));
                return Ok(());
            }
        }
        final_rotation(row,q,clip,t,surface)
    }
    fn translation(&mut self,key:(usize,usize,u8),row:&JointRow,d:V3,clip:&str,t:f64,surface:bool)->Result<()>{
        if !surface&&row.native_loose.is_none()&&row.linear_slide.is_none()&&row.intent.translation.source.is_none(){
            if let Some(ex)=translation_excess(&row.intent,None,d){
                self.note(key,ex,||format!("/rig/constraints/{}: clip {clip} translates {} at {t:.6}s by {:?}, outside {:?} recipe-local units",gb_core::diagnostic::pointer(&row.name),row.name,row.intent.translation.frame_rest_world.map(|a|dot(a,d)),row.intent.translation.range));
                return Ok(());
            }
        }
        final_translation(row,d,clip,t,surface)
    }
    fn scale(&mut self,key:(usize,usize,u8),row:&JointRow,s:V3,clip:&str,t:f64)->Result<()>{
        if row.intent.scale.source.is_none(){
            if let Some(ex)=scale_excess(&row.intent,s){
                self.note(key,ex,||format!("/rig/constraints/{}: clip {clip} scales {} at {t:.6}s by {:?}, outside {:?} local bind factors",gb_core::diagnostic::pointer(&row.name),row.name,s,row.intent.scale.range));
                return Ok(());
            }
        }
        final_scale(row,s,clip,t)
    }
    fn finish(self)->Result<()>{
        ensure!(self.0.is_empty(),"motion.jointIntent: undeclared/unresolved baked motion (peak actual violations):
{}",self.0.into_values().map(|(_,text)|text).collect::<Vec<_>>().join("
"));
        Ok(())
    }
}
pub fn require_baked_table(asset:&Asset,table:&JointTable,clips:&[Clip])->Result<()>{
    let n=asset.bones.len();
    ensure!(table.rows.len()==n,"motion.jointIntent: actual table and skeleton disagree");
    let rest:Vec<_>=asset.bones.iter().map(|b|b.parent.map_or(b.rest,|p|sub(b.rest,asset.bones[p].rest)).map(|x|x as f32 as f64)).collect();
    let mut missing=MissingBaked::default();
    for (ci,clip) in clips.iter().enumerate(){
        ensure!(!clip.times.is_empty()&&clip.times.iter().all(|t|t.is_finite())&&clip.times.windows(2).all(|w|w[0]<w[1]),"motion.jointIntent: invalid clock in {}",clip.name);
        let times=&clip.times;
        let mut surfaces=vec![false;n];
        // Derived carrier travel is authorized only by the actual explicit
        // glide and its recorded UV track, never by a generic name exemption.
        if !clip.glides.is_empty(){
            ensure!(clip.glides.len()==asset.layout.glides.len(),"motion.jointIntent: clip {} glide provenance does not match the actual rig",clip.name);
            for (g,rows) in asset.layout.glides.iter().zip(&clip.glides){
                ensure!(rows.len()==times.len(),"motion.jointIntent: clip {} has an invalid clock on glide {}",clip.name,g.name);
                let i=asset.bone_index[&g.carrier];
                ensure!(table.rows[i].surface_glide.is_some(),"motion.jointIntent: clip {} has no declared surface carrier {}",clip.name,g.carrier);
                for (t,w) in times.iter().zip(rows){
                    ensure!((0..2).all(|k|{let v=w.at[k] as f64;v.is_finite()&&v>=g.range[k][0]-DELTA_TOL&&v<=g.range[k][1]+DELTA_TOL}),
                        "motion.jointIntent: clip {} glide {} at {t:.6}s requests {:?} outside its declared path {:?}",
                        clip.name,g.name,w.at,g.range);
                }
                surfaces[i]=true;
            }
        }
        let mut seen=vec![[false;3];n];
        for track in &clip.tracks{
            let row=table.rows.get(track.bone).ok_or_else(||anyhow::anyhow!("motion.jointIntent: clip {} references a nonexistent joint {}",clip.name,track.bone))?;
            let i=track.bone;let surface=surfaces[i];
            match &track.channel{
                Channel::Rotation(q)=>{
                    ensure!(!std::mem::replace(&mut seen[i][0],true)&&q.len()==times.len(),"motion.jointIntent: invalid or duplicate rotation track for {}",row.name);
                    for (t,v) in times.iter().zip(q){missing.rotation((ci,i,0),row,v.map(f64::from),&clip.name,*t as f64,surface)?;}
                    for (k,w) in q.windows(2).enumerate(){missing.rotation((ci,i,0),row,quat_slerp(w[0].map(f64::from),w[1].map(f64::from),0.5),&clip.name,(times[k] as f64+times[k+1] as f64)*0.5,surface)?;}
                }
                Channel::Translation(v)=>{
                    ensure!(!std::mem::replace(&mut seen[i][1],true)&&v.len()==times.len(),"motion.jointIntent: invalid or duplicate translation track for {}",row.name);
                    for (t,v) in times.iter().zip(v){missing.translation((ci,i,1),row,sub(v.map(f64::from),rest[i]),&clip.name,*t as f64,surface)?;}
                }
                Channel::Scale(v)=>{
                    ensure!(!std::mem::replace(&mut seen[i][2],true)&&v.len()==times.len(),"motion.jointIntent: invalid or duplicate scale track for {}",row.name);
                    for (t,v) in times.iter().zip(v){missing.scale((ci,i,2),row,v.map(f64::from),&clip.name,*t as f64)?;}
                }
            }
        }
        for (i,row) in table.rows.iter().enumerate(){
            // A declaration may deliberately exclude the geometry bind pose;
            // the absence of an animation channel is still bind motion.
            if !seen[i][0]{final_rotation(row,QID,&clip.name,0.,surfaces[i])?;}
            if !seen[i][1]{final_translation(row,[0.;3],&clip.name,0.,surfaces[i])?;}
            if !seen[i][2]{final_scale(row,[1.;3],&clip.name,0.)?;}
        }
        require_loose(asset,table,clip)?;
    }
    missing.finish()
}
