//! Native BVH point observations, not a target-rig Euler retargeter.
use anyhow::{bail, ensure, Context, Result};
use gb_core::diagnostic::{Diagnostic,pointer};
use gb_core::math::*;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};
use crate::capture_observations::{self as capture, Frame, Source};

const MAX_FILE: u64 = 32 * 1024 * 1024;
const MAX_VALUES: usize = 8_000_000;
const MAX_NODES: usize = 512;
const MAX_DEPTH: usize = 64;
const MAX_NAME_BYTES: usize = 1024;

#[derive(Clone, Copy, Debug)]
struct Channel { axis: usize, rotation: bool }
impl Channel {
    fn parse(s: &str) -> Result<Self> {
        let (axis, rest) = match s.as_bytes().first() {
            Some(b'X') => (0, &s[1..]), Some(b'Y') => (1, &s[1..]), Some(b'Z') => (2, &s[1..]),
            _ => bail!("unknown BVH channel {s}"),
        };
        let rotation = match rest { "rotation" => true, "position" => false, _ => bail!("unknown BVH channel {s}") };
        Ok(Self { axis, rotation })
    }
    fn name(self) -> String { format!("{}{}",["X","Y","Z"][self.axis], if self.rotation {"rotation"} else {"position"}) }
}

struct Node { name: String, parent: Option<usize>, offset: V3, channels: Vec<Channel>, end: bool }
struct Bvh { nodes: Vec<Node>, frames: usize, dt: f64, dt_rounding:f64, width: usize, values: Vec<f64> }
#[derive(Clone,Copy,Deserialize,PartialEq)]
#[serde(rename_all="lowercase")]
enum PositionChannels{Absolute,Relative}
impl PositionChannels{
    fn name(self)->&'static str{match self{Self::Absolute=>"absolute",Self::Relative=>"relative"}}
}

// Split braces even when adjacent to names/numbers, but leave namespace
// colons inside joint names alone. Accept both "Frames:" and "Frames :".
struct Parser<'a> { remaining: &'a str, nodes: Vec<Node>, width: usize }
impl<'a> Parser<'a> {
    fn next(&mut self) -> Option<&'a str> {
        self.remaining = self.remaining.trim_start();
        if self.remaining.is_empty() { return None; }
        let n = if self.remaining.starts_with(['{','}']) { 1 } else {
            self.remaining.find(|c: char| c.is_whitespace() || c=='{' || c=='}').unwrap_or(self.remaining.len())
        };
        let (v, rest) = self.remaining.split_at(n);
        self.remaining = rest; Some(v)
    }
    fn take(&mut self) -> Result<&'a str> { self.next().context("unexpected end of BVH") }
    fn expect(&mut self, s: &str) -> Result<()> { let got=self.take()?; ensure!(got==s,"BVH expected {s}, got {got}"); Ok(()) }
    fn heading(&mut self, s: &str) -> Result<()> {
        let rest=self.remaining.trim_start();
        let got=self.take()?;
        if got==s {
            let tail=self.remaining.trim_start();
            ensure!(tail.starts_with(':'),"BVH expected {s}:");
            self.remaining=&tail[1..];
        } else {
            let (label,_)=got.split_once(':').context("BVH heading needs a colon")?;
            ensure!(label==s,"BVH expected {s}:, got {got}");
            self.remaining=&rest[s.len()+1..];
        }
        Ok(())
    }
    fn number(&mut self) -> Result<f64> {
        let s=self.take()?; let n=s.parse::<f64>().with_context(||format!("invalid BVH number {s}"))?;
        ensure!(n.is_finite(),"non-finite BVH number"); Ok(n)
    }
    fn count(&mut self) -> Result<usize> { self.take()?.parse().context("invalid BVH count") }
    fn name(&mut self) -> Result<String> {
        checked_name(self.take()?)
    }
    fn node(&mut self, name: String, parent: Option<usize>, end: bool, depth: usize, open: bool) -> Result<()> {
        ensure!(depth<=MAX_DEPTH && self.nodes.len()<MAX_NODES,"BVH hierarchy too large or deep");
        if !open { self.expect("{")?; }
        self.expect("OFFSET")?;
        let offset=[self.number()?,self.number()?,self.number()?];
        let mut channels=vec![];
        if !end {
            self.expect("CHANNELS")?; let n=self.count()?;
            ensure!(n<=6,"BVH node can have at most six distinct translation/rotation channels");
            for _ in 0..n {
                let ch=Channel::parse(self.take()?)?;
                ensure!(!channels.iter().any(|c:&Channel|c.axis==ch.axis && c.rotation==ch.rotation),"duplicate BVH channel");
                channels.push(ch);
            }
            self.width+=n;
        }
        let id=self.nodes.len(); self.nodes.push(Node{name,parent,offset,channels,end});
        loop {
            match self.take()? {
                "}" => break,
                "JOINT" if !end => {
                    let name=self.name()?; self.node(name,Some(id),false,depth+1,false)?;
                }
                "End" if !end => {
                    self.expect("Site")?;
                    let n=self.take()?;
                    // Standard BVH End Sites are unnamed; also accept an explicit
                    // single-token label. Numeric inspection IDs remain unambiguous.
                    if n=="{" {self.node(format!("{}:EndSite",self.nodes[id].name),Some(id),true,depth+1,true)?;}
                    else {self.node(checked_name(n)?,Some(id),true,depth+1,false)?;}
                }
                got => bail!("unexpected BVH hierarchy token {got}"),
            }
        }
        Ok(())
    }
}

