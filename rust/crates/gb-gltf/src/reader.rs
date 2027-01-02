//! The owned GLB container and the single decoder for its embedded byte ranges.
use anyhow::{Context, Result};
use serde_json::{json,Value};
use std::sync::OnceLock;

/// Maximum decoded numeric/geometry working set for one materialization.
/// Raw GLB bytes and decoded f64 components have different widths.
pub const MAX_DECODED_BYTES: usize = crate::MAX_GLB_BYTES;

fn component_bytes(count: usize, comps: usize, loc: &str, limit: usize) -> Result<usize> {
    let bytes=count.checked_mul(comps).and_then(|n|n.checked_mul(std::mem::size_of::<f64>()))
        .ok_or_else(||bad("glb.decodedOverflow",loc,"Decoded accessor byte count overflow",Some(json!({"count":count,"components":comps})),json!({"maximumBytes":limit})))?;
    if bytes>limit {return Err(bad("glb.decodedBudget",loc,"Decoded accessor byte count exceeds limit",Some(json!(bytes)),json!({"maximum":limit})));}
    Ok(bytes)
}

/// The shared structured diagnostic type used for consumed GLB input.
pub type ReadError=gb_core::diagnostic::Diagnostic;
fn bad(code:&'static str, loc:&str, msg:impl Into<String>, received:Option<Value>, allowed:Value)->anyhow::Error {
    ReadError::error(code,"glb",loc,msg,received,allowed).into()
}
fn integer(x: Option<&Value>, loc: &str) -> Result<usize> {
    x.and_then(Value::as_u64).and_then(|n| n.try_into().ok()).ok_or_else(||bad("glb.integer",loc,"Expected a nonnegative byte count or index",x.cloned(),json!({"type":"integer","minimum":0,"maximum":usize::MAX,"required":true})))
}
fn offset(v: &Value, key: &str, loc: &str) -> Result<usize> {
    v.get(key).map(|x| integer(Some(x),&format!("{loc}/{key}"))).transpose().map(|x| x.unwrap_or(0))
}
fn take<'a>(data: &'a [u8], at: usize, len: usize, loc: &str) -> Result<&'a [u8]> {
    data.get(at..).and_then(|s|s.get(..len)).ok_or_else(||bad("glb.byteRange",loc,"Byte range runs past the end",Some(json!({"offset":at,"length":len})),json!({"maximumEnd":data.len()})))
}
pub struct Glb { pub json: Value, pub bin: Vec<u8>, layouts: Vec<OnceLock<Layout>> }
struct Storage { at: usize, span: usize, stride: usize, width: usize, size: usize, ct: usize }
struct Layout { count: usize, comps: usize, normalized: Option<f64>, base: Option<Storage>, sparse: Option<(Storage,Storage)> }
fn component_size(ct:usize,loc:&str)->Result<usize>{
    match ct{5126|5125=>Ok(4),5123|5122=>Ok(2),5121|5120=>Ok(1),_=>Err(bad("glb.componentType",loc,"Unsupported component type",Some(json!(ct)),json!({"enum":[5120,5121,5122,5123,5125,5126]})))}
}
/// Borrowed container for callers which only inspect the JSON or enforce their own file limits.
pub struct Chunks<'a>{pub json:&'a [u8],pub bin:Option<&'a [u8]>,pub trailing:bool}
pub fn chunks(bytes:&[u8])->Result<Chunks<'_>> {
        let word=|at| Ok::<_,anyhow::Error>(u32::from_le_bytes(take(bytes,at,4,"/header")?.try_into()?) as usize);
        if bytes.get(..4)!=Some(b"glTF") {return Err(bad("glb.magic","/header/magic","Not a GLB file",Some(json!(bytes.get(..4))),json!({"const":[103,108,84,70]})));}
        let version=word(4)?; if version!=2 {return Err(bad("glb.version","/header/version","Unsupported glTF version",Some(json!(version)),json!({"const":2})));}
        let declared=word(8)?; if declared!=bytes.len() {return Err(bad("glb.length","/header/length","GLB length header differs from file size",Some(json!(declared)),json!({"const":bytes.len()})));}
        if bytes.get(16..20)!=Some(b"JSON"){return Err(bad("glb.firstChunk","/chunks/0/type","First chunk is not JSON",Some(json!(bytes.get(16..20))),json!({"const":[74,83,79,78]})));}
        let jl=word(12)?;
        let chunk=take(bytes,20,jl,"/chunks/0")?;

        let mut rest=&bytes[20+jl..];
        let mut bin=None;let mut trailing=false;
        while !rest.is_empty() {
            // A complete BIN followed by a few stray bytes remains readable.
            // Capture can still insist on a strictly complete container.
            if bin.is_some() && rest.len()<8 { trailing=true; break; }
            let hdr=take(rest,0,8,"/chunks")?;
            let len=u32::from_le_bytes(hdr[..4].try_into()?) as usize;
            let payload=take(rest,8,len,"/chunks")?;
            if &hdr[4..]==b"BIN\0" {
                if bin.is_some(){return Err(bad("glb.duplicateBin","/chunks","Duplicate binary chunk",Some(json!(2)),json!({"maximum":1})));}
                bin=Some(payload);
            }else if bin.is_none(){return Err(bad("glb.secondChunk","/chunks/1/type","Second chunk is not BIN",Some(json!(&hdr[4..])),json!({"const":[66,73,78,0]})));}else{trailing=true;}
            rest=&rest[8+len..];
        }
        Ok(Chunks{json:chunk,bin,trailing})
}
impl Glb {
    pub fn parse(bytes:&[u8])->Result<Self>{Self::from_chunks(chunks(bytes)?)}
    pub fn from_chunks(c:Chunks<'_>)->Result<Self>{
        let bytes=20usize.checked_add(c.json.len()).and_then(|n|n.checked_add(c.bin.map_or(0,|b|b.len().saturating_add(8))))
            .ok_or_else(||bad("glb.chunkOverflow","/chunks","Embedded chunk byte count overflow",Some(json!({"json":c.json.len(),"bin":c.bin.map_or(0,|b|b.len())})),json!({"maximumBytes":crate::MAX_GLB_BYTES})))?;
        if bytes>crate::MAX_GLB_BYTES{return Err(bad("glb.chunkBudget","/chunks","Embedded chunk byte budget exceeded",Some(json!(bytes)),json!({"maximum":crate::MAX_GLB_BYTES})));}
        let json:Value=serde_json::from_slice(c.json).map_err(|e|bad("glb.invalidJson","/chunks/0","Invalid GLB JSON",Some(json!({"line":e.line(),"column":e.column()})),json!({"format":"JSON"})))?;
        let bin=c.bin.unwrap_or_default().to_vec();
        let layouts=(0..json["accessors"].as_array().map_or(0,Vec::len)).map(|_|OnceLock::new()).collect();
        Ok(Self{json,bin,layouts})
    }
    /// Return explicitly counted bytes (e.g. images), bounded by the actual BIN. No URI is followed.
    pub fn view_bytes(&self, view: usize) -> Result<&[u8]> {
        let (start,v)=self.view_start(view)?;
        let loc=format!("/bufferViews/{view}");
        take(&self.bin,start,integer(v.get("byteLength"),&format!("{loc}/byteLength"))?,&loc)
    }
    fn view_start(&self,view:usize)->Result<(usize,&Value)> {
        let loc=format!("/bufferViews/{view}");
        let v=self.json["bufferViews"].get(view).ok_or_else(||bad("glb.missingView",&loc,"Missing buffer view",Some(json!(view)),json!({"exclusiveMaximum":self.json["bufferViews"].as_array().map_or(0,Vec::len)})))?;
        let b=offset(v,"buffer",&loc)?;
        if b!=0 || self.json["buffers"][0].get("uri").is_some() {
            // A conventional fallback may legally coexist with meshopt.
            // Name missing embedded fallback only for the consumed view;
            // do not refuse a usable buffer or inspect unused resources.
            if v["extensions"].get("EXT_meshopt_compression").is_some() {
                return Err(bad("glb.meshoptFallback",&format!("{loc}/buffer"),"Compressed view has no stored conventional fallback",Some(json!(b)),json!({"const":0,"embedded":true})));
            }
            return Err(bad("glb.externalBuffer",&format!("{loc}/buffer"),"Buffer is outside the GLB binary chunk",Some(json!(b)),json!({"const":0,"embedded":true})));
        }
        let start=offset(v,"byteOffset",&loc)?;
        take(&self.bin,start,0,&loc)?; Ok((start,v))
    }
    fn layout(&self,id:usize)->Result<&Layout> {
        let slot=self.layouts.get(id).ok_or_else(||bad("glb.missingAccessor",&format!("/accessors/{id}"),"Missing accessor",Some(json!(id)),json!({"exclusiveMaximum":self.layouts.len()})))?;
        if let Some(l)=slot.get(){return Ok(l);}
        let layout=self.compile(id)?;
        Ok(slot.get_or_init(||layout))
    }
    /// Resolve data spans (once per consumed accessor) without materializing its values.
    pub fn shape(&self,id:usize)->Result<(usize,usize)> {let l=self.layout(id)?;Ok((l.count,l.comps))}
    fn compile(&self, accessor: usize) -> Result<Layout> {
        let loc=format!("/accessors/{accessor}");
        let a=&self.json["accessors"][accessor];
        let count=integer(a.get("count"),&format!("{loc}/count"))?;
        let comps=match a["type"].as_str(){Some("SCALAR")=>1,Some("VEC2")=>2,Some("VEC3")=>3,Some("VEC4")=>4,Some("MAT4")=>16,_=>return Err(bad("glb.accessorType",&format!("{loc}/type"),"Unknown accessor type",a.get("type").cloned(),json!({"enum":["SCALAR","VEC2","VEC3","VEC4","MAT4"]})))};
        let ct=integer(a.get("componentType"),&format!("{loc}/componentType"))?;
        component_size(ct,&format!("{loc}/componentType"))?;
        count.checked_mul(comps).ok_or_else(||bad("glb.componentOverflow",&loc,"Accessor component count overflow",Some(json!({"count":count,"components":comps})),json!({"maximumComponents":usize::MAX})))?;
        let storage=|at:&Value, ct:usize, count:usize, comps:usize|->Result<Storage>{
            let size=component_size(ct,&loc)?;
            let view=integer(at.get("bufferView"),&format!("{loc}/bufferView"))?;
            let (base,v)=self.view_start(view)?;
            let start=offset(at,"byteOffset",&loc)?;
            let width=size*comps;
            let stride=v.get("byteStride").map(|v|integer(Some(v),&format!("/bufferViews/{view}/byteStride"))).transpose()?.unwrap_or(width);
            if stride<width{return Err(bad("glb.stride",&format!("/bufferViews/{view}/byteStride"),"Buffer view stride is smaller than its element",Some(json!(stride)),json!({"minimum":width})));}
            let span=if count==0{0}else{(count-1).checked_mul(stride).and_then(|v|v.checked_add(width)).ok_or_else(||bad("glb.spanOverflow",&loc,"Accessor element span overflow",Some(json!({"count":count,"stride":stride,"width":width})),json!({"maximumBytes":usize::MAX})))?};
            // Ordinary readers use actual bytes: inaccurate buffer/view lengths
            // have historically not changed successfully decoded accessors.
            let at=base.checked_add(start).ok_or_else(||bad("glb.offsetOverflow",&loc,"Accessor offset overflow",Some(json!({"base":base,"offset":start})),json!({"maximumBytes":usize::MAX})))?;
            take(&self.bin,at,span,&format!("/bufferViews/{view}"))?;
            Ok(Storage{at,span,stride,width,size,ct})
        };
        let base=if a.get("bufferView").is_some(){Some(storage(a,ct,count,comps)?)}
            else {None};
        let sparse=if let Some(sp)=a.get("sparse") {
            let n=integer(sp.get("count"),&format!("{loc}/sparse/count"))?;
            if n>count{return Err(bad("glb.sparseCount",&format!("{loc}/sparse/count"),"Sparse count exceeds accessor count",Some(json!(n)),json!({"maximum":count})));}
            let ict=integer(sp["indices"].get("componentType"),&format!("{loc}/sparse/indices/componentType"))?;
            if ![5121,5123,5125].contains(&ict){return Err(bad("glb.sparseIndexType",&format!("{loc}/sparse/indices/componentType"),"Sparse index must use unsigned integer components",Some(json!(ict)),json!({"enum":[5121,5123,5125]})));}
            Some((storage(&sp["indices"],ict,n,1)?,storage(&sp["values"],ct,n,comps)?))
        }else{None};
        let normalized=if a["normalized"]==true && ct!=5126 {
            Some(match ct{5121=>255.,5120=>127.,5123=>65535.,5122=>32767.,_=>return Err(bad("glb.normalizedType",&format!("{loc}/componentType"),"Normalization requires byte or short components",Some(json!(ct)),json!({"enum":[5120,5121,5122,5123]})))})
        }else{None};
        Ok(Layout{base,sparse,normalized,count,comps})
    }
    /// Actual bytes needed for this accessor's returned f64 values, including
    /// zero-filled or sparse accessors. Shape lookup alone does not allocate.
    pub fn decoded_bytes(&self,accessor:usize)->Result<usize>{
        let l=self.layout(accessor)?;
        component_bytes(l.count,l.comps,&format!("/accessors/{accessor}"),MAX_DECODED_BYTES)
    }

