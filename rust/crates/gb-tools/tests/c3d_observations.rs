mod common;
use gb_core::{math::*, Recipe};
use serde_json::{json,Value};
use std::path::Path;

const P:usize=1024; // parameter block 3, deliberately not conventional block 2
const D:usize=2048; // data block 5; two parameter blocks
const RATE:f32=59.94;

// Independently authored C3D bytes. No production writer/parser used.
// Records are emitted by the documented field layout; linked offsets are
// relative to the offset word, with terminal pointer zero.
fn put16(b:&mut[u8],i:usize,v:u16){b[i..i+2].copy_from_slice(&v.to_le_bytes());}
fn putf(b:&mut[u8],i:usize,v:f32){b[i..i+4].copy_from_slice(&v.to_le_bytes());}
fn record(b:&mut Vec<u8>, name:&str,id:i8,locked:bool,payload:&[u8],last:bool){
    let n=name.len() as i8;
    b.extend([(if locked{-n}else{n}) as u8,id as u8]);b.extend(name.as_bytes());
    let offset=if last{0}else{2+payload.len() as u16};
    b.extend(offset.to_le_bytes());b.extend(payload);
}
fn param(b:&mut Vec<u8>,group:u8,name:&str,kind:i8,dims:&[u8],data:&[u8],last:bool){
    let mut payload=vec![kind as u8,dims.len() as u8];payload.extend(dims);payload.extend(data);payload.push(0);
    record(b,name,group as i8,name=="SCALE",&payload,last);
}
fn integer(b:&mut Vec<u8>,group:u8,name:&str,val:u16){param(b,group,name,2,&[],&val.to_le_bytes(),false);}
fn real(b:&mut Vec<u8>,group:u8,name:&str,val:f32){param(b,group,name,4,&[],&val.to_le_bytes(),false);}
fn string(b:&mut Vec<u8>,group:u8,name:&str,val:&str){param(b,group,name,-1,&[val.len() as u8],val.as_bytes(),false);}
#[derive(Clone,Copy)]
struct Pt{xyz:[f32;3],packed:i16}
fn fixture(scale:f32,rate:f32,labels:&[&str],units:&str,frames:&[Vec<Pt>],analog:[u16;2],float_count:bool,extra_long:bool)->Vec<u8>{
    let mut b=vec![0;D];
    b[0]=3;b[1]=0x50;
    put16(&mut b,2,labels.len() as u16);put16(&mut b,4,analog[0]*analog[1]);
    put16(&mut b,6,101);put16(&mut b,8,555); // provenance, intentionally not actual stored count
    putf(&mut b,12,scale);put16(&mut b,16,5);put16(&mut b,18,analog[1]);putf(&mut b,20,rate);
    let mut p=vec![0,0,2,84];
    // Parameters preceding group records, nonsequential group IDs, locked SCALE.
    integer(&mut p,7,"USED",labels.len() as u16);real(&mut p,7,"SCALE",scale);real(&mut p,7,"RATE",rate);
    integer(&mut p,7,"DATA_START",5);
    if extra_long{
        if float_count{real(&mut p,7,"FRAMES",65535.);}else{integer(&mut p,7,"FRAMES",65535);}
        real(&mut p,7,"LONG_FRAMES",65536.);
    }
    else if float_count{real(&mut p,7,"FRAMES",frames.len() as f32);}
    else{integer(&mut p,7,"FRAMES",frames.len() as u16);}
    let width=labels.iter().map(|s|s.len()).max().unwrap().max(1);
    let mut names=vec![];for label in labels {names.extend(label.as_bytes());names.extend(std::iter::repeat_n(b' ',width-label.len()));}
    param(&mut p,7,"LABELS",-1,&[width as u8,labels.len() as u8],&names,false);
    string(&mut p,7,"UNITS",units);
    record(&mut p,"POINT",-7,false,&[0],false);
    integer(&mut p,3,"USED",analog[0]);real(&mut p,3,"RATE",rate*analog[1] as f32);
    record(&mut p,"ANALOG",-3,false,&[0],true);
    assert!(p.len()<D-P);b[P..P+p.len()].copy_from_slice(&p);
    for (f,points) in frames.iter().enumerate(){
        assert_eq!(points.len(),labels.len());
        for point in points {
            if scale>0.{
                for xyz in point.xyz {b.extend(((xyz/scale).round() as i16).to_le_bytes());}
                b.extend(point.packed.to_le_bytes());
            }else{
                for xyz in point.xyz{b.extend(xyz.to_le_bytes());}
                b.extend((point.packed as f32).to_le_bytes());
            }
        }
        // Distinct outlier analog values deliberately interleaved every frame:
        // treating them as later XYZ values would yield obviously wrong points.
        for i in 0..analog[0]*analog[1]{
            if scale>0.{b.extend((25000+i as i16-f as i16).to_le_bytes());}
            else{b.extend((9000.+i as f32+f as f32).to_le_bytes());}
        }
    }
    b
}
fn sample_frames()->Vec<Vec<Pt>>{
    vec![
        vec![Pt{xyz:[10.,-20.,30.],packed:0x05c8},Pt{xyz:[50.,100.,150.],packed:0x0400}],
        vec![Pt{xyz:[-30.,45.,60.],packed:0x80ffu16 as i16},Pt{xyz:[55.,105.,155.],packed:0}],
        vec![Pt{xyz:[20.,-25.,40.],packed:0x0180},Pt{xyz:[65.,110.,165.],packed:0x0110}],
    ]
}
fn mapping()->Value{
    json!({"source":{"metersPerUnit":0.001,"up":"+Z","forward":"-Y","handedness":"right","frame":"world","targetOriginM":[0.1,0.2,0.3]},
        "clip":"act","length":2./RATE as f64,"rotations":["joint"],"rootTranslation":true,
        "landmarks":{"one":{"marker":0,"bone":"joint"},"two":{"marker":1,"bone":"joint","offsetM":[0.02,0.,0.]}}})
}
fn call(dir:&Path,bytes:&[u8],m:&Value,label:&str)->anyhow::Result<(Value,Value)>{
    let src=dir.join("source.c3d");let mp=dir.join("map.json");let out=dir.join(format!("{label}.json"));
    std::fs::write(&src,bytes)?;common::write_json(&mp,m);
    let a=common::digest(&src);let b=common::digest(&mp);let before=out.exists().then(||common::digest(&out));
    let r=common::cli(&["motion","c3d-observations",src.to_str().unwrap(),"--map",mp.to_str().unwrap(),"--out",out.to_str().unwrap()]);
    assert_eq!(a,common::digest(&src));assert_eq!(b,common::digest(&mp));
    match r{
        Ok(r)=>Ok((r,common::read_json(&out))),
        Err(e)=>{assert_eq!(before,out.exists().then(||common::digest(&out)));Err(e)}
    }
}
fn inspect(dir:&Path,bytes:&[u8])->anyhow::Result<Value>{
    let src=dir.join("inspect.c3d");std::fs::write(&src,bytes)?;
    common::cli(&["motion","c3d-inspect",src.to_str().unwrap()])
}
fn v(a:&Value)->V3{serde_json::from_value(a.clone()).unwrap()}
fn near(a:&Value,b:V3){assert!(len(sub(v(a),b))<1e-8,"{a} != {b:?}");}

