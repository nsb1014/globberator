//! Visualize the image observations a fit actually evaluated. No report paths
//! are followed and no recipe, camera, fit or mesh is rebuilt here.
use anyhow::{bail,ensure,Context,Result};
use gb_core::math::{sub,V3};
use gb_render::Image;
use serde_json::{json,Value};
use std::{collections::{BTreeMap,BTreeSet},io::{BufReader,Read,Write},path::Path};

const MAX_FILE:u64=64*1024*1024;
const MAX_PIXELS:usize=16*1024*1024;
const MAX_DIM:usize=8192;
const TARGET:[u8;3]=[255,255,255];
const PRIOR:[u8;3]=[255,151,45];
const AFTER:[u8;3]=[40,230,120];
const ASSEMBLED:[u8;3]=[75,185,255];
const DARK:[u8;3]=[20,24,30];
type Px=[f64;2];

fn read_report(path:&Path)->Result<Value>{
    let meta=gb_core::file_access::metadata(path).with_context(||format!("opening fit report {}",path.display()))?;
    ensure!(meta.is_file()&&meta.len()<=MAX_FILE,"reference overlay: fit report must be a local file at most 64 MiB");
    let file=gb_core::file_access::open(path)?;
    let mut bytes=vec![];
    file.take(MAX_FILE+1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64<=MAX_FILE,"reference overlay: fit report exceeds 64 MiB");
    serde_json::from_slice(&bytes).context("reference overlay: invalid fit report JSON")
}
fn dimensions(v:&Value)->Result<[usize;2]>{
    let size:[usize;2]=serde_json::from_value(v.clone()).context("reference overlay: report needs recorded integer imageSize; regenerate reference measure and fit for older reports")?;
    ensure!(size.iter().all(|&n|n>0&&n<=MAX_DIM)&&size[0].checked_mul(size[1]).is_some_and(|n|n<=MAX_PIXELS),
        "reference overlay: image dimensions exceed bounded 8192 per side/16M pixels");
    Ok(size)
}
fn decode(path:&Path,size:[usize;2])->Result<Image>{
    let meta=gb_core::file_access::metadata(path).with_context(||format!("opening explicit PNG {}",path.display()))?;
    ensure!(meta.is_file()&&meta.len()<=MAX_FILE,"reference overlay: PNG must be a local file at most 64 MiB");
    let f=gb_core::file_access::open(path)?;
    let mut decoder=png::Decoder::new(BufReader::new(f.take(MAX_FILE+1)));
    decoder.set_transformations(png::Transformations::EXPAND|png::Transformations::STRIP_16);
    decoder.set_limits(png::Limits{bytes:64*1024*1024});
    let mut reader=decoder.read_info().context("reference overlay: invalid PNG header")?;
    ensure!(reader.info().animation_control.is_none(),"reference overlay: expected a still PNG, not animated PNG");
    let actual=[reader.info().width as usize,reader.info().height as usize];
    ensure!(actual==size,"reference overlay: PNG dimensions {actual:?} do not match recorded imageSize {size:?}");
    let n=reader.output_buffer_size();
    ensure!(n<=MAX_PIXELS*4,"reference overlay: decoded PNG exceeds 64 MiB");
    let mut data=vec![0;n];
    let frame=reader.next_frame(&mut data).context("reference overlay: invalid PNG data")?;
    ensure!([frame.width as usize,frame.height as usize]==size&&frame.bit_depth==png::BitDepth::Eight,"reference overlay: unexpected PNG frame layout");
    let channels=frame.color_type.samples();
    ensure!(matches!(frame.color_type,png::ColorType::Rgb|png::ColorType::Rgba|png::ColorType::Grayscale|png::ColorType::GrayscaleAlpha)
        &&frame.buffer_size()==size[0]*size[1]*channels,"reference overlay: unsupported decoded PNG format");
    let mut img=Image::new(size[0],size[1],[255;3]);
    // Preserve source RGB. Composite transparent pixels on white for the
    // RGB annotation canvas; the explicit input image is never modified.
    for (dst,p) in img.px.iter_mut().zip(data[..frame.buffer_size()].chunks_exact(channels)){
        let alpha=if channels==2||channels==4{p[channels-1] as u32}else{255};
        for k in 0..3 {
            let c=p[if channels<=2{0}else{k}] as u32;
            dst[k]=((c*alpha+255*(255-alpha)+127)/255) as u8;
        }
    }
    Ok(img)
}
fn point<const N:usize>(v:&Value,path:&str)->Result<[f64;N]>{
    let a=v.as_array().with_context(||format!("reference overlay: invalid {path}: expected {N} coordinates"))?;
    ensure!(a.len()==N,"reference overlay: invalid {path}: expected {N} coordinates");
    let mut out=[0.;N];
    for (i,x) in a.iter().enumerate(){
        out[i]=x.as_f64().filter(|n|n.is_finite()&&n.abs()<=1e12).with_context(||format!("reference overlay: invalid {path}[{i}]"))?;
    }
    Ok(out)
}
fn label<'a>(v:&'a Value,key:&str)->Result<&'a str>{
    let s=v[key].as_str().with_context(||format!("reference overlay: missing {key} identity"))?;
    ensure!(!s.is_empty()&&s.len()<=1024,"reference overlay: invalid {key} identity");
    Ok(s)
}
struct Row {bone:String,landmark:String,target:Option<Px>,before:Option<Px>,after:Option<Px>,assembled:Option<Px>}
struct Data {size:[usize;2],view:String,time:Option<f64>,evaluation:&'static str,written:bool,rows:Vec<Row>}
fn rest(report:&Value,view:&str,time:Option<f64>)->Result<Data>{
    ensure!(time.is_none(),"reference overlay: --time is only for calibrated motion reports");
    let sources=report["sources"].as_array().context("reference overlay: rig fit needs saved sources")?;
    let index=if let Ok(i)=view.parse::<usize>() {
        ensure!(i<sources.len(),"reference overlay: source index {i} out of range");i
    } else {
        let matches:Vec<_>=sources.iter().enumerate().filter(|(_,s)|s["view"]==view).map(|(i,_)|i).collect();
        ensure!(matches.len()==1,"reference overlay: select a unique rest view name or zero-based source index; {view:?} matched {}",matches.len());matches[0]
    };
    let s=&sources[index];
    let name=label(s,"view")?;
    let project=crate::silhouette::projection(name)?;
    let origin:V3=point(&s["origin"],"source.origin")?;
    let pixel:Px=point(&s["originPixels"],"source.originPixels")?;
    let scale=s["unitsPerPixel"].as_f64().filter(|x|x.is_finite()&&*x>0.).context("reference overlay: invalid frozen unitsPerPixel")?;
    let flip=s["flipX"].as_bool().context("reference overlay: invalid frozen flipX")?;
    let convert=|v:&Value,key:&str|->Result<Px>{
        let p=point(v,key)?;
        let d=project(sub(p,origin));
        let px=[pixel[0]+if flip{-d[0]/scale}else{d[0]/scale},pixel[1]+d[1]/scale];
        ensure!(px.iter().all(|x|x.is_finite()&&x.abs()<=1e12),"reference overlay: invalid projected {key}");
        Ok(px)
    };
    let mut rows=vec![];
    for r in report["observations"].as_array().context("reference overlay: missing rig observations")? {
        if r["view"].as_u64()!=Some(index as u64){continue;}
        let assembled=if report["assembled"]==true {
            Some(convert(&r["afterAssembled"],"afterAssembled")?)
        }else{None};
        rows.push(Row{bone:label(r,"bone")?.into(),landmark:label(r,"landmark")?.into(),
            target:Some(point(&r["pixel"],"pixel")?),before:Some(convert(&r["before"],"before")?),
            after:Some(convert(&r["after"],"after")?),assembled});
    }
    Ok(Data{size:dimensions(&s["imageSize"])?,view:format!("{name} (source {index})"),time:None,
        evaluation:if report["assembled"]==true{"draft and assembled rest"}else{"draft rest"},written:report["recipe"].is_string(),rows})
}
fn motion(report:&Value,view:&str,time:Option<f64>)->Result<Data>{
    ensure!(report["units"]=="pixels","reference overlay: motion report must contain calibrated 2D image observations, not metre targets");
    let cameras=report["cameras"].as_object().context("reference overlay: missing calibrated cameras")?;
    let c=cameras.get(view).with_context(||format!("reference overlay: camera {view:?} not found"))?;
    let t=time.filter(|x|x.is_finite()).context("reference overlay: --time must be an exact observed sample time for motion")?;
    let samples=report["observations"].as_array().context("reference overlay: missing observed motion samples")?;
    let selected:Vec<_>=samples.iter().filter(|s|s["kind"]=="observed"&&s["time"].as_f64()==Some(t)).collect();
    ensure!(selected.len()==1,"reference overlay: no unique exact observed sample at {t}s (midpoints/interpolation are not observations)");
    let mut mapping=BTreeMap::new();
    for m in report["landmarkMappings"].as_array().context("reference overlay: missing landmark mappings")?{
        ensure!(mapping.insert(label(m,"landmark")?,label(m,"bone")?).is_none(),"reference overlay: duplicate landmark mapping");
    }
    let mut rows=vec![];
    for r in selected[0]["landmarks"].as_array().context("reference overlay: missing observed landmarks")?{
        if r["view"]!=view{continue;}
        let l=label(r,"landmark")?;
        let b=mapping.get(l).context("reference overlay: landmark has no mapped bone")?;
        let (target,before,after)=if r["observed"]==false {
            // The report has world poses here, not observed pixel points.
            (None,None,None)
        }else{
            (Some(point(&r["targetPx"],"targetPx")?),Some(point(&r["beforePx"],"beforePx")?),Some(point(&r["afterPx"],"afterPx")?))
        };
        rows.push(Row{bone:(*b).into(),landmark:l.into(),target,before,after,assembled:None});
    }
    let written=report["candidateWritten"].as_bool().context("reference overlay: missing saved-candidate status")?;
    Ok(Data{size:dimensions(&c["imageSize"])?,view:view.into(),time:Some(t),
        evaluation:if report["assembledGroundShiftM"].is_number()||report["rigEvaluation"]=="assembled" {"assembled motion skeleton"}else{"draft motion skeleton"},written,rows})
}
fn status(p:Option<Px>,size:[usize;2])->(&'static str,Option<(i64,i64)>){
    let Some([x,y])=p else{return ("missing",None)};
    if x<0.||y<0.||x>=size[0] as f64||y>=size[1] as f64{return ("outside",None);}
    ("visible",Some((x.round().min((size[0]-1) as f64) as i64,y.round().min((size[1]-1) as f64) as i64)))
}
fn link(img:&mut Image,a:Option<(i64,i64)>,b:Option<(i64,i64)>,c:[u8;3]){
    if let (Some(a),Some(b))=(a,b){crate::motion_diagnose::line(img,a,b,c);}
}
fn mark(img:&mut Image,p:Option<(i64,i64)>,color:[u8;3],r:i64,shape:usize){
    if let Some((x,y))=p{
        for dy in -r-1..=r+1 {for dx in -r-1..=r+1 {
            let inside=match shape{0=>dx.abs()<=1||dy.abs()<=1,1=>dx.abs().max(dy.abs())>=r-1,_=>dx*dx+dy*dy<=r*r};
            if inside&&x+dx>=0&&y+dy>=0 {
                let edge=dx.abs()>r||dy.abs()>r;
                img.set((x+dx) as usize,(y+dy) as usize,if edge{DARK}else{color});
            }
        }}
    }
}
fn clean_label(s:&str)->String{s.chars().take(56).map(|c|if c.is_ascii_graphic()||c==' '{c}else{'?'}).collect()}
fn annotation(img:&mut Image,where_:Option<(i64,i64)>,text:&str){
    if let Some((x,y))=where_ {
        let text=clean_label(text);
        let width=text.len()*6+2;
        let px=if x as usize+8+width<=img.w{x as usize+8}else{(x as usize).saturating_sub(width+8)};
        let py=(y as usize).saturating_sub(9).min(img.h.saturating_sub(9));
        img.fill(px,py,width,9,DARK);
        img.text(px+1,py+1,&text,1,TARGET);
    }
}

pub fn overlay(report:&Path,image:&Path,view:&str,time:Option<f64>,out:&Path)->Result<Value>{
    ensure!(!gb_core::file_access::exists(out),"reference overlay: choose a new output PNG (no overwrite)");
    ensure!(out.extension().and_then(|x|x.to_str()).is_some_and(|x|x.eq_ignore_ascii_case("png")),"reference overlay: --out must be a PNG filename");
    let report=read_report(report)?;
    let data=if report["sources"].is_array()&&report["draft"]==true {rest(&report,view,time)?}else if report["cameras"].is_object(){motion(&report,view,time)?}else{bail!("reference overlay: expected a rig fit or calibrated 2D motion fit report")};
    ensure!(!data.rows.is_empty()&&data.rows.len()<=512,"reference overlay: selected view needs 1..512 mapped landmark rows");
    let mut seen=BTreeSet::new();
    ensure!(data.rows.iter().all(|r|seen.insert((&r.bone,&r.landmark))),"reference overlay: duplicate mapped landmark in selected view");
    let mut img=decode(image,data.size)?;
    let mut rows=vec![];
    let mut counts=BTreeMap::<&str,usize>::new();
    for row in &data.rows {
        let (ts,t)=status(row.target,data.size);let (bs,b)=status(row.before,data.size);let (cs,c)=status(row.after,data.size);let (as_,a)=status(row.assembled,data.size);
        // Only draw actual in-frame endpoints; never clamp an out-of-frame
        // observation to the picture edge or synthesize a hidden position.
        link(&mut img,b,t,PRIOR);link(&mut img,c,t,AFTER);link(&mut img,a,t,ASSEMBLED);
        mark(&mut img,b,PRIOR,6,1);mark(&mut img,c,AFTER,4,1);mark(&mut img,a,ASSEMBLED,3,2);mark(&mut img,t,TARGET,3,0);
        annotation(&mut img,t.or(c).or(b).or(a),&format!("{} / {}",row.landmark,row.bone));
        for s in [ts,bs,cs]{*counts.entry(s).or_default()+=1;}
        if row.assembled.is_some(){*counts.entry(as_).or_default()+=1;}
        let state=|p,s|json!({"positionPx":p,"status":s});
        let mut v=json!({"landmark":row.landmark,"bone":row.bone,"target":state(row.target,ts),"prior":state(row.before,bs),"candidate":state(row.after,cs)});
        if row.assembled.is_some(){v["assembled"]=state(row.assembled,as_);}
        rows.push(v);
    }
    // Legend outside the picture, keeping the source image coordinates and
    // dimensions unscaled. This also avoids hiding points near the top edge.
    let mut canvas=Image::new(img.w,img.h+48,DARK);
    canvas.blit(&img,0,0);
    let text=if data.written{"CANDIDATE WRITTEN"}else{"EVALUATED / NOT WRITTEN"};
    canvas.text(4,img.h+3,&format!("{} | {text}",data.evaluation),1,TARGET);
    canvas.text(4,img.h+14,"WHITE: TARGET",1,TARGET);
    canvas.text(4,img.h+25,"ORANGE: PRIOR",1,PRIOR);
    canvas.text((img.w/2).max(4),img.h+14,"GREEN: CANDIDATE",1,AFTER);
    if data.evaluation=="draft and assembled rest" {canvas.text((img.w/2).max(4),img.h+25,"BLUE: ASSEMBLED",1,ASSEMBLED);}
    canvas.text(4,img.h+36,&format!("{} OUTSIDE / {} MISSING",counts.get("outside").copied().unwrap_or(0),counts.get("missing").copied().unwrap_or(0)),1,TARGET);
    let mut f=gb_core::file_access::create_new(out).context("reference overlay: choose a new output PNG")?;
    // The encoded canvas is bounded by the same input pixel cap plus legend.
    f.write_all(&canvas.png())?;
    Ok(json!({"image":out,"sourceImageSize":data.size,"outputImageSize":[canvas.w,canvas.h],
        "view":data.view,"time":data.time,"evaluation":data.evaluation,"candidateWritten":data.written,
        "points":rows,"counts":counts,"note":"Target/prior/candidate pixel points from saved calibration only; outside or missing points are not drawn. Transparent source pixels composite onto white. Not an acceptance or depth/skin check."}))
}
