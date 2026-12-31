//! The owned GLB container and the single decoder for its embedded byte ranges.
use anyhow::{Context, Result};
use serde_json::Value;
use std::{error::Error, fmt, sync::OnceLock};

/// An input problem, distinct from I/O errors. The location is relative to the file.
#[derive(Debug)]
pub struct ReadError { pub location: String, pub reason: String }
impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { write!(f,"{}: {}", self.location,self.reason) }
}
impl Error for ReadError {}
fn bad(loc: &str, msg: impl Into<String>) -> anyhow::Error {
    ReadError { location: loc.to_owned(), reason: msg.into() }.into()
}
fn integer(x: &Value, loc: &str) -> Result<usize> {
    x.as_u64().and_then(|n| n.try_into().ok()).ok_or_else(||bad(loc,"expected a nonnegative byte count or index"))
}
fn offset(v: &Value, key: &str, loc: &str) -> Result<usize> {
    v.get(key).map(|x| integer(x,loc)).transpose().map(|x| x.unwrap_or(0))
}
fn take<'a>(data: &'a [u8], at: usize, len: usize, loc: &str) -> Result<&'a [u8]> {
    data.get(at..).and_then(|s|s.get(..len)).ok_or_else(||bad(loc,"cut short: byte range runs past the end"))
}
pub struct Glb { pub json: Value, pub bin: Vec<u8>, layouts: Vec<OnceLock<Layout>> }
struct Storage { at: usize, span: usize, stride: usize, width: usize, size: usize, ct: usize }
struct Layout { count: usize, comps: usize, normalized: Option<f64>, base: Option<Storage>, sparse: Option<(Storage,Storage)> }
fn component_size(ct:usize,loc:&str)->Result<usize>{
    match ct{5126|5125=>Ok(4),5123|5122=>Ok(2),5121|5120=>Ok(1),_=>Err(bad(loc,"unsupported component type"))}
}
/// Borrowed container for callers which only inspect the JSON or enforce their own file limits.
pub struct Chunks<'a>{pub json:&'a [u8],pub bin:Option<&'a [u8]>,pub trailing:bool}
pub fn chunks(bytes:&[u8])->Result<Chunks<'_>> {
        let word=|at| Ok::<_,anyhow::Error>(u32::from_le_bytes(take(bytes,at,4,"GLB header")?.try_into()?) as usize);
        if bytes.get(..4)!=Some(b"glTF") {return Err(bad("GLB header","not a GLB file"));}
        if word(4)?!=2 {return Err(bad("GLB header","unsupported glTF version"));}
        if word(8)?!=bytes.len() {return Err(bad("GLB header","GLB length header disagrees with file size"));}
        if bytes.get(16..20)!=Some(b"JSON"){return Err(bad("GLB","first chunk is not JSON"));}
        let jl=word(12)?;
        let chunk=take(bytes,20,jl,"GLB JSON chunk")?;

        let mut rest=&bytes[20+jl..];
        let mut bin=None;let mut trailing=false;
        while !rest.is_empty() {
            // A complete BIN followed by a few stray bytes remains readable.
            // Capture can still insist on a strictly complete container.
            if bin.is_some() && rest.len()<8 { trailing=true; break; }
            let hdr=take(rest,0,8,"GLB chunk header")?;
            let len=u32::from_le_bytes(hdr[..4].try_into()?) as usize;
            let payload=take(rest,8,len,"GLB chunk")?;
            if &hdr[4..]==b"BIN\0" {
                if bin.is_some(){return Err(bad("GLB","duplicate binary chunk"));}
                bin=Some(payload);
            }else if bin.is_none(){return Err(bad("GLB","second chunk is not BIN"));}else{trailing=true;}
            rest=&rest[8+len..];
        }
        Ok(Chunks{json:chunk,bin,trailing})
}
impl Glb {
    pub fn parse(bytes:&[u8])->Result<Self>{Self::from_chunks(chunks(bytes)?)}
    pub fn from_chunks(c:Chunks<'_>)->Result<Self>{
        let json:Value=serde_json::from_slice(c.json).map_err(|e|bad("GLB JSON chunk",e.to_string()))?;
        let bin=c.bin.unwrap_or_default().to_vec();
        let layouts=(0..json["accessors"].as_array().map_or(0,Vec::len)).map(|_|OnceLock::new()).collect();
        Ok(Self{json,bin,layouts})
    }
    /// Return explicitly counted bytes (e.g. images), bounded by the actual BIN. No URI is followed.
    pub fn view_bytes(&self, view: usize) -> Result<&[u8]> {
        let (start,v)=self.view_start(view)?;
        let loc=format!("buffer view {view}");
        take(&self.bin,start,integer(&v["byteLength"],&loc)?,&loc)
    }
    fn view_start(&self,view:usize)->Result<(usize,&Value)> {
        let loc=format!("buffer view {view}");
        let v=self.json["bufferViews"].get(view).ok_or_else(||bad(&loc,"missing buffer view"))?;
        let b=offset(v,"buffer",&loc)?;
        if b!=0 || self.json["buffers"][0].get("uri").is_some() {
            // A conventional fallback may legally coexist with meshopt.
            // Name missing embedded fallback only for the consumed view;
            // do not refuse a usable buffer or inspect unused resources.
            if v["extensions"].get("EXT_meshopt_compression").is_some() {
                return Err(bad(&loc,format!("EXT_meshopt_compression conventional fallback buffer {b} is not embedded; compression decoding is unsupported; export an uncompressed self-contained GLB")));
            }
            return Err(bad(&loc,format!("buffer {b} is stored outside the GLB's binary chunk; export one self-contained .glb file")));
        }
        let start=offset(v,"byteOffset",&loc)?;
        take(&self.bin,start,0,&loc)?; Ok((start,v))
    }
    fn layout(&self,id:usize)->Result<&Layout> {
        let slot=self.layouts.get(id).ok_or_else(||bad(&format!("accessor {id}"),"missing accessor"))?;
        if let Some(l)=slot.get(){return Ok(l);}
        let layout=self.compile(id)?;
        Ok(slot.get_or_init(||layout))
    }
    /// Resolve data spans (once per consumed accessor) without materializing its values.
    pub fn shape(&self,id:usize)->Result<(usize,usize)> {let l=self.layout(id)?;Ok((l.count,l.comps))}
    fn compile(&self, accessor: usize) -> Result<Layout> {
        let loc=format!("accessor {accessor}");
        let a=&self.json["accessors"][accessor];
        let count=integer(&a["count"],&loc)?;
        let comps=match a["type"].as_str(){Some("SCALAR")=>1,Some("VEC2")=>2,Some("VEC3")=>3,Some("VEC4")=>4,Some("MAT4")=>16,_=>return Err(bad(&loc,"unknown accessor type"))};
        let ct=integer(&a["componentType"],&loc)?;
        component_size(ct,&loc)?;
        let length=count.checked_mul(comps).ok_or_else(||bad(&loc,"component count overflow"))?;
        let storage=|at:&Value, ct:usize, count:usize, comps:usize|->Result<Storage>{
            let size=component_size(ct,&loc)?;
            let view=integer(&at["bufferView"],&loc)?;
            let (base,v)=self.view_start(view)?;
            let start=offset(at,"byteOffset",&loc)?;
            let width=size*comps;
            let stride=v.get("byteStride").map(|v|integer(v,&loc)).transpose()?.unwrap_or(width);
            if stride<width{return Err(bad(&loc,"buffer view stride is smaller than the element"));}
            let span=if count==0{0}else{(count-1).checked_mul(stride).and_then(|v|v.checked_add(width)).ok_or_else(||bad(&loc,"element span overflow"))?};
            // Ordinary readers use actual bytes: inaccurate buffer/view lengths
            // have historically not changed successfully decoded accessors.
            let at=base.checked_add(start).ok_or_else(||bad(&loc,"accessor offset overflow"))?;
            take(&self.bin,at,span,&format!("{loc} buffer view {view}"))?;
            Ok(Storage{at,span,stride,width,size,ct})
        };
        let base=if a.get("bufferView").is_some(){Some(storage(a,ct,count,comps)?)}
            else {if length>1<<27{return Err(bad(&loc,"accessor is too large"));}None};
        let sparse=if let Some(sp)=a.get("sparse") {
            let n=integer(&sp["count"],&loc)?;
            if n>count{return Err(bad(&loc,"sparse count exceeds its accessor count"));}
            let ict=integer(&sp["indices"]["componentType"],&loc)?;
            if ![5121,5123,5125].contains(&ict){return Err(bad(&loc,"sparse index must use an unsigned integer component"));}
            Some((storage(&sp["indices"],ict,n,1)?,storage(&sp["values"],ct,n,comps)?))
        }else{None};
        let normalized=if a["normalized"]==true && ct!=5126 {
            Some(match ct{5121=>255.,5120=>127.,5123=>65535.,5122=>32767.,_=>return Err(bad(&loc,"normalization requires byte or short components"))})
        }else{None};
        Ok(Layout{base,sparse,normalized,count,comps})
    }
    pub fn read(&self,accessor:usize)->Result<(Vec<f64>,usize)> {
        let l=self.layout(accessor)?;
        let values=|s:&Storage|->Result<Vec<f64>>{
            let data=self.bin.get(s.at..).and_then(|d|d.get(..s.span)).context("embedded buffer changed after load")?;
            let mut out=Vec::new();
            out.try_reserve_exact(data.len().div_ceil(s.stride)*(s.width/s.size)).context("decoded accessor does not fit in memory")?;
            for elem in data.chunks(s.stride) { for b in elem[..s.width].chunks_exact(s.size) {
                out.push(match s.ct {
                    5126=>f32::from_le_bytes(b.try_into()?) as f64,5125=>u32::from_le_bytes(b.try_into()?) as f64,
                    5123=>u16::from_le_bytes(b.try_into()?) as f64,5122=>i16::from_le_bytes(b.try_into()?) as f64,
                    5121=>b[0] as f64,_=>b[0] as i8 as f64,
                });
            }}
            Ok(out)
        };
        let mut out=match &l.base{Some(base)=>values(base)?,None=>vec![0.;l.count*l.comps]};
        if let Some((at,to))=&l.sparse{
            let (at,to)=(values(at)?,values(to)?);
            for (target,vals) in at.iter().zip(to.chunks_exact(l.comps)){
                let i=*target as usize;
                if i>=l.count{return Err(bad(&format!("accessor {accessor}"),format!("sparse accessor {accessor} overrides element {i} of {}",l.count)));}
                out[i*l.comps..(i+1)*l.comps].copy_from_slice(vals);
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
        if !n.is_object(){return Err(bad(&format!("node {i}"),"expected an object"));}
        for (key,size) in [("translation",3),("rotation",4),("scale",3),("matrix",16)] {
            if let Some(v)=n.get(key) {
                if !v.as_array().is_some_and(|a|a.len()==size && a.iter().all(|x|x.as_f64().is_some_and(f64::is_finite))){
                    return Err(bad(&format!("node {i} {key}"),format!("expected {size} finite components")));
                }
            }
        }
        if let Some(c)=n.get("children").filter(|c|!c.is_null()){
            let loc=format!("node {i} children");
            for v in c.as_array().ok_or_else(||bad(&loc,"expected an array"))? {
                let k=integer(v,&loc)?;
                if parents.get_mut(k).ok_or_else(||bad(&loc,"child index outside nodes"))?.replace(i).is_some(){
                    return Err(bad(&loc,format!("invalid hierarchy (a node may appear twice): node {k} has multiple parent references")));
                }
            }
        }
    }
    let mut pending:Vec<_>=parents.iter().enumerate().filter(|(_,p)|p.is_none()).map(|(i,_)|(i,1)).collect();
    let mut order=Vec::with_capacity(nodes.len());
    while let Some((i,depth))=pending.pop(){
        if max_depth.is_some_and(|d|depth>d){return Err(bad(&format!("node {i}"),"hierarchy exceeds capture depth limit"));}
        order.push(i);
        for c in nodes[i]["children"].as_array().into_iter().flatten(){pending.push((c.as_u64().unwrap() as usize,depth+1));}
    }
    if order.len()!=nodes.len(){return Err(bad("nodes","hierarchy contains a cycle"));}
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
        let g=Glb::parse(&crate::pack(&json,&bytes)).unwrap();
        assert_eq!(g.read(0).unwrap(),(vec![1.,0.,0.,1.,-1.,1.],2));
        assert_eq!(g.view_bytes(2).unwrap(),[128,127]);
        assert!(g.shape(1).unwrap_err().is::<ReadError>());
    }
    #[test]
    fn view_boundary_and_external_policy_are_local_to_the_consumed_view(){
        let j=json!({"buffers":[{"byteLength":3},{"uri":"unused.bin","byteLength":9}],
          "bufferViews":[{"buffer":0,"byteOffset":2,"byteLength":1},{"buffer":0,"byteOffset":3,"byteLength":1},{"buffer":1,"byteLength":1}]});
        let g=Glb::parse(&crate::pack(&j,&[1,2,3])).unwrap();
        assert_eq!(g.view_bytes(0).unwrap(),[3]);
        assert!(g.view_bytes(1).unwrap_err().is::<ReadError>());
        assert!(g.view_bytes(2).unwrap_err().is::<ReadError>());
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
        let g=Glb::parse(&crate::pack(&j,&f)).unwrap();
        assert_eq!(g.read(0).unwrap(),(vec![2.5],1));
        assert_eq!(g.view_bytes(0).unwrap(),&f[..3]);
        assert!(Glb::parse(&crate::pack(&j,&f[..3])).unwrap().shape(0).unwrap_err().is::<ReadError>());
        let mut j=j;j["bufferViews"][0].as_object_mut().unwrap().remove("byteLength");
        let g=Glb::parse(&crate::pack(&j,&f)).unwrap();
        assert_eq!(g.read(0).unwrap(),(vec![2.5],1));
        assert!(g.view_bytes(0).unwrap_err().is::<ReadError>());
    }

}
