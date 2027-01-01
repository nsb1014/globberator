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
