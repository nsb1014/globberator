//! Public review route: actual exported geometry, physical samples and optional images.
mod common;
use gb_gltf::{Animation, Channel, Document, Joint, Material, MeshData, Track};
use serde_json::Value;
use std::path::{Path, PathBuf};

fn fixture(out: &Path) -> PathBuf {
    // Two independently connected boxes, plus an unreferenced vertex. The
    // greatest penetration is at an irregular actual key, not a movie-frame grid.
    let original = [
        [0.,0.1,0.], [1.,0.1,0.], [1.,1.1,0.], [0.,1.1,0.],
        [0.,0.1,1.], [1.,0.1,1.], [1.,1.1,1.], [0.,1.1,1.],
    ];
    let mut positions: Vec<f32> = original.iter().flatten().copied().collect();
    for p in original { positions.extend([p[0]+3.,p[1],p[2]]); }
    positions.extend([6.,0.2,0.]);
    let box_faces = [0,2,1,0,3,2,4,5,6,4,6,7,0,1,5,0,5,4,
        3,7,6,3,6,2,0,4,7,0,7,3,1,2,6,1,6,5];
    let mut indices = box_faces.to_vec();
    indices.extend(box_faces.iter().map(|i| i+8));
    let n = positions.len()/3;
    let glb = Document {
        scene_name:"review fixture".into(),
        joints:vec![Joint { name:"root".into(), parent:None, rest:[0.;3] }],
        meshes:vec![MeshData { name:"boxes".into(), positions, indices,
            normals:[0.,1.,0.].repeat(n), joints:vec![0;4*n],
            weights:[1.,0.,0.,0.].repeat(n), ..Default::default() }],
        material:Material::Clay { name:"plain".into(), roughness:0.5 },
        animations:vec![
            Animation { name:"sink".into(), weights:None, extras:None, tracks:vec![
                Track {joint:0, times:vec![0.,0.137,1.], channel:Channel::Translation(vec![[0.;3],[0.,-0.6,0.],[0.;3]])}
            ]},
            Animation { name:"tiny_floor".into(), weights:None, extras:None, tracks:vec![
                Track {joint:0, times:vec![0.,0.137,1.], channel:Channel::Translation(vec![[0.;3],[0.,-0.100001,0.],[0.;3]])}
            ]},
            Animation { name:"scale".into(), weights:None, extras:None, tracks:vec![
                Track {joint:0, times:vec![0.,0.137,1.], channel:Channel::Scale(vec![[1.;3],[2.,1.,0.5],[1.;3]])}
            ]}
        ],
        scene_extras:None,
    }.to_glb().unwrap();
    let path = out.join("test.glb");
    std::fs::write(&path, glb).unwrap();
    path
}
fn render(glb:&Path, out:&Path, extra:&[&str]) -> Value {
    let mut args = vec!["render","--glb",glb.to_str().unwrap(),"--out",out.to_str().unwrap(),
        "--views","three_quarter","--size","240x160"];
    args.extend_from_slice(extra);
    common::cli(&args).unwrap()
}
fn image(v:&Value)->(usize,usize,Vec<u8>) {
    let p = v["contactSheet"].as_str().expect("review returns a contact sheet");
    gb_render::Image::load_png(&std::fs::read(p).unwrap()).unwrap()
}
fn near(v:&Value, x:f64) {
    let n = v.as_f64().unwrap_or_else(||panic!("expected number, got {v}"));
    assert!((n-x).abs()<0.00002, "{n} != {x}");
}