    pub fn read(&self,accessor:usize)->Result<(Vec<f64>,usize)> {
        let l=self.layout(accessor)?;
        let loc=format!("/accessors/{accessor}");
        let count=self.decoded_bytes(accessor)? / std::mem::size_of::<f64>();
        let component=|b:&[u8],ct:usize|->Result<f64>{Ok(match ct {
            5126=>f32::from_le_bytes(b.try_into()?) as f64,5125=>u32::from_le_bytes(b.try_into()?) as f64,
            5123=>u16::from_le_bytes(b.try_into()?) as f64,5122=>i16::from_le_bytes(b.try_into()?) as f64,
            5121=>b[0] as f64,_=>b[0] as i8 as f64,
        })};
        let data=|s:&Storage|->Result<&[u8]>{
            self.bin.get(s.at..).and_then(|d|d.get(..s.span)).context("embedded buffer changed after load")
        };
        let mut out=Vec::new();
        out.try_reserve_exact(count).with_context(||format!("{loc}: decoded accessor does not fit in memory"))?;
        if let Some(base)=&l.base {
            for elem in data(base)?.chunks(base.stride) {
                for b in elem[..base.width].chunks_exact(base.size) {out.push(component(b,base.ct)?);}
            }
        }else{out.resize(count,0.);}
        // Decode sparse rows directly into their destination. Never retain an
        // expanded f64 copy of both the indices and values beside the base.
        if let Some((at,to))=&l.sparse{
            for (idx,vals) in data(at)?.chunks(at.stride).zip(data(to)?.chunks(to.stride)){
                let i=component(&idx[..at.size],at.ct)? as usize;
                if i>=l.count{return Err(bad("glb.sparseIndex",&format!("{loc}/sparse/indices"),"Sparse index exceeds accessor count",Some(json!(i)),json!({"exclusiveMaximum":l.count})));}
                for (k,b) in vals[..to.width].chunks_exact(to.size).enumerate() {out[i*l.comps+k]=component(b,to.ct)?;}
            }
        }
        if let Some(most)=l.normalized {for v in &mut out{*v=(*v/most).max(-1.);}}
        Ok((out,l.comps))
    }
}

