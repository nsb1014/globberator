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
    end_local:f64,
    end_second_lap:bool,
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
    let periodic=clip["loop"]==true;
    let compiled=ops::compile_checked(&rig,&parents,&spec.clip,clip,false,spec.interval[1],periodic)?
        .context("motion fit: contactAnchors require existing plant/release operations")?;
    ensure!(!compiled.events.is_empty()&&compiled.ops.iter().all(|o|matches!(o.kind.as_str(),"plant"|"release")),
        "motion fit: grounded fit permits only explicit plant/release ops");
    let (placements,supports)=gb_game::meta::socket_layout(asset,recipe,1.,asset.ground);
    let mut windows=if periodic {
        // Same forward plant -> next release search as the recorder's
        // check_typed_contacts. A release before the plant is on the next lap.
        // An event list that is not circularly alternating (except a single
        // whole-lap plant) cannot identify a unique held interval.
        let mut by_support=BTreeMap::<String,Vec<(String,f64,bool)>>::new();
        for e in &compiled.events {
            let key=e["foot"].as_str().context("motion fit: contact event missing support identity")?;
            let id=e["source"].as_str().context("motion fit: contact event missing op id")?;
            let time=e["time"].as_f64().context("motion fit: contact event missing time")?;
            by_support.entry(key.to_owned()).or_default().push((id.to_owned(),time,e["type"]=="footdown"));
        }
        let mut windows=vec![];
        for (key,mut events) in by_support {
            events.sort_by(|a,b|a.1.total_cmp(&b.1));
            ensure!(events.len()==1&&events[0].2 || events.len()>1&&events[0].2!=events.last().unwrap().2,
                "motion fit: periodic support {key} must alternate plant/release across the seam, or declare one whole-lap plant");
            for (i,(id,start,_)) in events.iter().enumerate().filter(|(_,e)|e.2) {
                let end_local=events.iter().skip(i+1).chain(events.iter().take(i)).find(|e|!e.2)
                    .map(|e|e.1).unwrap_or(*start);
                let second_lap=end_local<=*start;
                let end=if second_lap {end_local+spec.interval[1]}else{end_local};
                // Keep original compiled release time, not (release+T)-T:
                // that arithmetic can create a distinct, unencodable key.
                windows.push((id.clone(),key.clone(),*start,end,end_local,second_lap));
            }
        }
        windows
    } else {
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
                windows.push((plant,key.to_owned(),start,t,t,false));
            }
        }
        windows.extend(open.into_iter().map(|(key,(id,start))|(id,key,start,spec.interval[1],spec.interval[1],false)));
        windows
    };
    windows.sort_by(|a,b|a.2.total_cmp(&b.2).then(a.0.cmp(&b.0)));
    let ids:BTreeSet<_>=windows.iter().map(|w|w.0.as_str()).collect();
    ensure!(ids.len()==raw.len()&&raw.keys().all(|k|ids.contains(k.as_str())),
        gb_core::diagnostic::Diagnostic::error("fit.contactAnchorIds",&spec.clip,"/contactAnchors","contact anchors must correspond exactly to plant ids",Some(json!(raw.keys().collect::<Vec<_>>())),json!({"required":ids,"additionalProperties":false})));
    let mut out=vec![];
    let floor=-asset.ground*meters;
    for (id,key,start,end,end_local,end_second_lap) in windows {
        ensure!(start<end,"motion fit: plant {id} has an empty hold interval");
        let def=&raw[&id];
        ensure!(def.weight.is_finite()&&(1. ..=1e6).contains(&def.weight),"motion fit: anchor {id}.weight must be 1..1000000");
        ensure!(def.heel_m.is_some()==def.toe_m.is_some(),"motion fit: anchor {id} must specify both heelM and toeM, or neither");
        let support=rig.limbs.iter().find(|l|l.key==key&&l.role=="leg").with_context(||format!("motion fit: {key} is not a resolved support"))?;
        // A generated terminal/tip mesh must actually carry measured skin
        // contacts. The ordinary exporter can retain a legacy socket even
        // where no contact patch was measurable; that socket is not evidence
        // for this explicit anchor solve. Authored anatomical patches keep
        // their explicit declaration contract.
        if let Some((_,limb))=asset.layout.limbs.iter().find(|(k,_)|k==&key) {
            if limb.tip_contacts!=gb_rig::TipContacts::Anatomical {
                ensure!(asset.report["fittedContacts"][&key]["state"]=="measured",
                    gb_core::diagnostic::Diagnostic::error("fit.unmeasuredSupport",&id,format!("/contactAnchors/{}",gb_core::diagnostic::pointer(&id)),"support needs measured mesh contact patch",Some(json!({"support":key,"state":asset.report["fittedContacts"][&key]["state"]})),json!({"properties":{"state":{"const":"measured"}}})));
            }
        }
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
            if kind=="sole" {
                let height=position[1]-floor;
                ensure!(finite(position)&&height>=-1e-6&&height<=ht,
                    gb_core::diagnostic::Diagnostic::error("fit.anchorHeight",&id,format!("/contactAnchors/{}/positionM/1",gb_core::diagnostic::pointer(&id)),"sole height outside supported plant bound",Some(json!(position[1])),json!({"type":"number","minimum":floor-1e-6,"maximum":floor+ht})));
            } else {
                // Rounded feet may have heel/toe markers above the lowest
                // sole even while genuinely planted. Preserve explicit
                // measured heights; the sole remains within the near-floor plant bound.
                ensure!(finite(position)&&position[1]>=floor-1e-6,
                    gb_core::diagnostic::Diagnostic::error("fit.anchorMarkerHeight",&id,format!("/contactAnchors/{}/{}M/1",gb_core::diagnostic::pointer(&id),kind),"marker is below floor or outside finite coordinate domain",Some(json!(position[1])),json!({"type":"number","minimum":floor-1e-6,"maximum":1e4})));
            }
            let name=metadata[kind].as_str().with_context(||format!("motion fit: support {key} has no exported {kind} marker"))?;
            let (_,parent,at)=placements.iter().find(|(n,_,_)|n==name).with_context(||format!("motion fit: support {key} marker {name} missing"))?;
            let actual=sub(*at,asset.bones[bone].rest);
            ensure!(parent==&asset.bones[bone].name&&len(sub(actual,local))*meters<=1e-7,
                gb_core::diagnostic::Diagnostic::error("fit.contactMarker",&id,format!("/contactAnchors/{}",gb_core::diagnostic::pointer(&id)),"exported marker does not match recorder contact point",Some(json!({"marker":name,"parent":parent,"position":actual})),json!({"parent":{"const":asset.bones[bone].name},"position":{"reference":local,"toleranceM":1e-7}})));
            let mark=marks.len();
            marks.push(Landmark{name:format!("@plant:{id}:{kind}"),bone,local:actual,fit_position:false});
            targets.push(Target{mark,view:None,position,sigma:1.,confidence:def.weight,contact:true,direction:None});
            marker_names.push(name.to_owned());
        }
        out.push(Anchor{id,support:key,start,end,end_local,end_second_lap,targets,marker_names,height_tolerance_m:ht,lateral_tolerance_m:lt});
    }
    Ok(out)
}

