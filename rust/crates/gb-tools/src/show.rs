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
}
struct Samples { times:Vec<f64>, candidates:usize, method:&'static str }
const MAX_SAMPLES:usize=513;

fn sample_times(src:&Source, clip:Option<&str>, show:&ShowArgs)->Result<Samples> {
    ensure!(["stretch","overlap","floor","pieces"].contains(&show.mode.as_str()),
        "unknown --show {:?}; use stretch, overlap, floor or pieces",show.mode);
    if let Some([a,b])=&show.between {
        ensure!(show.mode=="overlap" && !a.is_empty() && !b.is_empty() && a!=b,
            "--between requires --show overlap and two distinct part names");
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
    ensure!(m.priority.is_finite()&&m.priority>=0.,"invalid diagnostic sample priority");
    if let Some((i,j))=m.peak {
        ensure!(m.values.get(i).and_then(|row|row.get(j)).is_some_and(Option::is_some),
            "diagnostic peak does not identify a measured face");
    }
    Ok(())
}

const UNKNOWN:[u8;3]=[100,100,100];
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
        let max=m.values.iter().flatten().flatten().map(|v|v.abs()).fold(0.,f64::max);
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
                "units":self.units,"unknown":UNKNOWN,"compression":COOL,"neutral":ZERO,"extension":WARM}),
            "pieces"=>json!({"kind":"categorical component ID","units":self.units,"unknown":UNKNOWN}),
            _=>json!({"kind":"depth","minimum":0.0,"maximum":self.max,"units":self.units,
                "unknown":UNKNOWN,"zero":ZERO,"maximumColor":WARM})
        }
    }
    fn stops(&self, peak:Option<f64>)->Vec<([u8;3],String)> {
        let mut out=match self.mode.as_str() {
            "stretch" if self.max==0.=>vec![(ZERO,"1x".into())],
            "floor"|"overlap" if self.max==0.=>vec![(ZERO,"0".into())],
            "stretch"=>vec![(COOL,format!("{:.4}x",2f64.powf(-self.max))),(ZERO,"1x".into()),
                (WARM,format!("{:.4}x",2f64.powf(self.max)))],
            "pieces"=>peak.map(|id|vec![(component_color(id),format!("component {id:.0}"))]).unwrap_or_default(),
            _=>vec![(ZERO,"0".into()),(WARM,format!("{:.5} {}",self.max,self.units))]
        };
        out.push((UNKNOWN,"unmeasured".into()));out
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

// Use the same kind of exact posed surface ray test as inspect's witness
// camera. A colored ring is explicitly see-through even if no ray can see
// the face; isolation then draws only the real selected triangle.
fn auto_camera(s:&Scene,peak:Option<(usize,usize)>,anchor:Option<V3>,aspect:f64,floor:bool)->Result<(Camera,bool)> {
    let (lo,hi)=s.bounds();
    ensure!(lo.iter().chain(hi.iter()).all(|v|v.is_finite()),"diagnostic has no finite geometry bounds");
    let mid=lerp3(lo,hi,0.5);
    let target=if floor {[mid[0],0.,mid[2]]}else{mid};
    let Some((mi,fi))=peak else {return Ok((full_cam(lo,hi,target,[1.,0.,0.],aspect),false))};
    let tri=face_points(&s.meshes[mi],fi);let at=anchor.unwrap_or_else(||center(tri));
    let normal=norm(cross(sub(tri[1],tri[0]),sub(tri[2],tri[0])));
    let dirs=if floor {vec![[1.,0.,0.],[-1.,0.,0.],[0.,0.,1.],[0.,0.,-1.]]} else {
        vec![normal,scale(normal,-1.),[1.,0.1,0.],[-1.,0.1,0.],[0.,0.12,1.],
             [0.,0.12,-1.],[0.12,0.85,0.25],[0.12,-0.85,0.25]]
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
    let mut marked=None;
    // Inset triangle sample points avoid calling a silhouette vertex visible
    // when the actual middle of its face is blocked.
    let probes=[at,lerp3(at,tri[0],0.6),lerp3(at,tri[1],0.6),lerp3(at,tri[2],0.6)];
    for dir in dirs {
        if len(dir)<1e-8 {continue}
        let cam=full_cam(lo,hi,target,dir,aspect);
        let midpoint=visible(&cam,at);
        let count=probes.iter().filter(|&&p|visible(&cam,p)).count();
        let face_on=dot(norm(sub(cam.eye,at)),normal).abs();
        let score=(if midpoint {10.}else{0.})+count as f64+face_on;
        if marked.as_ref().is_none_or(|(best,_,_)|score>*best){marked=Some((score,cam,midpoint));}
    }
    let (_,cam,visible)=marked.context("no diagnostic camera direction")?;
    Ok((cam,visible))
}
fn peak_names(src:&Source,s:&Scene,m:&Measurement)->Vec<String> {
    let mut out=BTreeSet::new();
    if let Some(n)=m.summary["peakName"].as_str(){if !n.is_empty(){out.insert(n.into());}}
    for n in m.summary["peakParts"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if !n.is_empty(){out.insert(n.into());}
    }
    if let Some((mi,fi))=m.peak {
        if let Ok((name,parts))=crate::show_floor_pieces::review_peak_names(src,s,(mi,fi)){
            if !name.is_empty(){out.insert(name);}
            out.extend(parts.into_iter().filter(|p|!p.is_empty()));
        }
        if out.is_empty(){out.insert(format!("render mesh {mi} face {fi}"));}
    }
    out.into_iter().collect()
}
fn isolated(s:&Scene,peak:(usize,usize),anchor:Option<V3>,color:[u8;3],aspect:f64,opts:&Options)->Result<Image> {
    let (mi,fi)=peak;let tri=face_points(&s.meshes[mi],fi);let at=center(tri);
    let mut lo=tri[0];let mut hi=lo;
    for p in tri {for k in 0..3 {lo[k]=lo[k].min(p[k]);hi[k]=hi[k].max(p[k]);}}
    let normal=norm(cross(sub(tri[1],tri[0]),sub(tri[2],tri[0])));
    let dir=if len(normal)>1e-8 {normal}else{[1.,0.1,0.]};
    let d=len(sub(hi,lo)).max(1e-6)*0.2;
    let cam=full_cam(sub(lo,[d;3]),add(hi,[d;3]),at,dir,aspect);
    let m=RenderMesh{positions:tri.into_iter().flatten().map(|v|v as f32).collect(),
        indices:vec![0,1,2],..Default::default()};
    let mut img=gb_render::raster::render_face_colors(&[m],&cam,opts,&[vec![color]])?;
    // A collapsed triangle may not have an area to draw.
    crate::inspect::ring(&mut img,&cam,anchor.unwrap_or(at),[255,241,95]);
    Ok(img)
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
        check_measure(&posed,&m)?;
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
    let has_peak=m.peak.filter(|_|m.priority>0.||show.mode=="pieces");
    let witness=has_peak.map(|p|witness(&posed,&m,&show.mode,p));
    let at=witness.map(|w|w.0);
    let counterpart=has_peak.filter(|_|show.mode=="overlap").and_then(|_|json_point(&m.summary["peakWitness"]["target"]["point"]));
    let peak_value=has_peak.and_then(|(i,j)|m.values[i][j]);
    let peak=has_peak.map(|(mesh,face)|json!({"mesh":mesh,"face":face,"value":peak_value,"point":at,"pointKind":witness.map(|w|w.1),"partNames":names}));
    let n=1+usize::from(has_peak.is_some())+a.views.len();
    gb_render::picture_size::sheet(a.width,a.height,n,n.min(2),false)?;
    let aspect=a.width as f64/a.height as f64;let floor=show.mode=="floor";
    let (cam,visible)=auto_camera(&posed,has_peak,at,aspect,floor)?;
    let opts=Options{width:a.width,height:a.height,ground:false,shadows:false,..Default::default()};
    let context=|cam:&Camera,level_floor:bool|->Result<Image>{
        let mut img=gb_render::raster::render_face_colors(&posed.meshes,cam,&opts,&colors)?;
        // The auto floor camera is level with y=0: the dashed line is the
        // exact projected reference plane, not an opaque floor that hides skin.
        if floor&&level_floor {let y=img.h/2;for x in 0..img.w {if (x/8)%2==0 {img.set(x,y,[28,28,28]);}}}
        if let Some(p)=counterpart {crate::inspect::ring(&mut img,cam,p,[255,152,38]);}
        if let Some(p)=at {crate::inspect::ring(&mut img,cam,p,[255,241,95]);}
        Ok(img)
    };
    let mut panels=vec![Panel{label:if at.is_some()&&!visible{"auto context - ring is see-through".into()}else{"auto context".into()},
        image:context(&cam,floor)?}];
    if let Some(p)=has_peak {
        panels.push(Panel{label:"isolated measured triangle - surrounding skin omitted".into(),
            image:isolated(&posed,p,at,palette.color(peak_value),aspect,&opts)?});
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
        panels.push(Panel{label:format!("view {v}"),image:context(&camera,false)?});
    }
    let counts=(m.values.iter().flatten().filter(|v|v.is_some()).count(),
        m.values.iter().flatten().filter(|v|v.is_none()).count());
    let mut meta=vec![format!("{} | {} | {} at {:.6}s",show.mode,source_detail,clip.unwrap_or("rest"),time),
        format!("sampled {} of {} candidates; {} faces measured, {} unmeasured at selected pose",spec.times.len(),spec.candidates,counts.0,counts.1)];
    if !names.is_empty(){meta.push(format!("peak parts: {}",names.join(", ")));}
    if floor{meta.push("depth below world Y=0; dashed floor line in auto context".into());}
    if counterpart.is_some(){meta.push("yellow source ring; orange other witness; both see-through".into());}
    if m.summary["peakWitness"]["estimated"]==true {meta.push("peak witness includes an estimate; see measurement details".into());}
    if counts.0==0 {meta.push("no measured faces at selected pose; gray is unmeasured".into());}
    else if m.priority==0.&&show.mode!="pieces"{meta.push("no nonzero value in the selected measurements".into());}
    let views=panels.iter().map(|p|p.label.clone()).collect::<Vec<_>>();
    let tiles=label_panels(panels,&meta,&palette,peak_value)?;
    let report=json!({"metric":show.mode,"sourceDetail":source_detail,"lod":lod,"clip":clip,"time":time,
        "sampling":{"method":spec.method,"candidateCount":spec.candidates,"sampledCount":spec.times.len(),
            "omittedCount":spec.candidates-spec.times.len(),"times":spec.times,"measuredSamples":measured_samples},
        "units":m.units,"peak":peak,"peakPointVisibleInContext":visible,
        "measuredFaces":counts.0,"unmeasuredFaces":counts.1,
        "measurement":m.summary,"scale":palette.report(),"views":views,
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