/// Parse the hierarchy once, with parent-before-child order. The optional depth
/// limit is a caller policy (capture); ordinary scene readers have no depth cap.
pub fn hierarchy(doc:&Value,max_depth:Option<usize>)->Result<(Vec<Option<usize>>,Vec<usize>)>{
    let nodes=doc["nodes"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut parents=vec![None;nodes.len()];
    for (i,n) in nodes.iter().enumerate() {
        if !n.is_object(){return Err(bad("glb.nodeType",&format!("/nodes/{i}"),"Expected node object",Some(json!(n)),json!({"type":"object"})));}
        for (key,size) in [("translation",3),("rotation",4),("scale",3),("matrix",16)] {
            if let Some(v)=n.get(key) {
                if !v.as_array().is_some_and(|a|a.len()==size && a.iter().all(|x|x.as_f64().is_some_and(f64::is_finite))){
                    return Err(bad("glb.nodeTransform",&format!("/nodes/{i}/{key}"),"Node transform has invalid component count or type",Some(v.clone()),json!({"type":"array","minItems":size,"maxItems":size,"items":{"type":"number"}})));
                }
            }
        }
        if let Some(c)=n.get("children").filter(|c|!c.is_null()){
            let loc=format!("/nodes/{i}/children");
            for v in c.as_array().ok_or_else(||bad("glb.childrenType",&loc,"Children must be an array",Some(c.clone()),json!({"type":"array"})))? {
                let k=integer(Some(v),&loc)?;
                if parents.get_mut(k).ok_or_else(||bad("glb.childIndex",&loc,"Child index exceeds node count",Some(json!(k)),json!({"exclusiveMaximum":nodes.len()})))?.replace(i).is_some(){
                    return Err(bad("glb.multipleParents",&loc,"Node has multiple parent references",Some(json!(k)),json!({"maximumParentCount":1})));
                }
            }
        }
    }
    let mut pending:Vec<_>=parents.iter().enumerate().filter(|(_,p)|p.is_none()).map(|(i,_)|(i,1)).collect();
    let mut order=Vec::with_capacity(nodes.len());
    while let Some((i,depth))=pending.pop(){
        if max_depth.is_some_and(|d|depth>d){return Err(bad("glb.hierarchyDepth",&format!("/nodes/{i}"),"Hierarchy exceeds capture depth limit",Some(json!(depth)),json!({"maximum":max_depth})));}
        order.push(i);
        for c in nodes[i]["children"].as_array().into_iter().flatten(){pending.push((c.as_u64().unwrap() as usize,depth+1));}
    }
    if order.len()!=nodes.len(){return Err(bad("glb.hierarchyCycle","/nodes","Hierarchy contains a cycle",Some(json!({"ordered":order.len(),"nodes":nodes.len()})),json!({"acyclic":true})));}
    Ok((parents,order))
}

#[cfg(test)]
mod tests{
    use super::*;
    use serde_json::json;
    #[test]
    fn interleaved_signed_normalized_with_sparse_override(){
        let mut bytes=vec![127,0,9,0,127,9,0,0,9];
        bytes.extend([2,128,127]);
        let json=json!({"buffers":[{"byteLength":12}],
            "bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":8,"byteStride":3},
                           {"buffer":0,"byteOffset":9,"byteLength":1},{"buffer":0,"byteOffset":10,"byteLength":2}],
            "accessors":[{"componentType":5120,"normalized":true,"type":"VEC2","count":3,"bufferView":0,
                "sparse":{"count":1,"indices":{"componentType":5121,"bufferView":1},"values":{"bufferView":2}}}]});
        let g=Glb::parse(&crate::pack(&json,&bytes).unwrap()).unwrap();
        assert_eq!(g.read(0).unwrap(),(vec![1.,0.,0.,1.,-1.,1.],2));
        assert_eq!(g.view_bytes(2).unwrap(),[128,127]);
        assert!(g.shape(1).unwrap_err().is::<ReadError>());
    }
    #[test]
    fn view_boundary_and_external_policy_are_local_to_the_consumed_view(){
        let j=json!({"buffers":[{"byteLength":3},{"uri":"unused.bin","byteLength":9}],
          "bufferViews":[{"buffer":0,"byteOffset":2,"byteLength":1},{"buffer":0,"byteOffset":3,"byteLength":1},{"buffer":1,"byteLength":1}]});
        let g=Glb::parse(&crate::pack(&j,&[1,2,3]).unwrap()).unwrap();
        assert_eq!(g.view_bytes(0).unwrap(),[3]);
        assert!(g.view_bytes(1).unwrap_err().is::<ReadError>());
        assert!(g.view_bytes(2).unwrap_err().is::<ReadError>());
    }
    #[test]
    fn small_metadata_cannot_allocate_a_huge_decoded_accessor() {
        let j=json!({"accessors":[{"type":"MAT4","componentType":5126,"count":4_194_305}]});
        let g=Glb::parse(&crate::pack(&j,&[]).unwrap()).unwrap();
        assert_eq!(g.shape(0).unwrap(),(4_194_305,16));
        let e=g.read(0).unwrap_err();
        let d=e.downcast_ref::<ReadError>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("glb.decodedBudget","/accessors/0"));
        assert_eq!(d.received,Some(json!(536871040)));
        assert_eq!(d.allowed["maximum"],536870912);
        // Count-only boundary tests exercise byte width without allocating.
        assert_eq!(component_bytes(2,4,"accessor",64).unwrap(),64);
        assert!(component_bytes(3,4,"accessor",64).is_err());
        assert!(component_bytes(usize::MAX,16,"accessor",64).is_err());
    }
    #[test]
    fn ordinary_depth_and_capture_depth_are_separate(){
        let mut nodes:Vec<_>=(0..80).map(|i|json!({"children":[i+1]})).collect();nodes.push(json!({}));
        let doc=json!({"nodes":nodes});
        let (parents,order)=hierarchy(&doc,None).unwrap();
        assert_eq!(parents[80],Some(79));assert_eq!(order,(0..81).collect::<Vec<_>>());
        assert!(hierarchy(&doc,Some(64)).is_err());
    }
    #[test]
    fn actual_accessor_bounds_and_explicit_image_counts_are_distinct() {
        let j=json!({"buffers":[{}],"bufferViews":[{"byteLength":3}],
            "accessors":[{"bufferView":0,"type":"SCALAR","componentType":5126,"count":1}]});
        let f=2.5f32.to_le_bytes();
        let g=Glb::parse(&crate::pack(&j,&f).unwrap()).unwrap();
        assert_eq!(g.read(0).unwrap(),(vec![2.5],1));
        assert_eq!(g.view_bytes(0).unwrap(),&f[..3]);
        assert!(Glb::parse(&crate::pack(&j,&f[..3]).unwrap()).unwrap().shape(0).unwrap_err().is::<ReadError>());
        let mut j=j;j["bufferViews"][0].as_object_mut().unwrap().remove("byteLength");
        let g=Glb::parse(&crate::pack(&j,&f).unwrap()).unwrap();
        assert_eq!(g.read(0).unwrap(),(vec![2.5],1));
        assert!(g.view_bytes(0).unwrap_err().is::<ReadError>());
    }

}