#[derive(Clone,Copy)]
pub(super) struct Cycle {
    period:f64,
    pub(super) lap_m:V3,
}

pub(super) fn cycle(asset:&Asset,clip:&Clip,meters:f64,anchors:&[Anchor])->Result<Option<Cycle>>{
    if clip.report["loop"]!=true {return Ok(None);}
    let start=sample(asset,clip,0.);
    let end=sample(asset,clip,clip.duration);
    let lap_m=scale(sub(end.t[0],start.t[0]),meters);
    let seam=super::angle(quat_normalize(start.q[0]),quat_normalize(end.q[0])).to_degrees();
    ensure!(lap_m[1].abs()<=1e-6&&seam<=1e-4,
        "motion fit: periodic planted contact needs matching root height and orientation at the lap seam");
    ensure!(clip.report["authoredRootMotion"]==true||len(lap_m)<=1e-6,
        "motion fit: traveling grounded loops require an explicit authored rootMotion journey; in-place loops have zero world lap");
    for a in anchors {
        ensure!((a.end-a.start)<clip.duration-1e-9||len(lap_m)<=1e-6,
            gb_core::diagnostic::Diagnostic::error("fit.wholeLapAnchor",&a.id,format!("/contactAnchors/{}",gb_core::diagnostic::pointer(&a.id)),"whole-lap anchor conflicts with nonzero root lap",Some(json!({"support":a.support,"lapM":lap_m,"holdDurationS":a.end-a.start})),json!({"anyOf":[{"lapLengthM":{"maximum":1e-6}},{"holdDurationS":{"exclusiveMaximum":clip.duration-1e-9}}]})));
    }
    Ok(Some(Cycle{period:clip.duration,lap_m}))
}

