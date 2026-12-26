//! Explicit metric anchors during authored plant intervals. The existing
//! typed contact checker remains authoritative; this only adds observations
//! to the shared direct-track solve and measures their saved candidate.
use super::{Fit,Landmark,Target,Spec,sample,finite};
use anyhow::{ensure,Context,Result};
use gb_core::{math::*,Recipe};
use gb_motion::{Clip,anim::{AnimRig,ops}};
use gb_rig::Asset;
use serde::Deserialize;
use serde_json::{json,Value};
use std::collections::{BTreeMap,BTreeSet};

#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub(super) struct AnchorSpec {
    position_m:V3,
    #[serde(default,deserialize_with="super::present")]
    heel_m:Option<V3>,
    #[serde(default,deserialize_with="super::present")]
    toe_m:Option<V3>,
    #[serde(default="weight")]
    weight:f64,
}
fn weight()->f64{100.}

pub(super) struct Anchor {
    id:String,
    support:String,
    start:f64,
    pub(super) end:f64,
    pub(super) targets:Vec<Target>,
    marker_names:Vec<String>,
    height_tolerance_m:f64,
    lateral_tolerance_m:f64,
}

pub(super) fn prepare(recipe:&Recipe,spec:&Spec,asset:&Asset,meters:f64,marks:&mut Vec<Landmark>)->Result<Vec<Anchor>> {
    let Some(raw)=&spec.contact_anchors else{return Ok(vec![])};
    ensure!(!raw.is_empty()&&raw.len()<=16,"motion fit: contactAnchors must map 1..16 plant op ids");
    ensure!(asset.layout.spine.is_some(),"motion fit: this grounded route needs the axial recorder's typed plant/release supports; spineless core clips do not yet execute these ops");
    let rig=AnimRig::from_asset(asset,recipe)?;
    let clip=&recipe.get("motion")["clips"][&spec.clip];
    let parents:Vec<_>=asset.bones.iter().map(|b|b.parent).collect();
    let compiled=ops::compile_checked(&rig,&parents,&spec.clip,clip,false,spec.interval[1],false)?
        .context("motion fit: contactAnchors require existing plant/release operations")?;
    ensure!(!compiled.events.is_empty()&&compiled.ops.iter().all(|o|matches!(o.kind.as_str(),"plant"|"release")),
        "motion fit: grounded fit permits only explicit plant/release ops");
    let (placements,supports)=gb_game::meta::socket_layout(asset,recipe,1.,asset.ground);
    let mut open=BTreeMap::<String,(String,f64)>::new();
    let mut windows=vec![];
    for event in &compiled.events {
        let key=event["foot"].as_str().context("motion fit: contact event missing support identity")?;
        let id=event["source"].as_str().context("motion fit: contact event missing op id")?;
        let t=event["time"].as_f64().context("motion fit: contact event missing time")?;
        if event["type"]=="footdown" {
            ensure!(open.insert(key.to_owned(),(id.to_owned(),t)).is_none(),"motion fit: support {key} already planted");
        }else{
            let (plant,start)=open.remove(key).with_context(||format!("motion fit: release {id} needs a preceding plant in this one-shot"))?;
            windows.push((plant,key.to_owned(),start,t));
        }
    }
    windows.extend(open.into_iter().map(|(key,(id,start))|(id,key,start,spec.interval[1])));
    windows.sort_by(|a,b|a.2.total_cmp(&b.2).then(a.0.cmp(&b.0)));
    let ids:BTreeSet<_>=windows.iter().map(|w|w.0.as_str()).collect();
    ensure!(ids.len()==raw.len()&&raw.keys().all(|k|ids.contains(k.as_str())),
        "motion fit: contactAnchors must name every plant op exactly once (expected {ids:?}); release ops do not have anchors");
    let mut out=vec![];
    let floor=-asset.ground*meters;
    for (id,key,start,end) in windows {
        ensure!(start<end,"motion fit: plant {id} has an empty hold interval");
        let def=&raw[&id];
        ensure!(def.weight.is_finite()&&(1. ..=1e6).contains(&def.weight),"motion fit: anchor {id}.weight must be 1..1000000");
        ensure!(def.heel_m.is_some()==def.toe_m.is_some(),"motion fit: anchor {id} must specify both heelM and toeM, or neither");
        let support=rig.limbs.iter().find(|l|l.key==key&&l.role=="leg").with_context(||format!("motion fit: {key} is not a resolved support"))?;
        let patch=support.contacts.as_ref().with_context(||format!("motion fit: support {key} needs resolved heel/toe contacts; no guessed terminal positions"))?;
        ensure!(support.knuckle_local.is_none(),"motion fit: {key} has a different active contact point; ordinary sole anchors are unsupported there");
        let bone=*support.bones.last().context("motion fit: support has no terminal bone")?;
        let metadata=supports.iter().find(|s|s["key"]==key).with_context(||format!("motion fit: no matching exported support descriptor for {key}"))?;
        let ht=0.01*support.length*meters;
        let lt=0.05*support.length*meters;
        ensure!(ht.is_finite()&&ht>0.,"motion fit: support {key} has no positive length");
        let mut targets=vec![];let mut marker_names=vec![];
        // Use the same marker descriptor and unscaled placement as export.
        // Require parity with the recorder's neutral contact point; a
        // user socket override or mesh-derived discrepancy is not an anchor.
        let mut wanted=vec![("sole",def.position_m,patch.sole)];
        if let (Some(h),Some(t))=(def.heel_m,def.toe_m){wanted.extend([("heel",h,patch.heel),("toe",t,patch.toe)]);}
        for (kind,position,local) in wanted {
            ensure!(finite(position)&& (position[1]-floor).abs()<=1e-6,
                "motion fit: anchor {id}.{kind} must be finite and on recipeWorld floor Y={floor:.9} m (subtract actual floor lift, not zero unless floor is zero)");
            let name=metadata[kind].as_str().with_context(||format!("motion fit: support {key} has no exported {kind} marker"))?;
            let (_,parent,at)=placements.iter().find(|(n,_,_)|n==name).with_context(||format!("motion fit: support {key} marker {name} missing"))?;
            let actual=sub(*at,asset.bones[bone].rest);
            ensure!(parent==&asset.bones[bone].name&&len(sub(actual,local))*meters<=1e-7,
                "motion fit: {key} {kind} marker does not match recorder contact point; use a genuine resolved contact or remove a conflicting socket override");
            let mark=marks.len();
            marks.push(Landmark{name:format!("@plant:{id}:{kind}"),bone,local:actual});
            targets.push(Target{mark,view:None,position,sigma:1.,confidence:def.weight,contact:true});
            marker_names.push(name.to_owned());
        }
        out.push(Anchor{id,support:key,start,end,targets,marker_names,height_tolerance_m:ht,lateral_tolerance_m:lt});
    }
    Ok(out)
}