// Bound before cloning any joint label or synthesizing a label for an End
// Site. A large parent token could otherwise multiply across unnamed sites.
fn checked_name(n:&str)->Result<String>{
    ensure!(!n.is_empty() && !matches!(n,"{"|"}"),"BVH joint or End Site name missing");
    if n.len()>MAX_NAME_BYTES {return Err(Diagnostic::error("bvh.nameBytes","joint","/hierarchy/name","BVH joint name exceeds byte limit",
        Some(json!(n.len())),json!({"maximum":MAX_NAME_BYTES,"unit":"bytes"})).into());}
    Ok(n.into())
}

// BVH writers such as Blender print frame time to six decimals. A fine
// printed clock can accumulate half its last decimal unit per source frame;
// do not infer coarse clocks (e.g. "0.1") were rounded from another rate.
fn tick_rounding(token:&str,dt:f64)->f64{
    let (mantissa,exp)=if let Some((m,e))=token.split_once(['e','E']){
        let Ok(exp)=e.parse::<i32>() else{return 0.};(m,exp)
    }else{(token,0)};
    let digits=mantissa.split_once('.').map_or(0,|(_,digits)|digits.len());
    let power=exp.saturating_sub(i32::try_from(digits).unwrap_or(i32::MAX));
    let r=0.5*10f64.powi(power);
    if r.is_finite() && r<=0.01*dt {r}else{0.}
}

fn parse(text: &str) -> Result<Bvh> {
    let mut p=Parser{remaining:text.trim_start_matches('\u{feff}'),nodes:vec![],width:0};
    p.expect("HIERARCHY")?; p.expect("ROOT")?; let name=p.name()?; p.node(name,None,false,1,false)?;
    p.expect("MOTION")?; p.heading("Frames")?; let frames=p.count()?;
    p.expect("Frame")?; p.heading("Time")?; let dt_text=p.take()?;
    let dt=dt_text.parse::<f64>().context("invalid BVH frame time")?;
    let dt_rounding=tick_rounding(dt_text,dt);
    ensure!(frames>0 && frames<=1_000_000 && p.width>0 && dt>0. && dt.recip().is_finite() && (frames as f64*dt).is_finite(),"BVH needs positive frame count, channels and finite positive frame time");
    let count=frames.checked_mul(p.width).filter(|n|*n<=MAX_VALUES).context("BVH motion exceeds bounded channel-value count")?;
    let mut values=Vec::with_capacity(count);
    for _ in 0..count { values.push(p.number()?); }
    ensure!(p.next().is_none(),"extra BVH motion values beyond declared frames/channels");
    Ok(Bvh{nodes:p.nodes,frames,dt,dt_rounding,width:p.width,values})
}

fn read(path:&Path)->Result<Bvh> {let data=capture::read_bounded(path,MAX_FILE)?;parse(std::str::from_utf8(&data).context("BVH must be UTF-8 text")?)}

