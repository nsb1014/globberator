//! Optional smooth numeric authoring, on actual axial and core rigs with no
//! prebuilt gait or animal asset. Independently inspect serialized GLB.
mod common;
use common::{blank, cli, digest, glb_world_at, read_json, scratch, star, write_json};
use gb_render::scene::GlbAsset;
use gb_core::{math::*, Recipe};
use serde_json::{json,Value};
use std::path::{Path,PathBuf};

fn fixture(core:bool)->(Value,String) {
    let (mut v,bone,center)=if core {
        (json!({"format":"globberator.recipe","name":"numeric","body":star(4,false),"clay":{"voxel":0.02}}),"core".to_string(),[0.,0.03,0.])
    } else {
        (blank(&[[0.25,-0.35,0.11,0.10],[0.25,0.,0.14,0.11],[0.25,0.35,0.10,0.09]], &["base","middle","crown"]),"middle".to_string(),[0.,0.25,0.])
    };
    v["scale"]=json!({"metersPerUnit":0.4});
    v["shapes"]=json!({"puff":{"ops":[{"op":"inflate","mask":{"sphere":center},"radius":0.09,"falloff":0.06,"strength":0.025}]}});
    v["skeleton"]=json!({"joints":[{"id":"twig","parent":bone,"at":[0,0.06,0],"radius":0.025},
        {"id":"tip","parent":"twig","at":[0,0.06,0],"radius":0.018}]});
    (v,bone)
}

fn continuous(keys:Value)->Value { json!({"keys":keys,"interpolation":"continuous"}) }

fn build(v:&Value,base:&Path,name:&str)->PathBuf {
    let recipe=base.join(format!("{name}.json")); write_json(&recipe,v);
    let out=base.join(name);
    let r=cli(&["build",recipe.to_str().unwrap(),"--out",out.to_str().unwrap(),"--lods","3000,1500,700","--texture","64"]).unwrap();
    assert_eq!(r["validation"]["errors"],0,"{r}");
    PathBuf::from(r["glb"].as_str().unwrap())
}

/// Sample actual scalar morph-weight channels, one per game LOD, using the
/// serialized sampler times and linear interpolation (not the authoring curve).
fn morph(g:&GlbAsset,clip:&str,t:f64)->Vec<f64> {
    let a=g.glb.json["animations"].as_array().unwrap().iter().find(|a|a["name"]==clip).unwrap();
    a["channels"].as_array().unwrap().iter().filter(|c|c["target"]["path"]=="weights").map(|c| {
        let s=&a["samplers"][c["sampler"].as_u64().unwrap() as usize];
        let (ts,_)=g.glb.read(s["input"].as_u64().unwrap() as usize).unwrap();
        let (vs,_)=g.glb.read(s["output"].as_u64().unwrap() as usize).unwrap();
        assert_eq!(ts.len(),vs.len(),"this fixture has one morph shape");
        let i=ts.partition_point(|x|*x<=t).clamp(1,ts.len()-1)-1;
        let u=((t-ts[i])/(ts[i+1]-ts[i])).clamp(0.,1.);
        vs[i]+(vs[i+1]-vs[i])*u
    }).collect()
}