#[test]
fn integer_and_float_marker_equivalence_and_provenance(){
    let d=common::scratch("c3d-storage");
    let f=sample_frames();let labels=["ns:hip","ns:hip"];
    let a=fixture(0.5,RATE,&labels,"mm",&f,[2,3],false,false);
    let mut floats=f.clone();floats[1][0].xyz=[f32::NAN;3]; // missing point's coordinates must be ignored
    let mut b=fixture(-0.5,RATE,&labels,"mm",&floats,[2,3],true,false);
    b.resize(b.len().div_ceil(512)*512,0); // ordinary final block padding
    let (ra,oa)=call(&d,&a,&mapping(),"int").unwrap();
    let (rb,ob)=call(&d,&b,&mapping(),"float").unwrap();
    assert_eq!(oa,ob); // Float XYZ pre-scaled, unsigned residual byte identical.
    assert_eq!(ra["rawHeaderFrameRange"],json!([101,555]));assert_eq!(ra["frames"],3);
    assert_eq!(ra["selectedFrames"],json!([0,1,2]));assert_eq!(ra["storedFrameNumbers"],json!([1,2,3]));
    assert_eq!(ra["sourceTimesSeconds"][1].as_f64(),Some(1./RATE as f64));
    assert_eq!(ra["sampleRateHz"].as_f64(),Some(RATE as f64));
    assert_eq!(ra["frameStrideBytes"],28);assert_eq!(rb["frameStrideBytes"],56);
    assert_eq!(ra["trailingDataBytes"],0);assert_eq!(rb["trailingDataBytes"],344);
    assert_eq!(ra["analog"]["channels"],2);assert_eq!(ra["analog"]["samplesPerChannelPerPointFrame"],3);
    assert_eq!(ra["sourceRootTravelM"],Value::Null);assert_eq!(ra["pointUnitsVerified"],true);
    near(&oa["samples"][0]["points"]["one"]["position"],[0.11,0.23,0.32]);
    near(&oa["samples"][2]["points"]["two"]["position"],[0.165,0.365,0.19]);
    assert_eq!(oa["samples"][1]["points"]["one"],Value::Null);
    assert_eq!(oa["samples"][1]["points"]["two"]["confidence"].as_f64(),Some(1.));
    let q=&ra["mapping"][0];
    assert_eq!(q["validSamples"],2);assert_eq!(q["missingSamples"],1);assert_eq!(q["packedMissingSamples"],1);assert_eq!(q["nanMissingSamples"],0);assert_eq!(q["maxResidualSourceUnits"].as_f64(),Some(100.));
    assert_eq!(q["minResidualSourceUnits"].as_f64(),Some(64.));assert_eq!(q["maxResidualM"].as_f64(),Some(0.1));
    assert_eq!(ra["mapping"],rb["mapping"]);
    assert_eq!(ra["mapping"][1]["zeroResidualSamples"],2); // zero residual isn't missing
    let i=inspect(&d,&a).unwrap();let j=inspect(&d,&b).unwrap();
    assert_eq!(i["markers"],j["markers"]);assert_eq!(i["markers"][0]["label"],"ns:hip");assert_eq!(i["markers"][1]["label"],"ns:hip");
    assert_eq!(i["markers"][0]["missingSamples"],1);assert_eq!(i["source"]["up"],Value::Null);
    let mut m=mapping();m["frames"]=json!([1,2]);m["length"]=json!(1./RATE as f64);m["every"]=json!(10);
    let (r,o)=call(&d,&a,&m,"trim").unwrap();assert_eq!(r["selectedFrames"],json!([1,2]));assert_eq!(o["samples"][0]["time"].as_f64(),Some(0.));
    assert_eq!(r["sourceTimesSeconds"][0].as_f64(),Some(1./RATE as f64));
    m["length"]=json!(1.);assert!(call(&d,&a,&m,"bad-retime").is_err());
    m["retime"]=json!(true);let(r,o)=call(&d,&a,&m,"retime").unwrap();assert_eq!(r["retimed"],true);assert_eq!(o["samples"][1]["time"].as_f64(),Some(1.));
    // Explicit reflected axis convention (source left handed -> -X).
    let mut m=mapping();m["source"]["handedness"]=json!("left");
    let (_,o)=call(&d,&a,&m,"reflected").unwrap();near(&o["samples"][0]["points"]["one"]["position"],[0.09,0.23,0.32]);
}

