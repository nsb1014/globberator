//! Small shared conventions for external point-observation adapters.
use anyhow::{bail, ensure, Context, Result};
use gb_core::math::*;
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};
use std::{collections::BTreeSet, fs, io::{Read, Write}, path::Path};

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all="camelCase")]
pub(crate) enum Frame { World, RootRelative }
#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all="lowercase")]
enum Handedness { Right, Left }
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub(crate) struct Source {
    pub meters_per_unit:f64, up:String, forward:String, handedness:Handedness, pub frame:Frame,
    #[serde(default)] pub target_origin_m:V3,
}
fn axis(format:&str,s:&str)->Result<V3>{
    let mut a=[0.;3];
    let (sign,name)=match s.as_bytes().first(){Some(b'+')=>(1.,&s[1..]),Some(b'-')=>(-1.,&s[1..]),_=>bail!("{format} axes need explicit sign (+X,-X,+Y,-Y,+Z,-Z)")};
    let i=match name{"X"=>0,"Y"=>1,"Z"=>2,_=>bail!("unknown {format} axis {s}")};
    a[i]=sign;Ok(a)
}
impl Source {
    pub fn left(&self)->bool {self.handedness==Handedness::Left}
    pub fn vector_converter(&self,format:&str)->Result<impl Fn(V3)->V3+'_>{
        let up=axis(format,&self.up)?;let forward=axis(format,&self.forward)?;
        ensure!(dot(up,forward)==0.,"{format} source up and forward axes must be distinct");
        ensure!(self.meters_per_unit.is_finite() && self.meters_per_unit>0. && self.target_origin_m.into_iter().all(f64::is_finite),"{format} source requires positive metres per unit and finite target origin");
        let right=scale(cross(up,forward),if self.left() {-1.} else {1.});
        Ok(move |v|scale([dot(v,right),dot(v,up),dot(v,forward)],self.meters_per_unit))
    }
    pub fn report(&self)->Value {
        json!({"metersPerUnit":self.meters_per_unit,"up":self.up,"forward":self.forward,
            "handedness":if self.left() {"left"} else {"right"},
            "frame":if self.frame==Frame::World {"world"} else {"rootRelative"},"targetOriginM":self.target_origin_m})
    }
}
pub(crate) fn validate_controls(clip:&str,length:f64,rotations:&[String],root_translation:bool,landmarks:usize,iterations:Option<usize>,huber_m:Option<f64>)->Result<()>{
    ensure!(!clip.trim().is_empty() && length>0. && length<=60.,"target clip and length in (0,60] seconds required");
    ensure!(!rotations.is_empty() || root_translation,"select target rotations or rootTranslation");
    ensure!(rotations.iter().all(|n|!n.trim().is_empty()) && rotations.iter().collect::<BTreeSet<_>>().len()==rotations.len() && rotations.len()<=48,"target rotations must be distinct nonempty names, at most 48");
    ensure!(iterations.is_none_or(|n|(1..=40).contains(&n)) && huber_m.is_none_or(|n|(0.001..=10.).contains(&n)),"motion fit controls iterations 1..40, huberM 0.001..10");
    ensure!((1..=32).contains(&landmarks),"motion fit needs 1..32 mapped landmarks");
    Ok(())
}
// Match a requested clip span without rescaling the source clock. Permit a
// small fraction of a raw sample and documented source timestamp rounding,
// capped at one tenth of a sample so a substantive duration mismatch still needs
// the caller's explicit retime. Only the final target timestamp is snapped.
pub(crate) fn duration_tolerance(format:&str,span:f64,length:f64,step:f64,rounding:f64,retime:bool)->Result<f64>{
    ensure!(span>0. && span.is_finite() && step>0. && step.is_finite() && rounding>=0. && rounding.is_finite(),"invalid {format} source clock");
    let tolerance=(1e-10*span.max(length).max(1.)).max(0.01*step).max(rounding).min(0.1*step);
    ensure!(retime || (span-length).abs()<=tolerance,"target length differs from selected {format} sample span {span} (tolerance {tolerance} seconds); set retime:true to explicitly scale observation times");
    Ok(tolerance)
}
pub(crate) struct Selection {pub start:usize,pub end:usize,pub span:f64,pub duration_tolerance:f64,pub frames:Vec<usize>,pub times:Vec<f64>}
pub(crate) fn select(format:&str,total:usize,dt:f64,tick_rounding:f64,range:Option<[usize;2]>,every:usize,length:f64,retime:bool)->Result<Selection>{
    ensure!(total>0,"{format} contains no sample frames");
    let [start,end]=range.unwrap_or([0,total-1]);
    ensure!(start<end && end<total && every>0,"{format} frames must select at least two source frames in range, every must be positive");
    let span=(end-start) as f64*dt;
    let duration_tolerance=duration_tolerance(format,span,length,dt,(end-start) as f64*tick_rounding,retime)?;
    let count=(end-start)/every+1+usize::from((end-start)%every!=0);
    ensure!(count<=128,"motion fit accepts at most 128 samples; choose an explicit frames range or increase every");
    let mut frames:Vec<_>=(start..=end).step_by(every).collect();
    if frames.last()!=Some(&end) {frames.push(end);}
    let mut times=vec![];
    for f in frames.iter().copied(){
        let time=if f==end {length} else if retime {(f-start) as f64/(end-start) as f64*length} else {(f-start) as f64*dt};
        ensure!(times.last().is_none_or(|v|*v<time) && time<=length,"{format} observation times are not distinct inside target interval");
        times.push(time);
    }
    Ok(Selection{start,end,span,duration_tolerance,frames,times})
}
pub(crate) fn read_bounded(path:&Path,max:u64)->Result<Vec<u8>>{
    let f=fs::File::open(path).with_context(||format!("reading {}",path.display()))?;
    ensure!(f.metadata()?.len()<=max,"{} exceeds file size limit",path.display());
    let mut data=Vec::new();f.take(max+1).read_to_end(&mut data)?;
    ensure!(data.len() as u64<=max,"{} exceeds file size limit",path.display());Ok(data)
}
pub(crate) fn read_map<T:DeserializeOwned>(format:&str,path:&Path)->Result<T>{
    serde_json::from_slice(&read_bounded(path,128*1024)?).with_context(||format!("reading {format} mapping"))
}
pub(crate) fn write_observations(path:&Path,map:&Path,out:&Path,obs:Value,mut report:Value)->Result<Value>{
    let data=serde_json::to_vec_pretty(&obs)?;
    ensure!(data.len()<=1_000_000,"mapped observation file exceeds motion fit's 1 MB limit");
    // Never overwrite a capture, map, prior observations or symlink.
    let mut f=fs::OpenOptions::new().write(true).create_new(true).open(out).with_context(||format!("choose a new output file: {}",out.display()))?;
    f.write_all(&data)?;
    report["sourceFile"]=json!(path);
    report["mappingFile"]=json!(map);
    report["observations"]=json!(out);
    Ok(report)
}