#[test]
fn authored_numeric_curves_keep_moving_brake_and_close_on_every_lod() {
    let tmp=scratch("continuous-direct");
    for core in [false,true] {
        let label=if core {"core"} else {"axial"};
        let here=tmp.join(label);
        let (mut v,bone)=fixture(core);
        let tr=format!("bone:{bone}.translation");
        let move_keys=json!([[0,0,0,0],[0.5,0,0.1,0],[1,0,0.2,0]]);
        let weight_keys=json!([[0,0],[0.5,0.4],[1,0.8]]);
        let cycle=json!([[0,0,0,0],[0.25,0,0.1,0],[0.5,0,0,0],[0.75,0,-0.1,0],[1,0,0,0]]);
        v["motion"]=json!({"fps":30,"include":["move","eased","hold","cycle","match","delay"],"clips":{
            "move":{"from":"rest","ground":false,"tracks":{(tr.clone()):continuous(move_keys.clone()),"shape:puff":continuous(weight_keys.clone())}},
            "eased":{"from":"rest","ground":false,"tracks":{(tr.clone()):move_keys.clone(),"shape:puff":weight_keys.clone()}},
            "hold":{"from":"rest","ground":false,"tracks":{(tr.clone()):continuous(json!([[0,0,0,0],[0.3,0,0.04,0],[0.6,0,0.04,0],[1,0,0.12,0]])),
                "shape:puff":continuous(json!([[0,0],[0.3,0.2],[0.6,0.2],[1,0.8]]))}},
            "cycle":{"from":"rest","ground":false,"loop":true,"length":1,"tracks":{(tr.clone()):continuous(cycle.clone())},
                "overlay":{"shape:puff":continuous(json!([[0,0.5],[0.25,0.8],[0.5,0.5],[0.75,0.2],[1,0.5]]))}},
            "match":{"from":"rest","ground":false,
                "rootMotion":[[0,0,0,0,0],[0.5,0,0,0.14,0],[1,0,0,0.35,0]],
                "tracks":{(tr.clone()):continuous(json!([[0,0,0,0],[0.5,0,0,-0.14],[1,0,0,-0.35]]))}},
            "delay":{"from":"rest","ground":false,"loop":true,"length":1,"tracks":{},
                "overlay":{"bone:twig.translation":{"keys":cycle.clone(),"chain":["tip"],"delay":0.1,"interpolation":"continuous"}}}
        }});
        let p=build(&v,&here,"all");
        let glb=GlbAsset::load(&std::fs::read(&p).unwrap()).unwrap();
        assert_eq!(glb.mesh_nodes().len(),3);
        let y=|name:&str,t:f64| glb_world_at(&p,Some(name),t)[&bone].0[1];
        let speed=|name:&str,t:f64| 30.*(y(name,t+1./30.)-y(name,t));
        let flow=[speed("move",0.5-1./30.),speed("move",0.5)];
        let old=[speed("eased",0.5-1./30.),speed("eased",0.5)];
        let seam=[speed("cycle",1.-1./30.),speed("cycle",0.)];
        eprintln!("{label} translation through middle {flow:?}, eased {old:?}, seam {seam:?} metres/s");
        assert!(flow.iter().all(|s|*s>0.07) && (flow[0]-flow[1]).abs()<1e-5);
        assert!(old.iter().all(|s|s.abs()<0.02));
        assert!(seam.iter().all(|s|*s>0.12) && (seam[0]-seam[1]).abs()<2e-5);
        assert!((y("hold",0.3)-y("hold",0.45)).abs()<2e-6 && (y("hold",0.6)-y("hold",0.45)).abs()<2e-6);
        assert!(speed("hold",0.3-1./30.).abs()<0.02 && speed("hold",0.6).abs()<0.03);
        let rest=glb_world_at(&p,None,0.);
        for i in 0..=60 {
            let t=i as f64/60.;
            let sampled=glb_world_at(&p,Some("match"),t);
            assert!(len(sub(sampled[&bone].0,rest[&bone].0))<2e-6,"cancel {label} at {t}");
            // Both cycle endpoints close locally with the same rest-to-start
            // transform; child delay is in phase, not seconds or key index.
            let tw=glb_world_at(&p,Some("delay"),t);
            let local=tw["tip"].0[1]-tw["twig"].0[1]-(rest["tip"].0[1]-rest["twig"].0[1]);
            let shifted=(t-0.1).rem_euclid(1.);
            let other=glb_world_at(&p,Some("delay"),shifted)["twig"].0[1]-rest["twig"].0[1];
            assert!((local-other).abs()<2e-6,"delay {label} at {t}: {local} vs {other}");
        }
        assert!((y("cycle",0.)-y("cycle",1.)).abs()<2e-6);
        for lod in 0..3 {
            let at=|clip:&str,t:f64| {let w=morph(&glb,clip,t);assert_eq!(w.len(),3);w[lod]};
            let slope=|clip:&str,t:f64| 30.*(at(clip,t+1./30.)-at(clip,t));
            let moving=[slope("move",0.5-1./30.),slope("move",0.5)];
            let baseline=[slope("eased",0.5-1./30.),slope("eased",0.5)];
            let seam=[slope("cycle",1.-1./30.),slope("cycle",0.)];
            eprintln!("{label} LOD {lod} morph moving {moving:?}, eased {baseline:?}, seam {seam:?} weight/s");
            assert!(moving.iter().all(|s|*s>0.7) && (moving[0]-moving[1]).abs()<1e-5);
            assert!(baseline.iter().all(|s|*s<0.16));
            assert!(seam.iter().all(|s|*s>1.) && (seam[0]-seam[1]).abs()<1e-5);
            for t in [0.3,0.45,0.6] { assert!((at("hold",t)-0.2).abs()<1e-6); }
            for i in 0..=60 { assert!((0.2-1e-6..=0.8+1e-6).contains(&at("cycle",i as f64/60.))); }
        }
        // Unspecified vs explicit eased produce identical exported bytes for
        // the same clip (including shapes and local bone translations).
        v["motion"]["include"]=json!(["eased"]);
        let default=build(&v,&here,"default");
        v["motion"]["clips"]["eased"]["tracks"][&tr]=json!({"keys":move_keys,"interpolation":"eased"});
        v["motion"]["clips"]["eased"]["tracks"]["shape:puff"]=json!({"keys":weight_keys,"interpolation":"eased"});
        let explicit=build(&v,&here,"explicit");
        assert_eq!(digest(&default),digest(&explicit),"{label} default changed");
        let tools=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools");
        let three=std::env::var_os("GB_THREE_DIR").map(PathBuf::from).unwrap_or_else(||tools.clone());
        if three.join("node_modules/three/package.json").exists() {
            let samples=here.join("samples.json");
            cli(&["motion","samples",p.to_str().unwrap(),"--out",samples.to_str().unwrap(),"--every","9"]).unwrap();
            let out=here.join("three.json");
            let status=std::process::Command::new("node").arg(tools.join("three_motion_parity.mjs")).arg(&three).arg(&p).arg(&samples).arg(&out).status().unwrap();
            let r=read_json(&out);
            assert!(status.success() && r["pass"]==true,"{r}");
        } else { eprintln!("Three.js parity skipped: install pinned dependency"); }
    }
}

