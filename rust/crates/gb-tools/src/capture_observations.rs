//! Small shared conventions for external point-observation adapters.
use anyhow::{bail, ensure, Context, Result};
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
    gb_core::asset_io::read(path,max).with_context(||format!("reading {}",path.display()))
}
pub(crate) fn read_map<T:DeserializeOwned>(format:&str,path:&Path)->Result<T>{
    serde_json::from_slice(&read_bounded(path,128*1024)?).with_context(||format!("reading {format} mapping"))
}
pub(crate) fn write_observations(path:&Path,map:&Path,out:&Path,obs:Value,mut report:Value)->Result<Value>{
    let data=serde_json::to_vec_pretty(&obs)?;
    ensure!(data.len()<=1_000_000,"mapped observation file exceeds motion fit's 1 MB limit");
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
    let error = serde_json::from_value::<T>(json!({"__field_probe__": null}))
        .err().expect("strict unknown-field rejection").to_string();
    assert!(error.contains("unknown field `__field_probe__`"), "{error}");
    let expected: BTreeSet<_> = error.split('`').skip(3).step_by(2).collect();
    let count = groups.iter().map(|g| g.len()).sum::<usize>();
    let actual: BTreeSet<_> = groups.iter().flat_map(|g| g.iter().map(|f| f.0)).collect();
    assert_eq!(actual.len(), count, "duplicate field facts");
    assert_eq!(actual, expected, "{error}");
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