impl Anchor {
    fn active(&self,t:f64)->bool{t>=self.start&&t<=self.end}
}

/// Include actual baked keys within contact intervals and the exact plant and
/// release boundaries, not a hidden global resampling of free motion.
pub(super) fn add_times(anchors:&[Anchor],clip:&Clip,times:&mut Vec<f64>)->Result<()> {
    for a in anchors {times.extend([a.start,a.end]);}
    times.sort_by(f64::total_cmp);times.dedup();
    ensure!(times.len()<=128,"motion fit: planted boundaries plus observations exceed the 128 sample bound");
    // Avoid nearly duplicate keys when a declared time differs from its
    // f32 encoded clock by a few ns. Preserve authored observation/event times.
    for t in clip.times.iter().map(|&t|(t as f64).min(clip.duration)){
        if anchors.iter().any(|a|a.active(t)) && !times.iter().any(|u|(*u-t).abs()<1e-7) {
            times.push(t);
            ensure!(times.len()<=128,"motion fit: planted baked keys plus observations exceed the 128 sample bound; shorten the direct clip");
        }
    }
    Ok(())
}

pub(super) fn at(anchors:&[Anchor],t:f64)->Vec<Target>{
    anchors.iter().filter(|a|a.active(t)).flat_map(|a|a.targets.iter().copied()).collect()
}