#[test]
fn continuous_local_tracks_refuse_ambiguous_loop_or_rotation() {
    for core in [false,true] {
        let (v,bone)=fixture(core);
        let r=Recipe::from_value(v).unwrap();
        let asset=gb_rig::assemble(&r,&Default::default()).unwrap();
        let tr=format!("bone:{bone}.translation");
        let rot=format!("bone:{bone}.rotation");
        for (bad,reason) in [
            (json!({"from":"rest","loop":true,"tracks":{(tr.clone()):continuous(json!([[0,0,0,0],[1,0,0,0.1]]))}}),"first and last values must match"),
            (json!({"from":"rest","loop":true,"length":1,"tracks":{(tr.clone()):continuous(json!([[0,0,0,0],[2,0,0,0]]))}}),"fit its period"),
            (json!({"from":"rest","tracks":{(rot.clone()):continuous(json!([[0,0,170,0],[1,0,-170,0]]))}}),"continuous rotation is not supported"),
            (json!({"from":"rest","tracks":{(tr.clone()):{"keys":[[0,0,0,0],[1,0,0,0]],"interpolation":"cubicish"}}}),"interpolation must be eased or continuous"),
            (json!({"from":"rest","tracks":{"shape:puff":continuous(json!([[0,0],[1,1.1]]))}}),"shape goes from 0 to 1")
        ] {
            let mut r=r.clone();r.0["motion"]["clips"]["bad"]=bad;
            let err=gb_motion::build_clips(&asset,&r,Some(&["bad".into()])).err().expect("invalid authoring accepted");
            assert!(format!("{err:#}").contains(reason),"{err:#}");
        }
    }
}
