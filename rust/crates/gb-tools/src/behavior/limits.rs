//! Reimport the actual local TRS channels against the frozen resolved contract.
//! No reconstructed joint planes, full skin poses or recipe rebuilds.
use anyhow::{ensure,Context,Result};
use gb_core::{math::*,Recipe};
use gb_motion::{intent::{self,Excess},Channel,Clip};
use gb_render::scene::GlbAsset;
use gb_rig::{Asset,joint_limits::{JointTable,JointIntent,RotationIntent,Limit,LinearSlide,SurfaceGlide,NativeLoose}};
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use std::collections::{BTreeMap,HashSet};

const KEY:&str="jointMotionContract";
const MAX_VALUES:usize=8_000_000;

#[derive(Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Contract {
    version:u32,
    source_fingerprint:String,
    meters_per_unit:f64,
    rows:Vec<Row>,
}
#[derive(Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Row {
    node:usize,
    name:String,
    parent:Option<usize>,
    bind_translation_m:V3,
    intent:JointIntent,
    #[serde(default,skip_serializing_if="Option::is_none")]
    linear_slide:Option<LinearSlide>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    surface_glide:Option<SurfaceGlide>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    native_loose:Option<NativeLoose>,
}

/// Canonical source of actual frame/range resolution. Exclude clip authoring,
/// expectations, review settings and detail-pass materials entirely. Geometry,
/// skin/pivots and mount declarations can affect actual signed bind references.
fn fingerprint(recipe:&Recipe)->Result<String>{
    let recipe=recipe.expanded()?;
    let mut v=serde_json::Map::new();
    for k in ["body","spine","skeleton","rig","limbs","parts","cages","sculpt","clay","skin","scale","loose"] {
        if let Some(x)=recipe.0.get(k){v.insert(k.into(),x.clone());}
    }
    if let Some(r)=v.get_mut("rig").and_then(Value::as_object_mut){r.shift_remove("exportMetadata");}
    for l in v.get_mut("limbs").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(l)=l.as_object_mut(){for k in ["motion","motionCap","dynamics","stance"]{l.shift_remove(k);}}
    }
    fn sorted(v:&mut Value){match v{
        Value::Object(o)=>{o.sort_keys();for x in o.values_mut(){sorted(x);}},
        Value::Array(a)=>for x in a{sorted(x);},
        _=>{}
    }}
    let mut normalized=crate::jsfmt::normalize(Value::Object(v));
    sorted(&mut normalized);
    Ok(format!("{:x}",Sha256::digest(serde_json::to_vec(&normalized)?)))
}
pub(crate) fn export_contract(asset:&Asset,table:&JointTable,recipe:&Recipe,s:f64)->Result<Value>{
    ensure!(asset.bones.len()==table.rows.len(),"actual contract and skeleton disagree");
    let rows=asset.bones.iter().zip(&table.rows).enumerate().map(|(node,(b,r))|Row{
        node,name:b.name.clone(),parent:b.parent,
        bind_translation_m:b.parent.map_or(scale(b.rest,s),|p|sub(scale(b.rest,s),scale(asset.bones[p].rest,s))),
        intent:r.intent.clone(),linear_slide:r.linear_slide.clone(),surface_glide:r.surface_glide.clone(),native_loose:r.native_loose.clone(),
    }).collect();
    Ok(serde_json::to_value(Contract{version:1,source_fingerprint:fingerprint(recipe)?,meters_per_unit:s,rows})?)
}