/// Strip only check-only plant/release ops from an internal clone. The input
/// and eventual written candidate always retain their original ops.
pub(super) fn without_checks(recipe:&Recipe,clip:&str)->Result<Recipe>{
    let mut r=recipe.0.clone();
    r["motion"]["clips"][clip].as_object_mut().context("motion fit: missing selected clip")?.shift_remove("ops");
    Recipe::from_value(r)
}

pub(super) fn report(fit:&Fit,clip:&Clip,anchors:&[Anchor])->(Value,bool){
    let keys:Vec<_>=clip.times.iter().map(|&t|(t as f64).min(clip.duration)).collect();
    let mut safe=true;
    let mut rows=vec![];
    let mut count=0usize;
    for a in anchors {
        let mut clock:Vec<_>=keys.iter().copied().chain(keys.windows(2).map(|w|(w[0]+w[1])*0.5))
            .chain([a.start,a.end]).filter(|&t|a.active(t)).collect();
        clock.sort_by(f64::total_cmp);clock.dedup_by(|x,y|(*x-*y).abs()<1e-7);
        let mut metrics=vec![(0f64,0f64,0f64,0f64,0f64);a.targets.len()];
        let mut first=vec![];
        for (i,t) in clock.iter().enumerate(){
            let points=fit.points(&sample(fit.asset,clip,*t));
            for (j,target) in a.targets.iter().enumerate() {
                let p=points[target.mark];let delta=sub(p,target.position);
                if i==0 {first.push(p);}
                let h=delta[1].abs();let lateral=delta[0].hypot(delta[2]);
                let drift=sub(p,first[j]);let drift=drift[0].hypot(drift[2]);
                let m=&mut metrics[j];
                if h>m.0 {m.0=h;m.3=*t;}
                if lateral>m.1 {m.1=lateral;m.4=*t;}
                m.2=m.2.max(drift);
            }
        }
        count+=clock.len();
        let points:Vec<_>=a.targets.iter().zip(&metrics).zip(&a.marker_names).map(|((target,m),name)|{
            let ok=m.0<=a.height_tolerance_m&&m.1<=a.lateral_tolerance_m&&m.2<=a.lateral_tolerance_m;
            safe&=ok;
            json!({"marker":name,"positionM":target.position,"weight":target.confidence,
                "maxHeightErrorM":m.0,"maxLateralAnchorErrorM":m.1,"maxLateralDriftM":m.2,
                "worstHeightTime":m.3,"worstLateralTime":m.4,"withinTolerance":ok})
        }).collect();
        rows.push(json!({"plant":a.id,"support":a.support,"interval":[a.start,a.end],"samples":clock.len(),
            "heightToleranceM":a.height_tolerance_m,"lateralToleranceM":a.lateral_tolerance_m,"markers":points}));
    }
    (json!({"frame":"recipeWorld","floorYM":-fit.asset.ground*fit.scale,
        "sampling":"actual baked keys, key midpoints and exact plant/release boundaries",
        "tolerance":"existing neutral plant height (1% limb length) and lateral drift (5% limb length); requested world anchor also compared at those bounds",
        "sampleCount":count,"plants":rows,"withinTolerance":safe}),safe)
}

pub(super) fn verified(clip:&Clip,anchors:&[Anchor])->bool {
    let Some(rows)=clip.report["typedContacts"].as_array() else{return false};
    anchors.iter().all(|a|rows.iter().any(|r|r["op"]==a.id&&r["limb"]==a.support&&r["type"]=="plant"&&r["verified"]==true))
}
