//! Bounded native Intel/IEEE C3D marker observations. See the C3D technical
//! user guide (c3d.org): Parameter Section, Header Section, POINT:FRAMES,
//! Notes for programmers – Integer/Floating-point 3D Data. No analog/event
//! decoding, source skeleton inference, or vendor long-frame extensions.
use anyhow::{ensure,Context,Result};
use gb_core::math::*;
use gb_core::diagnostic::{Diagnostic,pointer};
use serde::Deserialize;
use serde_json::{json,Value};
use std::{collections::{BTreeMap,BTreeSet},path::Path};
use crate::capture_observations::{self as capture,Frame,Source};

const BLOCK:usize=512;
const MAX_FILE:u64=64*1024*1024;
const MAX_FRAMES:usize=1_000_000;

fn part(b:&[u8],at:usize,n:usize)->Result<&[u8]> {
    let end=at.checked_add(n).context("C3D byte offset overflow")?;
    b.get(at..end).context("truncated C3D record")
}
fn byte(b:&[u8],at:usize)->Result<u8>{Ok(*part(b,at,1)?.first().unwrap())}
fn u16_at(b:&[u8],at:usize)->Result<u16>{Ok(u16::from_le_bytes(part(b,at,2)?.try_into().unwrap()))}
fn i16_at(b:&[u8],at:usize)->Result<i16>{Ok(u16_at(b,at)? as i16)}
fn f32_at(b:&[u8],at:usize)->Result<f64>{Ok(f32::from_le_bytes(part(b,at,4)?.try_into().unwrap()) as f64)}
fn block(n:usize)->Result<usize>{ensure!(n>0,"C3D block pointer is zero");(n-1).checked_mul(BLOCK).context("C3D block offset overflow")}

struct Param<'a>{kind:i8,dims:&'a[u8],data:&'a[u8]}
impl Param<'_>{
    fn scalar(&self)->bool{self.dims.is_empty()||self.dims==[1]}
    fn integer(&self,name:&str)->Result<usize>{
        ensure!(self.kind==2 && self.scalar(),"C3D {name} must be a scalar 16-bit integer");
        Ok(u16_at(self.data,0)? as usize)
    }
    fn float(&self,name:&str)->Result<f64>{
        ensure!(self.kind==4 && self.scalar(),"C3D {name} must be a scalar IEEE float");
        let v=f32_at(self.data,0)?;ensure!(v.is_finite(),"C3D {name} is non-finite");Ok(v)
    }
    fn frame_count(&self)->Result<usize>{
        if self.kind==2 {return self.integer("POINT:FRAMES")}
        let v=self.float("POINT:FRAMES")?;
        ensure!(v>=1. && v<=MAX_FRAMES as f64 && v.fract()==0.,"C3D POINT:FRAMES float must be a positive bounded integer");
        Ok(v as usize)
    }
    fn string(&self,name:&str)->Result<String>{
        ensure!(self.kind== -1 && self.dims.len()<=1 && !self.data.is_empty(),"C3D {name} must be a character string");
        text(self.data,name)
    }
    fn strings(&self,name:&str)->Result<Vec<String>>{
        ensure!(self.kind== -1 && (1..=2).contains(&self.dims.len()),"C3D {name} must be a character array");
        if self.data.is_empty(){return Ok(vec![])}
        let width=self.dims[0] as usize;
        ensure!(width>0,"C3D {name} string width is zero");
        self.data.chunks_exact(width).map(|v|text(v,name)).collect()
    }
    fn labels(&self,used:usize)->Result<Vec<String>>{
        let mut labels=self.strings("POINT:LABELS")?;
        ensure!(labels.len()>=used,"C3D POINT:LABELS does not name all stored points; segmented/vendor labels are unsupported");
        labels.truncate(used);Ok(labels)
    }
}
fn text(b:&[u8],name:&str)->Result<String>{
    Ok(std::str::from_utf8(b).with_context(||format!("C3D {name} has unsupported non-UTF-8 text"))?
        .trim_matches(|c:char|c=='\0'||c.is_whitespace()).to_string())
}
fn parameter_name(b:&[u8])->Result<String>{
    ensure!(!b.is_empty() && b.iter().all(|c|c.is_ascii_alphanumeric()||*c==b'_'),"invalid C3D parameter/group name");
    Ok(std::str::from_utf8(b)?.to_ascii_uppercase())
}
struct Params<'a>{groups:BTreeMap<String,u8>,values:BTreeMap<(u8,String),Param<'a>>}
impl<'a> Params<'a>{
    fn get(&self,group:&str,name:&str)->Option<&Param<'a>>{
        let id=*self.groups.get(group)?;
        self.values.get(&(id,name.to_owned()))
    }
    fn require(&self,group:&str,name:&str)->Result<&Param<'a>>{
        self.get(group,name).with_context(||format!("missing C3D {group}:{name} parameter"))
    }
}