// Check the diagnostic image itself, not its legend or a different camera.
// The see-through ring is rendered in exact yellow on the close-up. Require
// a real area of red/blue measured skin within a small neighborhood of it,
// not just an orange/yellow marker or a few anti-aliased pixels.
fn colored_closeup_near_witness(v:&Value, allow_blue:bool) {
    let p=v["files"][1].as_str().expect("expected actual close-up frame");
    let (w,h,px)=gb_render::Image::load_png(&std::fs::read(p).unwrap()).unwrap();
    let rings:Vec<_>=px.chunks_exact(4).enumerate()
        .filter(|(_,p)|p[0]==255&&p[1]==241&&p[2]==95)
        .map(|(i,_)|(i%w,i/w)).collect();
    assert!(!rings.is_empty(),"exact yellow witness ring missing in {p}");
    let x0=rings.iter().map(|p|p.0).min().unwrap().saturating_sub(12);
    let y0=rings.iter().map(|p|p.1).min().unwrap().saturating_sub(12);
    let x1=(rings.iter().map(|p|p.0).max().unwrap()+12).min(w-1);
    let y1=(rings.iter().map(|p|p.1).max().unwrap()+12).min(h-1);
    // Shading is intentional; recognize both saturated tints irrespective
    // of brightness, and exclude yellow witness pixels and dark outline.
    let mut count=0;
    for y in y0..=y1 {for x in x0..=x1 {
        let p=&px[4*(y*w+x)..][..4];let (r,g,b)=(p[0] as u16,p[1] as u16,p[2] as u16);
        let red=r>55 && 2*r>3*g && 2*r>3*b;
        let blue=allow_blue && b>55 && 2*b>3*r && 2*b>3*g;
        count+=usize::from(red||blue);
    }}
    assert!(count>=8,"only {count} colored skin pixels near actual witness in {p}");
}

