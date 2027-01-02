//! Explicit 3D direction evidence. A source segment's length is not a target
//! length. Normalize only the specified pair and use its measured target-rest
//! span as the metre lever in the existing point residual objective.
use super::{Fit,Landmark,Spec,Target,Observation,sample};
use anyhow::{ensure,Context,Result};
use gb_core::math::*;
use gb_motion::Clip;
use gb_rig::Asset;
use serde::Deserialize;
use serde_json::{json,Value};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub(super) struct DirectionSpec {
    from:String,
    to:String,
    #[serde(default="super::one")]
    weight:f64,
}

pub(super) struct Direction {
    pub(super) name:String,
    pub(super) from:usize,
    pub(super) to:usize,
    pub(super) lever_m:f64,
    weight:f64,
    rigid_same_bone:bool,
}

const MIN_SPAN_M:f64=1e-9;

pub(super) fn prepare(spec:&Spec,asset:&Asset,meters:f64,marks:&[Landmark])->Result<Vec<Direction>>{
    let Some(raw)=&spec.directions else{
        ensure!(marks.iter().all(|m|m.fit_position),"motion fit: fitPosition:false requires explicit directions using that evidence");
        return Ok(vec![]);
    };
    ensure!(spec.units=="meters",gb_core::diagnostic::Diagnostic::error("fit.directionUnits",&spec.clip,"/units","directions require metre observations",Some(json!(spec.units)),json!({"const":"meters"})));
    ensure!((1..=32).contains(&raw.len()),"motion fit: map 1..32 explicit directions");
    let mut out=vec![];
    for (name,d) in raw {
        ensure!(!name.is_empty()&&d.from!=d.to,"motion fit: direction {name} must name two distinct landmark mappings");
        ensure!(d.weight.is_finite()&&(0.001..=100.).contains(&d.weight),"motion fit: direction {name}.weight must be 0.001..100");
        let index=|n:&str|marks.iter().position(|m|m.name==n).with_context(||format!("motion fit: direction {name} maps unknown landmark {n}"));
        let (from,to)=(index(&d.from)?,index(&d.to)?);
        let rest=|i:usize|scale(add(asset.bones[marks[i].bone].rest,marks[i].local),meters);
        let lever_m=len(sub(rest(to),rest(from)));
        ensure!(lever_m.is_finite()&&lever_m>MIN_SPAN_M,
            gb_core::diagnostic::Diagnostic::error("fit.directionRestSpan",name,format!("/directions/{}",gb_core::diagnostic::pointer(name)),"coincident rest endpoints",Some(json!(lever_m)),json!({"type":"number","exclusiveMinimum":MIN_SPAN_M})));
        out.push(Direction{name:name.clone(),from,to,lever_m,weight:d.weight,rigid_same_bone:marks[from].bone==marks[to].bone});
    }
    ensure!(marks.iter().enumerate().all(|(i,m)|m.fit_position||out.iter().any(|d|d.from==i||d.to==i)),
        "motion fit: each fitPosition:false mapping must participate in an explicit direction");
    Ok(out)
}

fn raw<'a>(marks:&[Landmark],i:usize,points:&'a BTreeMap<String,Option<Observation>>)->Option<&'a Observation>{
    points.get(&marks[i].name).and_then(Option::as_ref).filter(|o|o.confidence>0.)
}

fn evidence(marks:&[Landmark],d:&Direction,points:&BTreeMap<String,Option<Observation>>)->Option<(V3,f64,f64)>{
    let a=raw(marks,d.from,points)?;let b=raw(marks,d.to,points)?;
    let v=sub(b.position,a.position);let span=len(v);
    (span>MIN_SPAN_M).then(||(scale(v,1./span),span,a.confidence.min(b.confidence)))
}

/// Direction targets occupy one additional residual row per visible pair.
/// They use the same Huber cutoff in metre chord units as point targets.
pub(super) fn targets(marks:&[Landmark],directions:&[Direction],points:&BTreeMap<String,Option<Observation>>)->Vec<Target>{
    directions.iter().enumerate().filter_map(|(i,d)|{
        let (unit,_,confidence)=evidence(marks,d,points)?;
        Some(Target{mark:d.to,view:None,position:scale(unit,d.lever_m),sigma:1.,confidence:confidence*d.weight,
            contact:false,direction:Some(i)})
    }).collect()
}