// Parameters may precede their group definitions. The signed record name
// length also carries the locked flag (ignored for this read-only adapter).
// The relative offset begins at the offset word itself, not after it.
fn parameters(section:&[u8])->Result<Params<'_>>{
    let mut groups=BTreeMap::new();let mut ids=BTreeSet::new();let mut values=BTreeMap::new();
    let mut at=4;
    while at<section.len(){
        let n=byte(section,at)? as i8;
        if n==0 {break}
        let id=byte(section,at+1)? as i8;
        ensure!(n!=i8::MIN && id!=0 && id!=i8::MIN,"invalid C3D parameter name length or group ID");
        let len=n.unsigned_abs() as usize;
        let name=parameter_name(part(section,at+2,len)?)?;
        let offset_at=at+2+len;
        let next=u16_at(section,offset_at)?;
        ensure!(next==0||next>=2,"invalid short C3D parameter record offset");
        let payload=offset_at+2;
        let limit=if next==0{section.len()}else{offset_at+next as usize};
        ensure!(payload<=limit && limit<=section.len(),"C3D parameter record points outside parameter blocks");
        let rec=&section[payload..limit];
        if id<0{
            let d=byte(rec,0)? as usize;part(rec,1,d)?;
            let group_id=id.unsigned_abs();
            ensure!(ids.insert(group_id) && groups.insert(name,group_id).is_none(),"duplicate C3D group ID or name");
        }else{
            let kind=byte(rec,0)? as i8;
            ensure!(matches!(kind,-1|1|2|4),"unsupported C3D parameter data type {kind}");
            let ndim=byte(rec,1)? as usize;ensure!(ndim<=7,"C3D parameter has too many dimensions");
            let dims=part(rec,2,ndim)?;
            let count=dims.iter().try_fold(1usize,|n,&d|n.checked_mul(d as usize)).context("C3D parameter dimension overflow")?;
            let bytes=count.checked_mul(kind.unsigned_abs() as usize).context("C3D parameter size overflow")?;
            let data=part(rec,2+ndim,bytes)?;
            let desc_at=2+ndim+bytes;
            let d=byte(rec,desc_at)? as usize;part(rec,desc_at+1,d)?;
            ensure!(values.insert((id as u8,name),Param{kind,dims,data}).is_none(),"duplicate C3D parameter");
        }
        if next==0 {break}
        at=limit;
    }
    ensure!(values.keys().all(|(id,_)|ids.contains(id)),"C3D parameter refers to undefined group");
    Ok(Params{groups,values})
}