impl Bvh {
    fn position_channels_required(&self)->bool {
        self.nodes.iter().any(|n|n.offset.iter().any(|x|*x!=0.) && n.channels.iter().any(|c|!c.rotation))
    }
    fn inspect(&self) -> Result<Value> {
        let mut values=self.values[..self.width].iter();
        let mut evidence=vec![];
        for (id,n) in self.nodes.iter().enumerate(){
            let mut raw=[None;3];let mut minus=[None;3];
            for c in &n.channels{
                let v=*values.next().unwrap();
                if !c.rotation{
                    let d=v-n.offset[c.axis];
                    ensure!(d.is_finite(),"BVH first-frame channel-minus-offset evidence overflow at node {id}");
                    raw[c.axis]=Some(v);minus[c.axis]=Some(d);
                }
            }
            if raw.iter().any(Option::is_some){
                evidence.push(json!({"id":id,"name":n.name,"offsetSourceUnits":n.offset,
                    "firstPositionChannelsSourceUnits":raw,"firstChannelMinusOffsetSourceUnits":minus}));
            }
        }
        Ok(json!({"format":"BVH","frames":self.frames,"frameTimeSeconds":self.dt,"frameTimeRoundingBoundSeconds":self.dt_rounding,"sampleRateHz":self.dt.recip(),
            "sampleSpanSeconds":(self.frames-1) as f64*self.dt,"nominalFrameDurationSeconds":self.frames as f64*self.dt,
            "channelsPerFrame":self.width,"source":{"metersPerUnit":null,"up":null,"forward":null,"handedness":null,"positionChannels":null},
            "positionChannelsRequired":self.position_channels_required(),"firstFramePositionEvidence":evidence,
            "nodes":self.nodes.iter().enumerate().map(|(id,n)|json!({"id":id,"name":n.name,"parent":n.parent,"endSite":n.end,
                "offsetSourceUnits":n.offset,"channels":n.channels.iter().map(|c|c.name()).collect::<Vec<_>>() })).collect::<Vec<_>>() }))
    }
    fn positions(&self, frame: usize, left: bool, convention:PositionChannels) -> Result<Vec<V3>> {
        let mut world:Vec<(V3,Quat)>=vec![];
        let mut values=self.values[frame*self.width..(frame+1)*self.width].iter();
        for (id,n) in self.nodes.iter().enumerate() {
            // T(offset) followed by each declared transform in file order.
            // Rotations are intrinsic, and a translation after a rotation is
            // expressed in the axes already rotated by preceding channels.
            let mut p=n.offset;
            let mut q=[0.,0.,0.,1.];
            for c in &n.channels {
                let mut axis=[0.;3];axis[c.axis]=1.;
                let v=*values.next().unwrap();
                if c.rotation {
                    // Quaternion math uses a right-hand rule. Interpret the
                    // numeric source angle in its explicitly declared rule.
                    let radians=(v%360.).to_radians()*if left {-1.} else {1.};
                    q=quat_normalize(quat_mul(q,quat_axis_angle(axis,radians)));
                } else {
                    // Absolute-position writers include the corresponding
                    // OFFSET component in the numeric channel. Remove it
                    // from that channel, not from other axes nor from the
                    // ordered transform. Unchanneled axes retain OFFSET.
                    let v=if convention==PositionChannels::Absolute {v-n.offset[c.axis]}else{v};
                    ensure!(v.is_finite(),"BVH position channel adjustment overflow at frame {frame}, node {id}");
                    p=add(p,quat_rotate(q,scale(axis,v)));
                }
            }
            if let Some(parent)=n.parent {
                let (r,s)=world[parent]; p=add(r,quat_rotate(s,p)); q=quat_normalize(quat_mul(s,q));
            }
            ensure!(p.into_iter().all(f64::is_finite),"BVH forward transform overflow at frame {frame}");
            world.push((p,q));
        }
        Ok(world.into_iter().map(|x|x.0).collect())
    }
}

#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Mapping { joint:usize, bone:String, #[serde(default)] offset_m:V3 }
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Map {
    source:Source, clip:String, length:f64, rotations:Vec<String>, root_translation:bool,
    landmarks:BTreeMap<String,Mapping>,
    #[serde(default)] position_channels:Option<PositionChannels>,
    #[serde(default)] frames:Option<[usize;2]>,
    #[serde(default="one")] every:usize,
    #[serde(default)] retime:bool,
    #[serde(default)] iterations:Option<usize>,
    #[serde(default)] huber_m:Option<f64>,
}
fn one()->usize{1}