#[test]
fn refuses_malformed_storage_and_mapping(){
    let d=common::scratch("c3d-malformed");
    let f=sample_frames();let a=fixture(0.5,RATE,&["a","b"],"mm",&f,[2,3],false,false);
    for processor in [85,86,0]{
        let mut bad=a.clone();bad[P+3]=processor;let e=inspect(&d,&bad).unwrap_err();
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("c3d.processor","/header/processor"));
        assert_eq!(d.received,Some(json!(processor)));
        assert_eq!(d.allowed["const"],84);
    }
    for (i,x) in [(1,0),(0,1),(P+2,0),(2,3),(4,5),(16,4),(18,2)]{
        let mut bad=a.clone();bad[i]=x;assert!(inspect(&d,&bad).is_err(),"{i}");
    }
    let mut bad=a.clone();bad.truncate(bad.len()-1);assert!(inspect(&d,&bad).is_err());
    let mut bad=a.clone(); // first param offset points into its own payload
    put16(&mut bad,P+4+2+4,1);assert!(inspect(&d,&bad).is_err());
    let mut bad=a.clone(); // wrong parameter type for POINT:USED
    bad[P+4+2+4+2]=4;assert!(inspect(&d,&bad).is_err());
    let mut bad=a.clone(); // analog rate parameter itself inconsistent with verified stride:
    let needle=RATE.mul_add(3.,0.).to_le_bytes();
    let pos=bad[P..D].windows(4).position(|x|x==needle).unwrap()+P;
    putf(&mut bad,pos,9.);assert!(inspect(&d,&bad).is_err());
    let bad=fixture(0.5,RATE,&["a","b"],"mm",&f,[2,3],false,true);
    let e=inspect(&d,&bad).unwrap_err();let error=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((error.code,error.path.as_str()),("c3d.vendorFrames","/POINT/FRAMES"));
    assert_eq!(error.received,Some(json!({"frames":65535,"vendorFields":true})));
    let b=fixture(-0.5,RATE,&["a","b"],"mm",&f,[2,3],true,false);
    for value in [0.5,65536.,f32::NAN]{
        let mut bad=b.clone();putf(&mut bad,D+12,value);assert!(inspect(&d,&bad).is_err());
        assert!(call(&d,&bad,&mapping(),"bad-packed").is_err());
    }
    let mut bad=b.clone();putf(&mut bad,D,f32::INFINITY);assert!(inspect(&d,&bad).is_err());
    for (key,val) in [("metersPerUnit",json!(1)),("up",json!("-Y")),("frame",json!("rootRelative")),("targetOriginM",json!([20000.,0,0]))]{
        let mut m=mapping();m["source"][key]=val;assert!(call(&d,&a,&m,"bad-source").is_err(),"{key}");
    }
    let mut m=mapping();m["landmarks"]["one"]["marker"]=json!(100);assert!(call(&d,&a,&m,"bad-id").is_err());
    let mut m=mapping();m["landmarks"]["one"]["offsetM"]=json!([10000.01,0,0]);assert!(call(&d,&a,&m,"bad-offset").is_err());
    let unknown=fixture(0.5,RATE,&["a","b"],"custom",&f,[2,3],false,false);
    let(r,_)=call(&d,&unknown,&mapping(),"unknown-unit").unwrap();assert_eq!(r["pointUnitsVerified"],false);
    let missing:Vec<_>=f.clone().into_iter().map(|mut frame|{for p in &mut frame {p.packed=-1;}frame}).collect();
    let missing=fixture(0.5,RATE,&["a","b"],"mm",&missing,[2,3],false,false);
    assert!(call(&d,&missing,&mapping(),"all-missing").is_err());
    call(&d,&a,&mapping(),"kept").unwrap();
    let digest=common::digest(&d.join("kept.json"));assert!(call(&d,&a,&mapping(),"kept").is_err());
    assert_eq!(common::digest(&d.join("kept.json")),digest);
    // Shared MCP dispatch uses the same inspection metadata.
    let args=json!({"action":"c3d-inspect","c3d":d.join("source.c3d")});
    gb_tools::actions::complete("motion",&args).unwrap();
    let argv=gb_tools::actions::to_argv("motion",&args).unwrap();
    assert_eq!(gb_tools::cmd::dispatch(&argv).unwrap()["frames"],3);
    assert!(gb_tools::actions::help(&["motion","c3d-observations"]).unwrap().contains("POINT:FRAMES"));
    for (query,want) in [
        ("inspect C3D marker labels missing residual frame rate","motion c3d-inspect"),
        ("convert C3D capture marker trajectories to timed landmark observations","motion c3d-observations"),
    ]{
        let found=gb_tools::actions::find(query,5,None,None).unwrap();
        assert!(found["found"].as_array().unwrap().iter().any(|x|x["action"]==want),"{query}: {found}");
    }
}