// Some applications store computed angles, forces etc. in the same four
// words as marker trajectories. Respect explicit type labels, not name
// heuristics. Unknown or nonposition type groups cannot be mapped as XYZ.
fn position_type(kind:&str)->bool{matches!(kind,"MARKERS"|"VIRTUAL_MARKERS")}
fn point_types(p:&Params<'_>,labels:&[String])->Result<Vec<Vec<String>>>{
    let mut names:BTreeSet<String>=["ANGLES","FORCES","MOMENTS","POWERS","SCALARS"].into_iter().map(str::to_owned).collect();
    if let Some(groups)=p.get("POINT","TYPE_GROUPS"){
        for group in groups.strings("POINT:TYPE_GROUPS")?.into_iter().filter(|n|!n.is_empty()){
            let name=parameter_name(group.as_bytes())?;
            if p.get("POINT",&name).is_none() {
                return Err(Diagnostic::error("c3d.missingTypeLabels","POINT:TYPE_GROUPS","/POINT/TYPE_GROUPS","Point type group lacks label parameter",
                    Some(json!(name)),json!({"requiredParameter":name})).into());
            }
            names.insert(name);
        }
    }
    let mut types=vec![vec![];labels.len()];
    for name in names{
        if let Some(v)=p.get("POINT",&name){
            let names=v.strings(&format!("POINT:{name}"))?;
            for (i,label) in labels.iter().enumerate(){
                if !label.is_empty() && names.iter().any(|n|n.eq_ignore_ascii_case(label)){types[i].push(name.clone());}
            }
        }
    }
    Ok(types)
}
struct C3d{
    data:Vec<u8>,labels:Vec<String>,types:Vec<Vec<String>>,units:String,frames:usize,rate:f64,scale:f64,
    data_start:usize,stride:usize,word:usize,raw:[u16;2],analog_channels:usize,
    analog_per_channel:usize,analog_rate:Option<f64>,trailing:usize,vendor_frame_fields:bool,
}
impl C3d {
    fn read(path:&Path)->Result<Self>{
        let data=capture::read_bounded(path,MAX_FILE)?;
        // Endianness must be known before reading any binary numeric fields.
        let header=part(&data,0,BLOCK)?;
        ensure!(header[1]==0x50,"unsupported C3D header/data format (expected 3D point record 0x50)");
        let parameter_start=block(header[0] as usize)?;
        ensure!(parameter_start>=BLOCK,"C3D parameter blocks overlap header");
        let ph=part(&data,parameter_start,4)?;
        if ph[3]!=84 {return Err(Diagnostic::error("c3d.processor","processor","/header/processor","Unsupported C3D processor",Some(json!(ph[3])),json!({"const":84})).into());}
        ensure!(ph[2]>0,"C3D parameter block count is zero");
        let parameter_size=ph[2] as usize*BLOCK;
        let section=part(&data,parameter_start,parameter_size)?;
        let p=parameters(section)?;
        let used=p.require("POINT","USED")?.integer("POINT:USED")?;
        ensure!(used>0,"C3D has no stored point markers");
        let scale=p.require("POINT","SCALE")?.float("POINT:SCALE")?;
        ensure!(scale!=0.,"C3D POINT:SCALE must be nonzero");
        let rate=p.require("POINT","RATE")?.float("POINT:RATE")?;
        ensure!(rate>0.,"C3D POINT:RATE must be positive");
        let frame_parameter=p.require("POINT","FRAMES")?;
        let frames=frame_parameter.frame_count()?;
        ensure!(frames>0 && frames<=MAX_FRAMES,"C3D POINT:FRAMES outside supported frame count");
        let vendor_frame_fields=p.get("POINT","LONG_FRAMES").is_some()||p.get("TRIAL","ACTUAL_START_FIELD").is_some()||p.get("TRIAL","ACTUAL_END_FIELD").is_some();
        // The sentinel is a frame-count value, not a parameter storage type.
        if frames==65535 && vendor_frame_fields {return Err(Diagnostic::error("c3d.vendorFrames","POINT:FRAMES","/POINT/FRAMES","Vendor long-frame encoding is unsupported",
            Some(json!({"frames":frames,"vendorFields":vendor_frame_fields})),json!({"vendorFieldsWith65535":false})).into());}
        let labels=p.require("POINT","LABELS")?.labels(used)?;
        let types=point_types(&p,&labels)?;
        let units=p.require("POINT","UNITS")?.string("POINT:UNITS")?;
        ensure!(!units.is_empty(),"C3D POINT:UNITS is empty; source must describe its point units");
        let data_block=p.require("POINT","DATA_START")?.integer("POINT:DATA_START")?;
        let data_start=block(data_block)?;
        ensure!(data_start>=parameter_start+parameter_size,"C3D POINT:DATA_START overlaps parameter blocks");
        ensure!(u16_at(header,2)? as usize==used && u16_at(header,16)? as usize==data_block &&
            f32_at(header,12)?==scale && f32_at(header,20)?==rate,"C3D header and POINT layout parameters disagree (USED, DATA_START, SCALE or RATE)");
        // Header raw first/last describe origin of the data, not sample count.
        let raw=[u16_at(header,6)?,u16_at(header,8)?];
        let analog_total=u16_at(header,4)? as usize;
        let analog_per_channel=u16_at(header,18)? as usize;
        let analog_channels=p.get("ANALOG","USED").map(|v|v.integer("ANALOG:USED")).transpose()?;
        let analog_rate=p.get("ANALOG","RATE").map(|v|v.float("ANALOG:RATE")).transpose()?;
        let analog_channels=if analog_total==0{
            ensure!(analog_per_channel==0 && analog_channels.unwrap_or(0)==0,"C3D analog header/USED contradict zero samples");
            0
        }else{
            let ch=analog_channels.context("C3D interleaved analog data requires ANALOG:USED")?;
            let r=analog_rate.context("C3D interleaved analog data requires ANALOG:RATE")?;
            ensure!(ch>0 && analog_per_channel>0 && ch.checked_mul(analog_per_channel)==Some(analog_total),
                "C3D analog samples per frame disagree with channel count and per-channel samples");
            let expected=rate*analog_per_channel as f64;
            ensure!(r>0. && (r-expected).abs()<=8.*f32::EPSILON as f64*expected.max(r),
                "C3D ANALOG:RATE is not the declared integer multiple of POINT:RATE");
            ch
        };
        let word=if scale<0.{4}else{2};
        let stride=(4*used+analog_total)*word;
        let data_bytes=frames.checked_mul(stride).context("C3D data size overflow")?;
        part(&data,data_start,data_bytes).context("truncated C3D frame data (POINT:FRAMES and verified stride)")?;
        let trailing=data.len()-(data_start+data_bytes);
        ensure!(trailing<BLOCK,"C3D data has unaccounted full blocks after declared frame count; unsupported layout");
        Ok(Self{data,labels,types,units,frames,rate,scale,data_start,stride,word,raw,analog_channels,analog_per_channel,analog_rate,trailing,vendor_frame_fields})
    }
    fn dt(&self)->f64{self.rate.recip()}
    fn marker_supported(&self,i:usize)->bool{self.types[i].iter().all(|s|position_type(s))}
    fn point(&self,frame:usize,marker:usize)->Result<PointSample>{
        ensure!(self.marker_supported(marker),"C3D point {marker} is declared nonposition or unknown type");
        let at=self.data_start+frame*self.stride+marker*4*self.word;
        let bytes=&self.data[at..at+4*self.word];
        // A floating-point C3D's fourth number is a *numeric* signed
        // packed word, not the low bits of the IEEE floating representation.
        let packed=if self.word==2{i16_at(bytes,6)?}else{
            let v=f32_at(bytes,12)?;
            ensure!(v.is_finite() && v.fract()==0. && v>=i16::MIN as f64 && v<=i16::MAX as f64,
                "unsupported/malformed C3D packed float residual at stored frame {frame}, marker {marker}");
            v as i16
        };
        if packed<0{return Ok(PointSample::PackedMissing)}
        let mut xyz=[0.;3];
        for (i,v) in xyz.iter_mut().enumerate(){
            *v=if self.word==2{i16_at(bytes,i*2)? as f64*self.scale}else{f32_at(bytes,i*4)?};
        }
        // Some marker writers (e.g. ezc3d) encode missing coordinates
        // as NaN without setting the packed invalid flag. Do not create a
        // target from them; infinity in a nominally valid marker is malformed.
        if xyz.into_iter().any(f64::is_infinite) {
            return Err(Diagnostic::error("c3d.infinitePoint","XYZ",format!("/frames/{frame}/markers/{marker}"),"C3D valid marker contains infinity",
                Some(json!(xyz.map(|n|if n.is_finite(){json!(n)}else{json!(n.to_string())}))),json!({"items":{"not":{"enum":["inf","-inf"]}}})).into());
        }
        if xyz.into_iter().any(f64::is_nan){return Ok(PointSample::NanMissing)}
        Ok(PointSample::Valid(Point{xyz,residual:(packed as u16&0xff) as f64*self.scale.abs()}))
    }
    fn metadata(&self)->Value{
        json!({"format":"C3D","processor":"Intel/IEEE little-endian","storage":if self.word==2{"integer16"}else{"float32"},
            "frames":self.frames,"sampleRateHz":self.rate,"frameTimeSeconds":self.dt(),"sampleSpanSeconds":(self.frames-1) as f64*self.dt(),
            "pointCount":self.labels.len(),"unsupportedPointCount":(0..self.labels.len()).filter(|&i|!self.marker_supported(i)).count(),"pointUnits":self.units,"pointScale":self.scale,"rawHeaderFrameRange":self.raw,
            "rawHeaderFrameRangeIsProvenanceOnly":true,"vendorFrameFieldsIgnored":self.vendor_frame_fields,
            "dataStartBlock":self.data_start/BLOCK+1,"frameStrideBytes":self.stride,"trailingDataBytes":self.trailing,
            "analog":{"channels":self.analog_channels,"samplesPerChannelPerPointFrame":self.analog_per_channel,"sampleRateHz":self.analog_rate,"decoded":false},
            "source":{"metersPerUnit":known_unit(&self.units),"up":null,"forward":null,"handedness":null}})
    }
}
struct Point{xyz:V3,residual:f64}
enum PointSample{Valid(Point),PackedMissing,NanMissing}
#[derive(Default)]
struct Quality{valid:usize,packed_missing:usize,nan_missing:usize,zero:usize,min:Option<f64>,max:Option<f64>}
impl Quality{
    fn add(&mut self,p:&PointSample){
        match p{
            PointSample::Valid(p)=>{
                self.valid+=1;if p.residual==0.{self.zero+=1}
                self.min=Some(self.min.map_or(p.residual,|r|r.min(p.residual)));
                self.max=Some(self.max.map_or(p.residual,|r|r.max(p.residual)));
            }
            PointSample::PackedMissing=>self.packed_missing+=1,
            PointSample::NanMissing=>self.nan_missing+=1,
        }
    }
    fn report(&self)->Value{
        json!({"validSamples":self.valid,"missingSamples":self.packed_missing+self.nan_missing,
            "packedMissingSamples":self.packed_missing,"nanMissingSamples":self.nan_missing,"zeroResidualSamples":self.zero,
            "minResidualSourceUnits":self.min,"maxResidualSourceUnits":self.max})
    }
}
// POINT:UNITS is descriptive, not a second numeric scale. Known units must
// agree with the user's declared conversion; unknown text stays explicit.
fn known_unit(s:&str)->Option<f64>{
    match s.to_ascii_lowercase().as_str(){
        "mm"|"millimeter"|"millimeters"|"millimetre"|"millimetres"=>Some(0.001),
        "cm"|"centimeter"|"centimeters"|"centimetre"|"centimetres"=>Some(0.01),
        "dm"|"decimeter"|"decimeters"|"decimetre"|"decimetres"=>Some(0.1),
        "m"|"meter"|"meters"|"metre"|"metres"=>Some(1.),
        "in"|"inch"|"inches"=>Some(0.0254),
        "ft"|"foot"|"feet"=>Some(0.3048),
        _=>None,
    }
}
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Mapping{marker:usize,bone:String,#[serde(default)]offset_m:V3}
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Map{
    source:Source,clip:String,length:f64,rotations:Vec<String>,root_translation:bool,
    landmarks:BTreeMap<String,Mapping>,
    #[serde(default)]frames:Option<[usize;2]>,#[serde(default="one")]every:usize,
    #[serde(default)]retime:bool,#[serde(default)]iterations:Option<usize>,#[serde(default)]huber_m:Option<f64>,
}
fn one()->usize{1}
fn convert(c:&C3d,m:&Map)->Result<(Value,Value)>{
    let s=&m.source;let vector=s.vector_converter("C3D")?;
    ensure!(s.frame==Frame::World,"C3D markers do not define a source root; declare frame:world and explicit targetOriginM if alignment is needed");
    let unit=known_unit(&c.units);
    if let Some(u)=unit{
        ensure!((u-s.meters_per_unit).abs()<=1e-10*u,"C3D POINT:UNITS {:?} requires metersPerUnit {u}; mapping declares {}. Correct the mapping or source units metadata first.",c.units,s.meters_per_unit);
    }
    capture::validate_controls(&m.clip,m.length,&m.rotations,m.root_translation,m.landmarks.len(),m.iterations,m.huber_m)?;
    for (name,v) in &m.landmarks{
        ensure!(!name.trim().is_empty() && v.marker<c.labels.len() && !v.bone.trim().is_empty(),"invalid C3D mapping for {name}: inspect marker ID and declare target bone/offsetM");
        if !c.marker_supported(v.marker) {
            return Err(Diagnostic::error("c3d.nonpositionMarker",name,format!("/landmarks/{}/marker",pointer(name)),"Mapped point does not represent a positional marker",
                Some(json!({"marker":v.marker,"label":c.labels[v.marker],"type":format!("{:?}",c.types[v.marker])})),
                json!({"positionalMarker":true})).into());
        }
        ensure!(crate::landmark_fit::finite(v.offset_m),"C3D landmarks.{name}.offsetM must contain finite components within ±10000 metres (motion fit limit)");
    }
    let plan=capture::select("C3D",c.frames,c.dt(),c.dt()*f32::EPSILON as f64,m.frames,m.every,m.length,m.retime)?;
    let mut quality:BTreeMap<_,_>=m.landmarks.keys().map(|n|(n,Quality::default())).collect();
    let landmarks:BTreeMap<_,_>=m.landmarks.iter().map(|(k,v)|(k,json!({"bone":v.bone,"offsetM":v.offset_m}))).collect();
    let mut samples=vec![];
    for (&f,&time) in plan.frames.iter().zip(&plan.times){
        let mut points=BTreeMap::new();
        for (name,v) in &m.landmarks{
            let p=c.point(f,v.marker)?;
            quality.get_mut(name).unwrap().add(&p);
            let point=if let PointSample::Valid(p)=p{
                let xyz=add(vector(p.xyz),s.target_origin_m);
                ensure!(crate::landmark_fit::finite(xyz),"C3D landmark {name} position at stored frame {f} after unit/axis/origin conversion must contain finite components within ±10000 metres (motion fit limit)");
                json!({"position":xyz,"confidence":1.})
            }else{Value::Null};
            points.insert(name,point);
        }
        samples.push(json!({"time":time,"points":points}));
    }
    ensure!(quality.values().any(|q|q.valid>0),"C3D mapped selection has no valid observations");
    let mut obs=json!({"units":"meters","frame":"recipeWorld","clip":m.clip,"interval":[0.,m.length],
        "rotations":m.rotations,"rootTranslation":m.root_translation,"landmarks":landmarks,"samples":samples});
    if let Some(n)=m.iterations {obs["iterations"]=json!(n);}
    if let Some(n)=m.huber_m {obs["huberM"]=json!(n);}
    let mapping:Vec<_>=m.landmarks.iter().map(|(name,v)|{
        let q=&quality[name];let mut result=q.report();
        result["landmark"]=json!(name);result["marker"]=json!(v.marker);result["sourceLabel"]=json!(c.labels[v.marker]);result["declaredPointTypes"]=json!(c.types[v.marker]);
        result["bone"]=json!(v.bone);result["offsetM"]=json!(v.offset_m);
        result["minResidualM"]=json!(q.min.map(|r|r*s.meters_per_unit));result["maxResidualM"]=json!(q.max.map(|r|r*s.meters_per_unit));
        result
    }).collect();
    ensure!(quality.values().all(|q|q.max.is_none_or(|r|(r*s.meters_per_unit).is_finite())),"C3D residual metre conversion overflow");
    let mut report=c.metadata();
    report["sourceFrames"]=json!([plan.start,plan.end]);report["selectedFrames"]=json!(plan.frames);
    report["storedFrameNumbers"]=json!(plan.frames.iter().map(|f|f+1).collect::<Vec<_>>());
    report["sourceTimesSeconds"]=json!(plan.frames.iter().map(|f|*f as f64*c.dt()).collect::<Vec<_>>());
    report["sourceSampleSpanSeconds"]=json!(plan.span);report["targetLengthSeconds"]=json!(m.length);report["sampleCount"]=json!(plan.frames.len());report["retimed"]=json!(m.retime);
    report["durationToleranceSeconds"]=json!(plan.duration_tolerance);report["endpointSnapSeconds"]=json!((!m.retime).then_some(m.length-plan.span));
    report["sourceConvention"]=s.report();report["pointUnitsVerified"]=json!(unit.is_some());
    report["confidenceConvention"]=json!("valid packed word and finite XYZ: 1 (including residual zero); negative packed word or NaN XYZ: null, reported separately; residual is not confidence");
    report["sourceRootTravelM"]=Value::Null;
    report["mapping"]=json!(mapping);
    Ok((obs,report))
}
pub fn inspect(path:&Path)->Result<Value>{
    let c=C3d::read(path)?;let mut report=c.metadata();let mut quality:Vec<_>=(0..c.labels.len()).map(|_|Quality::default()).collect();
    for f in 0..c.frames{for (i,q) in quality.iter_mut().enumerate(){if c.marker_supported(i){q.add(&c.point(f,i)?);}}}
    report["markers"]=json!(c.labels.iter().enumerate().map(|(i,label)|{
        let supported=c.marker_supported(i);
        let mut q=if supported{quality[i].report()}else{json!({"validSamples":null,"missingSamples":null,"packedMissingSamples":null,"nanMissingSamples":null,"zeroResidualSamples":null,"minResidualSourceUnits":null,"maxResidualSourceUnits":null})};
        q["id"]=json!(i);q["label"]=json!(label);q["markerSupported"]=json!(supported);q["declaredPointTypes"]=json!(c.types[i]);q
    }).collect::<Vec<_>>());
    report["sourceFile"]=json!(path);Ok(report)
}
pub fn observations(path:&Path,map:&Path,out:&Path)->Result<Value>{
    let c=C3d::read(path)?;let m:Map=capture::read_map("C3D",map)?;
    let (obs,report)=convert(&c,&m)?;
    capture::write_observations(path,map,out,obs,report)
}

const MAP_EXTRA_FIELDS: &[capture::FileField] = &[
    ("frames", "Inclusive zero-based stored [start,end]; at least two, default all. Header frame labels are provenance only."),
];
const SOURCE_ID_FIELD: &[capture::FileField] = &[
    ("marker", "Zero-based positional marker ID from inspect; nonposition/unknown point types refused."),
];

pub(crate) fn file_help() -> String {
    capture::map_help(
        "C3D integer16/float32 marker observations, Intel/IEEE little-endian only (64 MiB source limit, standard POINT:FRAMES). No analog/event decoding or source root; inspect marker IDs with motion c3d-inspect. Missing packed/NaN points become null; residual is not confidence, valid=1.",
        MAP_EXTRA_FIELDS,
        SOURCE_ID_FIELD,
    )
}

#[cfg(test)]
mod file_help_tests {
    use super::*;

    #[test]
    fn help_matches_mapping_parser() {
        capture::assert_file_fields::<Map>(&[capture::MAP_FIELDS, MAP_EXTRA_FIELDS]);
        capture::assert_file_fields::<Mapping>(&[capture::MAPPING_FIELDS, SOURCE_ID_FIELD]);
        assert!(file_help().len() < 4000);
    }
}
