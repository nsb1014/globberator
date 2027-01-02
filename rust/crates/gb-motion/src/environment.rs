//! Explicit, finite rigid reference geometry. Never a skin or an exported node.
use anyhow::{ensure, Context, Result};
use gb_core::{math::*, Recipe};
use serde::{Deserialize, Serialize};
use serde_json::{json,Value};
use std::collections::BTreeMap;
use gb_core::field_fact::{FieldFact, FieldGroup};

// These facts describe the strict serde structs below. The coverage test
// compares them to the serialized types, so adding a field needs a fact.
const SCENE: &[FieldFact] = &[
    FieldFact::new("objects", "Required map of 1..32 finite reference objects; nonempty names up to 128 bytes. Direct timed clip with explicit positive length only; cannot copy, mirror, blend or retime a scene clip. Not exported nodes."),
    FieldFact::new("probes", "Optional array of at most 32 measurement probes; defaults empty."),
];
const OBJECT: &[FieldFact] = &[
    FieldFact::with_example("shape", "Required tagged box (centered) or cylinder (capped on local Y); dimensions in metres, 0.00001..10000.", r#"{"type":"box","size":[1,0.1,1]}"#),
    FieldFact::with_example("keys", "Required 1..128 object poses in strictly increasing seconds from 0 to clip length; for a multi-key loop, last at length and same pose as first. Linear position, shortest quaternion rotation; final pose holds after last key.", r#"[{"time":0,"position":[0,0,0]}]"#),
];
const SHAPE: &[FieldFact] = &[
    FieldFact::new("type", "Required box or cylinder."),
    FieldFact::new("size", "Required for box only: full [x,y,z] size in metres; each 0.00001..10000."),
    FieldFact::new("radius", "Required for cylinder only: radius metres 0.00001..10000."),
    FieldFact::new("height", "Required for cylinder only: full height metres 0.00001..10000."),
];
const KEYS: &[FieldFact] = &[
    FieldFact::new("time", "Required seconds 0..clip length; first key at 0, strictly increasing."),
    FieldFact::new("position", "Required [x,y,z] world metres after grounding, +Y up and +Z forward; finite components with absolute value <=10000."),
    FieldFact::new("rotation", "Optional Euler [x,y,z] degrees, applied Z then X then Y; default [0,0,0], finite components with absolute value <=10000."),
];
const FACE: FieldFact = FieldFact::new("face", "Required box +x,-x,+y,-y,+z,-z or cylinder side,+y,-y.");
const POINT: FieldFact = FieldFact::new("point", "Required fixed local point [u,v]: box ±x uses [y,z], ±y [z,x], ±z [x,y], in metres within half-size. Cylinder cap [x,z] within radius; side [angle radians,height metres] with |angle|<=2π and |height|<=half-height. Follows the object pose.");
const ANCHOR: &[FieldFact] = &[FACE, POINT];
const PROBE: &[FieldFact] = &[
    FieldFact::new("joint", "Required nonempty joint name to measure."),
    FieldFact::new("object", "Required name of a declared scene object."),
    FACE, POINT,
    FieldFact::new("start", "Required start seconds, 0..end."),
    FieldFact::new("end", "Required end seconds, start..clip length."),
];
pub(crate) fn field_groups() -> Vec<FieldGroup> {
    vec![
        FieldGroup::new("motion.clips.scene", SCENE),
        FieldGroup::new("motion.clips.scene.objects", OBJECT),
        FieldGroup::new("motion.clips.scene.objects.shape", SHAPE),
        FieldGroup::new("motion.clips.scene.objects.keys", KEYS),
        FieldGroup::new("motion.clips.scene.probes", PROBE),
        FieldGroup::new("motion.clips.ops.hold.at", ANCHOR),
    ]
}
#[cfg(test)]
mod field_tests {
    use super::*;
    use serde_json::json;
    fn keys(v: Value) -> std::collections::BTreeSet<String> {
        v.as_object().unwrap().keys().cloned().collect()
    }
    fn fact_keys(facts: &[FieldFact]) -> std::collections::BTreeSet<String> {
        facts.iter().map(|f| f.key.to_owned()).collect()
    }
    #[test]
    fn declared_scene_fields_match_serde_types() {
        let raw = json!({"length":1,"scene":{"objects":{
            "floor":{"shape":{"type":"box","size":[1,0.1,1]},"keys":[{"time":0,"position":[0,0,0]}]},
            "post":{"shape":{"type":"cylinder","radius":0.1,"height":1},"keys":[{"time":0,"position":[0,0,0]}]}
        },"probes":[{"joint":"foot","object":"floor","face":"+y","point":[0,0],"start":0,"end":1}]}});
        let scene = Environment::new("test",&raw).unwrap().unwrap();
        let encoded = serde_json::to_value(&scene).unwrap();
        assert_eq!(keys(encoded.clone()), fact_keys(SCENE));
        assert_eq!(keys(encoded["objects"]["floor"].clone()), fact_keys(OBJECT));
        let mut shape = keys(encoded["objects"]["floor"]["shape"].clone());
        shape.extend(keys(encoded["objects"]["post"]["shape"].clone()));
        assert_eq!(shape, fact_keys(SHAPE));
        assert_eq!(keys(encoded["objects"]["floor"]["keys"][0].clone()), fact_keys(KEYS));
        assert_eq!(keys(encoded["probes"][0].clone()), fact_keys(PROBE));
        let anchor = json!({"face":"+y","point":[0,0]});
        let parsed: Anchor = serde_json::from_value(anchor.clone()).unwrap();
        assert_eq!(keys(serde_json::to_value(parsed).unwrap()), fact_keys(ANCHOR));
        assert!(Target::new(Some(&scene),"floor",&anchor,"test",1.,"/test").is_ok());
        for g in field_groups() { for f in g.fields {
            assert!(!f.fact.is_empty());
            if let Some(example) = f.example { serde_json::from_str::<Value>(example).unwrap(); }
        } }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Key { pub time:f64, pub position:V3, #[serde(default)] pub rotation:V3 }

impl Key {
    fn orientation(&self)->Quat {
        let [x,y,z]=self.rotation.map(f64::to_radians);
        crate::anim::m3::euler(x,y,z).to_quat()
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag="type", rename_all="lowercase", deny_unknown_fields)]
pub enum Shape { Box { size:V3 }, Cylinder { radius:f64, height:f64 } }

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Object { pub shape:Shape, pub keys:Vec<Key> }

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Probe { pub joint:String, pub object:String, pub face:String, pub point:[f64;2], pub start:f64, pub end:f64 }

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Environment { pub objects:BTreeMap<String,Object>, #[serde(default)] pub probes:Vec<Probe> }

impl Environment {
    pub fn new(name:&str,raw:&Value)->Result<Option<Self>> {
        let Some(v)=raw.get("scene") else {return Ok(None)};
        let at=format!("motion.clips.{name}.scene");
        ensure!(raw.get("copy").is_none() && raw.get("blend").is_none(), "{at}: scene declarations are unsupported on copies or blends");
        let length=raw["length"].as_f64().filter(|x|x.is_finite()&&*x>0.).with_context(||format!("{at}: declare positive clip length in seconds"))?;
        let ptr=format!("/motion/clips/{}/scene",gb_core::diagnostic::pointer(name));
        let s:Self=match serde_json::from_value(v.clone()){
            Ok(s)=>s,
            Err(e)=>{
                for (id,o) in v["objects"].as_object().into_iter().flatten(){for (i,k) in o["keys"].as_array().into_iter().flatten().enumerate(){
                    for field in ["position","rotation"] {if let Some(value)=k.get(field){if serde_json::from_value::<V3>(value.clone()).is_err(){return Err(gb_core::diagnostic::Diagnostic::error("motion.sceneKeyVector",name,format!("{ptr}/objects/{}/keys/{i}/{field}",gb_core::diagnostic::pointer(id)),"scene key requires three numbers",Some(value.clone()),json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"}})).into());}}}
                }}
                return Err(anyhow::Error::from(e).context(format!("{at}: invalid scene declaration")));
            }
        };
        ensure!(!s.objects.is_empty()&&s.objects.len()<=32&&s.probes.len()<=32,"{at}: use 1–32 objects and at most 32 probes");
        let bound=|x:f64| x.is_finite() && x.abs()<=1e4;
        let dimension=|x:f64| bound(x)&&x>=1e-5;
        for (id,o) in &s.objects {
            ensure!(!id.is_empty()&&id.len()<=128,"{at}: invalid object name");
            ensure!(match o.shape {Shape::Box{size}=>size.into_iter().all(dimension),Shape::Cylinder{radius,height}=>dimension(radius)&&dimension(height)},"{at}.{id}: invalid dimensions (metres)");
            ensure!(!o.keys.is_empty()&&o.keys.len()<=128&&o.keys[0].time==0.,gb_core::diagnostic::Diagnostic::error("motion.sceneKeyClock",name,format!("{ptr}/objects/{}/keys",gb_core::diagnostic::pointer(id)),"scene keys require initial time zero",Some(json!({"count":o.keys.len(),"firstTime":o.keys.first().map(|k|k.time)})),json!({"properties":{"count":{"minimum":1,"maximum":128},"firstTime":{"const":0}}})));
            for k in &o.keys { ensure!(k.time.is_finite()&&k.time>=0.&&k.time<=length&&k.position.into_iter().all(bound)&&k.rotation.into_iter().all(bound),"{at}.{id}: invalid time, metre position or rotation degrees [x,y,z]"); }
            ensure!(o.keys.windows(2).all(|w|w[0].time<w[1].time),"{at}.{id}: keys must increase strictly");
            if raw["loop"]==true && o.keys.len()>1 {let a=&o.keys[0];let b=o.keys.last().unwrap(); ensure!(b.time==length&&len(sub(a.position,b.position))<1e-8&&(a.orientation().iter().zip(b.orientation()).map(|(x,y)|x*y).sum::<f64>().abs()-1.).abs()<1e-5,"{at}.{id}: a loop must close its object pose");}
        }
        for (i,p) in s.probes.iter().enumerate() {
            let path=format!("{at}.probes[{i}]");
            let o=s.objects.get(&p.object).with_context(||format!("{path}.object: unknown object {:?}; have {:?}",p.object,s.objects.keys().collect::<Vec<_>>()))?;
            ensure!(!p.joint.is_empty()&&p.start.is_finite()&&p.end.is_finite()&&0.<=p.start&&p.start<=p.end&&p.end<=length,"{path}: invalid probe interval or joint");
            o.shape.surface(&p.face,p.point).map_err(|err|scene_surface_error(&o.shape,&p.face,p.point,&format!("{ptr}/probes/{i}"),name,err))?;
        }
        Ok(Some(s))
    }
    pub fn all(recipe:&Recipe)->Result<BTreeMap<String,Self>> {
        let clips=&recipe.get("motion")["clips"];
        let mut out=BTreeMap::new();
        for (name,raw) in clips.as_object().into_iter().flatten() {
            if let Some(s)=Self::new(name,raw)? {out.insert(name.clone(),s);}
            for (i,op) in raw["ops"].as_array().into_iter().flatten().enumerate() {
                if let Some(id)=op["to"].as_str().and_then(|s|s.strip_prefix("scene:")) {
                    ensure!(op["op"]=="hold","motion.clips.{name}: scene targets require a direct hold");
                    Target::new(out.get(name),id,&op["at"],&format!("motion.clips.{name}.ops[{i}]"),1.,&format!("/motion/clips/{}/ops/{i}",gb_core::diagnostic::pointer(name)))?;
                }
            }
        }
        for (name,raw) in clips.as_object().into_iter().flatten() {
            let source=raw["copy"].as_str().filter(|s|out.contains_key(*s)).map(|s|(String::from("copy"),s))
                .or_else(||raw["blend"].as_array().into_iter().flatten().enumerate()
                    .find_map(|(i,v)|v.as_str().filter(|s|out.contains_key(*s)).map(|s|(format!("blend/{i}"),s))));
            if let Some((field,source))=source {
                return Err(gb_core::diagnostic::Diagnostic::error(
                    "motion.sceneSourceReuse",name,format!("/motion/clips/{}/{field}",gb_core::diagnostic::pointer(name)),
                    format!("source clip {source:?} declares a scene; cannot copy, mirror, blend or retime a scene clip"),
                    Some(json!(source)),json!({"enum":clips.as_object().unwrap().keys().filter(|n|!out.contains_key(*n)).collect::<Vec<_>>() })).into());
            }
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
    /// Closest boundary point and outward normal in object-local metres.
    /// Negative signed distance is inside. At a corner outside, the
    /// direction is the normal of the closest-point displacement.
    pub fn closest(&self,p:V3)->(V3,V3,f64) {
        let (at,n,inside)=match *self {
            Self::Box{size}=>{
                let h=scale(size,0.5);
                let q=std::array::from_fn(|i|p[i].clamp(-h[i],h[i]));
                if p!=q {(q,norm(sub(p,q)),false)}
                else {
                    let i=(0..3).min_by(|a,b|(h[*a]-p[*a].abs()).total_cmp(&(h[*b]-p[*b].abs()))).unwrap();
                    let mut n=[0.;3]; n[i]=if p[i]<0. {-1.} else {1.};
                    let mut q=p; q[i]=n[i]*h[i]; (q,n,true)
                }
            }
            Self::Cylinder{radius,height}=>{
                let r=p[0].hypot(p[2]); let h=height*0.5;
                let radial=if r>0. {[p[0]/r,0.,p[2]/r]} else {[1.,0.,0.]};
                if r>radius||p[1].abs()>h {
                    let q=add(scale(radial,r.min(radius)),[0.,p[1].clamp(-h,h),0.]);
                    (q,norm(sub(p,q)),false)
                } else if radius-r<h-p[1].abs() {
                    (add(scale(radial,radius),[0.,p[1],0.]),radial,true)
                } else {
                    let sign=if p[1]<0. {-1.} else {1.};
                    ([p[0],sign*h,p[2]],[0.,sign,0.],true)
                }
            }
        };
        (at,n,len(sub(p,at))*if inside {-1.} else {1.})
    }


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

fn scene_surface_error(shape:&Shape,face:&str,point:[f64;2],source:&str,id:&str,error:anyhow::Error)->anyhow::Error {
    let faces:&[&str]=match shape{Shape::Box{..}=>&["+x","-x","+y","-y","+z","-z"],Shape::Cylinder{..}=>&["side","+y","-y"]};
    if !faces.contains(&face){return gb_core::diagnostic::Diagnostic::error("motion.sceneFace",id,format!("{source}/face"),"unknown scene face",Some(json!(face)),json!({"enum":faces})).into();}
    let allowed=match *shape{
        Shape::Box{size}=>{let axis=match &face[1..]{"x"=>0,"y"=>1,_=>2};let a=size[(axis+1)%3]*0.5;let b=size[(axis+2)%3]*0.5;json!({"prefixItems":[{"minimum":-a,"maximum":a},{"minimum":-b,"maximum":b}]})},
        Shape::Cylinder{height,..} if face=="side"=>json!({"prefixItems":[{"minimum":-std::f64::consts::TAU,"maximum":std::f64::consts::TAU},{"minimum":-height*0.5,"maximum":height*0.5}]}),
        Shape::Cylinder{radius,..}=>json!({"description":"Point lies within cylinder cap","radius":radius}),
    };
    gb_core::diagnostic::Diagnostic::error("motion.scenePoint",id,format!("{source}/point"),error.to_string(),Some(json!(point)),allowed).into()
}

/// A finite material point on a rigid reference object. Captured only in the
/// internal hold measurement record, never the exported scene metadata.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Target { pub name:String, object:Object, anchor:V3, normal:V3, metres_per_unit:f64 }

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Anchor { face:String, point:[f64;2] }

impl Target {
    pub fn new(scene:Option<&Environment>,id:&str,at:&Value,path:&str,metres_per_unit:f64,source:&str)->Result<Self> {
        let scene=scene.with_context(||format!("{path}: declare a scene to hold scene:{id}"))?;
        let object=scene.objects.get(id).ok_or_else(||gb_core::diagnostic::Diagnostic::error("motion.sceneUnknownTarget",id,format!("{source}/to"),"unknown scene object",Some(json!(format!("scene:{id}"))),json!({"enum":scene.objects.keys().map(|n|format!("scene:{n}")).collect::<Vec<_>>() })))?;
        let Anchor{face,point}=serde_json::from_value(at.clone()).with_context(||format!(r#"{path}.at: expected {{"face":"+y","point":[u,v]}}"#))?;
        let (anchor,normal,_)=object.shape.surface(&face,point).map_err(|err|scene_surface_error(&object.shape,&face,point,&format!("{source}/at"),id,err))?;
        ensure!(metres_per_unit.is_finite()&&metres_per_unit>0.,"{path}: scene holds need positive metresPerUnit");
        Ok(Self{name:format!("scene:{id}"),object:object.clone(),anchor,normal,metres_per_unit})
    }
    pub fn normal(&self,t:f64)->V3 {quat_rotate(self.object.pose(t).0,self.normal)}
    pub fn goal(&self,t:f64)->(V3,Quat,bool) {
        let (q,p)=self.object.pose(t);
        (scale(add(p,quat_rotate(q,self.anchor)),1./self.metres_per_unit),q,true)
    }
}

#[cfg(test)]
mod target_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn finite_closest_point_reports_distance_and_normal() {
        let box_shape=Shape::Box{size:[2.,0.2,2.]};
        for (p,expected_at,expected_n,expected_gap) in [
            ([0.2,0.12,0.3],[0.2,0.1,0.3],[0.,1.,0.],0.02),
            ([0.2,0.08,0.3],[0.2,0.1,0.3],[0.,1.,0.],-0.02),
            ([2.,0.,0.],[1.,0.,0.],[1.,0.,0.],1.),
        ] {
            let (at,n,gap)=box_shape.closest(p);
            assert!(len(sub(at,expected_at))<1e-10&&len(sub(n,expected_n))<1e-10&&(gap-expected_gap).abs()<1e-10);
        }
        let cylinder=Shape::Cylinder{radius:1.,height:0.2};
        let (at,n,gap)=cylinder.closest([0.3,0.2,0.4]);
        assert!(len(sub(at,[0.3,0.1,0.4]))<1e-10 && n==[0.,1.,0.] && (gap-0.1).abs()<1e-10);
        let (at,n,gap)=cylinder.closest([2.,0.,0.]);
        assert_eq!((at,n,gap),([1.,0.,0.],[1.,0.,0.],1.));
    }
    #[test]
    fn scene_target_follows_object_at_exact_time_and_scale() {
        let spec=json!({"length":1.,"scene":{"objects":{"ramp":{
            "shape":{"type":"box","size":[2.,0.2,1.]},
            "keys":[{"time":0.,"position":[0.5,-0.2,0.]},
                    {"time":1.,"position":[0.7,-0.3,0.1],"rotation":[20.,40.,0.]}]
        }}}});
        let env=Environment::new("move",&spec).unwrap().unwrap();
        let at=json!({"face":"+y","point":[0.3,0.4]});
        let target=Target::new(Some(&env),"ramp",&at,"hold",0.25,"/test").unwrap();
        let saved:Target=serde_json::from_value(serde_json::to_value(&target).unwrap()).unwrap();
        for t in [0.,0.13,0.51,0.99,1.] {
            let (q,p)=env.objects["ramp"].pose(t);
            let wanted=add(p,quat_rotate(q,[0.4,0.1,0.3]));
            let (goal,turn,clear)=saved.goal(t);
            assert!(clear && len(sub(scale(goal,0.25),wanted))<1e-12);
            assert_eq!(turn,q);
            // Same physical material point in a jointly translated and yawed frame.
            let rotation=quat_axis_angle([0.,1.,0.],0.65);
            let translation=[2.,-1.,0.8];
            let w=add(quat_rotate(rotation,wanted),translation);
            let back=quat_rotate(quat_conj(rotation),sub(w,translation));
            assert!(len(sub(back,scale(goal,0.25)))<1e-12);
        }
        assert!(Target::new(Some(&env),"ramp",&json!({"face":"+y","point":[9.,0.]}),"hold",1.,"/test").is_err());
        assert!(Target::new(Some(&env),"ramp",&at,"hold",0.,"/test").is_err());
    }
}