impl Anchor {
    fn active(&self,t:f64)->bool{t>=self.start&&t<=self.end}
    // Each held physical instant is in the first or second lap. The first
    // clip's t=0 pose represents the previous lap's wrapped stance.
    fn laps(&self,t:f64,cycle:Option<Cycle>)->impl Iterator<Item=(f64,V3)>+'_ {
        let held=|u:f64| if cycle.is_some() {u>=self.start-1e-9&&u<=self.end+1e-9}else{self.active(u)};
        let first=held(t).then_some((t,[0.;3]));
        let second=cycle.and_then(|c|held(t+c.period).then_some((t+c.period,c.lap_m)));
        first.into_iter().chain(second)
    }
}

/// Synthetic boundaries may share an original authored observation key;
/// retain the anchor's exact physical boundary for measurement.
#[derive(Default)]
pub(super) struct FitClock {
    merged:Vec<(f64,usize,f64)>,
    pub(super) coalesced_baked:usize,
    pub(super) window:f64,
}
impl FitClock {
    pub(super) fn report(&self)->Value {
        json!({"windowSeconds":self.window,"mergedEvents":self.merged.iter().map(|(key,i,event)|
            json!({"keyTime":key,"anchorIndex":i,"eventTime":event})).collect::<Vec<_>>(),
            "coalescedBakedKeys":self.coalesced_baked,
            "strategy":"Synthetic event/baked keys within one quarter of the actual baked frame may share an original authored key; exact physical boundaries remain independently measured."})
    }
}
/// Include actual baked keys within contact windows and distinct event
/// boundaries. Never merge two authored observations with each other.
pub(super) fn add_times(anchors:&[Anchor],clip:&Clip,times:&mut Vec<f64>,cycle:Option<Cycle>)->Result<FitClock> {
    let authored=times.clone();
    let window=clip.times.windows(2).map(|w|w[1] as f64-w[0] as f64)
        .filter(|d|*d>0.).reduce(f64::min).unwrap_or(0.)*0.25;
    let near=|t:f64|authored.iter().copied().filter(|u|(*u-t).abs()<=window||*u as f32==t as f32)
        .min_by(|a,b|(a-t).abs().total_cmp(&(b-t).abs()).then(a.total_cmp(b)));
    let mut clock=FitClock{window,..Default::default()};
    for (i,a) in anchors.iter().enumerate() {
        for t in [a.start,a.end_local] {
            if let Some(key)=near(t).or_else(||times.iter().copied().find(|u|*u as f32==t as f32)) {
                if key!=t {clock.merged.push((key,i,t));}
            }else{times.push(t);}
        }
    }
    times.sort_by(f64::total_cmp);times.dedup();
    ensure!(times.len()<=128,"motion fit: planted boundaries plus observations exceed the 128 sample bound");
    for t in clip.times.iter().map(|&t|(t as f64).min(clip.duration)){
        if !anchors.iter().any(|a|a.laps(t,cycle).next().is_some()) {continue;}
        if near(t).is_some() {
            if !times.contains(&t) {clock.coalesced_baked+=1;}
        }else if !times.iter().any(|u|*u as f32==t as f32||(*u-t).abs()<1e-7) {
            times.push(t);
            ensure!(times.len()<=128,"motion fit: planted baked keys plus observations exceed the 128 sample bound; shorten the direct clip");
        }
    }
    Ok(clock)
}
fn append_targets(out:&mut Vec<Target>,a:&Anchor,t:f64,cycle:Option<Cycle>) {
    for (_,lap) in a.laps(t,cycle) {
        for target in &a.targets {
            let p=Target{position:sub(target.position,lap),..*target};
            if !out.iter().any(|old:&Target|old.mark==p.mark&&old.position==p.position) {out.push(p);}
        }
    }
}
pub(super) fn at(anchors:&[Anchor],t:f64,cycle:Option<Cycle>,clock:&FitClock)->Vec<Target>{
    let mut out=vec![];
    for a in anchors {append_targets(&mut out,a,t,cycle);}
    for &(key,i,event) in &clock.merged {
        if key==t {append_targets(&mut out,&anchors[i],event,cycle);}
    }
    out
}
/// Strip only check-only plant/release ops from an internal clone. The input
/// and eventual written candidate always retain their original ops.
pub(super) fn without_checks(recipe:&Recipe,clip:&str)->Result<Recipe>{
    let mut r=recipe.0.clone();
    r["motion"]["clips"][clip].as_object_mut().context("motion fit: missing selected clip")?.shift_remove("ops");
    Recipe::from_value(r)
}