#[test]
fn selected_floor_overlay_uses_actual_key_and_does_not_change_plain_render_or_source() {
    let d=common::scratch("visual-review-floor");
    let path=fixture(&d);
    let hash=common::digest(&path);
    let plain=render(&path,&d.join("plain"),&[]);
    assert!(plain.get("show").is_none(), "{plain}");
    let selected=render(&path,&d.join("selected"),&["--show","floor","--clip","sink","--time","0.137"]);
    let auto=render(&path,&d.join("auto"),&["--show","floor","--clip","sink"]);
    let rest=render(&path,&d.join("rest"),&["--show","floor","--clip","sink","--time","0"]);
    for report in [&selected,&auto] {
        let v=&report["show"];
        assert_eq!(v["metric"],"floor","{v}");
        near(&v["time"],0.137);
        near(&v["peak"]["value"],0.5);
        near(&v["measurement"]["deepest"],0.5);
        assert!(v.get("pass").is_none() && report.get("pass").is_none(),"{report}");
        let (w,h,px)=image(report);
        assert!(w>0 && h>0 && px.len()==w*h*4);
        colored_closeup_near_witness(report,false);
    }
    assert!(auto["show"]["sampling"]["sampledCount"].as_u64().unwrap()>=3);
    near(&rest["show"]["measurement"]["deepest"],0.0);
    assert_ne!(image(&selected).2,image(&rest).2,"actual penetrated pose should draw differently");
    assert_eq!(common::digest(&path),hash);
    assert_eq!(image(&render(&path,&d.join("plain-later"),&[])).2,image(&plain).2);
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn selected_stretch_and_connected_components_have_review_pictures() {
    let d=common::scratch("visual-review-strain-pieces");
    let path=fixture(&d);
    let s=render(&path,&d.join("stretch"),&["--show","stretch","--clip","scale"]);
    near(&s["show"]["time"],0.137);
    let peak=s["show"]["peak"]["value"].as_f64().unwrap().abs();
    assert!((peak-1.).abs()<0.0002,"{s}");
    colored_closeup_near_witness(&s,true);
    let p=render(&path,&d.join("pieces"),&["--show","pieces"]);
    assert_eq!(p["show"]["metric"],"pieces");
    // The extra vertex isn't a piece, and neither box is inherently a fault.
    assert_eq!(p["show"]["measurement"]["components"].as_u64(),Some(2),"{p}");
    for report in [&s,&p] {let (w,h,px)=image(report);assert!(w>0&&h>0&&px.len()==w*h*4);}
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn sub_display_resolution_floor_contact_keeps_raw_depth_without_false_red_peak() {
    let d=common::scratch("visual-review-tiny-floor");
    let path=fixture(&d);
    let report=render(&path,&d.join("tiny"),&["--show","floor","--clip","tiny_floor","--time","0.137"]);
    let show=&report["show"];
    let raw=show["measurement"]["deepest"].as_f64().unwrap();
    assert!(raw>0.&&raw<0.000005,"{show}");
    assert_eq!(show["belowDepthDisplayResolution"],true);
    assert!(show["peak"].is_null());
    assert_eq!(show["rawPeak"]["value"],show["measurement"]["deepest"]);
    assert_eq!(show["scale"]["maximum"],0.);
    assert!(show["measurement"]["belowPlaneFaces"].as_u64().unwrap()>0);
    let (_,_,px)=image(&report);
    assert!(!px.chunks_exact(4).any(|p|p[0]==255&&p[1]==241&&p[2]==95),
        "a sub-resolution depth should not draw a worst-position ring");
    std::fs::remove_dir_all(d).unwrap();
}

/// Two closed tessellated boxes in one *external* named mesh. Distinct
/// skin joints move one initially disconnected component into the other.
fn same_named_overlap_fixture(out:&Path)->PathBuf {
    let mut positions=vec![];let mut normals=vec![];let mut indices=vec![];
    let mut joints=vec![];let mut weights=vec![];
    for (joint,at,half,n) in [(0u16,[0.,0.,0.],[1.,0.5,1.],6u32),
                              (1u16,[0.1,1.4,0.],[0.2,0.3,0.2],3u32)] {
        for axis in 0..3 {for side in [-1.0f32,1.0] {
            let (u,v)=((axis+1)%3,(axis+2)%3);let base=(positions.len()/3) as u32;
            for i in 0..=n {for j in 0..=n {
                let mut p=[0.;3];p[axis]=side;p[u]=2.*i as f32/n as f32-1.;p[v]=2.*j as f32/n as f32-1.;
                positions.extend([0,1,2].map(|k|at[k]+half[k]*p[k]));
                let mut normal=[0.;3];normal[axis]=side;normals.extend(normal);
                joints.extend([joint,0,0,0]);weights.extend([1.,0.,0.,0.]);
            }}
            let id=|i:u32,j:u32|base+i*(n+1)+j;
            for i in 0..n {for j in 0..n {
                let [a,b,c,d]=[id(i,j),id(i+1,j),id(i+1,j+1),id(i,j+1)];
                indices.extend(if side>0. {[a,b,c,a,c,d]}else{[a,c,b,a,d,c]});
            }}
        }}
    }
    let mut glb=Document{
        scene_name:"external one-mesh loose components".into(),
        joints:vec![Joint{name:"root".into(),parent:None,rest:[0.;3]},
            Joint{name:"slider".into(),parent:Some(0),rest:[0.;3]}],
        meshes:vec![MeshData{name:"single named mesh".into(),positions,indices,normals,joints,weights,..Default::default()}],
        material:Material::Clay{name:"plain".into(),roughness:0.5},
        animations:vec![Animation{name:"cross".into(),weights:None,extras:None,tracks:vec![
            Track{joint:1,times:vec![0.,0.137,1.],
                channel:Channel::Translation(vec![[0.;3],[0.,-0.7,0.],[0.;3]])}
        ]}],scene_extras:None
    }.to_glb().unwrap();
    // Same-length generator identity removes native special treatment,
    // without altering the binary geometry or chunk lengths.
    let key=b"\"generator\":\"globberator\"";
    let start=glb.windows(key.len()).position(|w|w==key).expect("export generator marker")+b"\"generator\":\"".len();
    glb[start..start+11].copy_from_slice(b"foreignfile");
    let path=out.join("external-single-mesh.glb");std::fs::write(&path,glb).unwrap();path
}

#[test]
fn external_same_named_mesh_hides_only_covering_disconnected_component() {
    let d=common::scratch("visual-review-single-mesh-cover");
    let path=same_named_overlap_fixture(&d);
    let r=render(&path,&d.join("overlap"),&["--show","overlap","--clip","cross","--time","0.137"]);
    let show=&r["show"];let m=&show["measurement"];let w=&m["peakWitness"];
    assert!(show["sourceDetail"].as_str().unwrap().contains("external scene"),"{show}");
    assert_eq!(w["source"]["mesh"],w["target"]["mesh"],"{m}");
    assert_ne!(w["source"]["component"],w["target"]["component"],"{m}");
    assert_eq!(m["hiddenCover"]["kind"],"component","{m}");
    assert_eq!(m["hiddenCover"]["component"],w["target"]["component"],"{m}");
    let id=w["target"]["component"].as_u64().unwrap();
    assert!(id==1||id==2,"{m}");
    let expected=if id==1{432}else{108};
    assert_eq!(m["hiddenCover"]["triangles"],expected,"{m}");
    assert_eq!(show["closeUpHiddenFaces"],expected,"{show}");
    colored_closeup_near_witness(&r,false);
    std::fs::remove_dir_all(d).unwrap();
}
