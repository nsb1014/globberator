//! Native BVH point observations, not a target-rig Euler retargeter.
use anyhow::{bail, ensure, Context, Result};
use gb_core::math::*;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::{BTreeMap, BTreeSet}, fs, io::{Read, Write}, path::Path};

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
struct Bvh { nodes: Vec<Node>, frames: usize, dt: f64, width: usize, values: Vec<f64> }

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
    ensure!(n.len()<=MAX_NAME_BYTES,"BVH joint or End Site name exceeds {MAX_NAME_BYTES} bytes");
    Ok(n.into())
}

fn parse(text: &str) -> Result<Bvh> {
    let mut p=Parser{remaining:text.trim_start_matches('\u{feff}'),nodes:vec![],width:0};
    p.expect("HIERARCHY")?; p.expect("ROOT")?; let name=p.name()?; p.node(name,None,false,1,false)?;
    p.expect("MOTION")?; p.heading("Frames")?; let frames=p.count()?;
    p.expect("Frame")?; p.heading("Time")?; let dt=p.number()?;
    ensure!(frames>0 && frames<=1_000_000 && p.width>0 && dt>0. && dt.recip().is_finite() && (frames as f64*dt).is_finite(),"BVH needs positive frame count, channels and finite positive frame time");
    let count=frames.checked_mul(p.width).filter(|n|*n<=MAX_VALUES).context("BVH motion exceeds bounded channel-value count")?;
    let mut values=Vec::with_capacity(count);
    for _ in 0..count { values.push(p.number()?); }
    ensure!(p.next().is_none(),"extra BVH motion values beyond declared frames/channels");
    Ok(Bvh{nodes:p.nodes,frames,dt,width:p.width,values})
}

fn read_bounded(path: &Path, max: u64) -> Result<String> {
    let f=fs::File::open(path).with_context(||format!("reading {}",path.display()))?;
    ensure!(f.metadata()?.len()<=max,"{} exceeds file size limit",path.display());
    let mut text=String::new(); f.take(max+1).read_to_string(&mut text)?;
    ensure!(text.len() as u64<=max,"{} exceeds file size limit",path.display()); Ok(text)
}
fn read(path: &Path) -> Result<Bvh> { parse(&read_bounded(path,MAX_FILE)?) }

