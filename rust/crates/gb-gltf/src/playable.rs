//! Shapes, indices and associations that the native scene evaluator consumes.
//! This is not spec validation: unused attributes and unrelated accessors are not inspected.
use super::{Glb,ReadError};
use anyhow::Result;
use serde_json::Value;
fn err(loc:&str,reason:impl Into<String>)->anyhow::Error {ReadError{location:loc.to_owned(),reason:reason.into()}.into()}
fn index(v:&Value,loc:&str)->Result<usize>{v.as_u64().and_then(|i|i.try_into().ok()).ok_or_else(||err(loc,"expected a nonnegative index"))}
fn entry<'a>(doc:&'a Value,k:&str,id:usize,loc:&str)->Result<&'a Value>{
    doc[k].get(id).ok_or_else(||err(loc,format!("{k} entry {id} does not exist")))
}
impl Glb{
    /// Resolve a consumed JSON reference, never substituting entry zero or an unnamed node.
    pub fn referenced<'a>(table:&'a Value, key:&str, id:&Value, loc:&str)->Result<&'a Value>{
        entry(table,key,index(id,loc)?,loc)
    }
    pub fn require_shape(&self,val:&Value,width:usize,n:Option<usize>,loc:&str)->Result<(usize,usize)> {
        let id=index(val,loc)?;
        let (count,c)=self.shape(id)?;
        if c!=width||n.is_some_and(|x|x!=count){return Err(err(loc,format!("accessor {id}: expected {width} components{}; found {count} elements of {c}",n.map(|v|format!(" and {v} elements")).unwrap_or_default())));}
        Ok((id,count))
    }
    pub fn require_unsigned(&self,id:usize,loc:&str)->Result<()> {
        let a=&self.json["accessors"][id];
        if !matches!(a["componentType"].as_u64(),Some(5121|5123|5125))||a["normalized"]==true {
            return Err(err(loc,format!("accessor {id}: expected unsigned integer indices")));
        }
        Ok(())
    }
    pub fn playback_geometry(&self)->Result<()>{
        let j=&self.json;
        let nodes=j["nodes"].as_array().map(Vec::as_slice).unwrap_or_default();
        for (ni,n) in nodes.iter().enumerate(){
            let Some(mesh)=n.get("mesh") else {continue};
            let loc=format!("node {ni} mesh");
            let mi=index(mesh,&loc)?;
            let m=entry(j,"meshes",mi,&loc)?;
            let skin=if let Some(s)=n.get("skin").filter(|s|!s.is_null()){
                let s=entry(j,"skins",index(s,&loc)?,&loc)?;
                let js=s["joints"].as_array().filter(|x|!x.is_empty()).ok_or_else(||err(&loc,"skin has no joints"))?;
                for v in js{if index(v,&loc)?>=nodes.len(){return Err(err(&loc,"skin joint outside nodes"));}}
                if let Some(v)=s.get("inverseBindMatrices"){
                    let (_,k)=self.require_shape(v,16,None,&loc)?;if k<js.len(){return Err(err(&loc,"too few inverse bind matrices"));}
                }
                Some(js.len())
            }else{None};
            for (pi,p) in m["primitives"].as_array().ok_or_else(||err(&loc,"mesh primitives must be an array"))?.iter().enumerate(){
                let loc=format!("mesh {mi} primitive {pi}");
                let attrs=&p["attributes"];
                let (_,vertices)=self.require_shape(&attrs["POSITION"],3,None,&loc)?;
                for (k,c) in [("NORMAL",3),("TANGENT",4),("TEXCOORD_0",2),("WEIGHTS_0",4),("JOINTS_0",4)]{
                    if let Some(v)=attrs.get(k){self.require_shape(v,c,Some(vertices),&format!("{loc} {k}"))?;}
                }
                if let Some(v)=attrs.get("COLOR_0"){
                    let (k,c)=self.shape(index(v,&loc)?)?;
                    if k!=vertices||!matches!(c,3|4){return Err(err(&loc,"COLOR_0 requires an RGB or RGBA value per vertex"));}
                }
                if let Some(v)=p.get("indices"){
                    let(id,_)=self.require_shape(v,1,None,&loc)?;self.require_unsigned(id,&loc)?;
                    if self.read(id)?.0.iter().any(|&k|k as usize>=vertices){return Err(err(&loc,"index outside vertices"));}
                }
                if let Some(max)=skin{
                    if let (Some(js),Some(ws))=(attrs.get("JOINTS_0"),attrs.get("WEIGHTS_0")){
                        let id=index(js,&loc)?;self.require_unsigned(id,&loc)?;
                        let wi=index(ws,&loc)?;
                        let bytes=self.decoded_bytes(id)?.checked_add(self.decoded_bytes(wi)?).ok_or_else(||err(&loc,"decoded skin byte count overflow"))?;
                        if bytes>crate::MAX_DECODED_BYTES{return Err(err(&loc,&format!("decoded skin requires {bytes} bytes; limit is {} bytes",crate::MAX_DECODED_BYTES)));}
                        let weights=self.read(wi)?.0;
                        if self.read(id)?.0.iter().zip(weights).any(|(&v,w)|w!=0. && v as usize>=max){return Err(err(&loc,"vertex joint outside skin"));}
                    }
                }
                for t in p["targets"].as_array().into_iter().flatten(){
                    for k in ["POSITION","NORMAL","TANGENT"]{if let Some(v)=t.get(k){self.require_shape(v,3,Some(vertices),&format!("{loc} target {k}"))?;}}
                }
            }
        }
        Ok(())
    }
    pub fn playback_clip(&self,a:&Value)->Result<()>{
        let j=&self.json;
        for (ci,c) in a["channels"].as_array().into_iter().flatten().enumerate(){
            let loc=format!("clip {} channel {ci}",a["name"].as_str().unwrap_or("(unnamed)"));
            let node=Self::referenced(j,"nodes",&c["target"]["node"],&loc)?;
            let sampler=Self::referenced(a,"samplers",&c["sampler"],&loc)?;
            let (inp,n)=self.require_shape(&sampler["input"],1,None,&loc)?;
            if n==0{return Err(err(&loc,"animation input has no keys"));}
            let path=&c["target"]["path"];
            let (width,slots)=match path.as_str(){
                Some("rotation")=>(4,1),Some("translation"|"scale")=>(3,1),
                Some("weights")=>{
                    let m=entry(j,"meshes",index(&node["mesh"],&loc)?,&loc)?;
                    let k=m["primitives"][0]["targets"].as_array().map_or(0,Vec::len);
                    if k==0{return Err(err(&loc,"weights channel has no morph targets"));}(1,k)
                }
                _=>return Err(err(&loc,"unsupported animation target")),
            };
            let mul=match sampler["interpolation"].as_str(){Some("CUBICSPLINE")=>3,Some("STEP"|"LINEAR")|None=>1,_=>return Err(err(&loc,"unsupported interpolation"))};
            let cnt=n.checked_mul(slots).and_then(|x|x.checked_mul(mul)).ok_or_else(||err(&loc,"key count overflow"))?;
            self.require_shape(&sampler["output"],width,Some(cnt),&loc)?;
            let ts=self.read(inp)?.0;
            if !ts.iter().all(|v|v.is_finite())||ts.windows(2).any(|p|p[0]>p[1]){return Err(err(&loc,"key times must be finite and nondecreasing"));}
        }
        Ok(())
    }
}
