//! Small shared conventions for external point-observation adapters.
use anyhow::{Context, Result};
use gb_core::diagnostic::Diagnostic;
use gb_core::math::*;
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::Path};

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
fn observation_error(code:&'static str,id:&str,path:&str,received:Value,allowed:Value)->Diagnostic {
    Diagnostic::error(code,id,path,"Observation input violates the supported constraint",Some(received),allowed)
}
fn number(n:f64)->Value {if n.is_finite(){json!(n)}else{json!(n.to_string())}}
fn axis(format:&str,path:&str,s:&str)->Result<V3>{
    let mut a=[0.;3];
    let refuse=||observation_error("observation.axis",format,path,json!(s),json!({"enum":["+X","-X","+Y","-Y","+Z","-Z"]}));
    let (sign,name)=match s.as_bytes().first(){Some(b'+')=>(1.,&s[1..]),Some(b'-')=>(-1.,&s[1..]),_=>return Err(refuse().into())};
    let i=match name{"X"=>0,"Y"=>1,"Z"=>2,_=>return Err(refuse().into())};
    a[i]=sign;Ok(a)
}
impl Source {
    pub fn left(&self)->bool {self.handedness==Handedness::Left}
    pub fn vector_converter(&self,format:&str)->Result<impl Fn(V3)->V3+'_>{
        let up=axis(format,"/source/up",&self.up)?;let forward=axis(format,"/source/forward",&self.forward)?;
        if dot(up,forward)!=0. {return Err(observation_error("observation.orthogonalAxes",format,"/source/forward",json!({"up":self.up,"forward":self.forward}),json!({"dotProduct":0})).into());}
        if !(self.meters_per_unit.is_finite() && self.meters_per_unit>0.) {
            return Err(observation_error("observation.unitScale",format,"/source/metersPerUnit",number(self.meters_per_unit),json!({"type":"number","exclusiveMinimum":0})).into());
        }
        if !self.target_origin_m.into_iter().all(f64::is_finite) {
            return Err(observation_error("observation.origin",format,"/source/targetOriginM",json!(self.target_origin_m.map(number)),json!({"items":{"type":"number","finite":true}})).into());
        }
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
    if clip.trim().is_empty(){return Err(observation_error("observation.clip","mapping","/clip",json!(clip),json!({"type":"string","minLength":1})).into());}
    if !(length>0. && length<=60.){return Err(observation_error("observation.length","mapping","/length",number(length),json!({"exclusiveMinimum":0,"maximum":60,"unit":"seconds"})).into());}
    if rotations.is_empty()&&!root_translation{return Err(observation_error("observation.targetControls","mapping","/rotations",json!({"rotations":0,"rootTranslation":false}),json!({"anyOf":[{"rotations":{"minItems":1}},{"rootTranslation":{"const":true}}]})).into());}
    if !(rotations.iter().all(|n|!n.trim().is_empty()) && rotations.iter().collect::<BTreeSet<_>>().len()==rotations.len() && rotations.len()<=48){
        return Err(observation_error("observation.rotations","mapping","/rotations",json!({"count":rotations.len(),"distinct":rotations.iter().collect::<BTreeSet<_>>().len(),"firstEmpty":rotations.iter().position(|n|n.trim().is_empty())}),json!({"maxItems":48,"uniqueItems":true,"items":{"minLength":1}})).into());
    }
    if let Some(n)=iterations.filter(|n|!(1..=40).contains(n)){return Err(observation_error("observation.iterations","mapping","/iterations",json!(n),json!({"minimum":1,"maximum":40})).into());}
    if let Some(n)=huber_m.filter(|n|!(0.001..=10.).contains(n)){return Err(observation_error("observation.huber","mapping","/huberM",number(n),json!({"minimum":0.001,"maximum":10})).into());}
    if !(1..=32).contains(&landmarks){return Err(observation_error("observation.landmarkCount","mapping","/landmarks",json!(landmarks),json!({"minProperties":1,"maxProperties":32})).into());}
    Ok(())
}
// Match a requested clip span without rescaling the source clock. Permit a
// small fraction of a raw sample and documented source timestamp rounding,
// capped at one tenth of a sample so a substantive duration mismatch still needs
// the caller's explicit retime. Only the final target timestamp is snapped.
pub(crate) fn duration_tolerance(format:&str,span:f64,length:f64,step:f64,rounding:f64,retime:bool)->Result<f64>{
    if !(span>0. && span.is_finite() && step>0. && step.is_finite() && rounding>=0. && rounding.is_finite()) {
        return Err(observation_error("observation.sourceClock",format,"/frames",json!({"span":number(span),"step":number(step),"rounding":number(rounding)}),json!({"span":{"exclusiveMinimum":0},"step":{"exclusiveMinimum":0},"rounding":{"minimum":0}})).into());
    }
    let tolerance=(1e-10*span.max(length).max(1.)).max(0.01*step).max(rounding).min(0.1*step);
    if !(retime || (span-length).abs()<=tolerance) {
        return Err(observation_error("observation.duration",format,"/length",json!({"length":length,"retime":retime}),json!({"anyOf":[{"length":{"minimum":span-tolerance,"maximum":span+tolerance}},{"retime":{"const":true}}],"span":span,"tolerance":tolerance})).into());
    }
    Ok(tolerance)
}
pub(crate) struct Selection {pub start:usize,pub end:usize,pub span:f64,pub duration_tolerance:f64,pub frames:Vec<usize>,pub times:Vec<f64>}
pub(crate) fn select(format:&str,total:usize,dt:f64,tick_rounding:f64,range:Option<[usize;2]>,every:usize,length:f64,retime:bool)->Result<Selection>{
    if total==0{return Err(observation_error("observation.noFrames",format,"/frames",json!(total),json!({"minimum":1})).into());}
    let [start,end]=range.unwrap_or([0,total-1]);
    if !(start<end && end<total && every>0){return Err(observation_error("observation.frameSelection",format,"/frames",json!({"frames":[start,end],"every":every}),json!({"frames":{"items":{"minimum":0,"exclusiveMaximum":total},"endGreaterThanStart":true},"every":{"minimum":1}})).into());}
    let span=(end-start) as f64*dt;
    let duration_tolerance=duration_tolerance(format,span,length,dt,(end-start) as f64*tick_rounding,retime)?;
    let count=(end-start)/every+1+usize::from((end-start)%every!=0);
    if count>128{return Err(observation_error("observation.sampleBudget",format,"/every",json!(count),json!({"maximum":128})).into());}
    let mut frames:Vec<_>=(start..=end).step_by(every).collect();
    if frames.last()!=Some(&end) {frames.push(end);}
    let mut times=vec![];
    for f in frames.iter().copied(){
        let time=if f==end {length} else if retime {(f-start) as f64/(end-start) as f64*length} else {(f-start) as f64*dt};
        if !(times.last().is_none_or(|v|*v<time) && time<=length){return Err(observation_error("observation.sampleTime",format,"/frames",json!({"frame":f,"time":number(time)}),json!({"time":{"maximum":length,"exclusiveMinimum":times.last()}})).into());}
        times.push(time);
    }
    Ok(Selection{start,end,span,duration_tolerance,frames,times})
}
pub(crate) fn read_bounded(path:&Path,max:u64)->Result<Vec<u8>>{
    gb_core::asset_io::read(path,max).with_context(||format!("reading {}",path.display()))
}
pub(crate) fn read_map<T:DeserializeOwned>(format:&str,path:&Path)->Result<T>{
    serde_json::from_slice(&read_bounded(path,128*1024)?).with_context(||format!("reading {format} mapping"))
}
pub(crate) fn write_observations(path:&Path,map:&Path,out:&Path,obs:Value,mut report:Value)->Result<Value>{
    let data=serde_json::to_vec_pretty(&obs)?;
    if data.len()>1_000_000{return Err(observation_error("observation.outputBudget","mapping","--out",json!(data.len()),json!({"maximum":1_000_000,"unit":"bytes"})).into());}
    // Never overwrite a capture, map, prior observations or symlink.
    gb_core::file_access::write_new(out,&data).with_context(||format!("choose a new output file: {}",out.display()))?;
    report["sourceFile"]=json!(path);
    report["mappingFile"]=json!(map);
    report["observations"]=json!(out);
    Ok(report)
}