#[test]
fn actual_marker_fit_and_export(){
    let d=common::scratch("c3d-fit");
    let mut r=gb_tools::ops::new_recipe("c3d_fit","blank").unwrap();
    r["scale"]=json!({"metersPerUnit":0.8});r["clay"]["voxel"]=json!(0.018);
    r["skeleton"]=json!({"joints":[{"id":"hinge","parent":"chest","at":[0.2,0.02,0.03],"constraint":{"type":"hinge","axis":[0,0,1],"min":-35,"max":35}},
        {"id":"tip","parent":"hinge","at":[0.17,0.03,0.04]}]});
    r["motion"]=json!({"fps":60,"include":["act"],"clips":{"act":{"from":"rest","length":1.,"loop":false,"ground":false,"tracks":{}}}});
    let draft=gb_rig::asset::draft(&Recipe::from_value(r.clone()).unwrap()).unwrap();
    let pelvis=scale(sub(draft.bone("pelvis").unwrap().rest,[0.,draft.ground,0.]),0.8);
    let hinge=scale(sub(draft.bone("hinge").unwrap().rest,draft.bone("pelvis").unwrap().rest),0.8);
    let tip=scale(sub(draft.bone("tip").unwrap().rest,draft.bone("hinge").unwrap().rest),0.8);
    let mut frames=vec![];
    for (i,(angle,travel)) in [(0f64,[0.,0.,0.]),(20.,[0.03,-0.01,0.05]),(-15.,[0.06,-0.02,0.10])].into_iter().enumerate(){
        let(si,co)=angle.to_radians().sin_cos();
        let positions=[add(pelvis,travel),add(add(pelvis,hinge),travel),
            add(add(add(pelvis,hinge),travel),[co*tip[0]-si*tip[1],si*tip[0]+co*tip[1],tip[2]])];
        frames.push(positions.into_iter().enumerate().map(|(j,p)|Pt{xyz:scale(p,1000.).map(|x|x as f32),packed:if i==1&&j==1{-1}else{0x01c8}}).collect());
    }
    let bytes=fixture(-0.01,2.,&["pelvis","hinge","tip"],"mm",&frames,[0,0],true,false);
    let m=json!({"source":{"metersPerUnit":0.001,"up":"+Y","forward":"+Z","handedness":"right","frame":"world"},
        "clip":"act","length":1,"rotations":["hinge"],"rootTranslation":true,
        "landmarks":{"pelvis":{"marker":0,"bone":"pelvis"},"hinge":{"marker":1,"bone":"hinge"},"tip":{"marker":2,"bone":"tip"}}});
    let (_rc,obs)=call(&d,&bytes,&m,"observations").unwrap();
    assert_eq!(obs["samples"][1]["points"]["hinge"],Value::Null);
    let rp=d.join("recipe.json");common::write_json(&rp,&r);let digest=common::digest(&rp);
    let fitted=d.join("fitted");let report=common::cli(&["motion","fit",rp.to_str().unwrap(),"--observations",d.join("observations.json").to_str().unwrap(),"--out",fitted.to_str().unwrap()]).unwrap();
    println!("C3D fit {}",report["summary"]);assert_eq!(report["candidateWritten"],true);
    assert!(report["summary"]["afterRmsM"].as_f64().unwrap()<0.001,"{report}");
    assert_eq!(report["coverage"]["missing"],1);
    assert_eq!(common::digest(&rp),digest);
    let candidate=Recipe::load(&fitted.join("recipe.json")).unwrap();
    let built=gb_tools::build_asset(&candidate,&gb_tools::BuildOptions{texture:64,ao_rays:2,triangles:vec![3000,1500,700],..Default::default()}).unwrap();
    assert_eq!(built.report["validation"]["errors"],0);
    let glb=gb_render::scene::GlbAsset::load(&built.glb).unwrap();let floor=built.report["groundShift"].as_f64().unwrap()*0.8;
    let mut worst:f64=0.;
    for s in obs["samples"].as_array().unwrap(){
        let joints=glb.joint_transforms(Some("act"),s["time"].as_f64().unwrap()).unwrap();
        for (name,point) in s["points"].as_object().unwrap().iter().filter(|(_,p)|!p.is_null()){
            let pos=joints.iter().find(|j|j.name==*name).unwrap().position;
            worst=worst.max(len(sub(sub(pos,[0.,floor,0.]),v(&point["position"]))));
        }
    }
    let root=glb.joint_transforms(Some("act"),1.).unwrap().into_iter().find(|j|j.name=="root").unwrap();
    println!("C3D actual GLB max {worst}m, target-fitted root {:?}",root.position);
    assert!(worst<0.002);assert!(len(sub(root.position,[0.06,-0.02,0.10]))<0.002);
    std::fs::write(d.join("actual.glb"),built.glb).unwrap();
}