pub(super) fn unit(d:&Direction,points:&[V3])->Result<(V3,f64)>{
    let v=sub(points[d.to],points[d.from]);let span=len(v);
    ensure!(span.is_finite()&&span>MIN_SPAN_M,
        gb_core::diagnostic::Diagnostic::error("fit.directionPoseSpan",&d.name,format!("/directions/{}",gb_core::diagnostic::pointer(&d.name)),"coincident posed endpoints",Some(json!(span)),json!({"type":"number","exclusiveMinimum":MIN_SPAN_M})));
    Ok((scale(v,1./span),span))
}

fn angle_deg(a:V3,b:V3)->f64{
    // atan2 of sine/cosine is stable for nearly equal or antipodal vectors.
    len(cross(a,b)).atan2(dot(a,b).clamp(-1.,1.)).to_degrees()
}

fn median(mut v:Vec<f64>)->Option<f64>{
    if v.is_empty(){return None;}
    v.sort_by(f64::total_cmp);let n=v.len();
    Some(if n%2==0{v[n/2-1]*0.5+v[n/2]*0.5}else{v[n/2]})
}

fn speed<T:Copy>(samples:&[(f64,Option<T>)],distance:impl Fn(T,T)->f64)->Value{
    let mut speeds=vec![];
    let mut nonfinite=0usize;
    let mut peak=None::<(f64,[f64;2])>;
    for w in samples.windows(2) {
        if let (Some(a),Some(b))=(w[0].1,w[1].1) {
            let dt=w[1].0-w[0].0;
            if dt<=0. {continue;}
            let v=distance(a,b)/dt;
            if !v.is_finite(){nonfinite+=1;continue;}
            speeds.push(v);
            if peak.is_none_or(|p|v>p.0){peak=Some((v,[w[0].0,w[1].0]));}
        }
    }
    json!({"adjacentMeasuredIntervals":speeds.len(),"nonfiniteIntervals":nonfinite,"medianPerSecond":median(speeds),
        "peakPerSecond":peak.map(|p|p.0),"peakInterval":peak.map(|p|p.1)})
}