pub(super) fn report(fit:&Fit,clip:&Clip,anchors:&[Anchor],cycle:Option<Cycle>)->(Value,bool){
    let keys:Vec<_>=clip.times.iter().map(|&t|(t as f64).min(clip.duration)).collect();
    let mut safe=true;
    let mut rows=vec![];
    let mut count=0usize;
    for a in anchors {
        // Unwrapped physical instants: evaluate actual root/pose at local
        // clip time and translate by the measured lap only for the second lap.
        // Keep the two seam endpoints separately: they are distinct baked
        // poses even if they refer to the same physical time.
        let mut clock:Vec<(f64,f64,V3)>=keys.iter().copied()
            .chain(keys.windows(2).map(|w|(w[0]+w[1])*0.5))
            .flat_map(|t|a.laps(t,cycle).map(move |(u,lap)|(u,t,lap))).collect();
        clock.push((a.start,a.start,[0.;3]));
        let end_lap=if a.end_second_lap {cycle.map_or([0.;3],|c|c.lap_m)}else{[0.;3]};
        clock.push((a.end,a.end_local,end_lap));
        clock.sort_by(|a,b|a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        // Evaluate the exact authored boundary even when its baked f32
        // neighbor shares an encoded key. Only exact duplicate poses omit.
        clock.dedup_by(|a,b|a.0==b.0&&a.1==b.1&&a.2==b.2);
        let mut metrics=vec![(0f64,0f64,0f64,0f64,0f64);a.targets.len()];
        let floor=-fit.asset.ground*fit.scale;
        let mut achieved_height=vec![[f64::INFINITY,f64::NEG_INFINITY];a.targets.len()];
        let mut first=vec![];
        for (i,(u,t,lap)) in clock.iter().enumerate(){
            let points=fit.points(&sample(fit.asset,clip,*t));
            for (j,target) in a.targets.iter().enumerate() {
                let p=add(points[target.mark],*lap);let delta=sub(p,target.position);
                achieved_height[j][0]=achieved_height[j][0].min(p[1]-floor);
                achieved_height[j][1]=achieved_height[j][1].max(p[1]-floor);
                if i==0 {first.push(p);}
                let h=delta[1].abs();let lateral=delta[0].hypot(delta[2]);
                let drift=sub(p,first[j]);let drift=drift[0].hypot(drift[2]);
                let m=&mut metrics[j];
                if h>m.0 {m.0=h;m.3 = *u;}
                if lateral>m.1 {m.1=lateral;m.4 = *u;}
                m.2=m.2.max(drift);
            }
        }
        count+=clock.len();
        let points:Vec<_>=a.targets.iter().zip(&metrics).zip(&a.marker_names).zip(&achieved_height).map(|(((target,m),name),height)|{
            let ok=m.0<=a.height_tolerance_m&&m.1<=a.lateral_tolerance_m&&m.2<=a.lateral_tolerance_m;
            safe&=ok;
            json!({"marker":name,"positionM":target.position,"weight":target.confidence,
                "targetHeightAboveFloorM":target.position[1]-floor,"actualHeightAboveFloorRangeM":height,
                "maxHeightErrorM":m.0,"maxLateralAnchorErrorM":m.1,"maxLateralDriftM":m.2,
                "worstHeightTime":m.3,"worstLateralTime":m.4,"withinTolerance":ok})
        }).collect();
        let mut row=json!({"plant":a.id,"support":a.support,"interval":[a.start,a.end],"samples":clock.len(),
            "heightToleranceM":a.height_tolerance_m,"lateralToleranceM":a.lateral_tolerance_m,"markers":points});
        if let Some(c)=cycle {row["wrapped"]=json!(a.end>c.period);}
        rows.push(row);
    }
    let mut report=json!({"frame":"recipeWorld","floorYM":-fit.asset.ground*fit.scale,
        "sampling":"actual baked keys, key midpoints and exact plant/release boundaries",
        "tolerance":"existing neutral plant height (1% limb length) and lateral drift (5% limb length); requested world anchor also compared at those bounds",
        "sampleCount":count,"plants":rows,"withinTolerance":safe});
    if let Some(c)=cycle {
        report["periodic"]=json!({"period":c.period,"worldLapTranslationM":c.lap_m,
            "anchorConvention":"world position at plant in authored first lap; wrapped interval times unwrapped into second lap",
            "sampling":"actual baked keys, midpoints and event boundaries in unwrapped world space"});
    }
    (report,safe)
}

pub(super) fn verified(clip:&Clip,anchors:&[Anchor])->bool {
    let Some(rows)=clip.report["typedContacts"].as_array() else{return false};
    anchors.iter().all(|a|rows.iter().any(|r|r["op"]==a.id&&r["limb"]==a.support&&r["type"]=="plant"&&r["verified"]==true))
}

#[cfg(test)]
mod clock_tests {
    use super::*;
    #[test]
    fn synthetic_event_merges_but_nearby_authored_keys_remain_distinct() {
        let clip=Clip{name:"clock".into(),duration:1.,times:(0..=30).map(|i|i as f32/30.).collect(),
            tracks:vec![],report:Value::Null,shapes:vec![],glides:vec![],before:None,dents:vec![],pressed:vec![],skin_anchor_triangles:vec![],settle_pressure:vec![]};
        let anchor=Anchor{id:"plant".into(),support:"probe".into(),start:0.701,end:0.9,end_local:0.9,end_second_lap:false,
            targets:vec![Target{mark:0,view:None,position:[0.;3],sigma:1.,confidence:100.,contact:true,direction:None}],
            marker_names:vec!["sole".into()],height_tolerance_m:0.002,lateral_tolerance_m:0.01};
        let mut times=vec![0.,0.7,0.7002,1.];
        let clock=add_times(&[anchor],&clip,&mut times,None).unwrap();
        assert!(times.contains(&0.7)&&times.contains(&0.7002));
        assert!(!times.contains(&0.701));
        assert_eq!(clock.merged,vec![(0.7002,0,0.701)]);
        assert_eq!(clock.window,clip.times.windows(2).map(|w|w[1] as f64-w[0] as f64).reduce(f64::min).unwrap()*0.25);
    }
}

pub(super) const ANCHOR_FIELDS: &[super::FileField] = &[
    ("positionM", "Required finite sole vec3 metres ±10000, at actual unshifted floor Y=-asset.ground × scale or within 1% support length above."),
    ("heelM", "Optional finite heel metre vec3 at/above actual floor; must pair with toeM."),
    ("toeM", "Optional finite toe metre vec3, same bound as heelM; paired."),
    ("weight", "1–1e6, default 100; quadratic contact weight."),
];

#[cfg(test)]
mod file_help_tests {
    use super::*;

    #[test]
    fn help_matches_strict_parser() {
        crate::capture_observations::assert_file_fields::<AnchorSpec>(&[ANCHOR_FIELDS]);
    }
}