pub(crate) type FileField = (&'static str, &'static str);
pub(crate) const MAP_FIELDS: &[FileField] = &[
    ("source", "Coordinate convention object below; required."),
    ("clip", "Existing target direct-rest clip name."),
    ("length", "Target clip length seconds, (0,60]."),
    ("rotations", "Distinct nonempty target bone names, ≤48 names; actual fitter ≤48 DOFs."),
    ("rootTranslation", "Required boolean; select ≥1 rotation or true."),
    ("landmarks", "Named mapping object, 1–32 entries; names nonempty."),
    ("every", "Positive integer stride (default 1); final endpoint retained."),
    ("retime", "Boolean default false; explicit time scaling if span differs (rounding tolerance ≤0.1 sample)."),
    ("iterations", "Optional integer 1–40; fitter default 24."),
    ("huberM", "Optional metre Huber cutoff 0.001–10; fitter default 0.04."),
];
pub(crate) const SOURCE_FIELDS: &[FileField] = &[
    ("metersPerUnit", "Positive finite metres per source unit; GLB exactly 1; known C3D unit must match."),
    ("up", "Signed source axis +X/-X/+Y/-Y/+Z/-Z."),
    ("forward", "Signed axis distinct from up."),
    ("handedness", "right or left; source right = up × forward (negate for left)."),
    ("frame", "world (required GLB/C3D); BVH also rootRelative (subtract source root, forbids rootTranslation)."),
    ("targetOriginM", "Finite vec3 added after conversion to +Y up/+Z forward recipeWorld metres; default [0,0,0]."),
];
pub(crate) const MAPPING_FIELDS: &[FileField] = &[
    ("bone", "Nonempty target bone name; fitter requires resolved non-root bone."),
    ("offsetM", "Target bone local offset in metres, vec3 within ±10000, default [0,0,0]."),
];

