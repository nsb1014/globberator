//! Bounded external GLB node-pivot observation adapter. It preflights the
//! actual source inputs, then uses gb-render's existing animation sampler and
//! world transforms; no second solver, mesh deformation or texture loading.
use anyhow::{bail,ensure,Context,Result};
use gb_core::math::*;
use gb_gltf::Glb;
use gb_render::scene::GlbAsset;
use serde::Deserialize;
use serde_json::{json,Value};
use std::{collections::{BTreeMap,BTreeSet},path::Path};
use crate::capture_observations::{self as capture,Frame,Source};

const MAX_FILE:u64=64*1024*1024;
const MAX_JSON:usize=4*1024*1024;
const MAX_NODES:usize=512;
const MAX_CLIPS:usize=64;
const MAX_ACCESSORS:usize=4096;
const MAX_CHANNELS:usize=1024;
const MAX_KEYS:usize=32768;
const MAX_FLOAT_READ:usize=2_000_000;
const MAX_SAMPLE_WORK:usize=16_000_000;
const MAX_NAME:usize=1024;

fn uint(v:&Value,what:&str)->Result<usize>{
    v.as_u64().and_then(|x|usize::try_from(x).ok()).with_context(||format!("GLB {what} must be a nonnegative integer"))
}
fn offset(v:&Value,key:&str)->Result<usize>{v.get(key).map(|v|uint(v,key)).transpose().map(|x|x.unwrap_or(0))}
fn array<'a>(v:&'a Value,what:&str,max:usize)->Result<&'a[Value]>{
    let a=v.as_array().with_context(||format!("GLB {what} must be an array"))?;
    ensure!(a.len()<=max,"GLB {what} exceeds bounded count {max}");Ok(a)
}
fn index(v:&Value,len:usize,what:&str)->Result<usize>{
    let i=uint(v,what)?;ensure!(i<len,"GLB {what} index {i} out of range ({len})");Ok(i)
}
fn optional_name(v:&Value,what:&str)->Result<()>{
    if let Some(n)=v.get("name"){
        let s=n.as_str().with_context(||format!("GLB {what} name must be a string"))?;
        ensure!(s.len()<=MAX_NAME,"GLB {what} name exceeds {MAX_NAME} bytes");
    }Ok(())
}
fn no_extensions(v:&Value,what:&str)->Result<()>{
    if let Some(x)=v.get("extensions"){
        ensure!(x.as_object().is_some_and(|x|x.is_empty()),"unsupported GLB extensions on {what}");
    }Ok(())
}
fn finite_array<const N:usize>(v:&Value,what:&str)->Result<[f64;N]>{
    let a=v.as_array().with_context(||format!("GLB {what} must be an array"))?;
    ensure!(a.len()==N,"GLB {what} must contain {N} components");
    let mut x=[0.;N];for (i,v) in a.iter().enumerate(){x[i]=v.as_f64().filter(|x|x.is_finite()).with_context(||format!("GLB {what}[{i}] must be finite"))?;}Ok(x)
}
fn unit(q:&[f64])->bool{q.len()==4 && (q.iter().map(|x|x*x).sum::<f64>()-1.).abs()<=1e-4}