impl Bvh {
    fn inspect(&self) -> Value {
        json!({"format":"BVH","frames":self.frames,"frameTimeSeconds":self.dt,"sampleRateHz":self.dt.recip(),
            "sampleSpanSeconds":(self.frames-1) as f64*self.dt,"nominalFrameDurationSeconds":self.frames as f64*self.dt,
            "channelsPerFrame":self.width,"source":{"metersPerUnit":null,"up":null,"forward":null,"handedness":null},
            "nodes":self.nodes.iter().enumerate().map(|(id,n)|json!({"id":id,"name":n.name,"parent":n.parent,"endSite":n.end,
                "offsetSourceUnits":n.offset,"channels":n.channels.iter().map(|c|c.name()).collect::<Vec<_>>() })).collect::<Vec<_>>()})
    }
    fn positions(&self, frame: usize, left: bool) -> Result<Vec<V3>> {
        let mut world:Vec<(V3,Quat)>=vec![];
        let mut values=self.values[frame*self.width..(frame+1)*self.width].iter();
        for n in &self.nodes {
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
                } else { p=add(p,quat_rotate(q,scale(axis,v))); }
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

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all="camelCase")]
enum Frame { World, RootRelative }
#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all="lowercase")]
enum Handedness { Right, Left }
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Source {
    meters_per_unit:f64, up:String, forward:String, handedness:Handedness, frame:Frame,
    #[serde(default)] target_origin_m:V3,
}
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Mapping { joint:usize, bone:String, #[serde(default)] offset_m:V3 }
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Map {
    source:Source, clip:String, length:f64, rotations:Vec<String>, root_translation:bool,
    landmarks:BTreeMap<String,Mapping>,
    #[serde(default)] frames:Option<[usize;2]>,
    #[serde(default="one")] every:usize,
    #[serde(default)] retime:bool,
    #[serde(default)] iterations:Option<usize>,
    #[serde(default)] huber_m:Option<f64>,
}
fn one()->usize{1}

fn axis(s:&str)->Result<V3>{
    let mut a=[0.;3];
    let (sign,name)=match s.as_bytes().first(){Some(b'+')=>(1.,&s[1..]),Some(b'-')=>(-1.,&s[1..]),_=>bail!("BVH axes need explicit sign (+X,-X,+Y,-Y,+Z,-Z)")};
    let i=match name{"X"=>0,"Y"=>1,"Z"=>2,_=>bail!("unknown BVH axis {s}")};
    a[i]=sign;Ok(a)
}
fn convert(b:&Bvh,m:&Map)->Result<(Value,Value)> {
    let s=&m.source; let up=axis(&s.up)?;let forward=axis(&s.forward)?;
    ensure!(dot(up,forward)==0.,"BVH source up and forward axes must be distinct");
    ensure!(s.meters_per_unit.is_finite() && s.meters_per_unit>0. && s.target_origin_m.into_iter().all(f64::is_finite),"BVH source requires positive metres per unit and finite target origin");
    let left=s.handedness==Handedness::Left;
    let right=scale(cross(up,forward),if left {-1.} else {1.});
    let convert_vector=|v:V3|scale([dot(v,right),dot(v,up),dot(v,forward)],s.meters_per_unit);
    ensure!(s.frame==Frame::World || !m.root_translation,"rootRelative subtracts source root translation; do not enable rootTranslation");
    ensure!(!m.clip.trim().is_empty() && m.length>0. && m.length<=60.,"target clip and length in (0,60] seconds required");
    ensure!(!m.rotations.is_empty() || m.root_translation,"select target rotations or rootTranslation");
    ensure!(m.rotations.iter().all(|n|!n.trim().is_empty()) && m.rotations.iter().collect::<BTreeSet<_>>().len()==m.rotations.len() && m.rotations.len()<=48,"target rotations must be distinct nonempty names, at most 48");
    ensure!(m.iterations.is_none_or(|n|(1..=40).contains(&n)) && m.huber_m.is_none_or(|n|(0.001..=10.).contains(&n)),"motion fit controls iterations 1..40, huberM 0.001..10");
    ensure!((1..=32).contains(&m.landmarks.len()),"motion fit needs 1..32 mapped landmarks");
    for (name,v) in &m.landmarks {
        ensure!(!name.trim().is_empty() && v.joint<b.nodes.len() && !v.bone.trim().is_empty(),"invalid BVH mapping for {name}: inspect source ID and declare target bone/offsetM");
        ensure!(crate::landmark_fit::finite(v.offset_m),"BVH landmarks.{name}.offsetM must contain finite components within ±10000 metres (motion fit limit)");
    }
    let [start,end]=m.frames.unwrap_or([0,b.frames-1]);
    ensure!(start<end && end<b.frames && m.every>0,"BVH frames must select at least two source frames in range, every must be positive");
    let span=(end-start) as f64*b.dt;
    ensure!(span>0. && span.is_finite(),"invalid BVH sample span");
    ensure!(m.retime || (span-m.length).abs()<=1e-10*span.max(m.length).max(1.),"target length differs from selected BVH sample span {span}; set retime:true to explicitly scale observation times");
    let count=(end-start)/m.every+1+usize::from((end-start)%m.every!=0);
    ensure!(count<=128,"motion fit accepts at most 128 samples; choose an explicit frames range or increase every");
    let mut frames:Vec<_>=(start..=end).step_by(m.every).collect();
    if frames.last()!=Some(&end) {frames.push(end);}
    let landmarks:BTreeMap<_,_>=m.landmarks.iter().map(|(k,v)|(k,json!({"bone":v.bone,"offsetM":v.offset_m}))).collect();
    let mut samples=vec![];let mut roots=vec![];
    for f in frames.iter().copied() {
        let src=b.positions(f,left)?;
        let root=convert_vector(src[0]);ensure!(root.into_iter().all(f64::is_finite),"BVH source root coordinate conversion overflow at frame {f}");
        roots.push(root);
        let origin=if s.frame==Frame::RootRelative {src[0]} else {[0.;3]};
        let mut points=BTreeMap::new();
        for (name,v) in &m.landmarks {
            let p=add(convert_vector(sub(src[v.joint],origin)),s.target_origin_m);
            ensure!(crate::landmark_fit::finite(p),"BVH landmark {name} position at source frame {f} after unit/axis/origin conversion must contain finite components within ±10000 metres (motion fit limit)");
            points.insert(name,json!({"position":p}));
        }
        let time=if f==end {m.length} else if m.retime {(f-start) as f64/(end-start) as f64*m.length} else {(f-start) as f64*b.dt};
        ensure!(samples.last().is_none_or(|v:&Value|v["time"].as_f64().unwrap()<time) && time<=m.length,"BVH observation times are not distinct inside target interval");
        samples.push(json!({"time":time,"points":points}));
    }
    let travel=sub(*roots.last().unwrap(),roots[0]);
    ensure!(travel.into_iter().all(f64::is_finite),"BVH root displacement overflow");
    let mut obs=json!({"units":"meters","frame":"recipeWorld","clip":m.clip,"interval":[0.,m.length],
        "rotations":m.rotations,"rootTranslation":m.root_translation,"landmarks":landmarks,"samples":samples});
    if let Some(n)=m.iterations {obs["iterations"]=json!(n);}
    if let Some(n)=m.huber_m {obs["huberM"]=json!(n);}
    let report=json!({"sourceFrames":[start,end],"sourceFrameTimeSeconds":b.dt,"sourceSampleSpanSeconds":span,"targetLengthSeconds":m.length,
        "retimed":m.retime,"selectedFrames":frames,"sampleCount":frames.len(),
        "sourceConvention":{"metersPerUnit":s.meters_per_unit,"up":s.up,"forward":s.forward,"handedness":if left {"left"} else {"right"},
            "frame":if s.frame==Frame::World {"world"} else {"rootRelative"},"targetOriginM":s.target_origin_m},
        "sourceRootStartM":roots[0],"sourceRootEndM":roots.last(),"sourceRootTravelM":travel,
        "observationsRetainRootTranslation":s.frame==Frame::World,
        "mapping":m.landmarks.iter().map(|(name,v)|json!({"landmark":name,"joint":v.joint,"sourceName":b.nodes[v.joint].name,"bone":v.bone,"offsetM":v.offset_m})).collect::<Vec<_>>()});
    Ok((obs,report))
}

pub fn inspect(path:&Path)->Result<Value>{let mut report=read(path)?.inspect();report["sourceFile"]=json!(path);Ok(report)}
pub fn observations(path:&Path,map:&Path,out:&Path)->Result<Value>{
    let b=read(path)?;
    let m:Map=serde_json::from_str(&read_bounded(map,128*1024)?).context("reading BVH mapping")?;
    let (obs,mut report)=convert(&b,&m)?;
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