/// Compact sidecar facts, not a recipe field lookup.
pub(crate) fn file_fields(out: &mut String, label: &str, fields: &[FileField]) {
    use std::fmt::Write;
    if !label.is_empty() {
        writeln!(out, "{label}:").expect("String writing cannot fail");
    }
    for (key, fact) in fields {
        writeln!(out, "  {key}: {fact}").expect("String writing cannot fail");
    }
}

pub(crate) fn map_help(header: &str, extra: &[FileField], id: &[FileField]) -> String {
    let mut out = format!("{header}\nStrict JSON map (128 KiB max); unknown keys rejected. Output is a new observation JSON (1 MB max), 2–128 samples; no overwrite.\n");
    file_fields(&mut out, "Map", MAP_FIELDS);
    file_fields(&mut out, "", extra);
    file_fields(&mut out, "source", SOURCE_FIELDS);
    file_fields(&mut out, "landmarks.<name>", MAPPING_FIELDS);
    file_fields(&mut out, "", id);
    out
}

pub(crate) fn file_help(command: &str) -> Vec<(&'static str, String)> {
    let facts = match command {
        "motion fit" => return super::landmark_fit::file_help(),
        "motion bvh-observations" => super::bvh::file_help(),
        "motion c3d-observations" => super::c3d::file_help(),
        "motion glb-observations" => super::glb_observations::file_help(),
        _ => return vec![],
    };
    vec![("", facts)]
}

// Compare parser-generated strict field names with the published facts;
// this detects missing, stale, duplicate, or misspelled help rows.
#[cfg(test)]
pub(crate) fn assert_file_fields<T: DeserializeOwned>(groups: &[&[FileField]]) {
    // Serde derive passes its actual accepted key table to deserialize_struct.
    // Inspect that table without parsing human-readable dependency errors.
    struct Probe<'a>(&'a mut Option<&'static [&'static str]>);
    impl<'de> serde::Deserializer<'de> for Probe<'_> {
        type Error=serde::de::value::Error;
        fn deserialize_any<V:serde::de::Visitor<'de>>(self,_:V)->std::result::Result<V::Value,Self::Error>{
            Err(serde::de::Error::custom("field probe expects a struct"))
        }
        fn deserialize_struct<V:serde::de::Visitor<'de>>(self,_:&'static str,fields:&'static [&'static str],_:V)->std::result::Result<V::Value,Self::Error>{
            *self.0=Some(fields);
            Err(serde::de::Error::custom("field table captured"))
        }
        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf
            option unit unit_struct newtype_struct seq tuple tuple_struct map enum identifier ignored_any
        }
    }
    let mut fields=None;
    assert!(T::deserialize(Probe(&mut fields)).is_err());
    let expected:BTreeSet<_>=fields.expect("struct field table").iter().copied().collect();
    assert!(serde_json::from_value::<T>(json!({"__field_probe__":null})).is_err());
    let count=groups.iter().map(|g|g.len()).sum::<usize>();
    let actual:BTreeSet<_>=groups.iter().flat_map(|g|g.iter().map(|f|f.0)).collect();
    assert_eq!(actual.len(),count,"duplicate field facts");
    assert_eq!(actual,expected);
}

#[cfg(test)]
mod file_help_tests {
    use super::*;

    #[test]
    fn source_help_matches_strict_parser() {
        assert_file_fields::<Source>(&[SOURCE_FIELDS]);
        let source: Source = serde_json::from_value(json!({
            "metersPerUnit":0.01,"up":"+Y","forward":"+Z",
            "handedness":"right","frame":"world"
        })).unwrap();
        assert_eq!((source.vector_converter("help example").unwrap())([100.,0.,0.]), [1.,0.,0.]);
    }
}