/// Exact emitted channel clock/value provenance for authored/generated scene
/// journey and surface carriers. This is not a cryptographic trust assertion:
/// it prevents confusing mismatched animation bytes with the frozen provenance.
fn digest(times:impl IntoIterator<Item=f32>,values:impl IntoIterator<Item=f32>,n:usize,comps:usize)->String{
    let mut h=Sha256::new();
    h.update((n as u64).to_le_bytes());h.update((comps as u64).to_le_bytes());
    for t in times{h.update(t.to_le_bytes());}
    for v in values{h.update(v.to_le_bytes());}
    format!("{:x}",h.finalize())
}
fn digests(clip:&Clip,node:usize)->BTreeMap<String,String>{
    clip.tracks.iter().filter(|t|t.bone==node).filter_map(|t|{
        let n=clip.times.len();
        match &t.channel{
            Channel::Rotation(q)=>Some(("rotation".into(),digest(clip.times.iter().copied(),q.iter().flatten().copied(),n,4))),
            Channel::Translation(p)=>Some(("translation".into(),digest(clip.times.iter().copied(),p.iter().flatten().copied(),n,3))),
            Channel::Scale(_)=>None,
        }
    }).collect()
}
pub(crate) fn clip_provenance(asset:&Asset,clip:&Clip,authored:bool)->Value{
    let mut v=json!({});
    if authored{
        v["rootJourney"]=json!({"source":"authored","node":0,"channels":digests(clip,0)});
    }
    if !clip.glides.is_empty(){
        v["surfaceGlides"]=json!(asset.layout.glides.iter().zip(&clip.glides).map(|(g,keys)|{
            let node=asset.bone_index[&g.carrier];
            json!({"node":node,"name":g.name,"channels":digests(clip,node),
                "keys":clip.times.iter().zip(keys).map(|(&t,k)|[t,k.at[0],k.at[1]]).collect::<Vec<_>>()})
        }).collect::<Vec<_>>());
    }
    if let Some(loose)=clip.report.get("loose").and_then(Value::as_object){
        v["nativeLoose"]=json!(asset.layout.loose.iter().filter(|a|loose.contains_key(&a.name)).map(|a|
            json!({"node":asset.bone_index[&a.bone],"name":a.name,"simulated":loose[&a.name]["status"]!="unsimulatedInsufficientKeys"})).collect::<Vec<_>>());
    }
    v
}
fn valid_box<const N:usize>(r:[[f64;2];N])->bool{
    r.iter().all(|a|a[0].is_finite()&&a[1].is_finite()&&a[0]<=a[1])
}
fn unit(v:V3)->bool{v.iter().all(|x|x.is_finite())&&(len(v)-1.).abs()<1e-6}
fn frame(a:[V3;3])->bool{
    a.iter().copied().all(unit)&&dot(a[0],a[1]).abs()<1e-6&&dot(a[0],a[2]).abs()<1e-6&&dot(a[1],a[2]).abs()<1e-6
}
fn valid_row(r:&Row)->bool{
    let i=&r.intent;
    let angular=|a:f64|a.is_finite()&&a.abs()<=std::f64::consts::PI+1e-8;
    let rotation=match &i.rotation{
        RotationIntent::Undeclared=>true,
        RotationIntent::Unresolved{source,reason}=>!source.is_empty()&&!reason.is_empty(),
        RotationIntent::Declared{source,limit,reference_frame}=>{
            !source.is_empty()&&match limit{
                Limit::Zero=>false,
                Limit::Fixed=>reference_frame.is_none(),
                Limit::Free=>reference_frame.is_some_and(frame),
                Limit::Hinge{axis,min,max,reference}=>unit(*axis)&&angular(*min)&&angular(*max)&&min<=max&&reference.is_finite(),
                Limit::Swing{axis,cone,twist}=>unit(*axis)&&angular(*cone)&&*cone>=0.&&twist.iter().copied().all(angular)&&twist[0]<=twist[1]
                    &&reference_frame.is_some_and(|f|frame(f)&&len(sub(f[2],*axis))<1e-6),
            }
        }
    };
    rotation&&frame(i.translation.frame_rest_world)&&valid_box(i.translation.range)&&valid_box(i.scale.range)
        &&i.scale.range.iter().all(|r|r[0]>0.)
        &&(i.translation.source.is_some()||i.translation.range==[[0.;2];3])
        &&(i.scale.source.is_some()||i.scale.range==[[1.;2];3])
        &&r.linear_slide.as_ref().is_none_or(|s|i.translation.source.is_none()&&r.surface_glide.is_none()&&r.parent.is_some()
            &&frame(s.frame)&&unit(s.axis_rest_world)&&valid_box([s.range])&&!s.source.is_empty())
        &&r.surface_glide.as_ref().is_none_or(|g|i.translation.source.is_none()&&matches!(i.rotation,RotationIntent::Undeclared)&&r.linear_slide.is_none()&&r.parent.is_some()
            &&g.carrier==r.name&&valid_box(g.range)&&!g.name.is_empty()&&!g.host.is_empty())
        &&r.native_loose.as_ref().is_none_or(|l|i.translation.source.is_none()&&matches!(i.rotation,RotationIntent::Undeclared)
            &&i.scale.source.is_none()&&r.linear_slide.is_none()&&r.surface_glide.is_none()&&r.parent.is_some()
            &&l.carrier==r.name&&l.max_skin.is_finite()&&l.max_skin>0.&&l.share==gb_rig::loose::SHARE
            &&!l.name.is_empty()&&!l.source.is_empty()&&!l.host.is_empty())
}
fn bind<const N:usize>(node:&Value,name:&str,default:[f64;N])->Result<[f64;N]>
where [f64;N]:serde::de::DeserializeOwned{
    let out=if let Some(v)=node.get(name){serde_json::from_value(v.clone()).with_context(||format!("invalid bind {name}"))?}else{default};
    ensure!(out.iter().all(|v|v.is_finite()),"nonfinite bind {name}");
    Ok(out)
}
fn read_contract(glb:&GlbAsset,value:Value)->Result<Contract>{
    let c:Contract=serde_json::from_value(value).context("malformed exported joint contract")?;
    ensure!(c.version==1&&c.meters_per_unit.is_finite()&&c.meters_per_unit>0.,"unsupported joint contract version/scale");
    ensure!(c.source_fingerprint.len()==64&&c.source_fingerprint.bytes().all(|b|b.is_ascii_hexdigit()),"invalid joint contract source fingerprint");
    let nodes=gb_core::json::arr(&glb.glb.json,"nodes");
    ensure!(!c.rows.is_empty()&&c.rows.len()<=nodes.len()&&c.rows.len()<=4096,"invalid joint contract row count");
    let mut names=HashSet::new();
    let mut ids=HashSet::new();
    let mut counts=BTreeMap::new();
    for n in nodes.iter().filter(|n|n.get("mesh").is_none()) {if let Some(n)=n["name"].as_str(){*counts.entry(n).or_insert(0usize)+=1;}}
    // Ordinary load checks unique parents and acyclicity before sampling.
    let parents=glb.node_parents();
    for r in &c.rows{
        let n=nodes.get(r.node).context("contract node index outside GLB")?;
        ensure!(ids.insert(r.node)&&names.insert(r.name.as_str())&&!r.name.is_empty()&&n["name"]==r.name&&parents[r.node]==r.parent&&n.get("mesh").is_none(),"joint contract identity/parent mismatch at {}",r.name);
        ensure!(counts.get(r.name.as_str())==Some(&1),"ambiguous joint name {}",r.name);
        ensure!(n.get("matrix").is_none()&&bind(n,"rotation",QID)?==QID&&bind(n,"scale",[1.;3])?==[1.;3],"unsupported non-translation bind on {}",r.name);
        let p=bind(n,"translation",[0.;3])?;
        ensure!(len(sub(p,r.bind_translation_m))<=1e-9*c.meters_per_unit.max(1e-6),"actual bind translation mismatch on {}",r.name);
        ensure!(valid_row(r),"malformed joint ranges/frame on {}",r.name);
    }
    ensure!(c.rows.iter().all(|r|r.parent.is_none_or(|p|ids.contains(&p))),"joint contract is missing a parent row");
    for r in &c.rows{
        if let Some(l)=&r.native_loose{
            ensure!(r.parent.is_some_and(|p|nodes[p]["name"]==l.host)
                &&!c.rows.iter().any(|other|other.parent==Some(r.node)),"native loose host/leaf identity mismatch on {}",r.name);
        }
    }
    ensure!(c.rows.iter().filter(|r|r.parent.is_none()).count()==1,"joint contract must have one root");
    for r in &c.rows{
        let mut p=Some(r.node);for _ in 0..256{p=p.and_then(|i|parents[i]);if p.is_none(){break;}}
        ensure!(p.is_none(),"cyclic or overdeep joint contract hierarchy");
    }
    // All skin joints are covered except explicitly exported socket markers.
    let meta=&glb.glb.json["scenes"][0]["extras"]["globberator"];
    let sockets:HashSet<_>=gb_core::json::arr(meta,"sockets").iter().filter_map(|s|s["name"].as_str()).collect();
    let mut skin_ids=HashSet::new();
    for skin in gb_core::json::arr(&glb.glb.json,"skins"){
        for joint in gb_core::json::arr(skin,"joints"){
            let i=joint.as_u64().and_then(|i|usize::try_from(i).ok()).filter(|&i|i<nodes.len()).context("invalid skin joint index")?;
            skin_ids.insert(i);
            ensure!(ids.contains(&i)||nodes[i]["name"].as_str().is_some_and(|n|sockets.contains(n)),"missing contract row for skin joint {}",nodes[i]["name"]);
        }
    }
    ensure!(ids.is_subset(&skin_ids),"joint contract rows are not actual skin joints");
    Ok(c)
}

