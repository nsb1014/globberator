//! Confirm the overlap advisory against two independently exported solids.
//! A coarse global voxel must not hide genuinely shallow penetration.
mod common;
use common::{cli,scratch,write_json};
use serde_json::{json,Value};
use gb_render::scene::GlbAsset;
use gb_core::math::*;

fn ellipsoid_mesh(broad:bool) -> Value {
    let rx=if broad {0.02}else{0.06};
    let (n,k)=(32usize,16usize);
    let mut v=vec![[0.,0.045,0.]];
    for j in 1..k {
        for i in 0..n {
            let th=std::f64::consts::PI*j as f64/k as f64;
            let ph=std::f64::consts::TAU*i as f64/n as f64;
            v.push([rx*th.sin()*ph.cos(),0.045*th.cos(),0.12*th.sin()*ph.sin()]);
        }
    }
    v.push([0.,-0.045,0.]);
    let mut t=vec![];
    for i in 0..n {t.push([0,1+i,1+(i+1)%n]);}
    for j in 0..k-2 {for i in 0..n {
        let a=1+j*n+i;let b=1+j*n+(i+1)%n;
        t.extend([[a,a+n,b+n],[a,b+n,b]]);
    }}
    for i in 0..n {t.push([v.len()-1,1+(k-2)*n+(i+1)%n,1+(k-2)*n+i]);}
    for f in &mut t {
        let [a,b,c]=f.map(|i|v[i]);
        if dot(cross(sub(b,a),sub(c,a)),a)<0. {f.swap(1,2);}
    }
    gb_parts::mesh_shape::MeshShape{verts:v,tris:t.into_iter().map(|f|f.map(|i|i as u32)).collect()}.to_json()
}

fn recipe(kept:bool, broad:bool, travel:f64) -> Value {
    let mut r=gb_tools::ops::new_recipe("overlap-control","blank").unwrap();
    r["scale"]=json!({"metersPerUnit":1});
    r["clay"]["voxel"]=json!(0.025);
    if !kept {r["clay"]["detail"]=json!({"ends":{"on":["left","right"],"voxel":0.004}});}
    let shape=if kept {json!({"type":"mesh","keep":true,"mesh":ellipsoid_mesh(broad)})}
        else {json!({"type":"ellipsoid","center":[0,0,0],"radii":[0.06,0.06,0.08]})};
    let center=if broad {0.03}else{0.07};
    r["parts"]=json!([("left",-center),("right",center)].map(|(uid,x)|json!({
        "uid":uid,"part":"prims","surface":"separate","orient":"native","mount":{"bind":["r0","r1",0.5]},
        "params":{"offset":[x,0.21,0],"shapes":[shape.clone()]}
    })));
    r["rig"]["constraints"]=json!({"left":{"translation":[[0,0.06],[0,0],[0,0]]}});
    r["motion"]["clips"]=json!({"press":{"from":"rest","length":1,"ground":false,
        "tracks":{"bone:left.translation":[[0,0,0,0],[0.25,travel,0,0],[0.75,travel,0,0],[1,0,0,0]]}}});
    r
}

/// On the exported file, measure each pair's actual projected X overlap.
/// The centers share Y and Z, and the convex surfaces overlap at the center
/// line. The rest intervals remain separated.
fn overlap(g:&GlbAsset,t:Option<f64>) -> f64 {
    let j=&g.glb.json;
    let names=j["scenes"][0]["extras"]["globberator"]["regions"].as_array().unwrap();
    let ids=["left","right"].map(|n|names.iter().position(|r|r==n).unwrap() as u32);
    let mesh=j["nodes"][g.mesh_nodes()[0].0]["mesh"].as_u64().unwrap() as usize;
    let own=g.glb.read(j["meshes"][mesh]["primitives"][0]["attributes"]["_REGION"].as_u64().unwrap() as usize).unwrap().0;
    let m=g.scene(0,t.map(|_|"press"),t.unwrap_or(0.),false).unwrap().meshes.remove(0);
    let mut bounds=[[f64::INFINITY,f64::NEG_INFINITY];2];
    for (i,p) in m.positions.chunks_exact(3).enumerate(){
        if let Some(k)=ids.iter().position(|&id|own[i] as u32==id){
            bounds[k][0]=bounds[k][0].min(p[0] as f64);
            bounds[k][1]=bounds[k][1].max(p[0] as f64);
        }
    }
    bounds[0][1].min(bounds[1][1])-bounds[0][0].max(bounds[1][0])
}