// Insert extra POINT parameters ahead of the last group record to emulate a
// capture that stores computed channels as well as measured marker XYZ.
fn mixed_fixture(missing_group:bool)->Vec<u8>{
    let mut f=sample_frames();
    for row in &mut f{row.push(Pt{xyz:[1.,2.,3.],packed:0});}
    let mut b=fixture(-0.5,RATE,&["point","angle","custom"],"mm",&f,[0,0],true,false);
    let terminal=[6,253,b'A',b'N',b'A',b'L',b'O',b'G',0,0,0];
    let at=b[P..D].windows(terminal.len()).position(|v|v==terminal).unwrap()+P;
    let mut records=vec![];
    param(&mut records,7,"ANGLES",-1,&[5,1],b"angle",false);
    param(&mut records,7,"CUSTOM",-1,&[6,1],b"custom",false);
    param(&mut records,7,"MARKERS",-1,&[5,1],b"point",false);
    let list=if missing_group {b"ANGLES CUSTOM MISSING".as_slice()}else{b"ANGLES CUSTOM MARKERS".as_slice()};
    param(&mut records,7,"TYPE_GROUPS",-1,&[7,3],list,false);
    records.extend(terminal);assert!(at+records.len()<D);
    b[at..at+records.len()].copy_from_slice(&records);
    // Nonmarker data isn't decoded as XYZ/packed residual at all.
    putf(&mut b,D+16+12,0.5);
    b
}
#[test]
fn mixed_computed_channels_are_not_positional_markers(){
    let d=common::scratch("c3d-mixed");
    let b=mixed_fixture(false);
    let i=inspect(&d,&b).unwrap();
    assert_eq!(i["unsupportedPointCount"],2);
    assert_eq!(i["markers"][0]["markerSupported"],true);
    assert_eq!(i["markers"][0]["declaredPointTypes"],json!(["MARKERS"]));
    assert_eq!(i["markers"][1]["markerSupported"],false);
    assert_eq!(i["markers"][1]["declaredPointTypes"],json!(["ANGLES"]));
    assert_eq!(i["markers"][1]["validSamples"],Value::Null);
    assert_eq!(i["markers"][2]["declaredPointTypes"],json!(["CUSTOM"]));
    let mut m=mapping();
    m["landmarks"].as_object_mut().unwrap().remove("two");
    let (r,o)=call(&d,&b,&m,"marker-only").unwrap();
    assert_eq!(r["mapping"][0]["declaredPointTypes"],json!(["MARKERS"]));
    near(&o["samples"][0]["points"]["one"]["position"],[0.11,0.23,0.32]);
    for marker in [1,2]{
        m["landmarks"]["one"]["marker"]=json!(marker);
        let e=call(&d,&b,&m,"not-marker").unwrap_err();
        let error=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((error.code,error.path.as_str()),("c3d.nonpositionMarker","/landmarks/one/marker"));
        assert_eq!(error.received.as_ref().unwrap()["marker"],marker);
        assert_eq!(error.allowed["positionalMarker"],true);
    }
    let e=inspect(&d,&mixed_fixture(true)).unwrap_err();
    let error=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((error.code,error.path.as_str()),("c3d.missingTypeLabels","/POINT/TYPE_GROUPS"));
    assert_eq!(error.received.as_ref().unwrap(),&error.allowed["requiredParameter"]);
}

