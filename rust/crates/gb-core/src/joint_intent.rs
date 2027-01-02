//! Flat, typed joint intent declarations. The declaration's coordinate frame
//! is supplied by the owning skeleton joint, generated mount or exact-name
//! recipe-world row. The rig resolves that frame against the actual bind.
use crate::{diagnostic::{Diagnostic,pointer},json as j,math::*};
use anyhow::Result;
use serde::Serialize;
use serde_json::{json, Value};
use crate::field_fact::{FieldFact, FieldGroup, keys};

const TYPE: FieldFact = FieldFact::new("type", "fixed, hinge, swing or free; omit for translation/scale only. No declaration means no rotation authority.");
const INNER_TYPE: FieldFact = FieldFact::new("type", "fixed, hinge, swing, free; indexed inner joints also accept legacy ball or geometric bend with hinge/omitted type. Incomplete rows do not unlock rotation.");
const AXIS: FieldFact = FieldFact::new("axis", "Required nonzero [x,y,z] normalized in declaration frame for hinge/swing; geometric inner bend axis cannot run along bone. Missing legacy axis is unresolved.");
const MIN: FieldFact = FieldFact::new("min", "Hinge minimum signed degrees; <=max, interval relative to reference within ±180°. Required for authority; omitted legacy -180 unresolved.");
const MAX: FieldFact = FieldFact::new("max", "Hinge maximum signed degrees; >=min, interval relative to reference within ±180°. Required for authority; omitted legacy 180 unresolved.");
const REF: FieldFact = FieldFact::new("reference", "Hinge rest reference degrees, default 0; forbidden for swing (rest-relative).");
const FORWARD: FieldFact = FieldFact::new("forward", "Free rotation frame: nonzero direction, not collinear with up; missing legacy field unresolved.");
const UP: FieldFact = FieldFact::new("up", "Swing/free frame: nonzero direction, not collinear with axis/forward. Missing legacy field unresolved.");
const CONE: FieldFact = FieldFact::new("cone", "Swing cone degrees 0..180; required for authority, omitted legacy 45 unresolved.");
const TWIST: FieldFact = FieldFact::new("twist", "Swing signed ordered [min,max] degrees within ±180; required, omitted legacy [0,0] unresolved.");
const BEND: FieldFact = FieldFact::new("bend", "Indexed inner limb joint only: geometric signed [min,max] bend degrees measured between actual adjacent spans, not Euler rotation. Explicit nonzero axis required for authority; legacy ball bend is unresolved.");
const TRANSLATION: FieldFact = FieldFact::with_example("translation", "Three ordered finite [min,max] intervals for x,y,z in declaration-frame recipe units; absent [0,0] each.", "[[-0.1,0.1],[0,0],[0,0]]");
const SCALE: FieldFact = FieldFact::with_example("scale", "Three ordered finite positive [min,max] scale factors in declaration frame; absent [1,1] each.", "[[1,1],[0.8,1.2],[1,1]]");
const FIXED: [FieldFact;3] = [TYPE, TRANSLATION, SCALE];
const FIXED_KEYS: [&str;3] = keys(&FIXED);
const HINGE: [FieldFact;7] = [TYPE, AXIS, MIN, MAX, REF, TRANSLATION, SCALE];
const HINGE_KEYS: [&str;7] = keys(&HINGE);
const SWING: [FieldFact;8] = [TYPE, AXIS, UP, CONE, TWIST, REF, TRANSLATION, SCALE];
const SWING_KEYS: [&str;8] = keys(&SWING);
const FREE: [FieldFact;5] = [TYPE, FORWARD, UP, TRANSLATION, SCALE];
const FREE_KEYS: [&str;5] = keys(&FREE);
const GEOMETRIC: [FieldFact;5] = [INNER_TYPE, BEND, AXIS, TRANSLATION, SCALE];
const GEOMETRIC_KEYS: [&str;5] = keys(&GEOMETRIC);
const BALL: [FieldFact;6] = [INNER_TYPE, BEND, FORWARD, UP, TRANSLATION, SCALE];
const BALL_KEYS: [&str;6] = keys(&BALL);
const INNER_UNTYPED: [FieldFact;3] = [AXIS, TRANSLATION, SCALE];
const INNER_UNTYPED_KEYS: [&str;3] = keys(&INNER_UNTYPED);
const UNTYPED: [FieldFact;2] = [TRANSLATION, SCALE];
const UNTYPED_KEYS: [&str;2] = keys(&UNTYPED);
const DECL: &[FieldFact] = &[TYPE, AXIS, MIN, MAX, REF, FORWARD, UP, CONE, TWIST, TRANSLATION, SCALE];
const INNER_DECL: &[FieldFact] = &[INNER_TYPE, AXIS, MIN, MAX, REF, FORWARD, UP, CONE, TWIST, BEND, TRANSLATION, SCALE];