#[test]
fn sub_voxel_clipping_is_reported_once_per_pair() {
    let dir=scratch("overlap-advisory");
    for (kept,broad,travel) in [(false,false,0.032),(true,false,0.042),(true,true,0.035),(false,false,0.)] {
        let r=recipe(kept,broad,travel);
        let path=dir.join(format!("r-{kept}-{travel}.json"));write_json(&path,&r);
        let out=dir.join(format!("out-{kept}-{travel}"));
        let report=cli(&["check",path.to_str().unwrap(),"--only","overlap","--dense","--out",out.to_str().unwrap()]).unwrap();
        let glb=GlbAsset::load(&std::fs::read(report["glb"].as_str().unwrap()).unwrap()).unwrap();
        assert!(overlap(&glb,None) < -0.01);
        let depth=overlap(&glb,Some(0.5));
        let saved=common::read_json(std::path::Path::new(report["report"].as_str().unwrap()));
        let events=saved["diagnostics"]["clipping"]["clips"]["press"]["events"].as_array().unwrap();
        println!("kept={kept}, travel={travel}: export overlap {depth}, events={events:?}");
        if travel==0. {assert!(depth<0.&&events.is_empty());continue;}
        assert!((0.005..0.025).contains(&depth),"{depth}");
        let touch=cli(&["motion","touch",report["glb"].as_str().unwrap(),"--between","left,right"]).unwrap();
        let worst=&touch["pairs"][0]["worst"];
        assert_eq!(worst["wrong"],"overlap");
        assert_eq!(worst["crosses"],true);
        assert!((0.005..0.025).contains(&worst["depthM"].as_f64().unwrap()),"{worst}");
        assert_eq!(events.len(),1,"{events:?}");
        // The event count above is measured from the saved exact rows.
        // The concise reply must not repeat the diagnostics object.
        assert!(report.get("diagnostics").is_none());
        let e=&events[0];
        assert_eq!(e["between"],json!(["left","right"]));
        assert!(e["depth"].as_f64().unwrap()>0.&&e["depth"].as_f64().unwrap()<0.025,"{e}");
        let flag=saved["flags"].as_array().unwrap().iter().find(|x|x["source"]=="clipping").unwrap();
        assert_eq!(flag["blocking"],false);
        assert!(e["affectedSurfaceShare"].as_f64().unwrap()>0.);
        let broad=e["broadSampleSeconds"].as_f64().unwrap()>=0.1 && e["broadSampleShare"].as_f64().unwrap()>=0.1;
        assert_eq!(flag["severity"],"warning","disconnected persistent intersections must warn even if small: {e}");
        assert!(e["separatedSampleSeconds"].as_f64().unwrap()>=0.1);
        assert!(e["separatedSampleShare"].as_f64().unwrap()>=0.1);
        if kept && travel==0.035 {assert!(broad,"broad exact mesh must warn: {e}");}

    }
}

#[test]
fn a_fold_declaration_cannot_excuse_real_sub_voxel_clipping() {
    let dir=scratch("overlap-fold-proof");
    let mut r=recipe(true,true,0.035);
    r["expectations"]["deformations"]=json!(["left","right"].map(|bone|json!({
        "clip":"press","bone":bone,"region":{"center":[0.,0.5,0.],"radius":2.},
        "kind":"fold","limit":1.
    })));
    let path=dir.join("r.json");write_json(&path,&r);
    let out=dir.join("out");
    let report=cli(&["check",path.to_str().unwrap(),"--only","overlap","--dense","--out",out.to_str().unwrap()]).unwrap();
    let saved=common::read_json(std::path::Path::new(report["report"].as_str().unwrap()));
    let events=saved["diagnostics"]["clipping"]["clips"]["press"]["events"].as_array().unwrap();
    assert_eq!(events.len(),1,"{events:?}");
    assert!(events[0].get("declaration").is_none(),"{events:?}");
    let flag=saved["flags"].as_array().unwrap().iter().find(|x|x["source"]=="clipping").unwrap();
    assert_eq!(flag["severity"],"warning");
    assert_eq!(flag["blocking"],false);
}
