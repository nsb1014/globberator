//! Native, deterministic binary FBX 7.4 export from generic glTF.
use anyhow::{bail, ensure, Context, Result};
use gb_gltf::{Glb, hierarchy};
use serde_json::{Value,json};
use std::collections::{BTreeMap,BTreeSet};
use crate::Limits;
mod motion;
mod mesh;
mod material;
#[cfg(test)]
mod skin_motion_tests;

pub(super) enum P { I(i32), L(i64), D(f64), F(f32), S(String), R(Vec<u8>), IA(Vec<i32>), LA(Vec<i64>), DA(Vec<f64>), FA(Vec<f32>) }
pub(super) struct N { name: &'static str, props: Vec<P>, children: Vec<N> }
impl N {
    pub(super) fn new(name:&'static str,props:Vec<P>)->Self {Self{name,props,children:vec![]}}
    pub(super) fn with(name:&'static str,props:Vec<P>,children:Vec<N>)->Self {Self{name,props,children}}
    fn size(&self)->Result<usize>{
        let mut len=13usize.checked_add(self.name.len()).context("FBX node header overflow")?;
        for p in &self.props {len=len.checked_add(p.size()?).context("FBX node size overflow")?;}
        for n in &self.children {len=len.checked_add(n.size()?).context("FBX node size overflow")?;}
        if !self.children.is_empty(){len=len.checked_add(13).context("FBX node terminator overflow")?;}
        Ok(len)
    }
    fn write(&self,out:&mut Vec<u8>)->Result<()>{
        let start=out.len(); let end=start.checked_add(self.size()?).context("FBX offset overflow")?;
        let property_bytes=self.props.iter().try_fold(0usize,|n,p|->Result<usize>{n.checked_add(p.size()?).context("FBX property length overflow")})?;
        out.extend(u32::try_from(end)?.to_le_bytes());
        out.extend(u32::try_from(self.props.len())?.to_le_bytes());
        out.extend(u32::try_from(property_bytes)?.to_le_bytes());
        out.push(u8::try_from(self.name.len())?); out.extend(self.name.as_bytes());
        for p in &self.props{p.write(out)?;}
        for n in &self.children{n.write(out)?;}
        if !self.children.is_empty(){out.extend([0u8;13]);}
        ensure!(out.len()==end,"FBX node offset miscalculation");Ok(())
    }
}
impl P {
    fn size(&self)->Result<usize>{
        let (prefix,count,width)=match self{
            P::I(_)|P::F(_)=>(1,1,4),P::L(_)|P::D(_)=>(1,1,8),
            P::S(s)=>(5,s.len(),1),P::R(s)=>(5,s.len(),1),
            P::IA(a)=>(13,a.len(),4),P::LA(a)=>(13,a.len(),8),P::DA(a)=>(13,a.len(),8),P::FA(a)=>(13,a.len(),4),
        };
        count.checked_mul(width).and_then(|v|v.checked_add(prefix)).context("FBX property size overflow")
    }
    fn write(&self,o:&mut Vec<u8>)->Result<()>{
        fn bytes(o:&mut Vec<u8>,tag:u8,b:&[u8])->Result<()>{o.push(tag);o.extend(u32::try_from(b.len())?.to_le_bytes());o.extend(b);Ok(())}
        macro_rules! array {($tag:expr,$a:expr,$w:expr)=>{{o.push($tag);o.extend(u32::try_from($a.len())?.to_le_bytes());o.extend(0u32.to_le_bytes());o.extend(u32::try_from($a.len().checked_mul($w).context("FBX array overflow")?)?.to_le_bytes());for v in $a{o.extend(v.to_le_bytes());}}}}
        match self{
            P::I(v)=>{o.push(b'I');o.extend(v.to_le_bytes());},P::L(v)=>{o.push(b'L');o.extend(v.to_le_bytes());},
            P::F(v)=>{o.push(b'F');o.extend(v.to_le_bytes());},P::D(v)=>{o.push(b'D');o.extend(v.to_le_bytes());},
            P::S(v)=>bytes(o,b'S',v.as_bytes())?,P::R(v)=>bytes(o,b'R',v)?,
            P::IA(a)=>array!(b'i',a,4),P::LA(a)=>array!(b'l',a,8),P::FA(a)=>array!(b'f',a,4),P::DA(a)=>array!(b'd',a,8),
        };Ok(())
    }
}
pub(super) fn s(v:&str)->P{P::S(v.into())}
pub(super) fn objname(name:&str,kind:&str)->P{P::S(format!("{name}\0\x01{kind}"))}
pub(super) fn oo(child:i64,parent:i64)->N{N::new("C",vec![s("OO"),P::L(child),P::L(parent)])}
pub(super) fn op(child:i64,parent:i64,property:&str)->N{N::new("C",vec![s("OP"),P::L(child),P::L(parent),s(property)])}
pub(super) fn id(next:&mut i64)->i64{let a=*next;*next+=1;a}
pub(super) fn p(name:&str,ty:&str,sub:&str,flags:&str,values:Vec<P>)->N{let mut v=vec![s(name),s(ty),s(sub),s(flags)];v.extend(values);N::new("P",v)}
pub(super) fn prop_vec(name:&str,ty:&str,value:[f64;3])->N{p(name,ty,"","A",value.into_iter().map(P::D).collect())}
pub(super) fn prop_num(name:&str,value:f64)->N{p(name,"double","Number","A",vec![P::D(value)])}
fn integer(name:&str,value:i32)->N{p(name,"int","Integer","",vec![P::I(value)])}
pub(super) fn list<'a>(v:&'a Value,key:&str)->Result<&'a [Value]>{match v.get(key){None=>Ok(&[]),Some(a)=>a.as_array().map(Vec::as_slice).with_context(||format!("{key} must be an array"))}}
pub(super) fn index(v:&Value,loc:&str)->Result<usize>{v.as_u64().and_then(|n|usize::try_from(n).ok()).with_context(||format!("{loc}: expected nonnegative index"))}
pub(super) fn indexed<'a>(v:&'a Value,key:&str,i:usize)->Result<&'a Value>{list(v,key)?.get(i).with_context(||format!("{key}[{i}] missing"))}
pub(super) fn read(glb:&Glb,a:&Value,comps:usize,count:usize,loc:&str)->Result<Vec<f64>>{
    let i=index(a,loc)?;ensure!(glb.shape(i)?==(count,comps),"{loc}: expected {count} rows of {comps}");
    let (v,_)=glb.read(i)?;ensure!(v.iter().all(|x|x.is_finite()),"{loc}: nonfinite data");Ok(v)
}
pub(super) fn vecn<const K:usize>(v:&Value,def:[f64;K])->Result<[f64;K]>{
    if v.is_null(){return Ok(def)}let a=v.as_array().context("expected numeric array")?;
    ensure!(a.len()==K,"expected {K} components"); let mut r=def;
    for (n,val) in r.iter_mut().zip(a){*n=val.as_f64().filter(|x|x.is_finite()).context("nonfinite component")?;}
    Ok(r)
}
pub(super) type Mat=[f64;16];
const IDENTITY:Mat=[1.,0.,0.,0.,0.,1.,0.,0.,0.,0.,1.,0.,0.,0.,0.,1.];
pub(super) fn mul(a:Mat,b:Mat)->Mat{std::array::from_fn(|i|{let c=i/4;let r=i%4;(0..4).map(|k|a[k*4+r]*b[c*4+k]).sum()})}
pub(super) fn inverse(a:Mat)->Result<Mat>{
    let mut m=[[0.;8];4];for r in 0..4{for c in 0..4{m[r][c]=a[c*4+r]}m[r][r+4]=1.;}
    for c in 0..4{
        let k=(c..4).max_by(|&i,&j|m[i][c].abs().total_cmp(&m[j][c].abs())).unwrap();m.swap(k,c);
        let d=m[c][c];ensure!(d.abs()>1e-14,"singular bind matrix");
        for x in &mut m[c]{*x/=d;} let row=m[c];
        for r in 0..4{if r!=c{let f=m[r][c];for j in 0..8{m[r][j]-=f*row[j];}}}
    }
    let res:Mat=std::array::from_fn(|i|m[i%4][i/4+4]);ensure!(res.iter().all(|x|x.is_finite()),"nonfinite inverse bind matrix");Ok(res)
}
fn quat_matrix(q:[f64;4])->Mat{let [x,y,z,w]=q;[
  1.-2.*(y*y+z*z),2.*(x*y+w*z),2.*(x*z-w*y),0.,
  2.*(x*y-w*z),1.-2.*(x*x+z*z),2.*(y*z+w*x),0.,
  2.*(x*z+w*y),2.*(y*z-w*x),1.-2.*(x*x+y*y),0.,0.,0.,0.,1.]}
pub(super) fn quat_to_euler(q:[f64;4])->[f64;3]{
    let m=quat_matrix(q);let y=(-m[2]).clamp(-1.,1.).asin();
    let (x,z)=if y.cos().abs()>1e-8{(m[6].atan2(m[10]),m[1].atan2(m[0]))}else{((-m[9]).atan2(m[5]),0.)};
    [x.to_degrees(),y.to_degrees(),z.to_degrees()]
}
pub(super) fn rest_trs(n:&Value)->Result<([f64;3],[f64;4],[f64;3])>{
    if n.get("matrix").is_none(){
        let t=vecn(&n["translation"],[0.;3])?;let mut q=vecn(&n["rotation"],[0.,0.,0.,1.])?;let scale=vecn(&n["scale"],[1.;3])?;
        let norm=q.iter().map(|x|x*x).sum::<f64>().sqrt();ensure!((norm-1.).abs()<1e-3,"node rotation is not a unit quaternion");for x in &mut q{*x/=norm;}
        return Ok((t,q,scale));
    }
    ensure!(n.get("translation").is_none()&&n.get("rotation").is_none()&&n.get("scale").is_none(),"matrix and TRS cannot coexist");
    let m=vecn(&n["matrix"],IDENTITY)?;ensure!(m[3]==0.&&m[7]==0.&&m[11]==0.&&m[15]==1.,"projective node matrix is unsupported");
    let mut scale:[f64;3]=std::array::from_fn(|i|(0..3).map(|j|m[i*4+j]*m[i*4+j]).sum::<f64>().sqrt());
    ensure!(scale.iter().all(|x|*x>1e-12),"singular node matrix cannot be decomposed");
    let mut r=m;for c in 0..3{for i in 0..3{r[c*4+i]/=scale[c];}}
    let det=r[0]*(r[5]*r[10]-r[9]*r[6])-r[4]*(r[1]*r[10]-r[9]*r[2])+r[8]*(r[1]*r[6]-r[5]*r[2]);
    ensure!((det.abs()-1.).abs()<1e-6,"node matrix shear cannot be represented");
    for a in 0..3{for b in a+1..3{ensure!((0..3).map(|i|r[a*4+i]*r[b*4+i]).sum::<f64>().abs()<1e-6,"node matrix shear cannot be represented");}}
    if det<0.{scale[0]= -scale[0];for x in &mut r[0..3]{*x= -*x;}}
    let tr=r[0]+r[5]+r[10];
    let q=if tr>0.{let d=(tr+1.).sqrt()*2.;[(r[6]-r[9])/d,(r[8]-r[2])/d,(r[1]-r[4])/d,d/4.]}
    else if r[0]>r[5]&&r[0]>r[10]{let d=(1.+r[0]-r[5]-r[10]).sqrt()*2.;[d/4.,(r[4]+r[1])/d,(r[8]+r[2])/d,(r[6]-r[9])/d]}
    else if r[5]>r[10]{let d=(1.+r[5]-r[0]-r[10]).sqrt()*2.;[(r[4]+r[1])/d,d/4.,(r[9]+r[6])/d,(r[8]-r[2])/d]}
    else{let d=(1.+r[10]-r[0]-r[5]).sqrt()*2.;[(r[8]+r[2])/d,(r[9]+r[6])/d,d/4.,(r[1]-r[4])/d]};
    Ok(([m[12],m[13],m[14]],q,scale))
}
fn trs_matrix(t:[f64;3],q:[f64;4],scale:[f64;3])->Mat{let mut m=quat_matrix(q);for c in 0..3{for i in 0..3{m[c*4+i]*=scale[c];}}m[12..15].copy_from_slice(&t);m}
// Source-indexed limitations: kind and reason are fixed at the call site,
// never inferred from display names. Context and feature identify actual
// occurrences, including identical display names on different source items.
#[derive(Default)]
pub(super) struct Notes {
    rows:BTreeMap<(&'static str,String,Option<String>),(&'static str,String)>
}
impl Notes {
    pub(super) fn record(&mut self,kind:&'static str,reason:&'static str,context:impl Into<String>,feature:Option<&str>,detail:impl Into<String>){
        self.rows.entry((kind,context.into(),feature.map(str::to_owned))).or_insert_with(||(reason,detail.into()));
    }
    fn into_report(self)->(Vec<String>,Vec<Value>){
        let mut details=Vec::new();
        let mut groups=BTreeMap::<&str,(&str,usize,BTreeMap<String,usize>)>::new();
        for ((kind,context,feature),(reason,detail)) in self.rows {
            details.push(format!("{context}: {detail}"));
            let group=groups.entry(kind).or_insert_with(||(reason,0,BTreeMap::new()));
            group.1+=1;
            if let Some(feature)=feature{*group.2.entry(feature).or_default()+=1;}
        }
        let kinds=groups.into_iter().map(|(kind,(reason,count,features))|{
            let mut row=json!({"kind":kind,"reason":reason,"count":count});
            if !features.is_empty(){row["features"]=json!(features);}
            row
        }).collect();
        (details,kinds)
    }
}
struct Scene<'a>{glb:&'a Glb, limits:&'a Limits, model_ids:Vec<i64>, global:Vec<Mat>, objects:Vec<N>, connections:Vec<N>, next_id:i64, notes:Notes, morph_ids:Vec<Vec<i64>>, vertices:usize,corners:usize,morph_rows:usize,morph_corner_rows:usize,estimated_bytes:usize,targets:usize, image_bytes:usize,image_budget:crate::textures::Budget<'a>,texture_count:usize, material_ids:BTreeMap<usize,i64>, video_ids:BTreeMap<usize,i64>}
impl Scene<'_>{
    fn account(&mut self,rows:usize,width:usize)->Result<()>{
        let n=rows.checked_mul(width).context("FBX working-array size overflow")?;
        self.estimated_bytes=self.estimated_bytes.checked_add(n).context("FBX working-array size overflow")?;
        ensure!(self.estimated_bytes<=self.limits.max_memory_bytes,"FBX working-array estimate exceeds memory limit");Ok(())
    }
    fn next(&mut self)->i64{id(&mut self.next_id)}
    fn note(&mut self,kind:&'static str,reason:&'static str,context:impl Into<String>,detail:impl Into<String>){self.notes.record(kind,reason,context,None,detail)}
    fn note_feature(&mut self,kind:&'static str,reason:&'static str,context:impl Into<String>,feature:&str,detail:impl Into<String>){self.notes.record(kind,reason,context,Some(feature),detail)}
}
#[derive(Debug,Clone)]
pub struct FbxWriteResult{pub fbx:Vec<u8>,pub report:Value}
/// Convert a self-contained GLB without changing the source bytes. The report
/// names interchange approximations and omissions; malformed or unsupported
/// geometry/rigging which cannot be represented is rejected.
pub fn write_fbx_bytes(bytes:&[u8],limits:&Limits,hz:f64)->Result<FbxWriteResult>{
    write_fbx_impl(bytes,limits,Some(hz))
}
/// Choose the first standard frame rate (24, 25, 30, 50, 60) which
/// represents every source animation key; use 30 if none fits or no keys exist.
pub fn write_fbx_bytes_auto(bytes:&[u8],limits:&Limits)->Result<FbxWriteResult>{
    write_fbx_impl(bytes,limits,None)
}
fn write_fbx_impl(bytes:&[u8],limits:&Limits,hz:Option<f64>)->Result<FbxWriteResult>{
    crate::validate_limits(limits)?;
    ensure!(bytes.len()<=limits.max_file_bytes,"GLB exceeds input byte limit");
    let glb=Glb::parse(bytes)?;let doc=&glb.json;
    let hz=match hz {Some(hz)=>hz,None=>motion::source_rate(&glb,limits)?};
    ensure!(hz.is_finite()&&hz>=1.&&hz<=limits.max_sample_rate_hz,"invalid FBX animation frame rate");
    ensure!(doc["asset"]["version"].as_str()==Some("2.0"),"expected glTF 2.0");
    for b in list(doc,"buffers")?{ensure!(b.get("uri").is_none(),"external/data-URI GLB buffers unsupported");}
    for e in list(doc,"extensionsRequired")?{bail!("required glTF extension unsupported: {e}");}
    let mut ctx=Scene{glb:&glb,limits,model_ids:vec![],global:vec![],objects:vec![],connections:vec![],next_id:1000,notes:Notes::default(),morph_ids:vec![],vertices:0,corners:0,morph_rows:0,morph_corner_rows:0,estimated_bytes:0,targets:0,image_bytes:0,image_budget:crate::textures::Budget::new(limits),texture_count:0,material_ids:BTreeMap::new(), video_ids:BTreeMap::new()};
    ctx.note("consumerCompatibility","Consumer compatibility has not been independently verified","export","Maya, Unity and Unreal Engine compatibility has not been independently verified");
    for e in list(doc,"extensionsUsed")? {
        let name=e.as_str().context("extensionsUsed entry must be a string")?;
        ctx.note_feature("gltfExtension","Only core glTF fallback is exported","extensionsUsed",name,format!("glTF extension {name} not reproduced; only its core fallback is exported"));
    }
    if doc.get("extras").is_some(){ctx.note("applicationMetadata","Application metadata is not represented","glTF","glTF application metadata is not represented in FBX");}
    let nodes=list(doc,"nodes")?; let (parents,order)=hierarchy(doc,Some(limits.max_node_depth as usize))?;
    ensure!(nodes.len()<=limits.max_expanded_vertices,"too many scene nodes");ctx.account(nodes.len(),2048)?;
    let scenes=list(doc,"scenes")?;let mut selected=vec![false;nodes.len()];
    if scenes.is_empty(){selected.fill(true);}else{
        let chosen=doc.get("scene").map(|v|index(v,"scene")).transpose()?.unwrap_or(0);
        let scene=scenes.get(chosen).context("default scene missing")?;
        for root in list(scene,"nodes")?{let i=index(root,"scene root")?;ensure!(i<nodes.len()&&parents[i].is_none(),"invalid scene root");selected[i]=true;}
        for &i in &order{if let Some(p)=parents[i]{selected[i]=selected[p];}}
        if scenes.len()>1||selected.iter().any(|x|!*x){ctx.note("sceneSelection","Only the default scene is exported","scenes","Only the default scene is exported; non-selected scenes/nodes are not represented");}
    }
    ctx.model_ids=selected.iter().map(|on|if *on{id(&mut ctx.next_id)}else{0}).collect();
    ctx.global=vec![IDENTITY;nodes.len()];ctx.morph_ids=vec![vec![];nodes.len()];
    let mut joint_nodes=BTreeSet::new();
    for (i,node) in nodes.iter().enumerate(){if !selected[i]{continue}if let Some(k)=node.get("skin"){
        ensure!(node.get("mesh").is_some(),"skin node must reference a mesh");let skin=indexed(doc,"skins",index(k,"skin")?)?;
        for j in list(skin,"joints")?{let j=index(j,"joint")?;ensure!(j<nodes.len()&&selected[j],"skin joint lies outside default scene");joint_nodes.insert(j);}
    }}
    ensure!(joint_nodes.len()<=limits.max_bones,"skin exceeds bone limit");
    for &i in &order{if !selected[i]{continue}let n=&nodes[i];let (t,q,sc)=rest_trs(n).with_context(||format!("nodes[{i}]"))?;
        let m=trs_matrix(t,q,sc);ctx.global[i]=parents[i].map(|parent|mul(ctx.global[parent],m)).unwrap_or(m);
        ensure!(ctx.global[i].iter().all(|x|x.is_finite()),"nonfinite global node transform");
        let model=ctx.model_ids[i];let parent=parents[i].map(|j|ctx.model_ids[j]).unwrap_or(0);
        let name=n["name"].as_str().map(str::to_owned).unwrap_or_else(||format!("Node_{i}"));
        ensure!(!name.contains('\0'),"node name contains a zero byte");
        let kind=if n.get("mesh").is_some(){"Mesh"}else if joint_nodes.contains(&i){"LimbNode"}else{"Null"};
        ctx.objects.push(N::with("Model",vec![P::L(model),objname(&name,"Model"),s(kind)],vec![
            N::new("Version",vec![P::I(232)]),N::with("Properties70",vec![],vec![
            prop_vec("Lcl Translation","Lcl Translation",t),prop_vec("Lcl Rotation","Lcl Rotation",quat_to_euler(q)),prop_vec("Lcl Scaling","Lcl Scaling",sc),
            p("RotationOrder","enum","","",vec![P::I(0)]),p("InheritType","enum","","",vec![P::I(1)])]),N::new("Shading",vec![P::I(1)]),N::new("Culling",vec![s("CullingOff")])]));
        ctx.connections.push(oo(model,parent));
        if joint_nodes.contains(&i)&&kind!="Mesh"{let attr=ctx.next();ctx.objects.push(N::with("NodeAttribute",vec![P::L(attr),objname(&name,"NodeAttribute"),s("LimbNode")],vec![N::new("TypeFlags",vec![s("Skeleton")])]));ctx.connections.push(oo(attr,model));}
        if n.get("camera").is_some(){ctx.note("camera","Cameras are not reproduced",format!("nodes[{i}].camera"),format!("nodes[{i}].camera is not reproduced"));}
        if n.get("extras").is_some(){ctx.note("applicationMetadata","Application metadata is not represented",format!("nodes[{i}].extras"),format!("nodes[{i}].extras is not reproduced"));}
    }
    for (i,n) in nodes.iter().enumerate(){if selected[i]&&n.get("mesh").is_some(){mesh::emit(&mut ctx,i,n)?;}}
    motion::emit(&glb,&ctx.model_ids,&ctx.morph_ids,limits,hz,&mut ctx.objects,&mut ctx.connections,&mut ctx.next_id,&mut ctx.notes)?;
    let clip_names=list(doc,"animations")?.iter().enumerate().map(|(i,a)|a["name"].as_str().filter(|s|!s.is_empty()).map(str::to_owned).unwrap_or_else(||format!("clip_{i}"))).collect::<Vec<_>>();
    let mut definition_counts=BTreeMap::<&str,usize>::new();for obj in &ctx.objects{*definition_counts.entry(obj.name).or_default()+=1;}
    let mut definitions=vec![N::new("Version",vec![P::I(100)]),N::new("Count",vec![P::I(i32::try_from(ctx.objects.len())?)])];
    for (kind,count) in definition_counts{definitions.push(N::with("ObjectType",vec![s(kind)],vec![N::new("Count",vec![P::I(i32::try_from(count)?)])]))}
    let roots=vec![N::with("FBXHeaderExtension",vec![],vec![N::new("FBXHeaderVersion",vec![P::I(1003)]),N::new("FBXVersion",vec![P::I(7400)]),N::new("Creator",vec![s("Globberator")])]),
    N::with("GlobalSettings",vec![],vec![N::new("Version",vec![P::I(1000)]),N::with("Properties70",vec![],vec![
        // FBX FrontAxis/Sign describe the third basis axis (not camera forward).
        // ufbx right_handed_y_up is +X, +Y, +Z. A negative front sign
        // declares a left-handed scene and forces geometry mirroring.
        integer("UpAxis",1),integer("UpAxisSign",1),integer("FrontAxis",2),integer("FrontAxisSign",1),integer("CoordAxis",0),integer("CoordAxisSign",1),
        prop_num("UnitScaleFactor",100.),prop_num("OriginalUnitScaleFactor",100.),p("TimeMode","enum","","",vec![P::I(14)]),prop_num("CustomFrameRate",hz)])]),
    N::with("Documents",vec![],vec![N::new("Count",vec![P::I(1)]),N::with("Document",vec![P::L(1),s("Scene"),s("Scene")],vec![N::with("Properties70",vec![],vec![]),N::new("RootNode",vec![P::L(0)])])]),
    N::with("Definitions",vec![],definitions),N::with("Objects",vec![],ctx.objects),N::with("Connections",vec![],ctx.connections)];
    let fbx=encode(&roots,limits.max_output_bytes.min(512*1024*1024))?;
    let motion_measurement=motion::measure(&glb,&fbx,&ctx.model_ids,&ctx.morph_ids,limits,hz).unwrap_or_else(|e|json!({"maxVertexError":null,"reason":format!("optional probe unavailable: {e}")}));
    let (limitations,limitation_kinds)=ctx.notes.into_report();
    Ok(FbxWriteResult{report:json!({"format":"FBX binary 7400","bytes":fbx.len(),"nodes":selected.iter().filter(|x|**x).count(),"vertices":ctx.vertices,"triangleCorners":ctx.corners,"morphTargets":ctx.targets,"frameRate":hz,"clips":clip_names,"materials":ctx.material_ids.len(),"textures":ctx.texture_count,"embeddedImages":ctx.video_ids.len(),"skinJoints":joint_nodes.len(),"motionMeasurement":motion_measurement,"limitations":limitations,"limitationKinds":limitation_kinds}),fbx})
}
fn encode(roots:&[N],limit:usize)->Result<Vec<u8>>{
    // Standard 7.4 footer: null record, file ID, alignment, reserved zero,
    // repeated version, zero padding and terminal magic.
    let payload=roots.iter().try_fold(27usize,|n,r|->Result<usize>{n.checked_add(r.size()?).context("FBX size overflow")})?;
    let pre=payload.checked_add(13+16).context("FBX footer overflow")?;
    let pad=(16-pre%16)%16;let total=pre.checked_add(pad+4+4+120+16).context("FBX size overflow")?;
    ensure!(total<=limit,"FBX output requires {total} bytes; limit is {limit}");
    let mut out=Vec::new();out.try_reserve_exact(total).context("allocate bounded FBX output")?;
    out.extend(b"Kaydara FBX Binary  \0\x1a\0");out.extend(7400u32.to_le_bytes());
    for root in roots{root.write(&mut out)?;}
    out.extend([0u8;13]);out.extend([0xfa,0xbc,0xab,0x09,0xd0,0xc8,0xd4,0x66,0xb1,0x76,0xfb,0x83,0x1c,0xf7,0x26,0x7e]);out.resize(out.len()+pad+4,0);
    out.extend(7400u32.to_le_bytes());out.extend([0u8;120]);out.extend([0xf8,0x5a,0x8c,0x6a,0xde,0xf5,0xd9,0x7e,0xec,0xe9,0x0c,0xe3,0x75,0x8f,0x29,0x0b]);ensure!(out.len()==total,"FBX footer length mismatch");Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn limitation_kinds_count_source_occurrences_not_display_names_or_repeated_calls(){
        let mut notes=Notes::default();
        for context in ["meshes[0].primitives[0]","meshes[1].primitives[0]","meshes[1].primitives[0]"]{
            notes.record("meshAttribute","Mesh attribute is not reproduced",context,Some("TANGENT"),"same:display:name attribute TANGENT is not reproduced");
        }
        notes.record("meshAttribute","Mesh attribute is not reproduced","meshes[0].primitives[0]",Some("_DETAIL"),"same:display:name attribute _DETAIL is not reproduced");
        let (details,kinds)=notes.into_report();
        assert_eq!(details.len(),3);
        assert_eq!(kinds.len(),1);
        assert_eq!(kinds[0]["kind"],"meshAttribute");
        assert_eq!(kinds[0]["count"],3);
        assert_eq!(kinds[0]["features"]["TANGENT"],2);
        assert_eq!(kinds[0]["features"]["_DETAIL"],1);
        assert!(details.iter().any(|s|s.contains("meshes[0].primitives[0]")&&s.contains("same:display:name")));
        assert!(details.iter().any(|s|s.contains("meshes[1].primitives[0]")&&s.contains("same:display:name")));
    }

    use super::*;
    fn pack(doc:&Value,bin:&[u8])->Vec<u8>{
        let mut json=serde_json::to_vec(doc).unwrap();while json.len()%4!=0{json.push(b' ')}
        let mut buf=bin.to_vec();while buf.len()%4!=0{buf.push(0)}
        let mut out=b"glTF".to_vec();out.extend(2u32.to_le_bytes());out.extend(((28+json.len()+buf.len()) as u32).to_le_bytes());
        out.extend((json.len() as u32).to_le_bytes());out.extend(b"JSON");out.extend(json);
        out.extend((buf.len() as u32).to_le_bytes());out.extend(b"BIN\0");out.extend(buf);out
    }
    #[test]
    fn deterministic_triangle_hierarchy_roundtrip(){
        let verts:[f32;9]=[0.,0.,0.,1.,0.,0.,0.,1.,0.];
        let normals:[f32;9]=[0.,0.,1.,0.,0.,1.,0.,0.,1.];
        let uv:[f32;6]=[0.,0.,1.,0.,0.,1.];
        let color:[f32;12]=[1.,0.,0.,1.,0.,1.,0.,1.,0.,0.,1.,1.];
        let bin=verts.into_iter().chain(normals).chain(uv).chain(color).flat_map(f32::to_le_bytes).collect::<Vec<_>>();
        let doc=json!({"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"name":"Parent","translation":[2,3,4],"children":[1]},{"name":"Triangle","mesh":0,"translation":[0,0,1]}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1,"TEXCOORD_0":2,"COLOR_0":3},"material":0}]}],"materials":[{"pbrMetallicRoughness":{"baseColorFactor":[0.25,0.5,0.75,1],"metallicFactor":0,"roughnessFactor":1}}],
            "buffers":[{"byteLength":bin.len()}],"bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":36},{"buffer":0,"byteOffset":72,"byteLength":24},{"buffer":0,"byteOffset":96,"byteLength":48}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"},{"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"},{"bufferView":2,"componentType":5126,"count":3,"type":"VEC2"},{"bufferView":3,"componentType":5126,"count":3,"type":"VEC4"}]});
        let src=pack(&doc,&bin);let lim=Limits::default();let a=write_fbx_bytes(&src,&lim,30.).unwrap();let b=write_fbx_bytes(&src,&lim,30.).unwrap();
        assert_eq!(&a.fbx[..23],b"Kaydara FBX Binary  \0\x1a\0");assert_eq!(a.fbx,b.fbx);assert_eq!(a.report["vertices"],3);
        let raw=ufbx::load_memory(&a.fbx,ufbx::LoadOpts::default()).unwrap();
        assert_eq!(raw.settings.axes.right,ufbx::CoordinateAxis::PositiveX);
        assert_eq!(raw.settings.axes.up,ufbx::CoordinateAxis::PositiveY);
        assert_eq!(raw.settings.axes.front,ufbx::CoordinateAxis::PositiveZ);
        let round=crate::read_fbx_bytes(&a.fbx,&lim).unwrap();assert_eq!(round.report["source"]["originalUnitMeters"].as_f64(),Some(1.));let glb=Glb::parse(&round.glb).unwrap();
        assert_eq!(list(&glb.json,"meshes").unwrap().len(),1);
        let nodes=list(&glb.json,"nodes").unwrap();
        let parent=nodes.iter().find(|n|n["name"]=="Parent").unwrap();
        let tr=vecn(&parent["translation"],[0.;3]).unwrap();assert!((tr[0]-2.).abs()<1e-5);
        let prim=&glb.json["meshes"][0]["primitives"][0]["attributes"];
        assert!(prim.get("NORMAL").is_some()&&prim.get("TEXCOORD_0").is_some()&&prim.get("COLOR_0").is_some());
        let (p,_)=glb.read(index(&prim["POSITION"],"pos").unwrap()).unwrap();assert_eq!(p.len(),9);for expected in [[0.,0.,0.],[1.,0.,0.],[0.,1.,0.]] {assert!(p.chunks_exact(3).any(|v|v.iter().zip(expected).all(|(a,b)|(a-b).abs()<1e-5)),"expected position {expected:?}, got {p:?}");}
        let mut tiny=lim.clone();tiny.max_output_bytes=28;assert!(write_fbx_bytes(&src,&tiny,30.).is_err());
    }

    #[test]
    fn skinned_morph_with_nonidentity_bind_roundtrip(){
        for rotated in [false,true] {
        let position=[0f32,0.,0.,1.,0.,0.,0.,1.,0.];
        let morph=[0f32,0.,0.,0.,0.,0.25,0.,0.,0.];
        let weights=[1f32,0.,0.,0.,1.,0.,0.,0.,1.,0.,0.,0.];
        // The joint is translated +2 and the mesh +1. The rotated case
        // additionally applies +90 degrees about Z to the joint; its source
        // IBM is the inverse of that rotation followed by mesh translation.
        // Hard-code both matrices so the test is independent of the writer's
        // matrix multiplication order.
        let ibm=if rotated {[0f32,-1.,0.,0.,1.,0.,0.,0.,0.,0.,1.,0.,0.,1.,0.,1.]}else{[1f32,0.,0.,0.,0.,1.,0.,0.,0.,0.,1.,0.,-1.,0.,0.,1.]};
        let q=if rotated {[0.,0.,std::f64::consts::FRAC_1_SQRT_2,std::f64::consts::FRAC_1_SQRT_2]}else{[0.,0.,0.,1.]};
        let joint_world=if rotated {[0.,1.,0.,0.,-1.,0.,0.,0.,0.,0.,1.,0.,2.,0.,0.,1.]}else{[1.,0.,0.,0.,0.,1.,0.,0.,0.,0.,1.,0.,2.,0.,0.,1.]};
        let mesh_world=[1.,0.,0.,0.,0.,1.,0.,0.,0.,0.,1.,0.,1.,0.,0.,1.];
        let mut bin=position.into_iter().chain(morph).chain(weights).chain(ibm).flat_map(f32::to_le_bytes).collect::<Vec<_>>();
        let joint_offset=bin.len();bin.extend([0u8;12]);
        let doc=json!({"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0,1]}],
            "nodes":[{"name":"Bone","translation":[2,0,0],"rotation":q},{"name":"SkinMesh","mesh":0,"skin":0,"translation":[1,0,0]}],
            "skins":[{"joints":[0],"inverseBindMatrices":3}],"meshes":[{"weights":[0.5],"extras":{"targetNames":["Flex"]},"primitives":[{"attributes":{"POSITION":0,"JOINTS_0":4,"WEIGHTS_0":2},"targets":[{"POSITION":1}]}]}],
            "buffers":[{"byteLength":bin.len()}],"bufferViews":[{"buffer":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":36},{"buffer":0,"byteOffset":72,"byteLength":48},{"buffer":0,"byteOffset":120,"byteLength":64},{"buffer":0,"byteOffset":joint_offset,"byteLength":12}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"},{"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"},{"bufferView":2,"componentType":5126,"count":3,"type":"VEC4"},{"bufferView":3,"componentType":5126,"count":1,"type":"MAT4"},{"bufferView":4,"componentType":5121,"count":3,"type":"VEC4"}]});
        let lim=Limits::default();let out=write_fbx_bytes(&pack(&doc,&bin),&lim,30.).unwrap();
        let raw=ufbx::load_memory(&out.fbx,ufbx::LoadOpts::default()).unwrap();
        let cluster=raw.skin_clusters.iter().next().expect("one skin cluster");
        let assert_matrix=|actual:[f64;16],expected:[f64;16],label:&str|{
            assert!(actual.iter().zip(expected).all(|(a,b)|(a-b).abs()<1e-5),"{label}: expected {expected:?}, got {actual:?}");
        };
        assert_matrix(crate::matrix_to_col_major_f64(&cluster.geometry_to_bone),ibm.map(f64::from),"raw mesh-to-bone");
        assert_matrix(crate::matrix_to_col_major_f64(&cluster.bind_to_world),joint_world,"raw bone bind world");
        assert_matrix(crate::matrix_to_col_major_f64(&cluster.geometry_to_world),mesh_world,"raw skinned world at bind (joint * IBM)");
        let round=crate::read_fbx_bytes(&out.fbx,&lim).unwrap();let glb=Glb::parse(&round.glb).unwrap();
        let j=index(&glb.json["skins"][0]["inverseBindMatrices"],"IBM").unwrap();let (m,_)=glb.read(j).unwrap();assert_matrix(m.try_into().unwrap(),ibm.map(f64::from),"reimport IBM");
        let mesh=&glb.json["meshes"][0];let t=index(&mesh["primitives"][0]["targets"][0]["POSITION"],"morph").unwrap();let (d,_)=glb.read(t).unwrap();assert!(d.chunks_exact(3).any(|r|r[0].abs()<1e-5&&r[1].abs()<1e-5&&(r[2]-0.25).abs()<1e-5),"expected +Z morph delta, got {d:?}");
        assert!((mesh["weights"][0].as_f64().unwrap()-0.5).abs()<1e-5);
        }
    }
    #[test]
    fn matrix_shear_rejected_but_signed_trs_supported(){
        let (_,q,s)=rest_trs(&json!({"matrix":[-2,0,0,0,0,3,0,0,0,0,4,0,1,2,3,1]})).unwrap();
        assert_eq!(s,[-2.,3.,4.]);assert_eq!(q,[0.,0.,0.,1.]);
        assert!(rest_trs(&json!({"matrix":[1,0,0,0,0.2,1,0,0,0,0,1,0,0,0,0,1]})).is_err());
    }
}