fn convert(b:&Bvh,m:&Map)->Result<(Value,Value)> {
    let s=&m.source;let convert_vector=s.vector_converter("BVH")?;let left=s.left();
    ensure!(s.frame==Frame::World || !m.root_translation,"rootRelative subtracts source root translation; do not enable rootTranslation");
    capture::validate_controls(&m.clip,m.length,&m.rotations,m.root_translation,m.landmarks.len(),m.iterations,m.huber_m)?;
    for (name,v) in &m.landmarks {
        ensure!(!name.trim().is_empty() && v.joint<b.nodes.len() && !v.bone.trim().is_empty(),"invalid BVH mapping for {name}: inspect source ID and declare target bone/offsetM");
        if !crate::landmark_fit::finite(v.offset_m) {
            return Err(Diagnostic::error("bvh.landmarkOffset",name,format!("/landmarks/{}/offsetM",pointer(name)),"Landmark offset outside motion fit range",
                Some(json!(v.offset_m)),json!({"items":{"type":"number","minimum":-10000,"maximum":10000},"unit":"meters"})).into());
        }
    }
    if b.position_channels_required() && m.position_channels.is_none() {
        return Err(Diagnostic::error("bvh.positionConvention","positionChannels","/positionChannels","Translated joints with nonzero OFFSET require explicit position convention",
            None,json!({"required":true,"enum":["absolute","relative"]})).into());
    }
    let convention=m.position_channels.unwrap_or(PositionChannels::Relative);
    let plan=capture::select("BVH",b.frames,b.dt,b.dt_rounding,m.frames,m.every,m.length,m.retime)?;
    let landmarks:BTreeMap<_,_>=m.landmarks.iter().map(|(k,v)|(k,json!({"bone":v.bone,"offsetM":v.offset_m}))).collect();
    let mut samples=vec![];let mut roots=vec![];
    for (&f,&time) in plan.frames.iter().zip(&plan.times) {
        let src=b.positions(f,left,convention)?;
        let root=convert_vector(src[0]);ensure!(root.into_iter().all(f64::is_finite),"BVH source root coordinate conversion overflow at frame {f}");
        roots.push(root);
        let origin=if s.frame==Frame::RootRelative {src[0]} else {[0.;3]};
        let mut points=BTreeMap::new();
        for (name,v) in &m.landmarks {
            let p=add(convert_vector(sub(src[v.joint],origin)),s.target_origin_m);
            if !crate::landmark_fit::finite(p) {
                return Err(Diagnostic::error("bvh.landmarkPosition",name,format!("/landmarks/{}/joint",pointer(name)),"Converted landmark position outside motion fit range",
                    Some(json!({"frame":f,"position":p.map(|n|if n.is_finite(){json!(n)}else{json!(n.to_string())})})),
                    json!({"position":{"items":{"type":"number","minimum":-10000,"maximum":10000}},"unit":"meters"})).into());
            }
            points.insert(name,json!({"position":p}));
        }
        samples.push(json!({"time":time,"points":points}));
    }
    let travel=sub(*roots.last().unwrap(),roots[0]);
    ensure!(travel.into_iter().all(f64::is_finite),"BVH root displacement overflow");
    let mut obs=json!({"units":"meters","frame":"recipeWorld","clip":m.clip,"interval":[0.,m.length],
        "rotations":m.rotations,"rootTranslation":m.root_translation,"landmarks":landmarks,"samples":samples});
    if let Some(n)=m.iterations {obs["iterations"]=json!(n);}
    if let Some(n)=m.huber_m {obs["huberM"]=json!(n);}
    let report=json!({"sourceFrames":[plan.start,plan.end],"sourceFrameTimeSeconds":b.dt,"sourceSampleSpanSeconds":plan.span,"targetLengthSeconds":m.length,
        "retimed":m.retime,"selectedFrames":plan.frames,"sampleCount":plan.frames.len(),
        "durationToleranceSeconds":plan.duration_tolerance,"endpointSnapSeconds":(!m.retime).then_some(m.length-plan.span),
        "sourceConvention":s.report(),"positionChannels":convention.name(),"positionChannelsExplicit":m.position_channels.is_some(),
        "sourceRootStartM":roots[0],"sourceRootEndM":roots.last(),"sourceRootTravelM":travel,
        "observationsRetainRootTranslation":s.frame==Frame::World,
        "mapping":m.landmarks.iter().map(|(name,v)|json!({"landmark":name,"joint":v.joint,"sourceName":b.nodes[v.joint].name,"bone":v.bone,"offsetM":v.offset_m})).collect::<Vec<_>>()});
    Ok((obs,report))
}

pub fn inspect(path:&Path)->Result<Value>{let mut report=read(path)?.inspect()?;report["sourceFile"]=json!(path);Ok(report)}
pub fn observations(path:&Path,map:&Path,out:&Path)->Result<Value>{
    let b=read(path)?;
    let m:Map=capture::read_map("BVH",map)?;
    let (obs,report)=convert(&b,&m)?;
    capture::write_observations(path,map,out,obs,report)
}

const MAP_EXTRA_FIELDS: &[capture::FileField] = &[
    ("positionChannels", "absolute (channel includes axis OFFSET) or relative (added to OFFSET); required if translated axis has nonzero OFFSET, else relative default."),
    ("frames", "Inclusive zero-based [start,end]; at least two, default complete capture."),
];
const SOURCE_ID_FIELD: &[capture::FileField] = &[
    ("joint", "Zero-based BVH joint/End Site ID from inspect."),
];

pub(crate) fn file_help() -> String {
    capture::map_help(
        "BVH joint-pivot observations from ordered translation/rotation channels (degrees); inspect numeric joint IDs with motion bvh-inspect. Not Euler retargeting. 32 MiB source cap, 512 nodes/depth 64/8M channel values.",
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