/// Measured-time angles are independent of metre point/contact summaries.
/// The input advisory describes observations, not gates or automatic outlier
/// rejection. Only two offsets on the same bone prove a rigid separation.
pub(super) fn report(fit:&Fit,spec:&Spec,before:&Clip,after:&Clip)->Result<Value>{
    let mut rows=vec![];
    let mut sum=[0.;2];let mut max=[0f64;2];let mut total_weight=0.;let mut count=0usize;
    let mut by_pair=Vec::new();
    let frames:Vec<_>=spec.samples.iter().map(|s|{
        (fit.points(&sample(fit.asset,before,s.time)),fit.points(&sample(fit.asset,after,s.time)))
    }).collect();
    for d in fit.directions {
        let mut measured=vec![];let mut source_lengths=vec![];let mut raw_directions=vec![];
        let mut squares=[0.;2];let mut maxima=[0f64;2];let mut weights=0.;let mut visible=0usize;
        let mut missing=0usize;let mut zero_span=0usize;
        for (s,(b,a)) in spec.samples.iter().zip(&frames) {
            // Validated metric input always contains a points object.
            let raw_points=s.points.as_ref().unwrap();
            let (p,q)=(raw(&fit.marks,d.from,raw_points),raw(&fit.marks,d.to,raw_points));
            if let Some((u,span,c))=evidence(&fit.marks,d,raw_points) {
                let (ub,lb)=unit(d,b).with_context(||format!("authored direction at {}s",s.time))?;
                let (ua,la)=unit(d,a).with_context(||format!("serialized direction at {}s",s.time))?;
                let err=[angle_deg(ub,u),angle_deg(ua,u)];
                let w=c*d.weight;
                for i in 0..2{
                    squares[i]+=w*err[i]*err[i];maxima[i]=maxima[i].max(err[i]);
                    sum[i]+=w*err[i]*err[i];max[i]=max[i].max(err[i]);
                }
                weights+=w;total_weight+=w;visible+=1;count+=1;
                source_lengths.push(span);raw_directions.push((s.time,Some(u)));
                measured.push(json!({"time":s.time,"observed":true,"sourceDirection":u,"sourceLengthM":span,
                    "confidence":c,"effectiveWeight":w,"beforeDirection":ub,"afterDirection":ua,
                    "beforeTargetLengthM":lb,"afterTargetLengthM":la,
                    "beforeAngleDeg":err[0],"afterAngleDeg":err[1]}));
            } else {
                let zero=p.is_some()&&q.is_some();
                if zero{zero_span+=1;}else{missing+=1;}
                raw_directions.push((s.time,None));
                measured.push(json!({"time":s.time,"observed":false,
                    "reason":if zero{"source direction undefined: coincident endpoints"}else{"missing or zero-confidence endpoint"},
                    "beforeAngleDeg":Value::Null,"afterAngleDeg":Value::Null}));
            }
        }
        let lo=source_lengths.iter().copied().reduce(f64::min);
        let hi=source_lengths.iter().copied().reduce(f64::max);
        let med=median(source_lengths);
        let length_advisory=json!({"sourceMinM":lo,"sourceMedianM":med,"sourceMaxM":hi,
            "sourceMedianToTargetRestRatio":med.map(|v|v/d.lever_m),
            "rigidSameBoneMedianDifferenceM":if d.rigid_same_bone {med.map(|v|v-d.lever_m)}else{None},
            "interpretation":if d.rigid_same_bone {
                "Both target points are offsets on one rigid bone; their separation is invariant under rotation."
            }else{
                "Target-rest reference only; an articulated chain can change endpoint separation. Not a proof of infeasibility."
            }});
        by_pair.push(json!({"direction":d.name,"from":fit.marks[d.from].name,"to":fit.marks[d.to].name,
            "targetRestLeverM":d.lever_m,"weight":d.weight,
            "observations":visible,"missingOrZeroConfidence":missing,"coincidentSourcePairs":zero_span,
            "effectiveWeight":weights,
            "beforeRmsDeg":(weights>0.).then(||(squares[0]/weights).sqrt()),
            "afterRmsDeg":(weights>0.).then(||(squares[1]/weights).sqrt()),
            "beforeMaxDeg":(weights>0.).then_some(maxima[0]),"afterMaxDeg":(weights>0.).then_some(maxima[1]),
            "inputLengthAdvisory":length_advisory,"sourceAngularSpeedDeg":speed(&raw_directions,angle_deg)}));
        rows.push(json!({"direction":d.name,"samples":measured}));
    }
    let point_speed:Vec<_>=fit.marks[..fit.observed_marks].iter().enumerate().map(|(i,m)|{
        let values:Vec<_>=spec.samples.iter().map(|s|(s.time,raw(&fit.marks,i,s.points.as_ref().unwrap()).map(|o|o.position))).collect();
        json!({"landmark":m.name,"speedM":speed(&values,|a,b|len(sub(b,a)))})
    }).collect();
    Ok(json!({"objective":"target rest lever times the difference of source/target unit vectors; metre Huber loss, confidence is the smaller endpoint confidence times explicit weight",
        "sampling":"observed times only; no synthetic midpoint angles",
        "observations":count,"effectiveWeight":total_weight,
        "beforeRmsDeg":(total_weight>0.).then(||(sum[0]/total_weight).sqrt()),
        "afterRmsDeg":(total_weight>0.).then(||(sum[1]/total_weight).sqrt()),
        "beforeMaxDeg":(total_weight>0.).then_some(max[0]),"afterMaxDeg":(total_weight>0.).then_some(max[1]),
        "byDirection":by_pair,"angleSamples":rows,"sourcePointSpeedM":point_speed,
        "inputAdvisory":"Lengths and adjacent positive-confidence source speeds are observations, not gates. Missing gaps are not bridged for speed. No automatic rescaling, outlier rejection or smoothing."}))
}

pub(super) const DIRECTION_FIELDS: &[super::FileField] = &[
    ("from", "First landmark name."),
    ("to", "Distinct second landmark; target-rest separation >1e-9m."),
    ("weight", "0.001–100 default 1; residual unit-vector difference × target-rest lever; confidence=min endpoints × weight."),
];

#[cfg(test)]
mod file_help_tests {
    use super::*;

    #[test]
    fn help_matches_strict_parser() {
        crate::capture_observations::assert_file_fields::<DirectionSpec>(&[DIRECTION_FIELDS]);
    }
}
