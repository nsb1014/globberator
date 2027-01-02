//! Shapes, indices and associations that the native scene evaluator consumes.
//! This is not spec validation: unused attributes and unrelated accessors are not inspected.
use super::{Glb,ReadError};
use anyhow::Result;
use serde_json::{json,Value};
fn err(code:&'static str,loc:&str,reason:impl Into<String>,received:Option<Value>,allowed:Value)->anyhow::Error {ReadError::error(code,"glb",loc,reason,received,allowed).into()}
fn index(v:&Value,loc:&str)->Result<usize>{v.as_u64().and_then(|i|i.try_into().ok()).ok_or_else(||err("glb.index",loc,"Expected a nonnegative index",Some(v.clone()),json!({"type":"integer","minimum":0,"maximum":usize::MAX})))}
fn entry<'a>(doc:&'a Value,k:&str,id:usize,loc:&str)->Result<&'a Value>{
    doc[k].get(id).ok_or_else(||err("glb.reference",loc,"Referenced entry does not exist",Some(json!(id)),json!({"table":k,"exclusiveMaximum":doc[k].as_array().map_or(0,Vec::len)})))
}
impl Glb{
    /// Resolve a consumed JSON reference, never substituting entry zero or an unnamed node.
    pub fn referenced<'a>(table:&'a Value, key:&str, id:&Value, loc:&str)->Result<&'a Value>{
        entry(table,key,index(id,loc)?,loc)
    }
    pub fn require_shape(&self,val:&Value,width:usize,n:Option<usize>,loc:&str)->Result<(usize,usize)> {
        let id=index(val,loc)?;
        let (count,c)=self.shape(id)?;
        if c!=width||n.is_some_and(|x|x!=count){return Err(err("glb.accessorShape",loc,"Accessor shape differs from required shape",Some(json!({"accessor":id,"components":c,"count":count})),json!({"components":width,"count":n})));}
        Ok((id,count))
    }
    pub fn require_unsigned(&self,id:usize,loc:&str)->Result<()> {
        let a=&self.json["accessors"][id];
        if !matches!(a["componentType"].as_u64(),Some(5121|5123|5125))||a["normalized"]==true {
            return Err(err("glb.unsignedIndices",loc,"Accessor must contain unsigned integer indices",Some(json!({"accessor":id,"componentType":a["componentType"],"normalized":a["normalized"]})),json!({"componentType":{"enum":[5121,5123,5125]},"normalized":{"const":false}})));
        }
        Ok(())
    }
    pub fn playback_geometry(&self)->Result<()>{
        let j=&self.json;
        let nodes=j["nodes"].as_array().map(Vec::as_slice).unwrap_or_default();
        for (ni,n) in nodes.iter().enumerate(){
            let Some(mesh)=n.get("mesh") else {continue};
            let loc=format!("/nodes/{ni}/mesh");
            let mi=index(mesh,&loc)?;
            let m=entry(j,"meshes",mi,&loc)?;
            let skin=if let Some(s)=n.get("skin").filter(|s|!s.is_null()){
                let s=entry(j,"skins",index(s,&loc)?,&loc)?;
                let js=s["joints"].as_array().filter(|x|!x.is_empty()).ok_or_else(||err("glb.emptySkin",&loc,"Skin has no joints",s.get("joints").cloned(),json!({"type":"array","minItems":1})))?;
                for v in js{if index(v,&loc)?>=nodes.len(){return Err(err("glb.skinJoint",&loc,"Skin joint index outside nodes",Some(v.clone()),json!({"exclusiveMaximum":nodes.len()})));}}
                if let Some(v)=s.get("inverseBindMatrices"){
                    let (_,k)=self.require_shape(v,16,None,&loc)?;if k<js.len(){return Err(err("glb.skinMatrices",&loc,"Too few inverse bind matrices",Some(json!(k)),json!({"minimum":js.len()})));}
                }
                Some(js.len())
            }else{None};
            for (pi,p) in m["primitives"].as_array().ok_or_else(||err("glb.primitivesType",&loc,"Mesh primitives must be an array",m.get("primitives").cloned(),json!({"type":"array"})))?.iter().enumerate(){
                let loc=format!("/meshes/{mi}/primitives/{pi}");
                let attrs=&p["attributes"];
                let (_,vertices)=self.require_shape(&attrs["POSITION"],3,None,&loc)?;
                for (k,c) in [("NORMAL",3),("TANGENT",4),("TEXCOORD_0",2),("WEIGHTS_0",4),("JOINTS_0",4)]{
                    if let Some(v)=attrs.get(k){self.require_shape(v,c,Some(vertices),&format!("{loc}/attributes/{k}"))?;}
                }
                if let Some(v)=attrs.get("COLOR_0"){
                    let (k,c)=self.shape(index(v,&loc)?)?;
                    if k!=vertices||!matches!(c,3|4){return Err(err("glb.colorShape",&format!("{loc}/attributes/COLOR_0"),"COLOR_0 requires RGB or RGBA per vertex",Some(json!({"count":k,"components":c})),json!({"count":vertices,"components":{"enum":[3,4]}})));}
                }
                if let Some(v)=p.get("indices"){
                    let(id,_)=self.require_shape(v,1,None,&loc)?;self.require_unsigned(id,&loc)?;
                    if let Some(k)=self.read(id)?.0.iter().find(|&&k|k as usize>=vertices){return Err(err("glb.vertexIndex",&format!("{loc}/indices"),"Index outside vertices",Some(json!(k)),json!({"exclusiveMaximum":vertices})));}
                }
                if let Some(max)=skin{
                    if let (Some(js),Some(ws))=(attrs.get("JOINTS_0"),attrs.get("WEIGHTS_0")){
                        let id=index(js,&loc)?;self.require_unsigned(id,&loc)?;
                        let wi=index(ws,&loc)?;
                        let bytes=self.decoded_bytes(id)?.checked_add(self.decoded_bytes(wi)?).ok_or_else(||err("glb.skinByteOverflow",&loc,"Decoded skin byte count overflow",Some(json!({"joints":id,"weights":wi})),json!({"maximumBytes":crate::MAX_DECODED_BYTES})))?;
                        if bytes>crate::MAX_DECODED_BYTES{return Err(err("glb.skinBudget",&loc,"Decoded skin byte budget exceeded",Some(json!(bytes)),json!({"maximum":crate::MAX_DECODED_BYTES})));}
                        let weights=self.read(wi)?.0;
                        if let Some((v,_))=self.read(id)?.0.iter().zip(weights).find(|(v,w)|*w!=0. && **v as usize>=max){return Err(err("glb.vertexJoint",&format!("{loc}/attributes/JOINTS_0"),"Vertex joint outside skin",Some(json!(v)),json!({"exclusiveMaximum":max})));}
                    }
                }
                for t in p["targets"].as_array().into_iter().flatten(){
                    for k in ["POSITION","NORMAL","TANGENT"]{if let Some(v)=t.get(k){self.require_shape(v,3,Some(vertices),&format!("{loc}/targets/{k}"))?;}}
                }
            }
        }
        Ok(())
    }
    pub fn playback_clip(&self,a:&Value)->Result<()>{
        let j=&self.json;
        for (ci,c) in a["channels"].as_array().into_iter().flatten().enumerate(){
            let anim_index=j["animations"].as_array().and_then(|all|all.iter().position(|v|std::ptr::eq(v,a))).unwrap_or_else(||j["animations"].as_array().and_then(|all|all.iter().position(|v|v==a)).unwrap_or(0));
            let loc=format!("/animations/{anim_index}/channels/{ci}");
            let node=Self::referenced(j,"nodes",&c["target"]["node"],&loc)?;
            let sampler=Self::referenced(a,"samplers",&c["sampler"],&loc)?;
            let (inp,n)=self.require_shape(&sampler["input"],1,None,&loc)?;
            if n==0{return Err(err("glb.emptyKeys",&loc,"Animation input has no keys",Some(json!(n)),json!({"minimum":1})));}
            let path=&c["target"]["path"];
            let (width,slots)=match path.as_str(){
                Some("rotation")=>(4,1),Some("translation"|"scale")=>(3,1),
                Some("weights")=>{
                    let m=entry(j,"meshes",index(&node["mesh"],&loc)?,&loc)?;
                    let k=m["primitives"][0]["targets"].as_array().map_or(0,Vec::len);
                    if k==0{return Err(err("glb.noMorphTargets",&loc,"Weights channel has no morph targets",Some(json!(k)),json!({"minimum":1})));}(1,k)
                }
                _=>return Err(err("glb.animationTarget",&format!("{loc}/target/path"),"Unsupported animation target",Some(path.clone()),json!({"enum":["rotation","translation","scale","weights"]}))),
            };
            let mul=match sampler["interpolation"].as_str(){Some("CUBICSPLINE")=>3,Some("STEP"|"LINEAR")|None=>1,_=>return Err(err("glb.interpolation",&loc,"Unsupported interpolation",sampler.get("interpolation").cloned(),json!({"enum":["CUBICSPLINE","STEP","LINEAR"]})))};
            let cnt=n.checked_mul(slots).and_then(|x|x.checked_mul(mul)).ok_or_else(||err("glb.keyOverflow",&loc,"Key count overflow",Some(json!({"count":n,"slots":slots,"multiplier":mul})),json!({"maximum":usize::MAX})))?;
            self.require_shape(&sampler["output"],width,Some(cnt),&loc)?;
            let ts=self.read(inp)?.0;
            if !ts.iter().all(|v|v.is_finite())||ts.windows(2).any(|p|p[0]>p[1]){return Err(err("glb.keyTimes",&loc,"Key times must be finite and nondecreasing",Some(json!({"count":ts.len(),"firstNonfinite":ts.iter().position(|v|!v.is_finite()),"firstDecreasing":ts.windows(2).position(|p|p[0]>p[1])})),json!({"finite":true,"nondecreasing":true})));}
        }
        Ok(())
    }
}