struct SourceGlb{asset:GlbAsset,skin_membership:Vec<Vec<usize>>}
impl SourceGlb{
    fn read(path:&Path)->Result<Self>{
        let data=capture::read_bounded(path,MAX_FILE)?;
        let chunks=gb_gltf::chunks(&data)?;
        ensure!(chunks.json.len()<=MAX_JSON && chunks.json.len()%4==0,"GLB JSON chunk exceeds bounded size or is unaligned");
        ensure!(!chunks.trailing && chunks.bin.is_some_and(|b|b.len()%4==0),"GLB capture needs one complete BIN chunk with no trailing chunks");
        let glb=Glb::from_chunks(chunks)?;
        let j=&glb.json;
        ensure!(j["asset"]["version"]=="2.0" && j["asset"].get("minVersion").is_none_or(|v|v=="2.0"),"GLB capture requires glTF 2.0 asset");
        if let Some(x)=j.get("extensionsRequired"){ensure!(x.as_array().is_some_and(|a|a.is_empty()),"GLB required extensions unsupported for node capture");}
        if let Some(x)=j.get("extensionsUsed"){
            let a=array(x,"extensionsUsed",128)?;
            ensure!(a.iter().all(|v|v.is_string() && v!="KHR_draco_mesh_compression" && v!="EXT_meshopt_compression"),"GLB compressed or malformed extension declaration unsupported");
        }
        let buffers=array(&j["buffers"],"buffers",1)?;
        ensure!(buffers.len()==1 && buffers[0].is_object() && buffers[0].get("uri").is_none(),"GLB capture requires one embedded buffer, no external or URI buffers");
        no_extensions(&buffers[0],"buffer")?;
        let buffer_len=uint(&buffers[0]["byteLength"],"buffer byteLength")?;
        ensure!(buffer_len<=glb.bin.len() && glb.bin.len()-buffer_len<=3,"GLB buffer byteLength disagrees with BIN chunk");
        let views=array(&j["bufferViews"],"bufferViews",MAX_ACCESSORS)?;
        ensure!(!views.iter().any(|v|v["extensions"].get("EXT_meshopt_compression").is_some()),"compressed GLB buffer views unsupported");
        if let Some(meshes)=j["meshes"].as_array(){
            ensure!(!meshes.iter().flat_map(|m|m["primitives"].as_array().into_iter().flatten())
                .any(|p|p["extensions"].get("KHR_draco_mesh_compression").is_some()),"compressed GLB meshes unsupported");
        }
        array(&j["accessors"],"accessors",MAX_ACCESSORS)?;
        let nodes=array(&j["nodes"],"nodes",MAX_NODES)?;
        ensure!(!nodes.is_empty(),"GLB contains no nodes");
        for (i,n) in nodes.iter().enumerate(){
            ensure!(n.is_object(),"GLB node {i} must be an object");
            optional_name(n,&format!("node {i}"))?;no_extensions(n,&format!("node {i}"))?;
            if let Some(m)=n.get("matrix"){
                ensure!(!["translation","rotation","scale"].iter().any(|k|n.get(*k).is_some()),"GLB node {i} mixes matrix and TRS");
                let m=finite_array::<16>(m,&format!("node {i} matrix"))?;
                ensure!([m[3],m[7],m[11],m[15]]==[0.,0.,0.,1.],"GLB node {i} matrix must be affine");
            }
            for k in ["translation","scale"]{if let Some(v)=n.get(k){finite_array::<3>(v,&format!("node {i} {k}"))?;}}
            if let Some(v)=n.get("rotation"){
                let q=finite_array::<4>(v,&format!("node {i} rotation"))?;
                ensure!(unit(&q),"GLB node {i} rotation must be a unit quaternion");
            }
        }
        let clips=array(&j["animations"],"animations",MAX_CLIPS)?;
        ensure!(!clips.is_empty(),"GLB has no source animations");
        for (i,a) in clips.iter().enumerate(){ensure!(a.is_object(),"GLB animation {i} must be an object");optional_name(a,&format!("animation {i}"))?;}
        let skins=if let Some(s)=j.get("skins"){array(s,"skins",MAX_NODES)?}else{&[]};
        let mut skin_membership=vec![vec![];nodes.len()];
        for (i,s) in skins.iter().enumerate(){
            ensure!(s.is_object(),"GLB skin {i} must be an object");
            let joints=array(&s["joints"],"skin joints",MAX_NODES)?;
            ensure!(!joints.is_empty(),"GLB skin {i} has no joints");
            let mut unique=BTreeSet::new();
            for v in joints{
                let joint=index(v,nodes.len(),&format!("skin {i} joint"))?;
                ensure!(unique.insert(joint),"GLB skin {i} repeats joint {joint}");
                skin_membership[joint].push(i);
            }
            if let Some(v)=s.get("skeleton"){index(v,nodes.len(),&format!("skin {i} skeleton"))?;}
        }
        for (i,n) in nodes.iter().enumerate(){if let Some(s)=n.get("skin"){index(s,skins.len(),&format!("node {i} skin"))?;}}
        // Constructor bypasses ordinary mesh gather, and preflights parent
        // references/depth before the existing recursive world evaluator.
        let asset=GlbAsset::from_node_glb(glb)?;
        Ok(Self{asset,skin_membership})
    }
    fn nodes(&self)->&[Value]{self.asset.glb.json["nodes"].as_array().unwrap()}
    fn clips(&self)->&[Value]{self.asset.glb.json["animations"].as_array().unwrap()}