#[test]
fn long_frame_sentinel_is_a_value_not_storage_type(){
    let d=common::scratch("c3d-long-sentinel");
    let point=vec![Pt{xyz:[10.,20.,30.],packed:0}];
    let mut frames=vec![point.clone();65535];
    // Exactly 65535 ordinary frames remain valid with either standard
    // POINT:FRAMES scalar type, if there are no vendor long-frame fields.
    for float_count in [false,true] {
        let ordinary=fixture(-0.5,RATE,&["point"],"mm",&frames,[0,0],float_count,false);
        let report=inspect(&d,&ordinary).unwrap();
        assert_eq!(report["frames"],65535);
        assert_eq!(report["markers"][0]["validSamples"],65535);
    }
    let ordinary=fixture(-0.5,RATE,&["point"],"mm",&frames[..3],[0,0],true,false);
    let mut m=mapping();m["landmarks"].as_object_mut().unwrap().remove("two");
    m["frames"]=json!([0,2]);
    call(&d,&ordinary,&m,"kept").unwrap();
    let prior=common::digest(&d.join("kept.json"));
    // The physical data contains 65536 one-point floating frames. Treating
    // float FRAMES=65535 as ordinary would quietly classify the last 16
    // bytes as final-block padding. Reject by sentinel + vendor metadata,
    // independent of both the parameter's scalar type and data length.
    frames.push(point);
    for float_count in [false,true]{
        let extended=fixture(-0.5,RATE,&["point"],"mm",&frames,[0,0],float_count,true);
        assert_eq!(extended.len()-D,65536*16);
        let e=inspect(&d,&extended).unwrap_err();
        let diagnostic=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((diagnostic.code,diagnostic.path.as_str()),("c3d.vendorFrames","/POINT/FRAMES"));
        assert_eq!(diagnostic.received,Some(json!({"frames":65535,"vendorFields":true})));
        assert_eq!(diagnostic.allowed["vendorFieldsWith65535"],false);
        let e=call(&d,&extended,&m,"new").unwrap_err();
        let diagnostic=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((diagnostic.code,diagnostic.path.as_str()),("c3d.vendorFrames","/POINT/FRAMES"));
        assert_eq!(diagnostic.received,Some(json!({"frames":65535,"vendorFields":true})));
        assert_eq!(diagnostic.allowed["vendorFieldsWith65535"],false);
        assert!(call(&d,&extended,&m,"kept").is_err());
        assert_eq!(common::digest(&d.join("kept.json")),prior);
    }
}