/// A flat union at every actual declaration owner; inner bends/ball are
/// documented only on the indexed articulation-joint owner.
pub fn field_groups() -> Vec<FieldGroup> {
    let mut out: Vec<_> = ["rig.constraints.NAME", "rig.constraintGroups.constraint",
        "skeleton.joints.constraint", "limbs.articulation.each", "limbs.articulation.first",
        "limbs.articulation.last"].into_iter().map(|p| FieldGroup::new(p, DECL)).collect();
    out.push(FieldGroup::new("limbs.articulation.joints", INNER_DECL).rows());
    out
}

pub type BoxRange=[[f64;2];3];
#[derive(Clone,Debug,Serialize,PartialEq)]
#[serde(tag="type",rename_all="camelCase")]
pub enum Rotation {
    Fixed,
    Hinge{axis:V3,min:f64,max:f64,reference:f64},
    Swing{axis:V3,cone:f64,twist:[f64;2],#[serde(skip_serializing_if="Option::is_none")] up:Option<V3>},
    Free{forward:V3,up:V3},
    /// Inner generated bend angles are measured against the real two spans,
    /// not a nominal Euler axis. This is a distinct authoring reference.
    Bend{axis:Option<V3>,range:[f64;2]},
}
#[derive(Clone,Debug,Default,Serialize,PartialEq)]
pub struct Declaration {
    #[serde(flatten,skip_serializing_if="Option::is_none")]
    pub rotation:Option<Rotation>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub translation:Option<BoxRange>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub scale:Option<BoxRange>,
    /// Existing incomplete declarations are not an intentional unlock.
    /// Retain exact missing fields during migration so agents receive a
    /// specific correction rather than guessed motion or an inferred axis.
    #[serde(skip_serializing_if="Vec::is_empty")]
    pub unresolved:Vec<&'static str>,
}
fn err(code:&'static str,id:&str,path:String,message:String,received:Option<Value>,allowed:Value)->anyhow::Error{
    Diagnostic::error(code,id,path,message,received,allowed).into()
}
fn number(v:&Value,id:&str,path:&str)->Result<f64>{
    v.as_f64().filter(|x|x.is_finite()).ok_or_else(||err("recipe.invalidField",id,path.into(),"expected a finite number".into(),Some(v.clone()),json!({"type":"number"})))
}
pub fn range(v:&Value,id:&str,path:&str)->Result<[f64;2]>{
    let a=v.as_array().filter(|a|a.len()==2).ok_or_else(||err("rig.invalidLimit",id,path.into(),"range must be [min,max]".into(),Some(v.clone()),json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"},"ordered":true})))?;
    let lo=number(&a[0],id,&format!("{path}/0"))?;
    let hi=number(&a[1],id,&format!("{path}/1"))?;
    if lo>hi{return Err(err("rig.invalidLimit",id,path.into(),format!("min {lo} exceeds max {hi}"),Some(v.clone()),json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"},"ordered":true})));}
    Ok([lo,hi])
}
fn vector(v:&Value,id:&str,path:&str)->Result<V3>{
    let a=v.as_array().filter(|a|a.len()==3).and_then(|_|j::v3(v))
        .filter(|a|a.iter().all(|x|x.is_finite()))
        .ok_or_else(||err("rig.invalidFrame",id,path.into(),"expected a finite nonzero direction".into(),Some(v.clone()),json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"},"minMaxAbs":1e-9})))?;
    // Normalize after dividing by the largest component so finite very
    // large coordinates cannot overflow the squared norm into a zero axis.
    let max=a.iter().map(|x|x.abs()).fold(0.,f64::max);
    if max<1e-9{return Err(err("rig.invalidFrame",id,path.into(),"expected a finite nonzero direction".into(),Some(v.clone()),json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"},"minMaxAbs":1e-9})));}
    Ok(norm(a.map(|x|x/max)))
}
pub fn frame(forward:V3,up:V3,id:&str,path:&str)->Result<[V3;3]>{
    let r=cross(up,forward);
    if len(r)<=1e-6{return Err(err("rig.invalidFrame",id,path.into(),"forward and up are collinear".into(),Some(json!({"forward":forward,"up":up})),json!({"minimumCrossLength":1e-6,"exclusive":true})));}
    let r=norm(r);let f=norm(forward);Ok([r,norm(cross(f,r)),f])
}
fn box_range(v:&Value,id:&str,path:&str,scale:bool)->Result<BoxRange>{
    let a=v.as_array().filter(|a|a.len()==3).ok_or_else(||err("rig.invalidLimit",id,path.into(),"expected three [min,max] intervals for x,y,z".into(),Some(v.clone()),json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"},"ordered":true}})))?;
    let mut out=[[0.;2];3];
    for k in 0..3{
        out[k]=range(&a[k],id,&format!("{path}/{k}"))?;
        if scale&&out[k][0]<=0.{return Err(err("rig.invalidLimit",id,format!("{path}/{k}"),"scale factors must be positive".into(),Some(a[k].clone()),json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","exclusiveMinimum":0},"ordered":true})));}
    }
    Ok(out)
}
/// Parse a declaration exactly once. Only an indexed inner limb joint can
/// use `bend`; first/last/each and exact bones use explicit local rotations.
/// Incomplete authored legacy rows are represented as unresolved rather
/// than treated as free. Callers validate applicability in the actual rig.
pub fn read(v:&Value,id:&str,path:&str,inner:bool)->Result<Declaration>{
    let o=v.as_object().ok_or_else(||err("recipe.invalidField",id,path.into(),"joint declaration must be an object".into(),Some(v.clone()),json!({"type":"object"})))?;
    let mut d=Declaration::default();
    let kind=v["type"].as_str();
    if v.get("type").is_some()&&kind.is_none(){return Err(err("recipe.invalidField",id,format!("{path}/type"),"type must be a string".into(),v.get("type").cloned(),json!({"enum":if inner {vec!["fixed","hinge","swing","free","ball"]} else {vec!["fixed","hinge","swing","free"]}})));}
    let is_bend=inner&&v.get("bend").is_some();
    if kind==Some("ball")&&v.get("axis").is_some(){
        return Err(err("rig.invalidLimit",id,format!("{path}/axis"),"a ball joint does not specify one hinge axis".into(),v.get("axis").cloned(),json!({"not":{}})));
    }
    let allowed:&[&str]=match(kind,is_bend){
        (Some("fixed"),false)=>&FIXED_KEYS,
        (Some("hinge")|None,true)=>&GEOMETRIC_KEYS,
        (Some("hinge"),false)=>&HINGE_KEYS,
        (Some("swing"),false)=>&SWING_KEYS,
        (Some("free"),false)=>&FREE_KEYS,
        // An old ball row with only a bend magnitude lacks an explicit
        // orientation plane. Preserve its provenance but not an unlock.
        (Some("ball"),_) if inner=>&BALL_KEYS,
        (None,false) if inner=>&INNER_UNTYPED_KEYS,
        (None,false)=>&UNTYPED_KEYS,
        _=>return Err(err("recipe.invalidField",id,format!("{path}/type"),"unknown or inapplicable rotation type".into(),v.get("type").cloned(),json!({"enum":if inner {vec!["fixed","hinge","swing","free","ball"]} else {vec!["fixed","hinge","swing","free"]}}))),
    };
    for k in o.keys(){if !allowed.contains(&k.as_str()){return Err(err("recipe.unknownField",id,format!("{path}/{}",pointer(k)),format!("{k:?} is not a field here"),Some(json!(k)),json!({"enum":allowed})));}}
    let mut get_num=|k:&'static str,default:f64,required:bool|->Result<f64>{
        if let Some(x)=v.get(k){number(x,id,&format!("{path}/{k}"))}
        else{if required{d.unresolved.push(k);}Ok(default)}
    };
    let rot=match(kind,is_bend){
        (Some("fixed"),false)=>Some(Rotation::Fixed),
        (Some("hinge")|None,true)=>{
            let range=range(&v["bend"],id,&format!("{path}/bend"))?;
            let axis=v.get("axis").map(|x|vector(x,id,&format!("{path}/axis"))).transpose()?;
            if axis.is_none(){d.unresolved.push("axis");}
            Some(Rotation::Bend{axis,range})
        }
        (Some("hinge"),false)=>{
            let min=get_num("min",-180.,true)?;let max=get_num("max",180.,true)?;let reference=get_num("reference",0.,false)?;
            if min>max{return Err(err("rig.invalidLimit",id,format!("{path}/min"),format!("min {min} exceeds max {max}"),Some(json!(min)),json!({"type":"number","maximum":max})));}
            if min-reference< -180.-1e-9||max-reference>180.+1e-9{return Err(err("rig.invalidLimit",id,format!("{path}/reference"),"rest-relative hinge interval must be within ±180 degrees".into(),v.get("reference").cloned(),json!({"type":"number","minimum":max-180.-1e-9,"maximum":min+180.+1e-9})));}
            let axis=if let Some(x)=v.get("axis"){vector(x,id,&format!("{path}/axis"))?}else{d.unresolved.push("axis");[1.,0.,0.]};
            Some(Rotation::Hinge{axis,min,max,reference})
        }
        (Some("swing"),false)=>{
            if v.get("reference").is_some(){return Err(err("rig.invalidLimit",id,format!("{path}/reference"),"a swing is measured from rest".into(),v.get("reference").cloned(),json!({"not":{}})));}
            let cone=get_num("cone",45.,true)?;
            if !(0. ..=180.).contains(&cone){return Err(err("rig.invalidLimit",id,format!("{path}/cone"),"cone is outside 0 to 180 degrees".into(),Some(json!(cone)),json!({"type":"number","minimum":0,"maximum":180})));}
            let twist=if let Some(x)=v.get("twist"){range(x,id,&format!("{path}/twist"))?}else{d.unresolved.push("twist");[0.,0.]};
            if twist[0]< -180.||twist[1]>180.{return Err(err("rig.invalidLimit",id,format!("{path}/twist"),"twist range must be within ±180 degrees".into(),v.get("twist").cloned(),json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":-180,"maximum":180},"ordered":true})));}
            let axis=if let Some(x)=v.get("axis"){vector(x,id,&format!("{path}/axis"))?}else{d.unresolved.push("axis");[0.,0.,1.]};
            let up=v.get("up").map(|x|vector(x,id,&format!("{path}/up"))).transpose()?;
            if let Some(u)=up{frame(axis,u,id,path)?;}else{d.unresolved.push("up");}
            Some(Rotation::Swing{axis,cone,twist,up})
        }
        (Some("free"),false)|(Some("ball"),_)=>{
            // A legacy ball's unsigned bend is not an intentional free
            // rotation range and cannot silently become one.
            if kind==Some("ball")&&is_bend{let _=range(&v["bend"],id,&format!("{path}/bend"))?;d.unresolved.push("explicit rotation range");}
            let forward=v.get("forward").map(|x|vector(x,id,&format!("{path}/forward"))).transpose()?;
            let up=v.get("up").map(|x|vector(x,id,&format!("{path}/up"))).transpose()?;
            if forward.is_none(){d.unresolved.push("forward");}
            if up.is_none(){d.unresolved.push("up");}
            match(forward,up){(Some(f),Some(u))=>{frame(f,u,id,path)?;Some(Rotation::Free{forward:f,up:u})},_=>None}
        }
        (None,false)=>{
            if v.get("axis").is_some(){let _=vector(&v["axis"],id,&format!("{path}/axis"))?;d.unresolved.push("bend");}
            None
        }
        _=>unreachable!(),
    };
    d.rotation=rot;
    d.translation=v.get("translation").map(|x|box_range(x,id,&format!("{path}/translation"),false)).transpose()?;
    d.scale=v.get("scale").map(|x|box_range(x,id,&format!("{path}/scale"),true)).transpose()?;
    Ok(d)
}
/// Mirror polar directions through local x; angular axes are pseudovectors.
pub fn mirrored(d:&Declaration)->Declaration{
    let mut out=d.clone();
    let polar=|v:V3|[-v[0],v[1],v[2]];
    let axial=|v:V3|[v[0],-v[1],-v[2]];
    out.rotation=d.rotation.as_ref().map(|r|match r{
        Rotation::Fixed=>Rotation::Fixed,
        Rotation::Hinge{axis,min,max,reference}=>Rotation::Hinge{axis:axial(*axis),min:*min,max:*max,reference:*reference},
        Rotation::Bend{axis,range}=>Rotation::Bend{axis:axis.map(axial),range:*range},
        Rotation::Swing{axis,cone,twist,up}=>Rotation::Swing{axis:polar(*axis),cone:*cone,twist:[-twist[1],-twist[0]],up:up.map(polar)},
        Rotation::Free{forward,up}=>Rotation::Free{forward:polar(*forward),up:polar(*up)},
    });
    if let Some(r)=&mut out.translation{r[0]=[-r[0][1],-r[0][0]];}
    out
}

#[cfg(test)]
mod tests{
    use super::*;
    use serde_json::json;
    #[test]
    fn lookup_covers_actual_declaration_union_keys() {
        for fields in [FIXED.as_slice(), HINGE.as_slice(), SWING.as_slice(), FREE.as_slice(), UNTYPED.as_slice()] {
            for f in fields { assert!(DECL.iter().any(|x| x.key == f.key)); }
        }
        for fields in [GEOMETRIC.as_slice(), BALL.as_slice(), INNER_UNTYPED.as_slice()] {
            for f in fields { assert!(INNER_DECL.iter().any(|x| x.key == f.key)); }
        }
        assert!(read(&json!({"type":"hinge","axis":[1,0,0],"bend":[0,20]}),"j","/j",false).is_err());
        assert!(read(&json!({"type":"hinge","axis":[1,0,0],"bend":[0,20]}),"j","/j",true).is_ok());
        let e=read(&json!({"type":"swing","reference":0}),"j","/j",false).unwrap_err();
        let d=e.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("rig.invalidLimit","/j/reference"));
        assert_eq!(d.received, Some(json!(0)));
        assert_eq!(d.allowed,json!({"not":{}}));
    }
    #[test]
    fn typed_declarations_retain_missing_fields_and_mirror_polar_ranges(){
        let d=read(&json!({"type":"hinge","axis":[0,1,0],"min":20,"max":40,
            "translation":[[-0.02,0.03],[0,0],[0,0]],"scale":[[1,1],[0.7,1.2],[1,1]]}),"j","/j",false).unwrap();
        assert!(d.unresolved.is_empty());
        let r=mirrored(&d);assert_eq!(r.translation.unwrap()[0],[-0.03,0.02]);assert_eq!(d.scale,r.scale);
        assert!(matches!(r.rotation,Some(Rotation::Hinge{axis:[0.,-1.,0.],..})));
        let d=read(&json!({"type":"swing","axis":[0,0,1],"cone":45,"twist":[-30,40]}),"j","/j",false).unwrap();
        assert_eq!(d.unresolved,["up"]);
        let d=read(&json!({"translation":[[0,0],[0,1],[0,0]]}),"j","/j",false).unwrap();
        assert!(d.rotation.is_none());
        assert!(read(&json!({"type":"free","forward":[0,0,1],"up":[0,0,1]}),"j","/j",false).is_err());
        assert!(read(&json!({"type":"hinge","axis":[0,0,0],"min":0,"max":20}),"j","/j",false).is_err());
        assert!(read(&json!({"scale":[[0.,1.],[1,1],[1,1]]}),"j","/j",false).is_err());
        assert!(read(&json!({"type":"fixed","axis":[1,0,0]}),"j","/j",false).is_err());
        let huge=read(&json!({"type":"hinge","axis":[1e308,1e308,0],"min":0,"max":20}),"j","/j",false).unwrap();
        match huge.rotation{Some(Rotation::Hinge{axis,..})=>assert!((len(axis)-1.).abs()<1e-12),_=>panic!("missing normalized axis")}

    }
}
