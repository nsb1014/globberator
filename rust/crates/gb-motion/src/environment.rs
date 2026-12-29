//! Explicit, finite rigid reference geometry. Never a skin or an exported node.
use anyhow::{ensure, Context, Result};
use gb_core::{math::*, Recipe};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Key { pub time:f64, pub position:V3, #[serde(default)] pub rotation:V3 }

impl Key {
    fn orientation(&self)->Quat {
        let [x,y,z]=self.rotation.map(f64::to_radians);
        crate::anim::m3::euler(x,y,z).to_quat()
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag="type", rename_all="lowercase", deny_unknown_fields)]
pub enum Shape { Box { size:V3 }, Cylinder { radius:f64, height:f64 } }

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Object { pub shape:Shape, pub keys:Vec<Key> }

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Probe { pub joint:String, pub object:String, pub face:String, pub point:[f64;2], pub start:f64, pub end:f64 }

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Environment { pub objects:BTreeMap<String,Object>, #[serde(default)] pub probes:Vec<Probe> }

impl Environment {
    pub fn new(name:&str,raw:&Value)->Result<Option<Self>> {
        let Some(v)=raw.get("scene") else {return Ok(None)};
        let at=format!("motion.clips.{name}.scene");
        ensure!(raw.get("copy").is_none() && raw.get("blend").is_none() && raw.get("supportSchedule").is_none(), "{at}: author the scene and holds directly in a timed clip, not a copy, blend or schedule");
        let length=raw["length"].as_f64().filter(|x|x.is_finite()&&*x>0.).with_context(||format!("{at}: declare positive clip length in seconds"))?;
        let s:Self=serde_json::from_value(v.clone()).with_context(||format!("{at}: invalid scene declaration"))?;
        ensure!(!s.objects.is_empty()&&s.objects.len()<=32&&s.probes.len()<=32,"{at}: use 1–32 objects and at most 32 probes");
        let bound=|x:f64| x.is_finite() && x.abs()<=1e4;
        let dimension=|x:f64| bound(x)&&x>=1e-5;
        for (id,o) in &s.objects {
            ensure!(!id.is_empty()&&id.len()<=128,"{at}: invalid object name");
            ensure!(match o.shape {Shape::Box{size}=>size.into_iter().all(dimension),Shape::Cylinder{radius,height}=>dimension(radius)&&dimension(height)},"{at}.{id}: invalid dimensions (metres)");
            ensure!(!o.keys.is_empty()&&o.keys.len()<=128&&o.keys[0].time==0.,"{at}.{id}: give 1–128 keys starting at zero");
            for k in &o.keys { ensure!(k.time.is_finite()&&k.time>=0.&&k.time<=length&&k.position.into_iter().all(bound)&&k.rotation.into_iter().all(bound),"{at}.{id}: invalid time, metre position or rotation degrees [x,y,z]"); }
            ensure!(o.keys.windows(2).all(|w|w[0].time<w[1].time),"{at}.{id}: keys must increase strictly");
            if raw["loop"]==true && o.keys.len()>1 {let a=&o.keys[0];let b=o.keys.last().unwrap(); ensure!(b.time==length&&len(sub(a.position,b.position))<1e-8&&(a.orientation().iter().zip(b.orientation()).map(|(x,y)|x*y).sum::<f64>().abs()-1.).abs()<1e-5,"{at}.{id}: a loop must close its object pose");}
        }
        for (i,p) in s.probes.iter().enumerate() {
            let path=format!("{at}.probes[{i}]");
            let o=s.objects.get(&p.object).with_context(||format!("{path}.object: unknown object {:?}; have {:?}",p.object,s.objects.keys().collect::<Vec<_>>()))?;
            ensure!(!p.joint.is_empty()&&p.start.is_finite()&&p.end.is_finite()&&0.<=p.start&&p.start<=p.end&&p.end<=length,"{path}: invalid probe interval or joint");
            o.shape.surface(&p.face,p.point).map_err(|err|anyhow::anyhow!("{path}.face/point: {err}"))?;
        }
        Ok(Some(s))
    }
    pub fn all(recipe:&Recipe)->Result<BTreeMap<String,Self>> {
        let clips=&recipe.get("motion")["clips"];
        let mut out=BTreeMap::new();
        for (name,raw) in clips.as_object().into_iter().flatten() {
            if let Some(s)=Self::new(name,raw)? {out.insert(name.clone(),s);}
            for op in raw["ops"].as_array().into_iter().flatten() {
                if op["to"].as_str().is_some_and(|s|s.starts_with("scene:")) {anyhow::bail!("motion.clips.{name}: direct scene holds are not supported yet; author the motion directly");}
            }
        }
        for (name,raw) in clips.as_object().into_iter().flatten() {
            let uses=raw["copy"].as_str().is_some_and(|s|out.contains_key(s))||raw["blend"].as_array().is_some_and(|a|a.iter().any(|s|s.as_str().is_some_and(|s|out.contains_key(s))));
            ensure!(!uses,"motion.clips.{name}: cannot copy, mirror, blend or retime a scene clip; author the scene and holds directly");
        }
        Ok(out)
    }
}
impl Object {
    pub fn pose(&self,t:f64)->(Quat,V3) {
        let i=self.keys.partition_point(|k|k.time<=t).saturating_sub(1);
        let a=&self.keys[i]; let Some(b)=self.keys.get(i+1) else{return (a.orientation(),a.position)};
        let u=((t-a.time)/(b.time-a.time)).clamp(0.,1.);
        (quat_slerp(a.orientation(),b.orientation(),u),lerp3(a.position,b.position,u))
    }
}
impl Shape {
    /// Face coordinates in metres (cylinder side: angle in radians, height in metres).
    pub fn surface(&self,face:&str,uv:[f64;2])->Result<(V3,V3,V3)> {
        ensure!(uv.iter().all(|x|x.is_finite()),"face coordinates must be finite");
        let [u,v]=uv;
        match *self {
            Shape::Box{size}=>{
                let (axis,sign)= match face {"+x"=>(0,1.),"-x"=>(0,-1.),"+y"=>(1,1.),"-y"=>(1,-1.),"+z"=>(2,1.),"-z"=>(2,-1.),_=>anyhow::bail!("box face must be +x,-x,+y,-y,+z,-z")};
                let a=(axis+1)%3;let b=(axis+2)%3;
                ensure!(u.abs()<=size[a]*0.5&&v.abs()<=size[b]*0.5,"point outside finite box face");
                let mut p=[0.;3];let mut n=p;let mut tangent=p;
                p[axis]=sign*size[axis]*0.5;p[a]=u;p[b]=v;n[axis]=sign;tangent[a]=1.;
                Ok((p,n,tangent))
            },
            Shape::Cylinder{radius,height}=>{
                if face=="side" {ensure!(u.abs()<=std::f64::consts::TAU&&v.abs()<=height*0.5,"cylinder side: angle ±2π radians, height within caps"); let (s,c)=u.sin_cos();Ok(([radius*c,v,radius*s],[c,0.,s],[-s,0.,c]))}
                else {let sign=match face{"+y"=>1.,"-y"=>-1.,_=>anyhow::bail!("cylinder face must be side,+y,-y")};ensure!(u.hypot(v)<=radius,"point outside finite cylinder cap");Ok(([u,sign*height*0.5,v],[0.,sign,0.],[1.,0.,0.]))}
            }
        }
    }
}