/// The exact unit conversion of a matching exported bind. The rounded
/// presentation value in scene extras is not sufficient for hinge references.
pub(crate) fn audit_bind(glb:&GlbAsset, recipe:&Recipe)->Option<(f64, BTreeMap<String,V3>)>{
    let meta=&glb.glb.json["scenes"][0]["extras"]["globberator"];
    let c=read_contract(glb,meta.get(KEY)?.clone()).ok()?;
    if fingerprint(recipe).ok()?!=c.source_fingerprint{return None;}
    let positions=glb.joint_positions(None,0.).ok()?;
    let bind=c.rows.into_iter().map(|r|(r.name,positions[r.node].1)).collect();
    Some((c.meters_per_unit,bind))
}

struct Samples{times:Vec<f64>,values:Vec<f64>,comps:usize,step:bool}
impl Samples{
    fn hash(&self)->String{digest(self.times.iter().map(|x|*x as f32),self.values.iter().map(|x|*x as f32),self.times.len(),self.comps)}
    fn value(&self,k:usize)->&[f64]{&self.values[k*self.comps..(k+1)*self.comps]}
    fn at(&self,t:f64,rotation:bool)->Vec<f64>{
        let hi=self.times.partition_point(|x|*x<=t);
        if hi==0{return self.value(0).to_vec();}
        let a=self.value(hi-1);
        if hi==self.times.len()||self.step{return a.to_vec();}
        let b=self.value(hi);
        let u=(t-self.times[hi-1])/(self.times[hi]-self.times[hi-1]);
        if rotation{return quat_slerp(a.try_into().unwrap(),b.try_into().unwrap(),u).to_vec();}
        a.iter().zip(b).map(|(a,b)|a+(b-a)*u).collect()
    }
}
fn read_accessor(glb:&GlbAsset,i:usize,comps:usize,budget:&mut usize)->Result<Vec<f64>>{
    let a=glb.glb.json["accessors"].get(i).context("missing animation accessor")?;
    let count=a["count"].as_u64().and_then(|n|usize::try_from(n).ok()).filter(|&n|n>0).context("invalid animation accessor count")?;
    let total=count.checked_mul(comps).context("animation size overflow")?;
    ensure!(total<=*budget,"joint contract sampling exceeds bounded accessor work");
    *budget-=total;
    ensure!(a["componentType"]==5126&&a["type"]==match comps{1=>"SCALAR",3=>"VEC3",4=>"VEC4",_=>""}
        &&a["normalized"]!=true&&a.get("sparse").is_none(),"unsupported joint sampler accessor");
    let vi=a["bufferView"].as_u64().and_then(|n|usize::try_from(n).ok()).context("missing joint sampler view")?;
    let v=glb.glb.json["bufferViews"].get(vi).context("missing joint sampler view")?;
    // Native contract sampling accepts only float-aligned strides. The shared
    // reader owns all byte range, element-size and embedded buffer checks.
    ensure!(v.get("byteStride").is_none_or(|x|x.as_u64().is_some_and(|s|s%4==0)),"joint sampler stride is not float-aligned");
    let (out,n)=glb.glb.read(i)?;
    ensure!(n==comps&&out.len()==total&&out.iter().all(|v|v.is_finite()),"nonfinite/malformed joint sampler");
    Ok(out)
}
fn channel(glb:&GlbAsset,anim:&Value,ch:&Value,path:&str,budget:&mut usize)->Result<Samples>{
    let idx=|v:&Value,k:&str|v[k].as_u64().and_then(|n|usize::try_from(n).ok()).with_context(||format!("missing sampler {k}"));
    let s=anim["samplers"].get(idx(ch,"sampler")?).context("unknown joint sampler")?;
    let mode=s["interpolation"].as_str().unwrap_or("LINEAR");
    ensure!(matches!(mode,"LINEAR"|"STEP"),"unsupported joint contract sampler {mode}; native exports use LINEAR");
    let comps=if path=="rotation"{4}else{3};
    let times=read_accessor(glb,idx(s,"input")?,1,budget)?;
    let values=read_accessor(glb,idx(s,"output")?,comps,budget)?;
    ensure!(times.windows(2).all(|w|w[0]<w[1])&&times[0]>=0.&&values.len()==times.len()*comps,"invalid actual joint sampler clock/output");
    if path=="rotation"{ensure!(values.chunks_exact(4).all(|q|(q.iter().map(|x|x*x).sum::<f64>()-1.).abs()<1e-3),"non-unit joint quaternion");}
    Ok(Samples{times,values,comps,step:mode=="STEP"})
}