    // Validate exact dense animation buffer ranges before calling the
    // existing typed accessor reader (which is deliberately not a validator).
    fn floats(&self,id:usize,ty:&str,comps:usize,expect:Option<usize>,budget:&mut usize)->Result<Vec<f64>>{
        let j=&self.asset.glb.json;
        let a=j["accessors"].get(id).with_context(||format!("GLB animation accessor {id} missing"))?;
        ensure!(a.is_object(),"GLB animation accessor {id} must be an object");
        no_extensions(a,"animation accessor")?;
        ensure!(a.get("sparse").is_none() && a.get("normalized").is_none_or(|v|v==false),"unsupported sparse/normalized GLB animation accessor {id}");
        ensure!(a["componentType"]==5126 && a["type"]==ty,"GLB animation accessor {id} must be FLOAT {ty}");
        let count=uint(&a["count"],"animation accessor count")?;
        ensure!(count>0 && expect.is_none_or(|n|count==n),"GLB animation accessor {id} count {count} does not match keyframes/output");
        if expect.is_none(){ensure!(count<=MAX_KEYS,"GLB animation input key count exceeds {MAX_KEYS}");}
        let n=count.checked_mul(comps).context("GLB animation element count overflow")?;
        ensure!(n<=*budget,"GLB animation validation exceeds bounded key/value work; use a smaller source clip");
        let view=index(&a["bufferView"],j["bufferViews"].as_array().unwrap().len(),"animation accessor bufferView")?;
        let v=&j["bufferViews"][view];
        no_extensions(v,"animation buffer view")?;
        ensure!(v["buffer"]==0 && v.get("byteStride").is_none(),"GLB animation view {view} must be contiguous in the embedded buffer (strided unsupported)");
        ensure!(offset(v,"byteOffset")?%4==0 && offset(a,"byteOffset")?%4==0,"GLB animation accessor {id} is unaligned");
        // Ordinary playback bounds accessors by actual BIN bytes, but capture
        // has always required the declared contiguous view and buffer ranges.
        let declared=self.asset.glb.view_bytes(view)?.len();
        let buffer_len=uint(&j["buffers"][0]["byteLength"],"buffer byteLength")?;
        ensure!(offset(v,"byteOffset")?.checked_add(declared).is_some_and(|end|end<=buffer_len),"GLB animation view {view} extends outside the declared buffer");
        let start=offset(a,"byteOffset")?;
        ensure!(n.checked_mul(4).and_then(|len|start.checked_add(len)).is_some_and(|end|end<=declared),"GLB animation accessor {id} extends outside its view");
        *budget-=n;
        let (vals,c)=self.asset.glb.read(id)?;
        ensure!(c==comps && vals.len()==n && vals.iter().all(|x|x.is_finite()),"GLB animation accessor {id} must contain finite values of the declared shape");
        Ok(vals)
    }
    fn morph_count(&self,node:usize)->Result<usize>{
        let j=&self.asset.glb.json;
        let meshes=array(&j["meshes"],"meshes",MAX_ACCESSORS)?;
        let mesh=index(&self.nodes()[node]["mesh"],meshes.len(),"weights target mesh")?;
        let primitives=array(&meshes[mesh]["primitives"],"weights target primitives",MAX_ACCESSORS)?;
        ensure!(!primitives.is_empty(),"GLB weights target mesh has no primitives");
        let mut count=None;
        for p in primitives{
            let targets=array(&p["targets"],"weights target morph slots",MAX_NODES)?;
            ensure!(!targets.is_empty() && targets.iter().all(|v|v.as_object().is_some_and(|o|!o.is_empty())) && count.is_none_or(|n|n==targets.len()),"GLB weights target primitives have invalid or inconsistent morph target slots");
            count=Some(targets.len());
        }
        Ok(count.unwrap())
    }
    fn clip(&self,i:usize,budget:&mut usize)->Result<Clip>{
        let a=self.clips().get(i).context("GLB source animation index out of range")?;
        no_extensions(a,"animation")?;
        let channels=array(&a["channels"],"animation channels",MAX_CHANNELS)?;
        let samplers=array(&a["samplers"],"animation samplers",MAX_CHANNELS)?;
        ensure!(!channels.is_empty() && !samplers.is_empty(),"GLB animation has no channels or samplers");
        let mut keys=vec![];let mut paths=BTreeSet::new();let mut interps=BTreeSet::new();let mut weights=0;
        let before=*budget;
        for (ci,ch) in channels.iter().enumerate(){
            no_extensions(ch,"animation channel")?;let t=&ch["target"];no_extensions(t,"animation target")?;
            let si=index(&ch["sampler"],samplers.len(),&format!("animation channel {ci} sampler"))?;
            let s=&samplers[si];no_extensions(s,"animation sampler")?;
            let node=index(&t["node"],self.nodes().len(),&format!("animation channel {ci} target node"))?;
            let path=t["path"].as_str().context("GLB animation channel target path missing")?;
            ensure!(paths.insert((node,path)),"GLB animation repeats node {node} path {path}");
            let interpolation=if let Some(v)=s.get("interpolation"){v.as_str().context("GLB interpolation must be a string")?}else{"LINEAR"};
            ensure!(matches!(interpolation,"LINEAR"|"STEP"|"CUBICSPLINE"),"unsupported GLB interpolation {interpolation}");
            interps.insert(interpolation.to_owned());
            let factor=if interpolation=="CUBICSPLINE"{3}else{1};
            let (ty,comps,multiply)=match path{
                "translation"|"scale"=>("VEC3",3,1),
                "rotation"=>("VEC4",4,1),
                "weights"=>{weights+=1;("SCALAR",1,self.morph_count(node)?)},
                _=>bail!("unsupported GLB animation target path {path}"),
            };
            ensure!(path=="weights" || self.nodes()[node].get("matrix").is_none(),"GLB animated matrix node {node} is unsupported");
            let times=self.floats(uint(&s["input"],"animation sampler input")?,"SCALAR",1,None,budget)?;
            ensure!(times[0]>=0. && times.windows(2).all(|w|w[0]<w[1]),"GLB animation key times must be nonnegative and strictly increasing");
            ensure!(factor==1 || times.len()>=2,"GLB CUBICSPLINE needs at least two keys");
            let count=times.len().checked_mul(factor).and_then(|n|n.checked_mul(multiply)).context("GLB animation output count overflow")?;
            let vals=self.floats(uint(&s["output"],"animation sampler output")?,ty,comps,Some(count),budget)?;
            if path=="rotation"{
                for k in 0..times.len(){
                    let at=(k*factor+if factor==3{1}else{0})*4;
                    ensure!(unit(&vals[at..at+4]),"GLB rotation key {k} at node {node} is not a unit quaternion");
                }
            }
            keys.extend(times);
        }
        keys.sort_by(f64::total_cmp);keys.dedup_by(|a,b|*a==*b);
        let from=keys[0];let to=*keys.last().unwrap();
        Ok(Clip{keys,from,to,channels:channels.len(),weights,interps,work:before-*budget})
    }
    fn pivot_sampler(&mut self,index:usize){
        // Alias just the selected clip in memory to reuse the evaluator by
        // name, even when the original has a duplicate/absent name. Verified
        // morph channels are omitted: weights do not move node pivots.
        let mut a=self.asset.glb.json["animations"][index].clone();
        a["name"]=json!("__capture_pivots");
        a["channels"].as_array_mut().unwrap().retain(|c|c["target"]["path"]!="weights");
        self.asset.glb.json["animations"]=json!([a]);
        // Existing pose() clones nodes on each evaluation. Drop irrelevant
        // extras/meshes/skin metadata in this private transform-only copy.
        for n in self.asset.glb.json["nodes"].as_array_mut().unwrap(){
            n.as_object_mut().unwrap().retain(|k,_|matches!(k.as_str(),"name"|"children"|"matrix"|"translation"|"rotation"|"scale"));
        }
    }
}
struct Clip{keys:Vec<f64>,from:f64,to:f64,channels:usize,weights:usize,interps:BTreeSet<String>,work:usize}
impl Clip{
    fn report(&self)->Value{json!({"sourceInterval":[self.from,self.to],"sourceSampleSpanSeconds":self.to-self.from,
        "keyUnionCount":self.keys.len(),"channels":self.channels,"pivotTransformChannels":self.channels-self.weights,
        "ignoredWeightChannels":self.weights,"interpolations":self.interps})}
}
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Mapping{node:usize,bone:String,#[serde(default)]offset_m:V3}
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Map{
    source:Source,animation:usize,clip:String,length:f64,rotations:Vec<String>,root_translation:bool,
    landmarks:BTreeMap<String,Mapping>,
    #[serde(default)]source_interval:Option<[f64;2]>,#[serde(default)]source_times:Option<Vec<f64>>,
    #[serde(default="one")]every:usize,#[serde(default)]retime:bool,
    #[serde(default)]iterations:Option<usize>,#[serde(default)]huber_m:Option<f64>,
}
fn one()->usize{1}
fn select(c:&Clip,m:&Map)->Result<(Vec<f64>,Vec<f64>,f64)>{
    let [start,end]=m.source_interval.unwrap_or([c.from,c.to]);
    ensure!(start.is_finite() && end.is_finite() && c.from<=start && start<end && end<=c.to,"GLB sourceInterval must have positive span inside actual clip keys [{},{}]",c.from,c.to);
    let span=end-start;
    ensure!(m.every>0,"GLB every must be positive");
    let mut keys=vec![start];keys.extend(c.keys.iter().copied().filter(|&t|start<t && t<end));keys.push(end);
    let raw_step=keys.windows(2).map(|w|w[1]-w[0]).fold(f64::INFINITY,f64::min);
    let times=if let Some(t)=&m.source_times{
        ensure!(m.every==1 && (2..=128).contains(&t.len()) && t.first()==Some(&start) && t.last()==Some(&end)
            && t.windows(2).all(|w|w[0].is_finite() && w[0]<w[1]),"GLB sourceTimes must be 2..128 increasing finite times including the selected interval start/end, without every stride");
        t.clone()
    }else{
        let mut picked:Vec<_>=keys.iter().step_by(m.every).copied().collect();
        if picked.last()!=Some(&end){picked.push(end);}
        if picked.len()>128 {return Err(gb_core::diagnostic::Diagnostic::error("glb.observationSamples","samples","/every","Selected key union exceeds motion fit sample budget",
            Some(json!(picked.len())),json!({"maximum":128})).into());}
        picked
    };
    let selected_step=times.windows(2).map(|w|w[1]-w[0]).fold(raw_step,f64::min);
    // GLB key times are FLOAT values. Bound the span uncertainty from both
    // endpoints, not a percentage of the possibly very long clip.
    let rounding=f32::EPSILON as f64*(start.abs()+end.abs());
    let duration_tolerance=capture::duration_tolerance("GLB",span,m.length,selected_step,rounding,m.retime)?;
    let mut target=vec![];
    for &t in &times{
        let v=if t==end{m.length}else if m.retime{(t-start)/span*m.length}else{t-start};
        ensure!(target.last().is_none_or(|x|*x<v) && v.is_finite() && v<=m.length,"GLB target observation times must be increasing inside the target interval");
        target.push(v);
    }
    Ok((times,target,duration_tolerance))
}
pub fn inspect(path:&Path)->Result<Value>{
    let src=SourceGlb::read(path).with_context(||path.display().to_string())?;
    let nodes:Vec<_>=src.nodes().iter().enumerate().map(|(i,n)|json!({"id":i,"name":n.get("name"),"parent":src.asset.node_parents()[i],"skinMembership":src.skin_membership[i]})).collect();
    let mut budget=MAX_FLOAT_READ;
    let clips:Vec<_>=src.clips().iter().enumerate().map(|(i,a)|{
        let mut row=match src.clip(i,&mut budget){
            Ok(c)=>{let mut r=c.report();r["supported"]=json!(true);r},
            Err(e)=>json!({"supported":false,"reason":format!("{e:#}")}),
        };
        row["id"]=json!(i);row["name"]=json!(a.get("name"));row
    }).collect();
    Ok(json!({"format":"animatedGLB","sourceFile":path,"source":{"metersPerUnit":1.,"up":"+Y","forward":"+Z","handedness":"right"},
        "nodes":nodes,"clips":clips,"scope":"node pivots only; no mesh, skin deformation or textures evaluated"}))
}
pub fn observations(path:&Path,map:&Path,out:&Path)->Result<Value>{
    let mut src=SourceGlb::read(path).with_context(||path.display().to_string())?;
    let m:Map=capture::read_map("GLB",map)?;
    let s=&m.source;let vector=s.vector_converter("GLB")?;
    ensure!(s.meters_per_unit==1.,"GLB world coordinates are metres; source metersPerUnit must equal 1 (no second model scaling)");
    ensure!(s.frame==Frame::World,"GLB node observations retain world translations; declare frame:world and explicit targetOriginM for alignment");
    capture::validate_controls(&m.clip,m.length,&m.rotations,m.root_translation,m.landmarks.len(),m.iterations,m.huber_m)?;
    for (name,v) in &m.landmarks{
        ensure!(!name.trim().is_empty() && v.node<src.nodes().len() && !v.bone.trim().is_empty(),"invalid GLB mapping for {name}: inspect node ID and declare target bone/offsetM");
        ensure!(crate::landmark_fit::finite(v.offset_m),"GLB landmarks.{name}.offsetM must contain finite components within ±10000 metres (motion fit limit)");
    }
    let mut budget=MAX_FLOAT_READ;let c=src.clip(m.animation,&mut budget)?;
    let (times,target,duration_tolerance)=select(&c,&m)?;
    ensure!((c.work+src.nodes().len()).checked_mul(times.len()).is_some_and(|n|n<=MAX_SAMPLE_WORK),
        "GLB sampled animation work exceeds bound; choose fewer samples or a smaller source clip");
    let source_name=src.clips()[m.animation].get("name").cloned();
    let mapping:Vec<_>=m.landmarks.iter().map(|(name,v)|json!({"landmark":name,"node":v.node,"sourceName":src.nodes()[v.node].get("name"),"bone":v.bone,"offsetM":v.offset_m})).collect();
    let landmarks:BTreeMap<_,_>=m.landmarks.iter().map(|(k,v)|(k,json!({"bone":v.bone,"offsetM":v.offset_m}))).collect();
    src.pivot_sampler(m.animation);
    let mut samples=vec![];
    for (&t,&time) in times.iter().zip(&target){
        let nodes=src.asset.joint_transforms(Some("__capture_pivots"),t).with_context(||format!("sampling GLB source animation {} ({}) at source time {t}",m.animation,source_name.as_ref().and_then(Value::as_str).unwrap_or("<unnamed>")))?;
        ensure!(nodes.iter().all(|n|n.position.iter().chain(n.basis.iter().flatten()).all(|x|x.is_finite())),"GLB world transform overflow at source time {t}");
        let mut points=BTreeMap::new();
        for (name,v) in &m.landmarks{
            let p=add(vector(nodes[v.node].position),s.target_origin_m);
            ensure!(crate::landmark_fit::finite(p),"GLB landmark {name} position at source time {t} after axis/origin conversion must contain finite components within ±10000 metres");
            points.insert(name,json!({"position":p}));
        }
        samples.push(json!({"time":time,"points":points}));
    }
    let mut obs=json!({"units":"meters","frame":"recipeWorld","clip":m.clip,"interval":[0.,m.length],
        "rotations":m.rotations,"rootTranslation":m.root_translation,"landmarks":landmarks,"samples":samples});
    if let Some(n)=m.iterations{obs["iterations"]=json!(n);}
    if let Some(n)=m.huber_m{obs["huberM"]=json!(n);}
    let report=json!({"format":"animatedGLB","sourceAnimation":m.animation,"sourceAnimationName":source_name,"sourceClip":c.report(),
        "selectedSourceInterval":[times[0],times.last()],"sourceTimesSeconds":times,
        "sourceSampleSpanSeconds":times.last().unwrap()-times[0],"targetLengthSeconds":m.length,
        "sampleCount":times.len(),"retimed":m.retime,"durationToleranceSeconds":duration_tolerance,
        "endpointSnapSeconds":(!m.retime).then_some(m.length-(times.last().unwrap()-times[0])),"sourceConvention":s.report(),"mapping":mapping,
        "scope":"world node pivots only; verified morph weight channels ignored; no inferred source root or surface motion"});
    capture::write_observations(path,map,out,obs,report)
}

const MAP_EXTRA_FIELDS: &[capture::FileField] = &[
    ("animation", "Zero-based source animation index."),
    ("sourceInterval", "[start,end] seconds within actual key span; default full selected source clip."),
    ("sourceTimes", "Optional 2–128 increasing finite seconds including interval endpoints; requires every=1; otherwise union of keys sampled."),
];
const SOURCE_ID_FIELD: &[capture::FileField] = &[
    ("node", "Zero-based node ID from inspect; world pivot, not skinned surface."),
];

pub(crate) fn file_help() -> String {
    capture::map_help(
        "Animated glTF 2.0 GLB node pivots only (64 MiB; one embedded BIN, no URI, sparse/normalized animation or compressed assets). LINEAR/STEP/CUBICSPLINE FLOAT transform channels; verified morph weights ignored. Inspect numeric node/clip IDs with motion glb-capture-inspect.",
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