#[test]
fn valid_packed_nan_coordinate_is_missing_but_infinity_is_malformed(){
    let d=common::scratch("c3d-nan-missing");
    let mut f=sample_frames();
    // ezc3d-style missing data: valid, zero packed residual, NaN XYZ.
    f[1][0]=Pt{xyz:[f32::NAN,45.,60.],packed:0};
    let b=fixture(-0.5,RATE,&["a","b"],"mm",&f,[2,3],true,false);
    let i=inspect(&d,&b).unwrap();
    assert_eq!(i["markers"][0]["missingSamples"],1);
    assert_eq!(i["markers"][0]["packedMissingSamples"],0);
    assert_eq!(i["markers"][0]["nanMissingSamples"],1);
    assert_eq!(i["markers"][0]["zeroResidualSamples"],0);
    let mut m=mapping();m["length"]=json!(2./59.94f64); // nominal decimal rate, not the stored FLOAT rate
    let(r,o)=call(&d,&b,&m,"nan-null").unwrap();
    assert_eq!(o["samples"][1]["points"]["one"],Value::Null);
    assert_eq!(r["mapping"][0]["nanMissingSamples"],1);
    assert_eq!(r["mapping"][0]["packedMissingSamples"],0);
    assert_eq!(r["retimed"],false);
    assert_eq!(o["samples"][2]["time"].as_f64(),Some(2./59.94f64));
    assert!(r["endpointSnapSeconds"].as_f64().unwrap().abs()<0.01/RATE as f64);
    f[1][0].xyz=[f32::NAN,f32::INFINITY,60.];
    let b=fixture(-0.5,RATE,&["a","b"],"mm",&f,[2,3],true,false);
    let e=inspect(&d,&b).unwrap_err();let error=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((error.code,error.path.as_str()),("c3d.infinitePoint","/frames/1/markers/0"));
    assert_eq!(error.received.as_ref().unwrap()[1],"inf");
    assert!(call(&d,&b,&mapping(),"infinity").is_err());
}