fn diagnostic(clip:&str,row:&Row,path:&str,t:f64,value:Value,ex:Excess)->Value{
    let i=&row.intent;
    let (source,status,limits,units)=match path{
        "rotation"=>{
            let (source,status)=match &i.rotation{
                RotationIntent::Undeclared=>(None,"undeclared"),
                RotationIntent::Unresolved{source,..}=>(Some(source.as_str()),"unresolved"),
                RotationIntent::Declared{source,limit,..}=>(Some(source.as_str()),if matches!(limit,Limit::Fixed){"fixed"}else{"declared"}),
            };
            (source,status,json!(i.effective_rotation()),"deg")
        }
        "translation"=>{
            if let Some(l)=&row.native_loose{(Some(l.source.as_str()),"nativeLoose",json!(l),"skin-equivalent recipe units")}
            else if let Some(s)=&row.linear_slide{(Some(s.source.as_str()),"nativeSlide",json!(s),"recipe units")}
            else{(i.translation.source.as_deref(),if i.translation.source.is_some(){"declared"}else{"undeclared"},json!(i.translation),"recipe units")}
        }
        _=>(i.scale.source.as_deref(),if i.scale.source.is_some(){"declared"}else{"undeclared"},json!(i.scale),"factor"),
    };
    let mut v=json!({"clip":clip,"bone":row.name,"node":row.node,"channel":path,"status":status,
        "path":source.map(str::to_owned).unwrap_or_else(||format!("/rig/constraints/{}",gb_core::diagnostic::pointer(&row.name))),
        "limits":limits,"time":t,"value":value,
        "valueUnits":if path=="rotation"{"unit quaternion xyzw"}else{units},
        "limitUnits":if path=="rotation"{"radians"}else{units},"excessUnits":units,
        "maxExcess":ex.amount,"tolerance":ex.tolerance,"blocking":!ex.passes()});
    if !ex.passes(){
        v["class"]=json!("structural");v["code"]=json!("motion.jointLimit");v["severity"]=json!("error");
        if path=="translation" && status=="undeclared" {
            v["path"]=json!(format!("/rig/constraints/{}/translation",gb_core::diagnostic::pointer(&row.name)));
            v["reason"]=json!("the actual local translation exceeds the default zero range; a nonzero translation range is declared under rig.constraints.BONE.translation (or the resolved template/group)");
        } else {v["reason"]=json!("the actual local channel exceeds its effective joint range");}
    }
    v
}
fn malformed(clip:&str,e:impl std::fmt::Display)->Value{
    json!({"clip":clip,"status":"malformed","code":"motion.jointContract","blocking":true,"class":"structural","severity":"error","reason":e.to_string()})
}

