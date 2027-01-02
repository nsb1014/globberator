//! Opt-in diagnostic views of an actual recipe preview or the selected GLB
//! scene/LOD. Measurements and their pictures share the same posed triangles.
use anyhow::{ensure, Context, Result};
use gb_core::math::*;
use gb_render::{Camera, Image, Options, RenderMesh, Scene};
use serde_json::{json,Value};
use std::{collections::{BTreeSet,HashSet},path::Path};
use crate::render::{RenderArgs,Source};

#[derive(Clone,Debug)]
pub struct ShowArgs {
    pub mode:String,
    pub time:Option<f64>,
    pub between:Option<[String;2]>,
}

/// One optional measurement per rendered face, in the exact mesh/face order.
/// None is unmeasured, not zero. Priority ranks sampled poses, not the asset.
pub(crate) struct Measurement {
    pub values:Vec<Vec<Option<f64>>>,
    pub priority:f64,
    pub peak:Option<(usize,usize)>,
    pub summary:Value,
    pub units:String,
    /// Faces to leave out of the close-up because they cover the peak.
    pub cover:Option<Vec<Vec<bool>>>,
}
struct Samples { times:Vec<f64>, candidates:usize, method:&'static str }
const MAX_SAMPLES:usize=513;

fn sample_times(src:&Source, clip:Option<&str>, show:&ShowArgs)->Result<Samples> {
    ensure!(["stretch","overlap","floor","pieces"].contains(&show.mode.as_str()),
        "unknown --show {:?}; use stretch, overlap, floor or pieces",show.mode);
    if let Some([a,b])=&show.between {
        ensure!(show.mode=="overlap" && !a.is_empty() && !b.is_empty(),
            "--between requires --show overlap and two part names (use the same name for self-overlap)");
    }
    let Some(clip)=clip else {
        ensure!(show.time.is_none(),"--time requires --clip");
        return Ok(Samples{times:vec![0.],candidates:1,method:"rest"});
    };
    let duration=src.duration(clip)?;
    ensure!(duration.is_finite()&&duration>=0.,"clip {clip:?} has invalid duration {duration}");
    if let Some(t)=show.time {
        ensure!(t.is_finite() && t>=0. && t<=duration+1e-7,
            "--time {t} is outside clip {clip:?} (0 through {duration} seconds)");
        return Ok(Samples{times:vec![t.min(duration)],candidates:1,method:"explicit time"});
    }
    if show.mode=="pieces" {
        return Ok(Samples{times:vec![0.],candidates:1,method:"rest-topology component IDs on clip time zero"});
    }
    let mut keys=match src {
        Source::Asset{clips,..}=>clips.iter().find(|c| c.name==clip)
            .context("selected preview clip unavailable")?.times.iter().map(|&t|t as f64).collect::<Vec<_>>(),
        Source::Glb{glb,..}=>{
            let a=glb.glb.json["animations"].as_array().into_iter().flatten()
                .find(|a|a["name"].as_str()==Some(clip)).context("selected animation unavailable")?;
            let mut seen=HashSet::new();
            let mut keys=Vec::new();
            for sampler in a["samplers"].as_array().context("animation samplers missing")? {
                let index=sampler["input"].as_u64().context("invalid animation input index")? as usize;
                if seen.insert(index) { keys.extend(glb.glb.read(index)?.0); }
            }
            keys
        }
    };
    ensure!(!keys.is_empty()&&keys.iter().all(|t|t.is_finite()&&*t>=0.),
        "clip {clip:?} has no finite nonnegative key times");
    keys.sort_by(f64::total_cmp);
    keys.dedup();
    // Include the actual keys and intervening midpoints, not the render strip.
    let mut times=keys.clone();
    times.extend(keys.windows(2).map(|w|w[0]+(w[1]-w[0])*0.5));
    times.sort_by(f64::total_cmp);
    times.dedup();
    let candidates=times.len();
    if candidates>MAX_SAMPLES {
        // Deterministic coverage, preserving both endpoints. Disclose omitted
        // candidate count; this is not a continuous clearance guarantee.
        times=(0..MAX_SAMPLES).map(|i| times[((i as u128)*(candidates-1) as u128/(MAX_SAMPLES-1) as u128) as usize]).collect();
    }
    Ok(Samples { times,candidates,method:"actual clip keys and adjacent midpoints (bounded, deterministic subset if needed)" })
}

// Use the exact preview/export renderer skin, omitting scene objects supplied
// by --scene-recipe: those are context, not faces of the selected asset.
fn scene(src:&Source, clip:Option<&str>, t:f64)->Result<Scene> {
    match src {
        Source::Asset{asset,clips,..}=>{
            let c=clip.map(|n|clips.iter().find(|c|c.name==n).with_context(||format!("no clip {n}"))).transpose()?;
            gb_render::from_asset(asset,c,t,None)
        }
        Source::Glb{glb,lod,..}=>glb.render_scene(*lod,clip,t,false)
    }
}
fn detail(src:&Source)->(String,Option<usize>) {
    match src {
        Source::Asset{asset,..}=> (match asset.report["voxel"].as_f64(){
            Some(v)=>format!("recipe preview voxel {v} (not exported LOD)"),
            None=>"recipe preview (dense posed geometry; not exported LOD)".into()
        },None),
        Source::Glb{glb,lod,..} if glb.native_render()=> (format!("GLB LOD {lod}"),Some(*lod)),
        Source::Glb{..}=>("GLB selected external scene (not an LOD)".into(),None)
    }
}
fn check_measure(s:&Scene,m:&Measurement)->Result<()> {
    ensure!(s.meshes.len()==m.values.len(),"diagnostic mesh count mismatch");
    for (mesh,row) in s.meshes.iter().zip(&m.values) {
        ensure!(mesh.indices.len()%3==0 && mesh.indices.len()/3==row.len() && mesh.positions.len()%3==0 &&
            mesh.indices.iter().all(|&v|(v as usize)<mesh.positions.len()/3),
            "diagnostic face count mismatch");
        ensure!(row.iter().flatten().all(|v|v.is_finite()),"diagnostic value is nonfinite");
    }
    if let Some(cover)=&m.cover {
        ensure!(cover.len()==m.values.len()&&cover.iter().zip(&m.values).all(|(c,v)|c.len()==v.len()),
            "diagnostic cover mask does not match rendered faces");
    }
    ensure!(m.priority.is_finite()&&m.priority>=0.,"invalid diagnostic sample priority");
    if let Some((i,j))=m.peak {
        ensure!(m.cover.as_ref().is_none_or(|c|c.get(i).and_then(|row|row.get(j))==Some(&false)),
            "diagnostic cover mask hides the measured peak");
        ensure!(m.values.get(i).and_then(|row|row.get(j)).is_some_and(Option::is_some),
            "diagnostic peak does not identify a measured face");
    }
    Ok(())
}

// Depth labels use five decimal places in the source units. A smaller
// value is below that display resolution: retain exact measurements, but
// don't turn floating-point floor contact into a full red heat map.
const DEPTH_DISPLAY_MIN:f64=0.000005;
const UNKNOWN:[u8;3]=[168,172,178];
const ZERO:[u8;3]=[228,228,226];
const WARM:[u8;3]=[224,30,34];
const COOL:[u8;3]=[20,76,226];
fn mix_rgb(a:[u8;3],b:[u8;3],t:f64)->[u8;3]{
    let t=t.clamp(0.,1.);
    [0,1,2].map(|i|(a[i] as f64+(b[i] as f64-a[i] as f64)*t).round() as u8)
}
fn component_color(id:f64)->[u8;3] {
    // A deterministic hue sequence, independent of the selected pose.
    let h=(id*0.6180339887498949).fract()*6.;
    let x=1.-(h.rem_euclid(2.)-1.).abs();
    let c=match h as u32 {0=>[1.,x,0.],1=>[x,1.,0.],2=>[0.,1.,x],
        3=>[0.,x,1.],4=>[x,0.,1.],_=>[1.,0.,x]};
    c.map(|v|(45.+v*180.).round() as u8)
}
struct Palette { max:f64, mode:String, units:String }
impl Palette {
    fn new(mode:&str,m:&Measurement)->Self {
        // Stretch has one fixed scale, half to double, so that one sliver can't wash out the
        // rest and two edits can be compared by eye.
        let raw=m.values.iter().flatten().flatten().map(|v|v.abs()).fold(0.,f64::max);
        let max=if mode=="stretch"{1.}else if matches!(mode,"floor"|"overlap")&&raw<DEPTH_DISPLAY_MIN{0.}else{raw};
        Self{mode:mode.into(),max,units:m.units.clone()}
    }
    fn color(&self,v:Option<f64>)->[u8;3] {
        let Some(v)=v else{return UNKNOWN};
        if self.mode=="pieces" {return component_color(v)}
        if self.max==0. {return ZERO}
        mix_rgb(ZERO,if v<0. {COOL}else{WARM},v.abs()/self.max)
    }
    fn report(&self)->Value {
        match self.mode.as_str() {
            "stretch"=>json!({"kind":"diverging", "minimum":-self.max,"maximum":self.max,
                "minimumRatio":2f64.powf(-self.max),"maximumRatio":2f64.powf(self.max),
                "units":self.units,"unknown":UNKNOWN,"compression":COOL,"neutral":ZERO,"extension":WARM,
                "saturatedBeyondEndpoints":true,"shading":"view-oriented brightness; hue encodes measured magnitude"}),
            "pieces"=>json!({"kind":"categorical component ID","units":self.units,"unknown":UNKNOWN,"shading":"view-oriented brightness"}),
            _=>json!({"kind":"depth","minimum":0.0,"maximum":self.max,"units":self.units,
                "unknown":UNKNOWN,"zero":ZERO,"maximumColor":WARM,"shading":"view-oriented brightness",
                "depthDisplayMinimum":DEPTH_DISPLAY_MIN})
        }
    }
    fn stops(&self, peak:Option<f64>)->Vec<([u8;3],String)> {
        let mut out=match self.mode.as_str() {
            "stretch" if self.max==0.=>vec![(ZERO,"1x".into())],
            "floor"|"overlap" if self.max==0.=>vec![(ZERO,"0".into())],
            "stretch"=>vec![(COOL,"0.5x or less".into()),(ZERO,"1x".into()),(WARM,"2x or more".into())],
            "pieces"=>peak.map(|id|vec![(component_color(id),format!("component {id:.0}"))]).unwrap_or_default(),
            _=>vec![(ZERO,"0".into()),(WARM,format!("{:.5} {}",self.max,self.units))]
        };
        out.push((UNKNOWN,if self.mode=="overlap" {"no depth found here"} else {"unmeasured"}.into()));out
    }
}

fn point(mesh:&RenderMesh,id:u32)->V3 {
    [0,1,2].map(|i|mesh.positions[id as usize*3+i] as f64)
}
fn face_points(mesh:&RenderMesh,f:usize)->[V3;3] {
    [0,1,2].map(|i|point(mesh,mesh.indices[3*f+i]))
}
fn center(tri:[V3;3])->V3 { scale(add(add(tri[0],tri[1]),tri[2]),1./3.) }
fn full_cam(lo:V3,hi:V3,target:V3,direction:V3,aspect:f64)->Camera {
    let mut dir=norm(direction);
    if dir[1].abs()>0.995 {dir=norm([0.02,dir[1],0.12]);}
    let d=gb_render::fit_box(lo,hi,target,dir,30.,aspect,0.88)
        .max(len(sub(hi,lo))*0.25).max(1e-6);
    Camera{eye:add(target,scale(dir,d)),target,fov_deg:30.,near:(d*0.005).max(1e-8),far:d*20.}
}

/// The worst patch, not the worst single triangle. Estimate the mean
/// magnitude around each corner, weighted by rest-face area and spread twice.
/// Weld exact rest-position duplicates (UV seams). Unmeasured faces have no
/// weight, and each observed absolute log2 ratio is capped at 4 for selection;
/// the raw directional extrema are retained in the diagnostic report.
fn patch_peak(rest:&Scene,m:&Measurement)->Option<(f64,(usize,usize))> {
    const CAP:f64=4.;
    let mut best:Option<(f64,(usize,usize))>=None;
    for (mi,(mesh,row)) in rest.meshes.iter().zip(&m.values).enumerate() {
        if row.iter().all(Option::is_none)||mesh.indices.len()/3!=row.len(){continue}
        let mut ids=std::collections::HashMap::new();
        let weld:Vec<usize>=mesh.positions.chunks_exact(3).map(|p|{let n=ids.len();*ids.entry([p[0].to_bits(),p[1].to_bits(),p[2].to_bits()]).or_insert(n)}).collect();
        let area:Vec<f64>=(0..row.len()).map(|f|{let t=face_points(mesh,f);0.5*len(cross(sub(t[1],t[0]),sub(t[2],t[0])))}).collect();
        let mut v:Vec<f64>=row.iter().map(|x|x.unwrap_or(0.).abs().min(CAP)).collect();
        for _ in 0..2 {
            let mut sum=vec![(0.,0.);ids.len()];
            for f in 0..v.len() {
                if row[f].is_none() || !area[f].is_finite() || area[f]<=0. {continue}
                for k in 0..3 {let c=&mut sum[weld[mesh.indices[3*f+k] as usize]];c.0+=v[f]*area[f];c.1+=area[f];}
            }
            v=(0..v.len()).map(|f|(0..3).map(|k|{let c=sum[weld[mesh.indices[3*f+k] as usize]];if c.1>0.{c.0/c.1}else{0.}}).sum::<f64>()/3.).collect();
        }
        for (f,x) in v.into_iter().enumerate() {if row[f].is_some()&&best.is_none_or(|b|x>b.0) {best=Some((x,(mi,f)));}}
    }
    best
}
fn choose_stretch_patch(rest:&Scene,m:&mut Measurement) {
    if let Some((x,p))=patch_peak(rest,m) {
        if let Some((mi,fi))=m.peak {
            m.summary["worstSingleTriangle"]=json!({"mesh":mi,"face":fi,
                "displayLog2Ratio":m.values[mi][fi],"rawRatios":m.summary["peakRatios"]});
        }
        let v=m.values[p.0][p.1];
        m.summary["patchSelection"]=json!({
            "averageAbsLog2Ratio":x,"capAbsLog2Ratio":4.0,"mesh":p.0,"face":p.1,
            "selectedTriangleDisplayLog2Ratio":v,"selectedTriangleDisplayRatio":v.map(|v|2f64.powf(v)),
            "weighting":"rest triangle area; two passes through corner averages, welded exact rest positions; unmeasured faces excluded"
        });
        m.priority=x;m.peak=Some(p);
    }
}

/// The same color, darker where the skin turns away, so that form can be seen.
fn lit(s:&Scene,colors:&[Vec<[u8;3]>],cam:&Camera)->Vec<Vec<[u8;3]>> {
    lit_with_offset(s,colors,cam,[0.25,0.7,0.1])
}
fn lit_with_offset(s:&Scene,colors:&[Vec<[u8;3]>],cam:&Camera,offset:V3)->Vec<Vec<[u8;3]>>{
    let view=norm(sub(cam.eye,cam.target));
    let light=norm(add(view,offset));
    s.meshes.iter().zip(colors).map(|(m,row)|row.iter().enumerate().map(|(f,c)|{
        let t=face_points(m,f);let mut n=norm(cross(sub(t[1],t[0]),sub(t[2],t[0])));
        if m.normals.len()==m.positions.len() {
            let a=(0..3).fold([0.;3],|a,k|{let i=m.indices[3*f+k] as usize*3;add(a,[0,1,2].map(|j|m.normals[i+j] as f64))});
            if len(a)>1e-6 {n=norm(a);}
        }
        let b=0.42+0.58*(0.5+0.5*dot(n,light)).powi(2);
        c.map(|v|(v as f64*b).round() as u8)
    }).collect()).collect()
}
fn without(s:&Scene,colors:&[Vec<[u8;3]>],cover:Option<&Vec<Vec<bool>>>)->(Scene,Vec<Vec<[u8;3]>>) {
    let mut meshes=s.meshes.clone();let mut out=colors.to_vec();
    if let Some(cover)=cover {for (i,m) in meshes.iter_mut().enumerate() {
        let keep=|f:&usize|!cover[i][*f];
        let n=m.indices.len()/3;
        m.indices=(0..n).filter(keep).flat_map(|f|[m.indices[3*f],m.indices[3*f+1],m.indices[3*f+2]]).collect();
        out[i]=(0..n).filter(keep).map(|f|colors[i][f]).collect();
    }}
    (Scene{meshes,joints:s.joints.clone()},out)
}

/// When a stretch witness is buried from every useful angle, keep a
/// small exact topological neighborhood of that posed face. This is an
/// explicitly isolated view, not a claim that the surrounding skin is absent.
/// Rest-position welds keep duplicated UV seam corners together.
fn local_patch(rest:&Scene,posed:&Scene,colors:&[Vec<[u8;3]>],peak:(usize,usize),rings:usize)
    ->(Scene,Vec<Vec<[u8;3]>>,usize,(V3,V3)) {
    let (mi,fi)=peak;
    let mut keep=HashSet::from([fi]);
    let r=&rest.meshes[mi];
    let p=&posed.meshes[mi];
    if r.indices==p.indices&&r.positions.len()==p.positions.len() {
        let key=|v:u32|[0,1,2].map(|k|{
            let x=r.positions[3*v as usize+k];if x==0.{0}else{x.to_bits()}
        });
        for _ in 0..rings {
            let corners:HashSet<_>=keep.iter().flat_map(|&f|r.indices[3*f..3*f+3].iter().copied()).map(|v|key(v)).collect();
            let mut next=keep.clone();
            for (f,tri) in r.indices.chunks_exact(3).enumerate() {
                if tri.iter().any(|&v|corners.contains(&key(v))){next.insert(f);}
                if next.len()>=512{break;}
            }
            if next.len()==keep.len(){break;}
            keep=next;
        }
    }
    let mut cover:Vec<Vec<bool>>=posed.meshes.iter().map(|m|vec![true;m.indices.len()/3]).collect();
    let mut lo=[f64::INFINITY;3];let mut hi=[f64::NEG_INFINITY;3];
    for &f in &keep {
        cover[mi][f]=false;
        for v in face_points(p,f) {for k in 0..3{lo[k]=lo[k].min(v[k]);hi[k]=hi[k].max(v[k]);}}
    }
    let pad=(len(sub(hi,lo))*0.08).max(1e-6);
    let (patch,colors)=without(posed,colors,Some(&cover));
    (patch,colors,keep.len(),(sub(lo,[pad;3]),add(hi,[pad;3])))
}

fn auto_camera(s:&Scene,tri:Option<[V3;3]>,frame:Option<(V3,V3)>,anchor:Option<V3>,aspect:f64,floor:bool)->Result<(Camera,bool)> {
    let (lo,hi)=frame.unwrap_or_else(||s.bounds());
    ensure!(lo.iter().chain(hi.iter()).all(|v|v.is_finite()),"diagnostic has no finite geometry bounds");
    let mid=lerp3(lo,hi,0.5);
    let target=if floor {[mid[0],0.,mid[2]]}else{mid};
    let Some(tri)=tri else {return Ok((full_cam(lo,hi,target,[1.,0.,0.],aspect),false))};
    let at=anchor.unwrap_or_else(||center(tri));
    let normal=norm(cross(sub(tri[1],tri[0]),sub(tri[2],tri[0])));
    // Conventional front/side/three-quarter angles first. A steep
    // alternate view is useful only if these cannot show the witness face.
    let ordinary=if floor {vec![[1.,0.,0.],[-1.,0.,0.],[0.,0.,1.],[0.,0.,-1.]]} else {
        vec![[1.,0.1,0.],[-1.,0.1,0.],[0.,0.12,1.],[0.,0.12,-1.],
             [0.8,0.35,0.8],[-0.8,0.35,0.8],[0.8,0.35,-0.8],[-0.8,0.35,-0.8]]
    };
    let alternate=if floor {vec![]}else{
        vec![normal,scale(normal,-1.),[0.12,0.85,0.25],[0.12,-0.85,0.25],
            [0.8,-0.5,0.8],[-0.8,-0.5,0.8],[0.8,-0.5,-0.8],[-0.8,-0.5,-0.8]]
    };
    let mut pos=Vec::new();let mut indices=Vec::new();
    for m in &s.meshes {
        let offset=u32::try_from(pos.len()/3).context("diagnostic camera vertex offset overflow")?;
        pos.extend_from_slice(&m.positions);
        for &v in &m.indices {indices.push(v.checked_add(offset).context("diagnostic camera index overflow")?);}
    }
    let bvh=gb_game::bvh::Bvh::new(&pos,&indices);
    let eps=(len(sub(hi,lo))*1e-5).max(1e-7);
    let visible=|cam:&Camera,p:V3|{
        let d=sub(p,cam.eye);let l=len(d);
        l>eps*2.&&bvh.raycast(cam.eye,scale(d,1./l),eps,l-eps).is_none()
    };
    let mut marked:Option<(f64,Camera,bool)>=None;
    let mut conventional:Option<(f64,Camera,bool)>=None;
    // Inset triangle sample points avoid calling a silhouette vertex visible
    // when the actual middle of its face is blocked.
    let probes=[at,lerp3(at,tri[0],0.6),lerp3(at,tri[1],0.6),lerp3(at,tri[2],0.6)];
    for (ordinary,dir) in ordinary.into_iter().map(|d|(true,d)).chain(alternate.into_iter().map(|d|(false,d))) {
        if len(dir)<1e-8 {continue}
        let cam=full_cam(lo,hi,target,dir,aspect);
        let midpoint=visible(&cam,at);
        let count=probes.iter().filter(|&&p|visible(&cam,p)).count();
        let face_on=dot(norm(sub(cam.eye,at)),normal).abs();
        let score=(if midpoint {10.}else{0.})+count as f64+face_on;
        let useful=midpoint&&count>=2&&face_on>=0.10;
        if ordinary&&useful&&conventional.as_ref().is_none_or(|(best,_,_)|score>*best){
            conventional=Some((score,cam,true));
        }
        if marked.as_ref().is_none_or(|(best,_,_)|score>*best){marked=Some((score,cam,midpoint));}
    }
    let (_,cam,visible)=conventional.or(marked).context("no diagnostic camera direction")?;
    Ok((cam,visible))
}
fn peak_names(src:&Source,s:&Scene,m:&Measurement)->Vec<String> {
    let mut out=BTreeSet::new();
    // Structured part names are already independent of the numeric witness.
    // Never append the composite "part A, part B, mesh M, face F" label.
    for n in m.summary["peakParts"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if !n.is_empty(){out.insert(n.to_owned());}
    }
    if let Some((mi,fi))=m.peak {
        if let Ok((name,parts))=crate::show_floor_pieces::review_peak_names(src,s,(mi,fi)){
            if parts.is_empty()&&out.is_empty() {
                // Foreign scenes can have a named node but no _REGION. The
                // attribution helper appends an exact numeric suffix.
                let suffix=format!(", mesh {mi}, face {fi}");
                let n=name.strip_suffix(&suffix).unwrap_or(&name);
                if !n.is_empty()&&n!=format!("mesh {mi}"){out.insert(n.to_owned());}
            }
            out.extend(parts.into_iter().filter(|p|!p.is_empty()));
        }
    }
    out.into_iter().collect()
}
fn json_point(v:&Value)->Option<V3>{
    let a=v.as_array()?;
    if a.len()!=3{return None}
    let p=[a[0].as_f64()?,a[1].as_f64()?,a[2].as_f64()?];
    p.iter().all(|v|v.is_finite()).then_some(p)
}
fn witness(s:&Scene,m:&Measurement,mode:&str,peak:(usize,usize))->(V3,&'static str) {
    let tri=face_points(&s.meshes[peak.0],peak.1);
    if mode=="floor" {
        return (*tri.iter().min_by(|a,b|a[1].total_cmp(&b[1])).unwrap(),"deepest face vertex")
    }
    if mode=="overlap" {
        let w=&m.summary["peakWitness"]["source"];
        if w["mesh"].as_u64()==Some(peak.0 as u64)&&w["triangle"].as_u64()==Some(peak.1 as u64){
            if let Some(p)=json_point(&w["point"]){return (p,"measured posed witness")}
        }
    }
    (center(tri),"measured triangle center")
}
struct Panel { label:String, image:Image }
pub(crate) struct Drawing { pub tiles:Vec<(String,Image)>,pub report:Value }
fn wrap(lines:&[String],max:usize)->Vec<String> {
    let mut out=Vec::new();
    for s in lines {
        let c:Vec<char>=s.chars().collect();
        if c.is_empty(){out.push(String::new());}
        else {for chunk in c.chunks(max.max(1)){out.push(chunk.iter().collect())}}
    }
    out
}
fn plain_ratio(v:f64)->String {
    if v==0.{return "0".into()}
    if v<0.1{return "LESS THAN 0.1".into()}
    if v>=1000.{return "OVER 1000".into()}
    format!("{v:.1}")
}
// Use the same absolute log-ratio comparison as the face measurement.
fn triangle_ratio_label(lo:f64,hi:f64)->String {
    let ratio=if hi.log2().abs()>=lo.log2().abs(){hi}else{lo};
    if ratio<1. {
        format!("WORST TRIANGLE: SQUEEZED TO {}X",plain_ratio(ratio))
    }else if ratio>1. {
        format!("WORST TRIANGLE: STRETCHED TO {}X",plain_ratio(ratio))
    }else{
        "WORST TRIANGLE: 1.0X (UNCHANGED LENGTH)".into()
    }
}
fn label_panels(panels:Vec<Panel>,meta:&[String],palette:&Palette,peak:Option<f64>)->Result<Vec<(String,Image)>> {
    let w=panels[0].image.w;let h=panels[0].image.h;
    let scale=if w>=480 {2}else{1};let line_h=8*scale+2;let cols=(w.saturating_sub(12)/(6*scale)).max(1);
    let lines:Vec<_>=panels.iter().map(|p|{
        let mut l=vec![p.label.clone()];l.extend(meta.iter().cloned());wrap(&l,cols)
    }).collect();
    let rows=lines.iter().map(Vec::len).max().unwrap_or(0);
    let swatches=palette.stops(peak);
    let legends:Vec<_>=swatches.iter().map(|(_,s)|wrap(std::slice::from_ref(s),cols.saturating_sub(4))).collect();
    let legend_rows=legends.iter().map(Vec::len).sum::<usize>();
    let header=(rows+legend_rows).checked_mul(line_h).and_then(|n|n.checked_add(16))
        .context("diagnostic header too tall")?;
    let height=h.checked_add(header).context("diagnostic image height overflow")?;
    gb_render::picture_size::picture(w,height,"diagnostic labeled view")?;
    gb_render::picture_size::sheet(w,height,panels.len(),panels.len().min(2),false)?;
    Ok(panels.into_iter().zip(lines).map(|(p,lines)|{
        let mut img=Image::new(w,height,[245,244,240]);let mut y=5;
        for l in lines {img.text(6,y,&l,scale,[25,25,25]);y+=line_h;}
        // Keep labels and actual literal colors in the same image.
        for ((c,_),ls) in swatches.iter().zip(&legends){
            img.fill(6,y,12*scale,(line_h-2).max(1),*c);
            for l in ls {img.text(6+16*scale,y,l,scale,[25,25,25]);y+=line_h;}
        }
        img.blit(&p.image,0,header);
        (p.label,img)
    }).collect())
}

/// Render a selected sample and its exact measured triangles once; camera
/// choice never performs another diagnostic evaluation.
pub(crate) fn draw(src:&Source,a:&RenderArgs,show:&ShowArgs)->Result<Drawing> {
    ensure!(a.width>=128&&a.height>=96,"--show view needs at least 128x96 pixels");
    gb_render::picture_size::raster(a.width,a.height,2)?;
    ensure!(a.heat_bone.is_none()&&!a.wire,"--show is incompatible with --bone and --wire");
    for v in &a.views {crate::render::validate_view(v,"show")?;}
    ensure!(a.views.len()<=16,"--show supports at most 16 requested views");
    let spec=sample_times(src,a.clip.as_deref(),show)?;let clip=a.clip.as_deref();
    let rest=scene(src,None,0.)?;
    ensure!(rest.meshes.iter().any(|m|!m.indices.is_empty()),"selected source has no triangles");
    let between=show.between.as_ref().map(|p|(p[0].as_str(),p[1].as_str()));
    let strain=if show.mode=="stretch"{Some(crate::strain::ShowRest::new(&rest)?)}else{None};
    let overlap=if show.mode=="overlap"{Some(crate::show_overlap::Prepared::new(src,&rest,between)?)}else{None};
    let mut best:Option<(f64,Scene,Measurement)>=None;
    let mut measured_samples=0usize;
    for &t in &spec.times {
        let posed=if clip.is_none(){Scene{meshes:rest.meshes.clone(),joints:rest.joints.clone()}}else{scene(src,clip,t)?};
        let m=match show.mode.as_str() {
            "stretch"=>strain.as_ref().unwrap().measure(&rest,&posed)?,
            "overlap"=>overlap.as_ref().unwrap().measure(&posed,clip,t)?,
            "floor"=>crate::show_floor_pieces::floor(src,&rest,&posed,clip,t,between)?,
            "pieces"=>crate::show_floor_pieces::pieces(src,&rest,&posed,clip,t,between)?,
            _=>unreachable!()
        };
        let mut m=m;
        check_measure(&posed,&m)?;
        if show.mode=="stretch" {choose_stretch_patch(&rest,&mut m);}
        let measured=m.values.iter().flatten().any(Option::is_some);
        measured_samples+=usize::from(measured);
        // Prefer an actual measured pose to a wholly unmeasured tie.
        let better=best.as_ref().is_none_or(|(_,_,old)|m.priority>old.priority ||
            (m.priority==old.priority&&measured&&!old.values.iter().flatten().any(Option::is_some)));
        if better{best=Some((t,posed,m));}
    }
    let (time,posed,m)=best.context("no diagnostic sample")?;
    let palette=Palette::new(&show.mode,&m);
    let colors:Vec<Vec<[u8;3]>>=m.values.iter().map(|row|row.iter().map(|&v|palette.color(v)).collect()).collect();
    let (source_detail,lod)=detail(src);
    let names=peak_names(src,&posed,&m);
    let raw_peak=m.peak.filter(|_|m.priority>0.||show.mode=="pieces");
    let sub_resolution=matches!(show.mode.as_str(),"floor"|"overlap")&&m.priority>0.&&m.priority<DEPTH_DISPLAY_MIN;
    let has_peak=raw_peak.filter(|_|!sub_resolution);
    let raw_witness=raw_peak.map(|p|witness(&posed,&m,&show.mode,p));
    let raw_value=raw_peak.and_then(|(i,j)|m.values[i][j]);
    let raw_peak_report=raw_peak.map(|(mesh,face)|json!({"mesh":mesh,"face":face,"value":raw_value,
        "point":raw_witness.map(|w|w.0),"pointKind":raw_witness.map(|w|w.1),"partNames":names}));
    let at=has_peak.and_then(|_|raw_witness.map(|w|w.0));
    let counterpart=has_peak.filter(|_|show.mode=="overlap").and_then(|_|json_point(&m.summary["peakWitness"]["target"]["point"]));
    let peak_value=has_peak.and_then(|_|raw_value);
    let peak=if sub_resolution{None}else{raw_peak_report.clone()};
    let n=1+usize::from(has_peak.is_some())+a.views.len();
    gb_render::picture_size::sheet(a.width,a.height,n,n.min(2),false)?;
    let aspect=a.width as f64/a.height as f64;let floor=show.mode=="floor";
    let tri=has_peak.map(|(i,j)|face_points(&posed.meshes[i],j));
    let (cam,visible)=auto_camera(&posed,tri,None,at,aspect,floor)?;
    let opts=Options{width:a.width,height:a.height,ground:false,shadows:false,..Default::default()};
    let (bare,bare_colors)=without(&posed,&colors,m.cover.as_ref());
    let hidden_count=if has_peak.is_some(){m.cover.as_ref().map_or(0,|rows|rows.iter().flatten().filter(|&&hide|hide).count())}else{0};
    let draw_on=|s:&Scene,c:&[Vec<[u8;3]>],cam:&Camera,level_floor:bool|->Result<Image>{
        let mut img=gb_render::raster::render_face_colors(&s.meshes,cam,&opts,&lit(s,c,cam))?;
        // The auto floor camera is level with y=0: the dashed line is the
        // exact projected reference plane, not an opaque floor that hides skin.
        if floor&&level_floor {let y=img.h/2;for x in 0..img.w {if (x/8)%2==0 {img.set(x,y,[28,28,28]);}}}
        if let Some(p)=counterpart {crate::inspect::ring(&mut img,cam,p,[255,152,38]);}
        if let Some(p)=at {crate::inspect::ring(&mut img,cam,p,[255,241,95]);}
        Ok(img)
    };
    let context=|cam:&Camera,level_floor:bool,close:bool|->Result<Image>{
        let (s,c)=if close {(&bare,&bare_colors)}else{(&posed,&colors)};
        draw_on(s,c,cam,level_floor)
    };
    let mut isolation=Value::Null;
    let mut panels=vec![Panel{label:if at.is_some()&&!visible{"auto context - ring is see-through".into()}else{"auto context".into()},
        image:context(&cam,floor,false)?}];
    if let (Some(p),Some(peak_face))=(at,has_peak) {
        let (lo,hi)=posed.bounds();let r=(len(sub(hi,lo))*0.09).max(1e-6);
        let (cam,seen)=auto_camera(&bare,tri,Some((sub(p,[r;3]),add(p,[r;3]))),at,aspect,false)?;
        let mut label="close-up".to_owned();
        if hidden_count>0 {
            let name=m.summary["hiddenCover"]["part"].as_str().unwrap_or("covering surface");
            if let Some(id)=m.summary["hiddenCover"]["component"].as_u64(){
                label.push_str(&format!(" - component {id} of {name} hidden ({hidden_count} faces)"));
            }else{label.push_str(&format!(" - {name} hidden ({hidden_count} faces)"));}
        }
        if !seen&&show.mode=="stretch" {
            // Do not leave a ring on the wrong side of an opaque head.
            // First isolate a small real rest-topology patch, aiming at its
            // posed faces. If folded even within the patch, isolate only the
            // selected triangle and label that fact.
            let (mut patch,mut pc,mut count,mut frame)=local_patch(&rest,&posed,&colors,peak_face,3);
            let (mut local_cam,mut local_seen)=auto_camera(&patch,tri,Some(frame),at,aspect,false)?;
            if !local_seen&&count>1 {
                (patch,pc,count,frame)=local_patch(&rest,&posed,&colors,peak_face,0);
                (local_cam,local_seen)=auto_camera(&patch,tri,Some(frame),at,aspect,false)?;
            }
            let mut label=format!("close-up - isolated {count} neighboring face(s); other skin omitted");
            if !local_seen{label.push_str(" - ring is see-through");}
            isolation=json!({"faces":count,"peakVisible":local_seen,"reason":"full posed witness occluded",
                "scope":"actual neighboring posed triangles; all other geometry omitted in this close-up only"});
            panels.push(Panel{label,image:draw_on(&patch,&pc,&local_cam,false)?});
        }else{
            if !seen{label.push_str(" - ring is see-through");}
            panels.push(Panel{label,image:context(&cam,false,true)?});
        }
    }
    let (lo,hi)=posed.bounds();
    for v in &a.views {
        // For named close-ups follow the actual posed joint. A part without
        // an exact posed joint cannot be located by fabricating a centroid.
        let target=v.strip_prefix("joint:").or_else(||v.strip_prefix("part:"));
        let camera=if let Some(n)=target {
            let p=posed.joint(n).with_context(||format!("--show cannot locate posed joint/part {n:?}; request an ordinary angle"))?;
            let radius=len(sub(hi,lo))*0.12;
            full_cam(sub(p,[radius;3]),add(p,[radius;3]),p,[0.75,0.35,0.85],aspect)
        }else{gb_render::camera_for(v,lo,hi,posed.joint("head"),posed.joint("fore_paw_L"),aspect)};
        panels.push(Panel{label:format!("view {v}"),image:context(&camera,false,false)?});
    }
    let counts=(m.values.iter().flatten().filter(|v|v.is_some()).count(),
        m.values.iter().flatten().filter(|v|v.is_none()).count());
    let mut meta=vec![format!("{} | {} | {} at {:.6}s",show.mode,source_detail,clip.unwrap_or("rest"),time),
        format!("sampled {} of {} candidates; {} faces measured, {} unmeasured at selected pose",spec.times.len(),spec.candidates,counts.0,counts.1)];
    if has_peak.is_some() {
        meta.push(format!("WORST AT: {}",if names.is_empty(){"SELECTED SURFACE".into()}else{names.join(", ").to_uppercase()}));
    }
    if show.mode=="stretch"&&has_peak.is_some() {
        if let Some(mean)=m.summary["patchSelection"]["averageAbsLog2Ratio"].as_f64() {
            meta.push(format!("PATCH: ABOUT {}X CHANGE MAGNITUDE",plain_ratio(2f64.powf(mean))));
        }
        let r=&m.summary["worstSingleTriangle"]["rawRatios"];
        if let (Some(lo),Some(hi))=(r["minimumPrincipalRatio"].as_f64(),r["maximumPrincipalRatio"].as_f64()) {
            meta.push(triangle_ratio_label(lo,hi));
        }
    }
    if floor{meta.push("depth below world Y=0; dashed floor line in auto context".into());}
    if counterpart.is_some(){meta.push("yellow source ring; orange other witness; both see-through".into());}
    if m.summary["peakWitness"]["estimated"]==true {meta.push("peak witness includes an estimate; see measurement details".into());}
    if sub_resolution {meta.push(format!("NO DEPTH AT DISPLAY RESOLUTION (0.00001 {}); raw measurement in reply",m.units));}
    else if counts.0==0 {meta.push("no measured faces at selected pose; gray is unmeasured".into());}
    else if m.priority==0.&&show.mode!="pieces"{meta.push("no nonzero value in the selected measurements".into());}
    let views=panels.iter().map(|p|p.label.clone()).collect::<Vec<_>>();
    let tiles=label_panels(panels,&meta,&palette,peak_value)?;
    let report=json!({"metric":show.mode,"sourceDetail":source_detail,"lod":lod,"clip":clip,"time":time,
        "sampling":{"method":spec.method,"candidateCount":spec.candidates,"sampledCount":spec.times.len(),
            "omittedCount":spec.candidates-spec.times.len(),"times":spec.times,"measuredSamples":measured_samples},
        "units":m.units,"peak":peak,"rawPeak":raw_peak_report,"belowDepthDisplayResolution":sub_resolution,"peakPointVisibleInContext":visible,
        "measuredFaces":counts.0,"unmeasuredFaces":counts.1,
        "measurement":m.summary,"scale":palette.report(),"views":views,"closeUpHiddenFaces":hidden_count,"closeUpIsolation":isolation,
        "sceneryMeasured":false,"between":show.between});
    Ok(Drawing{tiles,report})
}

pub(crate) fn sheet(tiles:&[(String,Image)],reduce:bool)->Result<Image>{
    let (w,h)=tiles.first().map(|(_,i)|(i.w,i.h)).context("no diagnostic tiles")?;
    // Equal-size labels/tiles; no second contact-sheet caption obscures them.
    let step=if reduce&&w>=480&&h>=240{2}else{1};
    let cols=tiles.len().min(2);
    let (sw,sh)=gb_render::picture_size::sheet(w/step,h/step,tiles.len(),cols,false)?;
    let mut out=Image::new(sw,sh,[245,244,240]);
    for (i,(_,img)) in tiles.iter().enumerate() {
        let x=i%cols*(w/step);let y=i/cols*(h/step);
        if step==1{out.blit(img,x,y)}else{out.blit(&img.downsample(step),x,y)}
    }
    Ok(out)
}

/// The fixed strain palette is shared by every explicit moment. No patch
/// ranking or close-up selection is needed to display the actual faces.
pub(crate) fn stretch_face_colors(rest:&Scene,prepared:&crate::strain::ShowRest,posed:&Scene)->Result<Vec<Vec<[u8;3]>>> {
    let measured=prepared.measure(rest,posed)?;
    check_measure(posed,&measured)?;
    let palette=Palette::new("stretch",&measured);
    Ok(measured.values.iter().map(|row|row.iter().map(|&v|palette.color(v)).collect()).collect())
}

const SERIES_LEGEND_MAX_HEIGHT:usize=64;
const MAX_SERIES_BYTES:usize=gb_gltf::MAX_DECODED_BYTES;
struct SeriesPose { time:f64, posed:Scene, values:Vec<Vec<Option<f64>>>, units:String, joints:Vec<gb_render::scene::JointTransform> }

/// Capture only explicitly requested joint transforms, from the same pose
/// used to render the skin. Duplicate names in an imported scene are
/// ambiguous; do not choose one silently.
fn moving_scene(src:&Source,clip:Option<&str>,t:f64,wanted:&[String])->Result<(Scene,Vec<gb_render::scene::JointTransform>)>{
    if wanted.is_empty(){return Ok((scene(src,clip,t)?,vec![]));}
    let (s,all)=match src{
        Source::Asset{asset,clips,..}=>{
            let c=clip.map(|n|clips.iter().find(|c|c.name==n).with_context(||format!("no clip {n}"))).transpose()?;
            gb_render::scene::from_asset_with_joint_transforms(asset,c,t,None)?
        }
        Source::Glb{glb,lod,..}=>glb.render_scene_with_joint_transforms(*lod,clip,t,false)?
    };
    let selected:Vec<_>=all.into_iter().filter(|j|wanted.contains(&j.name)).collect();
    for name in wanted{
        ensure!(selected.iter().filter(|j|&j.name==name).count()==1,
            "joint-relative camera needs one actual joint named {name:?} at {t:.6}s");
    }
    Ok((s,selected))
}

#[derive(Clone,Copy)]
struct RigidJoint {point:V3,basis:[V3;3],handed:f64}
fn rigid_joint(transforms:&[gb_render::scene::JointTransform],name:&str)->Result<RigidJoint>{
    let j=transforms.iter().find(|j|j.name==name).with_context(||format!("joint-relative camera has no transform for {name:?}"))?;
    ensure!(j.position.iter().chain(j.basis.iter().flatten()).all(|x|x.is_finite())&&
        j.basis.iter().all(|a|len(*a)>1e-12),"joint {name:?} has a nonfinite or singular camera basis");
    let [x,y,z]=j.basis.map(norm);
    // A sheared transform has no unique rigid orientation in this basis.
    // Ordinary world views remain available instead of inventing one.
    ensure!(dot(x,y).abs()<1e-5&&dot(x,z).abs()<1e-5&&dot(y,z).abs()<1e-5,
        "joint {name:?} has a sheared camera basis; use an ordinary world view");
    let y=norm(sub(y,scale(x,dot(x,y))));
    let normal=norm(cross(x,y));
    Ok(RigidJoint{point:j.position,basis:[x,y,normal],handed:dot(normal,z).signum()})
}

fn relative_vector(v:V3,from:RigidJoint,to:RigidJoint)->V3 {
    (0..3).fold([0.;3],|sum,i|add(sum,scale(to.basis[i],dot(v,from.basis[i]))))
}
fn relative_point(p:V3,from:RigidJoint,to:RigidJoint)->V3 {
    add(to.point,relative_vector(sub(p,from.point),from,to))
}

#[derive(Clone,Copy)]
struct SeriesCamera {camera:Camera,up:Option<V3>,light_offset:V3,focus:Option<&'static str>}
fn world_camera(camera:Camera)->SeriesCamera{SeriesCamera{camera,up:None,light_offset:[0.25,0.7,0.1],focus:None}}

/// Actual rendered skin membership of a selected joint and its descendants.
/// This is for choosing the camera's subject, never for rating skin weights.
fn joint_subtree(parents:&[Option<usize>],root:usize)->Vec<bool>{
    (0..parents.len()).map(|mut i|{
        for _ in 0..parents.len(){
            if i==root{return true;}
            let Some(next)=parents.get(i).copied().flatten()else{return false};
            i=next;
        }
        false
    }).collect()
}

/// Match the renderer's native weights or the same selected GLB primitive
/// identities and four JOINTS_0/WEIGHTS_0 lanes. No new geometry/pose is
/// evaluated. An ambiguous imported name falls back to the spatial view.
fn joint_influences(src:&Source,rest:&Scene,name:&str)->Result<Option<Vec<Vec<f64>>>>{
    match src{
        Source::Asset{asset,..}=>{
            let Some(&root)=asset.bone_index.get(name)else{return Ok(None)};
            let parents:Vec<_>=asset.bones.iter().map(|b|b.parent).collect();
            let subtree=joint_subtree(&parents,root);
            ensure!(rest.meshes.len()==1&&asset.skin_index.len()==asset.skin_weight.len()&&
                asset.skin_index.len()==rest.meshes[0].positions.len()/3*4,"joint camera weights differ from the preview skin");
            let mut values=vec![];
            for (ids,weights) in asset.skin_index.chunks_exact(4).zip(asset.skin_weight.chunks_exact(4)){
                let mut sum=0.;let mut total=0.;
                for (&i,&w) in ids.iter().zip(weights){
                    total+=w as f64;
                    if subtree.get(i as usize).copied().unwrap_or(false){sum+=w as f64;}
                }
                values.push(if total>0.{sum/total}else{0.});
            }
            Ok(Some(vec![values]))
        }
        Source::Glb{glb,lod,..}=>{
            let j=&glb.glb.json;
            let nodes=j["nodes"].as_array().context("GLB camera node array missing")?;
            let roots:Vec<_>=nodes.iter().enumerate().filter_map(|(i,n)|(n["name"].as_str()==Some(name)).then_some(i)).collect();
            if roots.len()!=1{return Ok(None);}
            let subtree=joint_subtree(glb.node_parents(),roots[0]);
            let parts=glb.review_mesh_parts(*lod)?;
            ensure!(parts.len()==rest.meshes.len(),"joint camera primitive identity differs from rendered skin");
            let mut result=vec![];
            for ((node,pi,_),rendered) in parts.into_iter().zip(&rest.meshes){
                let nd=&nodes[node];
                let mesh=nd["mesh"].as_u64().context("GLB camera mesh index missing")? as usize;
                let p=&j["meshes"][mesh]["primitives"][pi];
                let attrs=&p["attributes"];
                let position=attrs["POSITION"].as_u64().context("GLB camera skin position accessor missing")? as usize;
                let (n,_)=glb.glb.shape(position)?;
                let mut values=if let Some(skin)=nd["skin"].as_u64(){
                    let skin=j["skins"][skin as usize]["joints"].as_array().context("GLB camera skin joints missing")?;
                    let members:Vec<bool>=skin.iter().map(|j|j.as_u64().and_then(|i|subtree.get(i as usize)).copied().unwrap_or(false)).collect();
                    match (attrs["JOINTS_0"].as_u64(),attrs["WEIGHTS_0"].as_u64()){
                        (Some(ji),Some(wi))=>{
                            let (js,jw)=glb.glb.read(ji as usize)?;let (ws,ww)=glb.glb.read(wi as usize)?;
                            ensure!(jw==4&&ww==4&&js.len()==n*4&&ws.len()==js.len(),"GLB camera influence accessors differ from rendered vertices");
                            let mut out=Vec::with_capacity(n);
                            for (ids,weights) in js.chunks_exact(4).zip(ws.chunks_exact(4)){
                                let mut sum=0.;let mut total=0.;
                                for (&i,&w) in ids.iter().zip(weights){
                                    if w==0.{continue;}
                                    ensure!(i.is_finite()&&i>=0.&&i.fract()==0.&&w.is_finite()&&w>=0.,"invalid rendered GLB camera influence");
                                    let member=*members.get(i as usize).context("GLB camera influence references a missing joint")?;
                                    total+=w;if member{sum+=w;}
                                }
                                out.push(if total>0.{sum/total}else{0.});
                            }
                            out
                        }
                        // Same rigid fallback used by the actual skin evaluator.
                        _=>vec![if members.first()==Some(&true){1.}else{0.};n]
                    }
                }else{vec![if subtree.get(node)==Some(&true){1.}else{0.};n]};
                if !glb.native_render()&&attrs.get("NORMAL").is_none(){
                    // The renderer expands flat-normal primitives in actual
                    // triangle corner order, including all skin attributes.
                    if let Some(a)=p["indices"].as_u64(){
                        let (indices,_)=glb.glb.read(a as usize)?;
                        values=indices.into_iter().map(|i|values.get(i as usize).copied().context("GLB camera corner outside skin")).collect::<Result<_>>()?;
                    }
                }
                ensure!(values.len()==rendered.positions.len()/3,"GLB camera weights differ from rendered triangle corners");
                result.push(values);
            }
            Ok(Some(result))
        }
    }
}

/// Keep the existing rest-space neighborhood, but choose the actual skin
/// that moves with the joint. Strongly influenced vertices define the view;
/// a neighboring surface with no influence cannot pull the local camera
/// back as it moves. For joints with no nearby weighted skin (or ambiguous
/// imported ownership), the explicit spatial closeup remains available.
fn joint_focus(src:&Source,rest:&Scene,name:&str,center:V3,radius:f64)->Result<(Vec<Vec<usize>>,&'static str)>{
    let nearby:Vec<Vec<usize>>=rest.meshes.iter().map(|m|{
        let mut used=vec![false;m.positions.len()/3];
        for &i in &m.indices{if let Some(v)=used.get_mut(i as usize){*v=true;}}
        m.positions.chunks_exact(3).enumerate().filter_map(|(i,p)|{
            (used[i]&&len(sub([p[0] as f64,p[1] as f64,p[2] as f64],center))<=radius).then_some(i)
        }).collect()
    }).collect();
    if let Ok(Some(weights))=joint_influences(src,rest,name){
        for (strong,mode) in [(true,"nearby skin primarily influenced by joint subtree"),(false,"nearby skin influenced by joint subtree")]{
            let focus:Vec<Vec<usize>>=nearby.iter().zip(&weights).map(|(ids,weights)|ids.iter().copied().filter(|&i|{
                if strong{weights[i]>=0.5}else{weights[i]>0.}
            }).collect()).collect();
            if focus.iter().any(|f|!f.is_empty()){return Ok((focus,mode));}
        }
    }
    Ok((nearby,"spatial neighborhood; no unambiguous nearby skin influence"))
}

/// Select the real vertices in the same rest neighborhood as the static
/// joint close-up and retain their identity through the actual posed frames.
/// Fit their union in the joint's rigid coordinate system, then move and
/// roll that stable local camera with the actual joint.
fn joint_cameras(src:&Source,rest:&Scene,rest_joints:&[gb_render::scene::JointTransform],poses:&[SeriesPose],name:&str,aspect:f64)->Result<Vec<SeriesCamera>>{
    let bind=rigid_joint(rest_joints,name)?;
    let (lo,hi)=rest.bounds();
    let radius=(len(sub(hi,lo))*0.12).max(1e-6);
    let (focus,focus_mode)=joint_focus(src,rest,name,bind.point,radius)?;
    ensure!(focus.iter().any(|f|!f.is_empty()),"joint {name:?} has no skin in its rest close-up neighborhood; use an ordinary world view");
    let mut low=[f64::INFINITY;3];let mut high=[f64::NEG_INFINITY;3];
    let mut include=|p:V3|for k in 0..3{low[k]=low[k].min(p[k]);high[k]=high[k].max(p[k]);};
    for (mesh,indices) in rest.meshes.iter().zip(&focus){
        for &i in indices{include(point(mesh,i as u32));}
    }
    let mut frames=Vec::with_capacity(poses.len());
    for p in poses {
        let frame=rigid_joint(&p.joints,name)?;
        ensure!(frame.handed==bind.handed,"joint {name:?} changes handedness; no stable rigid camera orientation");
        ensure!(p.posed.meshes.len()==rest.meshes.len(),"joint-relative camera cannot match changed mesh count to its rest skin");
        for ((mesh,base),indices) in p.posed.meshes.iter().zip(&rest.meshes).zip(&focus){
            ensure!(mesh.positions.len()==base.positions.len()&&mesh.indices==base.indices,
                "joint-relative camera cannot match changed triangle topology to its rest skin");
            for &i in indices {include(relative_point(point(mesh,i as u32),frame,bind));}
        }
        frames.push(frame);
    }
    let target=lerp3(low,high,0.5);
    let local=full_cam(low,high,target,[0.75,0.35,0.85],aspect);
    Ok(frames.into_iter().map(|frame|SeriesCamera{
        camera:Camera{eye:relative_point(local.eye,bind,frame),target:relative_point(local.target,bind,frame),..local},
        up:Some(relative_vector([0.,1.,0.],bind,frame)),
        light_offset:relative_vector([0.25,0.7,0.1],bind,frame),focus:Some(focus_mode),
    }).collect())
}

/// Whole-asset and part views keep their fixed world camera. Only an
/// explicit joint:NAME selects the joint-relative camera.
fn series_cameras(src:&Source,rest:&Scene,rest_joints:&[gb_render::scene::JointTransform],poses:&[SeriesPose],views:&[String],aspect:f64)->Result<Vec<Vec<SeriesCamera>>> {
    let (mut lo,mut hi)=rest.bounds();
    for p in poses { let (l,h)=p.posed.bounds();for k in 0..3 {lo[k]=lo[k].min(l[k]);hi[k]=hi[k].max(h[k]);} }
    ensure!(lo.iter().chain(&hi).all(|x|x.is_finite()),"stretch series has no finite bounds");
    let center=lerp3(lo,hi,0.5);
    views.iter().map(|view|{
        if let Some(name)=view.strip_prefix("joint:"){return joint_cameras(src,rest,rest_joints,poses,name,aspect);}
        if let Some(name)=view.strip_prefix("part:"){
            let point=rest.joint(name).with_context(||format!("--show cannot locate posed joint/part {name:?}; request an ordinary angle"))?;
            let (mut l,mut h)=(point,point);
            for p in poses {
                let point=p.posed.joint(name).with_context(||format!("--show cannot locate posed joint/part {name:?}"))?;
                for k in 0..3 {l[k]=l[k].min(point[k]);h[k]=h[k].max(point[k]);}
            }
            let r=(len(sub(hi,lo))*0.12).max(1e-6);
            return Ok(vec![world_camera(full_cam(sub(l,[r;3]),add(h,[r;3]),lerp3(l,h,0.5),[0.75,0.35,0.85],aspect));poses.len()]);
        }
        let camera=gb_render::camera_for(view,lo,hi,rest.joint("head"),rest.joint("fore_paw_L"),aspect);
        Ok(vec![world_camera(full_cam(lo,hi,center,sub(camera.eye,camera.target),aspect));poses.len()])
    }).collect()
}

/// Keep just the geometry actually consumed by the diagnostic raster and
/// its face palette; discard ordinary material/texture arrays. A selected
/// GLB may legitimately have different mesh correspondence in a pose, so
/// retain its own indices rather than substitute rest indices.
fn series_pose(time:f64,mut posed:Scene,joints:Vec<gb_render::scene::JointTransform>,measured:Measurement,retained:&mut usize)->Result<SeriesPose>{
    check_measure(&posed,&measured)?;
    let Measurement{values,units,..}=measured;
    for m in &mut posed.meshes {
        *m=RenderMesh{positions:std::mem::take(&mut m.positions),normals:std::mem::take(&mut m.normals),
            indices:std::mem::take(&mut m.indices),..Default::default()};
    }
    let bytes=posed.meshes.iter().try_fold(0usize,|n,m|{
        n.checked_add(m.positions.len()).and_then(|n|n.checked_add(m.normals.len())).and_then(|n|n.checked_add(m.indices.len()))
    }).and_then(|n|n.checked_mul(4))
        .and_then(|n|values.iter().try_fold(n,|n,c|n.checked_add(c.len().checked_mul(std::mem::size_of::<Option<f64>>())?)))
        .and_then(|n|joints.iter().try_fold(n,|n,j|n.checked_add(std::mem::size_of::<gb_render::scene::JointTransform>())?.checked_add(j.name.len())))
        .context("moving diagnostic geometry size overflow")?;
    *retained=retained.checked_add(bytes).context("moving diagnostic geometry size overflow")?;
    ensure!(*retained<=MAX_SERIES_BYTES,"moving diagnostic needs more than {MAX_SERIES_BYTES} bytes of posed geometry; request fewer frames or a coarser preview/LOD");
    Ok(SeriesPose{time,posed,values,units,joints})
}

pub(crate) fn draw_stretch_faces(posed:&Scene,colors:&[Vec<[u8;3]>],camera:&Camera,opts:&Options)->Result<Image>{
    gb_render::raster::render_face_colors(&posed.meshes,camera,opts,&lit(posed,colors,camera))
}

fn stretch_palette()->Palette{Palette{max:1.,mode:"stretch".into(),units:"log2 ratio".into()}}

pub(crate) fn stretch_legend_sheet(tiles:&[(String,Image)],columns:usize,title:&str)->Result<Image>{
    legend_sheet(tiles,columns,title,&stretch_palette())
}

/// One compact, literal color legend per sheet, not repeated in each frame.
fn legend_sheet(tiles:&[(String,Image)],columns:usize,title:&str,palette:&Palette)->Result<Image>{
    let sheet=gb_render::contact_sheet(tiles,columns,Some(title))?;
    add_sheet_legend(sheet,palette)
}

const SERIES_TITLE_HEIGHT:usize=28;
const SERIES_VIEW_HEADER_HEIGHT:usize=28;
const SERIES_TIME_HEIGHT:usize=22;

/// A title or view label owns its complete sheet-wide header. Use the
/// larger glyphs when they fit; otherwise wrap the small glyphs within two
/// rows. Extremely long user names retain their exact identity in the file
/// names and previewCoverage, while the visual header stays in its band.
fn series_header(img:&mut Image,y:usize,width:usize,label:&str){
    let chars=label.chars().count();
    if chars<=width.saturating_sub(16)/12{
        img.text(8,y+6,label,2,[40,40,40]);return;
    }
    let fit=width.saturating_sub(16)/6;
    if fit==0{return;}
    let mut lines=wrap(&[label.to_owned()],fit);
    if lines.len()>2{
        lines.truncate(2);
        if fit>=3{
            let short:String=lines[1].chars().take(fit-3).collect();
            lines[1]=format!("{short}...");
        }
    }
    for (i,line) in lines.iter().enumerate(){img.text(8,y+4+10*i,line,1,[40,40,40]);}
}

/// Time is the only per-frame label. Never let an overlong caption paint
/// into another tile; exact times are also present in the sampling report.
fn series_time(img:&mut Image,x:usize,y:usize,width:usize,label:&str){
    let n=label.chars().count();
    if n<=width.saturating_sub(10)/12{
        img.text(x+5,y+4,label,2,[30,30,30]);return;
    }
    let fit=width.saturating_sub(10)/6;
    if fit==0{return;}
    let mut compact=label.to_owned();
    if n>fit*2{
        if let Some(time)=label.strip_suffix('s').and_then(|s|s.parse::<f64>().ok()){
            compact=format!("{time:.1e}s");
        }
    }
    if compact.chars().count()>fit*2{return;}
    let lines=wrap(&[compact],fit);
    for (i,line) in lines.iter().enumerate(){img.text(x+5,y+2+9*i,line,1,[30,30,30]);}
}

/// Reserve the external view headers alongside the existing preview
/// planner's caption and legend allowance. Keeping the allowance for every
/// requested view is conservative if the bounded composite omits some.
fn series_preview_plan(a:&RenderArgs)->crate::render::ClipPreview{
    let headers=if a.views.len()>1{a.views.len()*SERIES_VIEW_HEADER_HEIGHT}else{0};
    crate::render::clip_preview_extra(a,SERIES_LEGEND_MAX_HEIGHT+headers)
}

/// Lay out each actual view in its own row group, with the full-width view
/// header separate from all per-frame times. Tiles already have an external
/// time band; blit them unchanged and paint only in that band.
fn moving_preview_sheet(tiles:&[(String,Image)],plan:crate::render::ClipPreview,views:&[String],
    frames:usize,title:&str,palette:&Palette)->Result<Image>{
    ensure!(views.len()==plan.views&&tiles.len()==frames.checked_mul(views.len()).context("moving view tile count overflow")?,
        "moving diagnostic view sheet does not match its samples");
    let view_header=if views.len()>1{SERIES_VIEW_HEADER_HEIGHT}else{0};
    let group_height=plan.rows_per_view.checked_mul(plan.cell_height()).and_then(|n|n.checked_add(view_header)).context("moving view group height overflow")?;
    let width=plan.width.checked_mul(plan.columns).context("moving view sheet width overflow")?.max(110);
    let height=group_height.checked_mul(views.len()).and_then(|n|n.checked_add(SERIES_TITLE_HEIGHT)).context("moving view sheet height overflow")?;
    gb_render::picture_size::picture(width,height,"moving diagnostic view sheet")?;
    let mut sheet=Image::new(width,height,[245,244,240]);
    series_header(&mut sheet,0,width,title);
    for (v,view) in views.iter().enumerate(){
        let y0=SERIES_TITLE_HEIGHT+v*group_height;
        if view_header>0{series_header(&mut sheet,y0,width,&format!("VIEW {}: {view}",v+1));}
        for f in 0..frames{
            let (time,img)=&tiles[v*frames+f];
            ensure!((img.w,img.h)==(plan.width,plan.cell_height()),"moving diagnostic preview frame size changed");
            let x=f%plan.columns*plan.width;
            let y=y0+view_header+f/plan.columns*plan.cell_height();
            sheet.blit(img,x,y);
            series_time(&mut sheet,x,y,plan.width,time);
        }
    }
    add_sheet_legend(sheet,palette)
}

/// Full diagnostic strips keep captions outside the actual rendered frame,
/// just as the bounded thumbnails do. Paint directly into the sheet rather
/// than retaining a second array of padded full-resolution tiles.
fn moving_strip(tiles:&[(String,Image)],columns:usize,title:&str,palette:&Palette)->Result<Image>{
    let (w,h)=tiles.first().map(|(_,i)|(i.w,i.h)).context("no moving diagnostic frames")?;
    let cell_h=h.checked_add(SERIES_TIME_HEIGHT).context("diagnostic caption height overflow")?;
    let (sw,sh)=gb_render::picture_size::sheet(w,cell_h,tiles.len(),columns,true)?;
    let width=sw.max(110);
    gb_render::picture_size::picture(width,sh,"moving diagnostic strip")?;
    let mut sheet=Image::new(width,sh,[245,244,240]);
    series_header(&mut sheet,0,width,title);
    for (i,(label,img)) in tiles.iter().enumerate(){
        ensure!((img.w,img.h)==(w,h),"diagnostic strip frame size changed");
        let x=i%columns*w;let y=i/columns*cell_h+SERIES_TITLE_HEIGHT;
        series_time(&mut sheet,x,y,w,label);
        sheet.blit(img,x,y+SERIES_TIME_HEIGHT);
    }
    add_sheet_legend(sheet,palette)
}

fn add_sheet_legend(sheet:Image,palette:&Palette)->Result<Image>{
    let swatches=if palette.mode=="stretch" {vec![(COOL,"0.5X OR LESS".to_owned()),(ZERO,"1X".into()),(WARM,"2X OR MORE".into()),(UNKNOWN,"UNMEASURED".into())]}
        else {
            let mut swatches=vec![(ZERO,"0".into())];
            if palette.max>0.{swatches.push((WARM,format!("{:.5} {}",palette.max,palette.units)));}
            swatches.push((UNKNOWN,if palette.mode=="overlap"{"no depth".into()}else{"unmeasured".into()}));swatches
        };
    let width=sheet.w.max(110);
    let cols=(width/110).clamp(1,4);
    let rows=swatches.len().div_ceil(cols);
    let extra=rows*14+4;
    let height=sheet.h.checked_add(extra).context("stretch legend height overflow")?;
    gb_render::picture_size::picture(width,height,"diagnostic sheet with legend")?;
    let mut out=Image::new(width,height,[245,244,240]);
    out.blit(&sheet,0,0);
    for (i,(color,label)) in swatches.iter().enumerate(){
        let x=i%cols*(width/cols);let y=sheet.h+2+i/cols*14;
        out.fill(x+2,y+1,12,10,*color);
        out.text(x+17,y+1,label,1,[25,25,25]);
    }
    Ok(out)
}

fn image_from_png(bytes:&[u8])->Result<Image>{
    let (w,h,rgba)=Image::load_png(bytes)?;
    Ok(Image{w,h,px:rgba.chunks_exact(4).map(|p|[p[0],p[1],p[2]]).collect()})
}

/// Saved original frames and strips, separate from the bounded inline
/// picture. Both CLI render and numbered try output keep these exact files.
pub(crate) struct SeriesFiles {
    files:Vec<(String,Vec<u8>)>, strips:Vec<String>, omitted:Vec<String>, coverage:Value,sheet_name:String,
}
impl SeriesFiles {
    pub(crate) fn write(&self,out:&Path)->Result<Value>{
        gb_core::file_access::create_dir_all(out)?;
        for (name,bytes) in &self.files {gb_core::file_access::write_data(out.join(name),bytes)?;}
        let absolute=|name:&str|out.join(name).display().to_string();
        Ok(json!({"files":self.files.iter().map(|(n,_)|absolute(n)).collect::<Vec<_>>(),
            "strips":self.strips.iter().map(|n|absolute(n)).collect::<Vec<_>>(),
            "previewOmittedStrips":self.omitted.iter().map(|n|absolute(n)).collect::<Vec<_>>(),
            "previewCoverage":self.coverage}))
    }
}
pub(crate) struct SeriesDrawing {pub sheet:Image,pub files:SeriesFiles,pub report:Value}

fn retain_png(total:&mut usize,img:&Image)->Result<Vec<u8>>{
    let bytes=img.png();
    *total=total.checked_add(bytes.len()).context("stretch series image size overflow")?;
    ensure!(*total<=MAX_SERIES_BYTES,"moving diagnostic originals exceed {MAX_SERIES_BYTES} bytes; request fewer frames or smaller images");
    Ok(bytes)
}

/// Draw prepared poses once per requested camera. Layout and file delivery
/// are independent of the selected measurement provider.
fn draw_series_poses(src:&Source,a:&RenderArgs,prefix:&str,clip:&str,show:&ShowArgs,rest:&Scene,rest_joints:&[gb_render::scene::JointTransform],poses:Vec<SeriesPose>)->Result<SeriesDrawing>{
    use crate::render::preview_tile;
    let plan=series_preview_plan(a);
    ensure!(plan.views>0,"moving diagnostic series cannot fit an inline sheet at the requested frame size and count");
    let cameras=series_cameras(src,rest,rest_joints,&poses,&a.views,a.width as f64/a.height as f64)?;
    let opts=Options{width:a.width,height:a.height,ground:false,shadows:false,..Default::default()};
    let times:Vec<_>=poses.iter().map(|p|p.time).collect();
    let units=poses.first().context("no moving samples")?.units.clone();
    ensure!(poses.iter().all(|p|p.units==units),"moving diagnostic units changed between poses");
    let raw=poses.iter().flat_map(|p|p.values.iter().flatten().flatten()).map(|v|v.abs()).fold(0.,f64::max);
    let palette=if show.mode=="stretch"{stretch_palette()}else{
        Palette{mode:show.mode.clone(),units,max:if raw<DEPTH_DISPLAY_MIN{0.}else{raw}}
    };
    let mut encoded:Vec<Vec<Vec<u8>>>=a.views.iter().map(|_|Vec::with_capacity(a.frames)).collect();
    let mut total=0usize;
    for (i,pose) in poses.into_iter().enumerate() {
        let colors:Vec<Vec<[u8;3]>>=pose.values.iter().map(|row|row.iter().map(|&v|palette.color(v)).collect()).collect();
        for (view,images) in cameras.iter().zip(&mut encoded){
            let camera=&view[i];
            let img=if let Some(up)=camera.up{
                gb_render::raster::render_face_colors_with_up(&pose.posed.meshes,&camera.camera,&opts,
                    &lit_with_offset(&pose.posed,&colors,&camera.camera,camera.light_offset),up)?
            }else{draw_stretch_faces(&pose.posed,&colors,&camera.camera,&opts)?};
            images.push(retain_png(&mut total,&img)?);
        }
    }
    let mut stems=vec![format!("{prefix}show_{}_sheet",show.mode)];
    for view in &a.views {
        stems.extend((0..a.frames).map(|i|format!("{prefix}show_{}_{view}_{clip}_{i:02}",show.mode)));
        stems.push(format!("{prefix}show_{}_{view}_{clip}_strip",show.mode));
    }
    let mut names=crate::portable_name::names(&stems,".png",255).into_iter();
    let sheet_name=names.next().context("diagnostic sheet filename missing")?;
    let mut files=vec![];let mut strips=vec![];let mut preview=vec![];
    let mut sheet=None;
    for (v,(view,images)) in a.views.iter().zip(encoded).enumerate(){
        let mut strip=vec![];
        for (i,bytes) in images.into_iter().enumerate(){
            let tile=image_from_png(&bytes)?.downsample(2);
            strip.push((format!("{:.2}s",times[i]),tile));
            files.push((names.next().unwrap(),bytes));
        }
        let original=moving_strip(&strip,a.frames.min(4),&format!("{view} / {} / {clip}",show.mode),&palette)?;
        let name=names.next().unwrap();
        files.push((name.clone(),retain_png(&mut total,&original)?));
        strips.push(name);
        if plan.original_strip {sheet=Some(original);}
        else if v<plan.views{
            preview.extend(strip.into_iter().map(|(label,img)|(label,preview_tile(img,plan))));
        }
    }
    let included=&a.views[..plan.views];
    let title=if included.len()==1{format!("{} / {} / {clip}",included[0],show.mode)}else{format!("{} / {clip}",show.mode)};
    let sheet=if let Some(sheet)=sheet{sheet}else{moving_preview_sheet(&preview,plan,included,a.frames,&title,&palette)?};
    let (detail,lod)=detail(src);
    let mut scale=palette.report();
    if show.mode!="stretch"{scale["rawMaximum"]=json!(raw);}
    let report=json!({"metric":show.mode,"sourceDetail":detail,"lod":lod,"clip":clip,
        "sampling":{"method":"evenly spaced clip frames","sampledCount":times.len(),"times":times},
        "scale":scale,"views":a.views,"sceneryMeasured":false,"between":show.between,
        "jointRelativeViews":a.views.iter().filter(|v|v.starts_with("joint:")).collect::<Vec<_>>(),
        "jointRelativeFocus":a.views.iter().zip(&cameras).filter_map(|(name,row)|row.first().and_then(|c|c.focus).map(|focus|json!({"view":name,"focus":focus}))).collect::<Vec<_>>()});
    let omitted=strips[plan.views..].to_vec();
    let coverage=json!({"views":&a.views[..plan.views],"framesPerView":a.frames,"columns":plan.columns,
        "rowsPerView":plan.rows_per_view,"frameSize":[plan.width,plan.height],"originalStrip":plan.original_strip,
        "titleHeight":SERIES_TITLE_HEIGHT,"viewHeaderHeight":if plan.views>1{SERIES_VIEW_HEADER_HEIGHT}else{0},
        "captionHeight":SERIES_TIME_HEIGHT});
    Ok(SeriesDrawing{sheet,files:SeriesFiles{files,strips,omitted,coverage,sheet_name},report})
}

fn prepare_moving_series(src:&Source,clip:&str,frames:usize,show:&ShowArgs,rest:&Scene,wanted:&[String])->Result<Vec<SeriesPose>>{
    let between=show.between.as_ref().map(|p|(p[0].as_str(),p[1].as_str()));
    ensure!(between.is_none()||show.mode=="overlap","--between requires --show overlap");
    let stretch=if show.mode=="stretch"{Some(crate::strain::ShowRest::new(&rest)?)}else{None};
    let overlap=if show.mode=="overlap"{Some(crate::show_overlap::Prepared::new(src,&rest,between)?)}else{None};
    let duration=src.duration(clip)?;
    ensure!(duration.is_finite()&&duration>=0.,"clip {clip:?} has invalid duration");
    let mut retained=0usize;
    (0..frames).map(|i|{
        let time=crate::render::strip_time(duration,i,frames,!src.loops(clip));
        let (posed,joints)=moving_scene(src,Some(clip),time,wanted)?;
        let measured=match show.mode.as_str(){
            "stretch"=>stretch.as_ref().unwrap().measure(&rest,&posed)?,
            "overlap"=>overlap.as_ref().unwrap().measure(&posed,Some(clip),time)?,
            "floor"=>crate::show_floor_pieces::floor(src,&rest,&posed,Some(clip),time,between)?,
            _=>unreachable!()
        };
        series_pose(time,posed,joints,measured,&mut retained)
    }).collect::<Result<Vec<_>>>()

}

pub(crate) fn draw_moving_series(src:&Source,a:&RenderArgs,show:&ShowArgs,prefix:&str)->Result<SeriesDrawing>{
    ensure!(matches!(show.mode.as_str(),"stretch"|"overlap"|"floor"),"--frames with --show supports stretch, overlap or floor");
    ensure!(show.time.is_none(),"--time and --frames choose distinct diagnostic views");
    let clip=a.clip.as_deref().context("--show --frames requires --clip NAME")?;
    ensure!(a.frames>0,"--show --frames needs at least one frame");
    ensure!(a.width>=128&&a.height>=96,"--show view needs at least 128x96 pixels");
    ensure!(!a.views.is_empty()&&a.views.len()<=16,"--show supports one to 16 requested views");
    ensure!(a.heat_bone.is_none()&&!a.wire,"--show is incompatible with --bone and --wire");
    a.validate_pictures()?;
    ensure!(series_preview_plan(a).views>0,
        "moving diagnostic cannot fit one complete sampled view; request fewer frames or smaller pictures");
    let (w,h)=gb_render::picture_size::sheet(a.width/2,(a.height/2).checked_add(22).context("diagnostic caption height overflow")?,a.frames,a.frames.min(4),true)?;
    gb_render::picture_size::picture(w.max(110),h.checked_add(SERIES_LEGEND_MAX_HEIGHT).context("diagnostic strip height overflow")?,"diagnostic strip with legend")?;
    let wanted:Vec<String>=a.views.iter().filter_map(|v|v.strip_prefix("joint:").map(str::to_owned)).collect::<BTreeSet<_>>().into_iter().collect();
    let (rest,rest_joints)=moving_scene(src,None,0.,&wanted)?;
    ensure!(rest.meshes.iter().any(|m|!m.indices.is_empty()),"selected source has no triangles");
    let poses=prepare_moving_series(src,clip,a.frames,show,&rest,&wanted)?;
    draw_series_poses(src,a,prefix,clip,show,&rest,&rest_joints,poses)
}

pub fn render_moving_series(src:&Source,out:&Path,a:&RenderArgs,prefix:&str,show:&ShowArgs)->Result<Value>{
    let drawing=draw_moving_series(src,a,show,prefix)?;
    let mut result=drawing.files.write(out)?;
    let sheet=if drawing.files.coverage["originalStrip"]==true {out.join(&drawing.files.strips[0])}
        else {let sheet=out.join(&drawing.files.sheet_name);drawing.sheet.save(&sheet)?;sheet};
    result["contactSheet"]=json!(sheet.display().to_string());
    result["show"]=drawing.report;
    src.render_limitations(&mut result,&a.clip.as_deref().into_iter().collect::<Vec<_>>());
    Ok(result)
}

pub fn render_views(src:&Source,out:&Path,a:&RenderArgs,prefix:&str,show:&ShowArgs)->Result<Value>{
    let drawing=draw(src,a,show)?;
    // Plan all output sizes before any write.
    let sheet=sheet(&drawing.tiles,true)?;
    let mut stems=vec![format!("{prefix}show_{}_sheet",show.mode)];
    stems.extend(drawing.tiles.iter().enumerate().map(|(i,_)|format!("{prefix}show_{}_{i:02}",show.mode)));
    let mut names=crate::portable_name::names(&stems,".png",255).into_iter();
    let sheet_path=out.join(names.next().context("no diagnostic sheet filename")?);
    gb_core::file_access::create_dir_all(out)?;
    let mut files=vec![];
    for ((_,img),name) in drawing.tiles.into_iter().zip(names) {
        let file=out.join(name);img.save(&file)?;files.push(file.display().to_string());
    }
    sheet.save(&sheet_path)?;
    let mut res=json!({"files":files,"contactSheet":sheet_path.display().to_string(),"show":drawing.report});
    src.render_limitations(&mut res,&a.clip.as_deref().into_iter().collect::<Vec<_>>());
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn triangle(z:f32)->RenderMesh{
        RenderMesh{positions:vec![-0.8,-0.8,z,0.8,-0.8,z,0.,0.8,z],
            normals:vec![0.,0.,1.,0.,0.,1.,0.,0.,1.],indices:vec![0,1,2],..Default::default()}
    }

    #[test]
    fn long_joint_view_header_never_overwrites_adjacent_frame_times(){
        let a=RenderArgs{views:vec!["joint:fore_pastern_L".into(),"side".into()],
            frames:3,width:240,height:160,clip:Some("walk".into()),..Default::default()};
        let plan=series_preview_plan(&a);
        assert_eq!(plan.views,2);
        let labels=["0.00s","0.50s","1.00s"];
        let frames:Vec<_>=(0..6).map(|i|{
            (labels[i%3].to_owned(),Image::new(120,80,[40+i as u8*20,80,120]))
        }).collect();
        let previews:Vec<_>=frames.iter().cloned().map(|(t,i)|(t,crate::render::preview_tile(i,plan))).collect();
        let sheet=moving_preview_sheet(&previews,plan,&a.views,a.frames,"stretch / walk",&stretch_palette()).unwrap();
        let group=SERIES_VIEW_HEADER_HEIGHT+plan.rows_per_view*plan.cell_height();
        for (v,view) in a.views.iter().enumerate(){
            let y0=SERIES_TITLE_HEIGHT+v*group;
            let mut header=Image::new(sheet.w,SERIES_VIEW_HEADER_HEIGHT,[245,244,240]);
            let label=format!("VIEW {}: {view}",v+1);
            series_header(&mut header,0,sheet.w,&label);
            for y in 0..SERIES_VIEW_HEADER_HEIGHT{for x in 0..sheet.w{
                assert_eq!(sheet.get(x,y0+y),header.get(x,y),"view header {v} x{x} y{y}");
            }}
            for f in 0..a.frames{
                let x0=f*plan.width;let y=y0+SERIES_VIEW_HEADER_HEIGHT;
                let mut caption=Image::new(plan.width,SERIES_TIME_HEIGHT,[245,244,240]);
                series_time(&mut caption,0,0,plan.width,labels[f]);
                for yy in 0..SERIES_TIME_HEIGHT{for x in 0..plan.width{
                    assert_eq!(sheet.get(x0+x,y+yy),caption.get(x,yy),"time caption {v}:{f} x{x} y{yy}");
                }}
                let frame=&frames[v*a.frames+f].1;
                for yy in 0..frame.h{for x in 0..frame.w{
                    assert_eq!(sheet.get(x0+x,y+SERIES_TIME_HEIGHT+yy),frame.get(x,yy));
                }}
            }
        }
        // The long first view is fully visible in its own header.
        let final_glyph=8+12*("VIEW 1: joint:fore_pastern_L".chars().count()-1);
        assert!((0..14).any(|y|(0..10).any(|x|sheet.get(final_glyph+x,SERIES_TITLE_HEIGHT+6+y)==[40,40,40])));
        let strip=moving_strip(&frames[..3],3,"joint:fore_pastern_L / stretch / walk",&stretch_palette()).unwrap();
        for f in 0..3{
            let mut caption=Image::new(120,SERIES_TIME_HEIGHT,[245,244,240]);
            series_time(&mut caption,0,0,120,labels[f]);
            for y in 0..SERIES_TIME_HEIGHT{for x in 0..120{
                assert_eq!(strip.get(f*120+x,SERIES_TITLE_HEIGHT+y),caption.get(x,y));
            }}
        }
    }

    #[test]
    fn stretch_legend_labels_use_supported_glyphs_and_fit_narrow_sheet(){
        // The smallest supported legend column must show the whole phrase,
        // including the final letters, with no unsupported comparison glyph.
        let sheet=Image::new(64,32,[245,244,240]);
        let legend=add_sheet_legend(sheet,&stretch_palette()).unwrap();
        assert_eq!((legend.w,legend.h),(110,92));
        let text=[25,25,25];
        let last_letter=|row:usize,col:usize|(0..7).any(|dy|(0..5).any(|dx|legend.get(17+6*col+dx,32+3+14*row+dy)==text));
        assert!(last_letter(0,11),"0.5X OR LESS must be complete");
        assert!(last_letter(2,9),"2X OR MORE must be complete");
        assert_eq!(legend.get(0,31),[245,244,240]);
    }

    #[test]
    fn moving_joint_camera_follows_actual_pose_translation_rotation_and_roll(){
        let mut raw=crate::bodies::walker("joint_camera");
        raw["rig"]["constraints"]["chest"]=json!({"type":"hinge","axis":[0,0,1],"min":0,"max":90});
        raw["motion"]=json!({"include":["turn"],"clips":{"turn":{"from":"rest","length":1.0,"loop":false,"ground":false,
            "tracks":{"bone:chest.rotation":[[0,0,0,0],[1,0,0,80]]}}}});
        let recipe=gb_core::Recipe::from_value(raw).unwrap();
        let asset=Source::from_recipe_selected(&recipe,None,true,Some(&["turn".into()])).unwrap();
        let built=crate::build_asset(&recipe,&crate::BuildOptions{dense:true,clips:Some(vec!["turn".into()]),..Default::default()}).unwrap();
        let glb=Source::from_bytes(&built.glb,0).unwrap();
        let wanted=vec!["head".to_owned()];
        let views=vec!["side".to_owned(),"joint:head".to_owned()];
        let show=ShowArgs{mode:"stretch".into(),time:None,between:None};
        let a=RenderArgs{views:views.clone(),clip:Some("turn".into()),frames:2,width:240,height:160,..Default::default()};
        for src in [&asset,&glb]{
            let (rest,rest_joints)=moving_scene(src,None,0.,&wanted).unwrap();
            let poses=prepare_moving_series(src,"turn",2,&show,&rest,&wanted).unwrap();
            let bind=rigid_joint(&rest_joints,"head").unwrap();
            let first=rigid_joint(&poses[0].joints,"head").unwrap();
            let last=rigid_joint(&poses[1].joints,"head").unwrap();
            assert!(len(sub(first.point,last.point))>1e-3,"head must actually travel");
            assert!(len(sub(first.basis[0],last.basis[0]))>0.4,"head must actually rotate");
            let cams=series_cameras(src,&rest,&rest_joints,&poses,&views,1.5).unwrap();
            let (mut lo,mut hi)=rest.bounds();
            for p in &poses{let (l,h)=p.posed.bounds();for k in 0..3{lo[k]=lo[k].min(l[k]);hi[k]=hi[k].max(h[k]);}}
            let old=gb_render::camera_for("side",lo,hi,rest.joint("head"),rest.joint("fore_paw_L"),1.5);
            let old=full_cam(lo,hi,lerp3(lo,hi,0.5),sub(old.eye,old.target),1.5);
            for world in &cams[0]{
                assert_eq!(world.camera.eye,old.eye);assert_eq!(world.camera.target,old.target);assert!(world.up.is_none());
            }
            let eye=relative_point(cams[1][0].camera.eye,first,bind);
            let target=relative_point(cams[1][0].camera.target,first,bind);
            let original_up=relative_vector(cams[1][0].up.unwrap(),first,bind);
            let (lo,hi)=rest.bounds();let radius=(len(sub(hi,lo))*0.12).max(1e-6);
            let (focus,mode)=joint_focus(src,&rest,"head",bind.point,radius).unwrap();
            assert!(mode.starts_with("nearby skin"),"{mode}");
            // A wrist/hand-sized terminal should not make every neighboring
            // limb vertex part of its local camera when those vertices have
            // no relevant skin influence.
            let paw=rest.joint("fore_paw_L").unwrap();
            let (paw_focus,paw_mode)=joint_focus(src,&rest,"fore_paw_L",paw,radius).unwrap();
            assert!(paw_mode.starts_with("nearby skin"),"{paw_mode}");
            let weights=joint_influences(src,&rest,"fore_paw_L").unwrap().unwrap();
            assert!(paw_focus.iter().zip(&weights).all(|(ids,w)|ids.iter().all(|&i|w[i]>0.)));
            let mut extra=0usize;
            for (m,w) in rest.meshes.iter().zip(&weights){
                let mut used=vec![false;m.positions.len()/3];
                for &i in &m.indices{used[i as usize]=true;}
                extra+=(0..used.len()).filter(|&i|used[i]&&w[i]==0.&&len(sub(point(m,i as u32),paw))<=radius).count();
            }
            if extra>0 {
                let nearby_count:usize=rest.meshes.iter().map(|m|{
                    let mut used=vec![false;m.positions.len()/3];
                    for &i in &m.indices{used[i as usize]=true;}
                    (0..used.len()).filter(|&i|used[i]&&len(sub(point(m,i as u32),paw))<=radius).count()
                }).sum();
                assert!(paw_focus.iter().map(Vec::len).sum::<usize>()<nearby_count);
            }
            for (p,view) in poses.iter().zip(&cams[1]){
                let frame=rigid_joint(&p.joints,"head").unwrap();
                assert!(len(sub(relative_point(view.camera.eye,frame,bind),eye))<1e-7);
                assert!(len(sub(relative_point(view.camera.target,frame,bind),target))<1e-7);
                assert!(len(sub(relative_vector(view.up.unwrap(),frame,bind),original_up))<1e-7);
                let f=norm(sub(view.camera.target,view.camera.eye));
                let right=norm(cross(f,view.up.unwrap()));let up=cross(right,f);
                let ty=(view.camera.fov_deg.to_radians()/2.).tan();
                // All actual posed vertices from the rest skin neighborhood
                // fit the same local camera, not just the joint marker.
                for (m,ids) in p.posed.meshes.iter().zip(&focus){
                    for &i in ids {
                        let d=sub(point(m,i as u32),view.camera.eye);let z=dot(d,f);
                        assert!(z>view.camera.near&&z<view.camera.far);
                        assert!(dot(d,right).abs()<z*ty*1.5&&dot(d,up).abs()<z*ty);
                    }
                }
            }
            let drawing=draw_series_poses(src,&a,"","turn",&show,&rest,&rest_joints,poses).unwrap();
            assert_eq!(drawing.report["jointRelativeViews"],json!(["joint:head"]));
            assert_eq!(drawing.files.files.len(),6);
        }
    }

    #[test]
    fn moving_stretch_preserves_actual_time_face_colors_on_recipe_and_export(){
        let walker=gb_core::Recipe::from_value(crate::bodies::walker("strain-series-walker")).unwrap();
        let recipe=crate::render::Source::from_recipe_selected(&walker,None,true,Some(&["walk".into()])).unwrap();
        let flyer=gb_core::Recipe::from_value(crate::bodies::flyer("strain-series-flyer")).unwrap();
        let b=crate::build_asset(&flyer,&crate::BuildOptions{dense:true,clips:Some(vec!["flap".into()]),..Default::default()}).unwrap();
        let glb=crate::render::Source::from_bytes(&b.glb,0).unwrap();
        for (src,clip) in [(&recipe,"walk"),(&glb,"flap")] {
            let rest=scene(src,None,0.).unwrap();
            let prepared=crate::strain::ShowRest::new(&rest).unwrap();
            let show=ShowArgs{mode:"stretch".into(),time:None,between:None};
            let series=prepare_moving_series(src,clip,3,&show,&rest,&[]).unwrap();
            assert_eq!(series.len(),3);
            let mut changed=false;
            for p in &series {
                let explicit=ShowArgs{time:Some(p.time),..show.clone()};
                let spec=sample_times(src,Some(clip),&explicit).unwrap();
                let posed=scene(src,Some(clip),spec.times[0]).unwrap();
                let mut m=prepared.measure(&rest,&posed).unwrap();
                choose_stretch_patch(&rest,&mut m);
                assert_eq!(p.values,m.values,"{clip} at {}",p.time);
                let palette=Palette::new("stretch",&m);
                let expected:Vec<Vec<_>>=m.values.iter().map(|r|r.iter().map(|&v|palette.color(v)).collect()).collect();
                let actual:Vec<Vec<_>>=p.values.iter().map(|r|r.iter().map(|&v|stretch_palette().color(v)).collect()).collect();
                assert_eq!(actual,expected);
                changed|=p.values.iter().flatten().flatten().any(|v|v.abs()>1e-4);
            }
            assert!(changed,"{clip} should exercise moving skin");
        }
    }

    #[test]
    fn moving_depth_preserves_selected_pair_and_floor_values_and_shared_scale(){
        let raw=crate::bodies::walker("depth-series");
        let recipe=gb_core::Recipe::from_value(raw).unwrap();
        let src=crate::render::Source::from_recipe_selected(&recipe,None,true,Some(&["walk".into()])).unwrap();
        let rest=scene(&src,None,0.).unwrap();
        let Source::Asset{asset,..}=&src else{unreachable!()};
        let face_parts=gb_motion::touch::face_parts(&asset.indices,&asset.region);
        let names:BTreeSet<String>=face_parts.iter().map(|&i|asset.regions[i as usize].clone()).collect();
        let pair:Vec<_>=names.into_iter().take(2).collect();
        assert_eq!(pair.len(),2);
        let a=RenderArgs{views:vec!["side".into(),"front".into()],clip:Some("walk".into()),frames:3,width:240,height:160,..Default::default()};
        for show in [ShowArgs{mode:"floor".into(),time:None,between:None},ShowArgs{mode:"overlap".into(),time:None,between:Some([pair[0].clone(),pair[1].clone()])}]{
            let series=prepare_moving_series(&src,"walk",a.frames,&show,&rest,&[]).unwrap();
            let between=show.between.as_ref().map(|p|(p[0].as_str(),p[1].as_str()));
            let overlap=if show.mode=="overlap"{Some(crate::show_overlap::Prepared::new(&src,&rest,between).unwrap())}else{None};
            let mut max=0f64;
            for p in &series{
                let explicit=ShowArgs{time:Some(p.time),..show.clone()};
                let spec=sample_times(&src,Some("walk"),&explicit).unwrap();
                let posed=scene(&src,Some("walk"),spec.times[0]).unwrap();
                let direct=if let Some(o)=&overlap{o.measure(&posed,Some("walk"),p.time).unwrap()}
                    else{crate::show_floor_pieces::floor(&src,&rest,&posed,Some("walk"),p.time,None).unwrap()};
                assert_eq!(p.values,direct.values,"{} at {}",show.mode,p.time);
                max=max.max(direct.values.iter().flatten().flatten().map(|v|v.abs()).fold(0.,f64::max));
            }
            let drawing=draw_series_poses(&src,&a,"","walk",&show,&rest,&[],series).unwrap();
            assert_eq!(drawing.report["scale"]["rawMaximum"].as_f64().unwrap(),max);
            assert_eq!(drawing.report["scale"]["maximum"].as_f64().unwrap(),if max<DEPTH_DISPLAY_MIN{0.}else{max});
            assert_eq!(drawing.report["between"],json!(show.between));
            assert_eq!(drawing.files.files.len(),8);
            assert_eq!(drawing.files.strips.len(),2);
            assert!(drawing.files.omitted.is_empty());
            assert_eq!(drawing.files.coverage["views"],json!(["side","front"]));
            assert_eq!(drawing.files.coverage["framesPerView"],3);
        }
    }

    #[test]
    fn colored_peak_pixels_are_visible_when_cover_is_removed() {
        // The front surface actually hides the red measured face at the same
        // projection. Only that cover is removed for the close-up.
        let scene=Scene{meshes:vec![triangle(0.),triangle(0.45)],joints:vec![]};
        let mut m=Measurement{values:vec![vec![Some(0.1)],vec![None]],priority:0.1,
            peak:Some((0,0)),summary:json!({}),units:"m".into(),
            cover:Some(vec![vec![false],vec![true]])};
        check_measure(&scene,&m).unwrap();
        let colors=vec![vec![WARM],vec![UNKNOWN]];
        let cam=Camera{eye:[0.,0.,4.],target:[0.,0.,0.],fov_deg:30.,near:0.04,far:40.};
        let opts=Options{width:128,height:128,ground:false,shadows:false,..Default::default()};
        let draw=|s:&Scene,c:&[Vec<[u8;3]>]|{
            let mut img=gb_render::raster::render_face_colors(&s.meshes,&cam,&opts,&lit(s,c,&cam)).unwrap();
            crate::inspect::ring(&mut img,&cam,[0.,0.,0.],[255,241,95]);img
        };
        let red_inside_ring=|img:&Image| {
            let mut n=0;
            for y in 58..71 {for x in 58..71 {
                let [r,g,b]=img.get(x,y);
                if r as i16-g as i16>40 && r as i16-b as i16>40{n+=1;}
            }} n
        };
        let full=draw(&scene,&colors);
        let (bare,bare_colors)=without(&scene,&colors,m.cover.as_ref());
        assert_eq!(bare.meshes[0].indices,scene.meshes[0].indices);
        assert!(bare.meshes[1].indices.is_empty()&&bare_colors[1].is_empty());
        let close=draw(&bare,&bare_colors);
        assert!(red_inside_ring(&full)<5,"opaque cover should hide measured face");
        assert!(red_inside_ring(&close)>80,"actual measured red surface must appear inside witness ring");
        m.cover=Some(vec![vec![true],vec![false]]);
        assert!(check_measure(&scene,&m).is_err(),"cannot remove the selected measured face");
        m.cover=Some(vec![vec![false]]);
        assert!(check_measure(&scene,&m).is_err(),"mask must preserve exact row dimensions");
    }

    #[test]
    fn hidden_stretch_witness_isolates_real_neighboring_faces() {
        let selected=RenderMesh{positions:vec![-0.8,-0.8,0.,0.8,-0.8,0.,0.8,0.8,0.,-0.8,0.8,0.],
            normals:[0.,0.,1.].repeat(4),indices:vec![0,1,2,0,2,3],..Default::default()};
        let scene=Scene{meshes:vec![selected,triangle(0.45),triangle(-0.45)],joints:vec![]};
        let colors=vec![vec![WARM,COOL],vec![UNKNOWN],vec![UNKNOWN]];
        let (patch,pc,count,_)=local_patch(&scene,&scene,&colors,(0,0),3);
        assert_eq!(count,2);
        assert_eq!(patch.meshes[0].indices,scene.meshes[0].indices);
        assert_eq!(pc[0],colors[0]);
        assert!(patch.meshes[1].indices.is_empty()&&patch.meshes[2].indices.is_empty());
        let at=center(face_points(&scene.meshes[0],0));
        let cam=Camera{eye:add(at,[0.,0.,4.]),target:at,fov_deg:30.,near:0.04,far:40.};
        let opts=Options{width:128,height:128,ground:false,shadows:false,..Default::default()};
        let mut image=gb_render::raster::render_face_colors(&patch.meshes,&cam,&opts,&lit(&patch,&pc,&cam)).unwrap();
        crate::inspect::ring(&mut image,&cam,at,[255,241,95]);
        let mut red=0;
        for y in 58..71 {for x in 58..71 {let [r,g,b]=image.get(x,y);
            if r as i16-g as i16>40&&r as i16-b as i16>40{red+=1;}
        }}
        assert!(red>80,"selected posed neighboring faces should be visible inside the ring");
    }

    #[test]
    fn extreme_triangle_label_distinguishes_squeeze_and_stretch() {
        assert_eq!(triangle_ratio_label(0.08,6.6),"WORST TRIANGLE: SQUEEZED TO LESS THAN 0.1X");
        assert_eq!(triangle_ratio_label(0.2,10.),"WORST TRIANGLE: STRETCHED TO 10.0X");
        assert_eq!(triangle_ratio_label(0.,20.),"WORST TRIANGLE: SQUEEZED TO 0X");
        assert_eq!(triangle_ratio_label(0.5,2.),"WORST TRIANGLE: STRETCHED TO 2.0X");
        assert_eq!(triangle_ratio_label(1.,1.),"WORST TRIANGLE: 1.0X (UNCHANGED LENGTH)");
    }

    #[test]
    fn stretch_scale_and_patch_selection_do_not_let_one_sliver_set_color() {
        // A tiny face whose three corners sit on large faces must have small
        // weight. The actual worst ratio remains in the report regardless.
        let mesh=RenderMesh {
            positions:vec![0.,0.,0.,1.,0.,0.,0.,0.0001,0.,0.,1.,0.,1.,1.,0.,-1.,0.,0.,0.,-1.,0.],
            indices:vec![0,1,2,0,3,4,1,4,6,2,5,3],..Default::default()
        };
        let rest=Scene{meshes:vec![mesh],joints:vec![]};
        let mut m=Measurement{values:vec![vec![Some(7.0),Some(1.0),Some(1.0),Some(1.0)]],
            priority:7.,peak:Some((0,0)),summary:json!({"peakRatios":{"minimumPrincipalRatio":1.0,"maximumPrincipalRatio":128.0}}),
            units:"log2 ratio".into(),cover:None};
        let pal=Palette::new("stretch",&m);
        assert_eq!(pal.color(Some(1.)),WARM);
        assert_eq!(pal.color(Some(-1.)),COOL);
        assert_eq!(pal.color(Some(7.)),WARM);
        choose_stretch_patch(&rest,&mut m);
        assert!(m.priority<1.01&&m.priority>=1.0,"area weighted patch score {}",m.priority);
        assert_eq!(m.summary["worstSingleTriangle"]["face"],0);
        assert_eq!(m.summary["worstSingleTriangle"]["rawRatios"]["maximumPrincipalRatio"],128.0);
        assert_eq!(m.summary["patchSelection"]["capAbsLog2Ratio"],4.0);
    }
}