fn measure_clip(glb:&GlbAsset,c:&Contract,anim:&Value)->Result<Value>{
    let clip=anim["name"].as_str().context("missing clip name")?;
    let mut channels=BTreeMap::new();
    let rows:BTreeMap<_,_>=c.rows.iter().map(|r|(r.node,r)).collect();
    let mut budget=MAX_VALUES;
    for ch in gb_core::json::arr(anim,"channels"){
        let path=ch["target"]["path"].as_str().context("missing actual joint path")?;
        if path=="weights"{continue;}
        ensure!(matches!(path,"rotation"|"translation"|"scale"),"unknown actual joint channel {path}");
        let node=ch["target"]["node"].as_u64().and_then(|n|usize::try_from(n).ok()).context("missing joint target node")?;
        ensure!(rows.contains_key(&node),"actual animated node {node} has no frozen joint contract row (sockets are not independent controls)");
        ensure!(channels.insert((node,path),channel(glb,anim,ch,path,&mut budget)?).is_none(),"duplicate actual {path} channel on node {node}");
    }
    let meta=&anim["extras"]["globberator"];
    let prov=&meta["jointMotionProvenance"];
    ensure!(prov.is_null()||prov.is_object(),"malformed joint trajectory provenance");
    ensure!(prov.get("surfaceGlides").is_none_or(Value::is_array),"malformed native surface provenance");
    if meta["rootMotion"]==true{
        ensure!(prov.get("rootJourney").is_some(),"scene journey is declared but has no actual channel provenance");
    }
    let mut exemptions=HashSet::new();
    let check_hashes=|node:usize,v:&Value,allowed:&[&str],required:bool,exemptions:&mut HashSet<(usize,String)>|->Result<()>{
        let hashes=v.as_object().context("missing channel provenance")?;
        for &path in allowed{
            match (channels.get(&(node,path)),hashes.get(path)){
                (Some(s),Some(h))=>{ensure!(!s.step&&h==&s.hash(),"actual {path} channel on node {node} differs from frozen trajectory provenance");exemptions.insert((node,path.into()));}
                (None,None) if !required=>{},
                _=>anyhow::bail!("missing/mismatched {path} trajectory provenance on node {node}"),
            }
        }
        ensure!(hashes.keys().all(|k|allowed.contains(&k.as_str())),"unsupported trajectory provenance channel");
        Ok(())
    };
    if let Some(journey)=prov.get("rootJourney"){
        let root=c.rows.iter().find(|r|r.parent.is_none()).unwrap();
        ensure!(journey["node"]==root.node&&root.name=="root"&&meta["rootMotion"]==true,"invalid scene journey provenance");
        let paths=match journey["source"].as_str(){
            Some("authored") if meta["authoredRootMotion"]==true=>&["translation","rotation"][..],
            Some("generated") if meta["authoredRootMotion"]!=true=>&["translation"][..],
            _=>anyhow::bail!("invalid root journey source"),
        };
        check_hashes(root.node,&journey["channels"],paths,true,&mut exemptions)?;
    }
    let mut surface=HashSet::new();
    for g in gb_core::json::arr(prov,"surfaceGlides"){
        let node=g["node"].as_u64().and_then(|n|usize::try_from(n).ok()).context("invalid surface carrier index")?;
        let row=rows.get(&node).context("unknown surface carrier")?;
        let way=row.surface_glide.as_ref().context("no declared native surface carrier")?;
        ensure!(g["name"]==way.name&&surface.insert(node),"duplicate/mismatched native surface carrier");
        let keys:Vec<[f32;3]>=serde_json::from_value(g["keys"].clone()).context("missing native glide UV keys")?;
        ensure!(!keys.is_empty()&&keys.len()<=MAX_VALUES/3&&keys.windows(2).all(|w|w[0][0]<w[1][0])
            &&keys.iter().all(|k|k[0].is_finite()&&k[0]>=0.&&(0..2).all(|i|k[i+1].is_finite()&&k[i+1] as f64>=way.range[i][0]-1e-6&&k[i+1] as f64<=way.range[i][1]+1e-6)),"native glide UV clock/range invalid for {}",way.name);
        for path in ["rotation","translation"]{
            if let Some(s)=channels.get(&(node,path)){
                ensure!(s.times.len()==keys.len()&&s.times.iter().zip(&keys).all(|(&t,k)|t==k[0] as f64),"native glide UV clock differs from actual sampler");
            }
        }
        check_hashes(node,&g["channels"],&["rotation","translation"],false,&mut exemptions)?;
    }
    ensure!(prov.get("nativeLoose").is_none_or(Value::is_array),"malformed native loose provenance");
    let mut loose_nodes=HashSet::new();
    let mut unsimulated=HashSet::new();
    for l in gb_core::json::arr(prov,"nativeLoose"){
        let node=l["node"].as_u64().and_then(|v|usize::try_from(v).ok()).context("invalid native loose carrier index")?;
        let row=rows.get(&node).context("unknown native loose carrier")?;
        let spec=row.native_loose.as_ref().context("no declared native loose carrier")?;
        let p=row.parent.and_then(|p|rows.get(&p)).context("missing native loose host")?;
        ensure!(l["name"]==spec.name&&l["simulated"].is_boolean()&&p.name==spec.host&&loose_nodes.insert(node),"duplicate/mismatched native loose carrier");
        if l["simulated"]==false {unsimulated.insert(node);}
    }
    let duration=channels.values().map(|s|*s.times.last().unwrap()).fold(0.,f64::max);
    let mut out=vec![];
    let mut loose_work=MAX_VALUES;
    for r in &c.rows{
        for path in ["rotation","translation","scale"]{
            if exemptions.contains(&(r.node,path.to_owned())){
                out.push(json!({"clip":clip,"bone":r.name,"node":r.node,"channel":path,
                    "status":if surface.contains(&r.node){"unmeasuredNativeSurface"}else{"sceneJourney"},
                    "blocking":false,"measured":!surface.contains(&r.node),
                    "reason":if surface.contains(&r.node){"native UV range and actual carrier-channel provenance checked; surface reconstruction unmeasured"}else{"actual scene journey channel matches frozen export provenance"}}));
                continue;
            }
            // Native loose translation is bounded in the actual composed
            // parent linear frame, not exempted by its declaration. Use
            // union of relevant sampler clocks (and adjacent midpoints).
            if path=="translation" && r.native_loose.is_some(){
                let spec=r.native_loose.as_ref().unwrap();
                let tr=channels.get(&(r.node,path));
                ensure!(tr.is_none()||loose_nodes.contains(&r.node),"native loose translation without actual per-clip provenance");
                let mut chain=vec![];
                let mut p=r.parent;
                while let Some(i)=p {
                    let row=rows.get(&i).context("missing native loose ancestor")?;
                    chain.push(i);p=row.parent;
                    ensure!(chain.len()<=c.rows.len(),"native loose parent cycle");
                }
                let mut times=vec![0.,duration];
                if let Some(tr)=tr{times.extend(&tr.times);times.extend(tr.times.windows(2).map(|w|(w[0]+w[1])*0.5));}
                let scaled=chain.iter().any(|i|channels.contains_key(&(*i,"scale")));
                if scaled{
                    for i in &chain{for name in ["rotation","scale"]{if let Some(ch)=channels.get(&(*i,name)){times.extend(&ch.times);times.extend(ch.times.windows(2).map(|w|(w[0]+w[1])*0.5));}}}
                }
                times.sort_by(f64::total_cmp);times.dedup();
                let count=times.len().saturating_mul(2).saturating_mul(if scaled{chain.len().max(1)}else{1});
                ensure!(count<=loose_work,"native loose measurement exceeds bounded work");loose_work-=count;
                let mut best=None;
                for t in times.iter().copied().chain(times.windows(2).map(|w|(w[0]+w[1])*0.5)){
                    let p:V3=tr.map(|s|s.at(t,false).try_into().unwrap()).unwrap_or(r.bind_translation_m);
                    let d=scale(sub(p,r.bind_translation_m),1./c.meters_per_unit);
                    let mut world=d;
                    if scaled{for i in &chain{
                        let q:Quat=channels.get(&(*i,"rotation")).map(|s|s.at(t,true).try_into().unwrap()).unwrap_or(QID);
                        let sc:V3=channels.get(&(*i,"scale")).map(|s|s.at(t,false).try_into().unwrap()).unwrap_or([1.;3]);
                        world=quat_rotate(q,[0,1,2].map(|j|world[j]*sc[j]));
                    }}
                    let distance=spec.share*len(world);
                    let excess=intent::loose_excess(spec,world).context("invalid native loose displacement")?;
                    if best.as_ref().is_none_or(|(_,v,_):&(f64,f64,Excess)|distance>*v){best=Some((t,distance,excess));}
                }
                let (t,v,e)=best.context("no native loose samples")?;
                let mut report=diagnostic(clip,r,path,t,json!(v),e);
                if unsimulated.contains(&r.node){
                    ensure!(v<=1e-6,"unsimulated short native loose carrier {} contains nonzero displacement",r.name);
                    report["status"]=json!("nativeLooseUnsimulated");report["reason"]=json!("fewer than four baked keys; no spring simulation");
                }
                out.push(report);
                continue;
            }
            let evaluate=|v:&[f64]|->Result<(Value,Excess)>{
                match path{
                    "rotation"=>{let q:[f64;4]=v.try_into()?;Ok((json!(q),intent::rotation_excess(&r.intent,q).context("invalid local rotation")?))}
                    "translation"=>{let p:V3=v.try_into()?;let d=scale(sub(p,r.bind_translation_m),1./c.meters_per_unit);Ok((json!(d),intent::translation_excess(&r.intent,r.linear_slide.as_ref(),d).context("invalid local translation")?))}
                    _=>{let s:V3=v.try_into()?;Ok((json!(s),intent::scale_excess(&r.intent,s).context("invalid local scale")?))}
                }
            };
            let mut best:Option<(f64,Value,Excess)>=None;
            let mut visit=|t,v:&[f64]|->Result<()>{
                let (value,ex)=evaluate(v)?;
                if best.as_ref().is_none_or(|b|ex.amount>b.2.amount){best=Some((t,value,ex));}
                Ok(())
            };
            if let Some(s)=channels.get(&(r.node,path)){
                visit(0.,s.value(0))?;
                for k in 0..s.times.len(){
                    visit(s.times[k],s.value(k))?;
                    if k+1<s.times.len(){
                        let a=s.value(k);let b=s.value(k+1);
                        let t=(s.times[k]+s.times[k+1])*0.5;
                        if s.step{visit(t,a)?;}
                        else if path=="rotation"{visit(t,&quat_slerp(a.try_into()?,b.try_into()?,0.5))?;}
                        else{let mid:[f64;3]=std::array::from_fn(|i|(a[i]+b[i])*0.5);visit(t,&mid)?;}
                    }
                }
                visit(duration.max(*s.times.last().unwrap()),s.value(s.times.len()-1))?;
            }else{
                match path{"rotation"=>visit(0.,&QID)?,"translation"=>visit(0.,&r.bind_translation_m)?,_=>visit(0.,&[1.;3])?,}
            }
            let (t,v,e)=best.context("no joint samples")?;
            out.push(diagnostic(clip,r,path,t,v,e));
        }
    }
    Ok(json!({"status":if surface.is_empty(){"measured"}else{"partial"},"rows":out}))
}

/// Independent exported measurements for recipe and standalone checks. One
/// pass; no foreign GLB is claimed compliant without an actual contract.
pub(crate) fn measure(glb:&GlbAsset,recipe:Option<&Recipe>,only:Option<&[String]>)->Value{
    let meta=&glb.glb.json["scenes"][0]["extras"]["globberator"];
    let anims=gb_core::json::arr(&glb.glb.json,"animations");
    let selected=|a:&&Value|only.is_none_or(|names|a["name"].as_str().is_some_and(|n|names.iter().any(|s|s==n)));
    let mut clips=serde_json::Map::new();
    let Some(raw)=meta.get(KEY) else{
        for a in anims.iter().filter(selected){if let Some(name)=a["name"].as_str(){clips.insert(name.into(),json!({"status":"unmeasured","rows":[]}));}}
        return json!({"status":"unmeasured","reason":"export has no frozen joint motion contract","sourceMatch":null,"blocking":false,"clips":clips});
    };
    let c=match read_contract(glb,raw.clone()){
        Ok(c)=>c,
        Err(e)=>return json!({"status":"malformed","blocking":true,"reason":format!("{e:#}"),"sourceMatch":null,"clips":clips}),
    };
    let source_match=recipe.map(|r|fingerprint(r).is_ok_and(|h|h==c.source_fingerprint));
    let mut blocking=source_match==Some(false);
    let mut malformed_clips=vec![];
    let mut surface_clips=vec![];
    for a in anims.iter().filter(selected){
        let Some(name)=a["name"].as_str()else{blocking=true;continue;};
        let result=measure_clip(glb,&c,a).unwrap_or_else(|e|json!({"status":"malformed","rows":[malformed(name,format!("{e:#}"))]}));
        blocking|=gb_core::json::arr(&result,"rows").iter().any(|r|r["blocking"]==true);
        if result["status"]=="malformed"{malformed_clips.push(name);}
        if result["status"]=="partial"{surface_clips.push(name);}
        if clips.insert(name.into(),result).is_some(){blocking=true;}
    }
    json!({"status":if !malformed_clips.is_empty()||!surface_clips.is_empty(){"partial"}else{"measured"},
        "malformedClips":malformed_clips,"unmeasuredSurfaceClips":surface_clips,
        "reason":(!malformed_clips.is_empty()||!surface_clips.is_empty()).then_some("see affected clip rows for invalid channels or native surface coverage"),
        "sourceMatch":source_match,
        "sourceMismatchReason":(source_match==Some(false)).then_some("supplied recipe rig/geometry declaration source differs from the frozen export contract; measured actual export only"),
        "blocking":blocking,"clips":clips,"sampling":"actual local channel keys, adjacent interpolation midpoints and held endpoints; no mesh/rebuild"})
}
