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
    common::assert_published_integrity(&r);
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
        common::intent(&mut v,&bone,json!({"translation":[[0,0],[-0.1,0.2],[-0.35,0]]}));
        for name in ["twig","tip"] {
            common::intent(&mut v,name,json!({"translation":[[0,0],[-0.1,0.1],[0,0]]}));
        }
        let tr=format!("bone:{bone}.translation");
        let move_keys=json!([[0,0,0,0],[0.5,0,0.1,0],[1,0,0.2,0]]);
        let weight_keys=json!([[0,0],[0.5,0.4],[1,0.8]]);
        let cycle=json!([[0,0,0,0],[0.25,0,0.1,0],[0.5,0,0,0],[0.75,0,-0.1,0],[1,0,0,0]]);
        v["motion"]=json!({"fps":30,"include":["move","eased","hold","cycle","match","delay"],"clips":{
            "move":{"from":"rest","ground":false,"tracks":{(tr.clone()):continuous(move_keys.clone()),"shape:puff":continuous(weight_keys.clone())}},
            "eased":{"from":"rest","ground":false,"tracks":{(tr.clone()):move_keys.clone(),"shape:puff":weight_keys.clone()}},
            "hold":{"from":"rest","ground":false,"tracks":{(tr.clone()):continuous(json!([[0,0,0,0],[0.3,0,0.04,0],[0.6,0,0.04,0],[1,0,0.12,0]])),
                "shape:puff":continuous(json!([[0,0],[0.3,0.2],[0.6,0.2],[1,0.8]]))}},
            "cycle":{"from":"rest","ground":false,"loop":true,"length":1,"tracks":{(tr.clone()):continuous(cycle.clone()),
                "shape:puff":continuous(json!([[0,0.5],[0.25,0.8],[0.5,0.5],[0.75,0.2],[1,0.5]]))}},
            "match":{"from":"rest","ground":false,
                "rootMotion":[[0,0,0,0,0],[0.5,0,0,0.14,0],[1,0,0,0.35,0]],
                "tracks":{(tr.clone()):continuous(json!([[0,0,0,0],[0.5,0,0,-0.14],[1,0,0,-0.35]]))}},
            "delay":{"from":"rest","ground":false,"loop":true,"length":1,"tracks":{"bone:twig.translation":{"keys":cycle.clone(),"chain":["tip"],"delay":0.1,"interpolation":"continuous"}}}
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
            // transform; child delay is in authored seconds, with cyclic wrap.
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
fn continuous_local_tracks_refuse_ambiguous_loop_or_half_turn() {
    for core in [false,true] {
        let (mut v,bone)=fixture(core);
        common::intent(&mut v,&bone,common::free());
        common::intent(&mut v,&bone,json!({"translation":[[0,0],[0,0],[0,0.1]]}));
        let r=Recipe::from_value(v).unwrap();
        let asset=gb_rig::assemble(&r,&Default::default()).unwrap();
        let tr=format!("bone:{bone}.translation");
        let rot=format!("bone:{bone}.rotation");
        for (bad,reason) in [
            (json!({"from":"rest","loop":true,"tracks":{(tr.clone()):continuous(json!([[0,0,0,0],[1,0,0,0.1]]))}}),"first and last values must match"),
            (json!({"from":"rest","loop":true,"length":1,"tracks":{(tr.clone()):continuous(json!([[0,0,0,0],[2,0,0,0]]))}}),"fit its period"),
            (json!({"from":"rest","tracks":{(rot.clone()):continuous(json!([[0,0,0,0],[1,0,180,0]]))}}),"ambiguous 180-degree key pair"),
            (json!({"from":"rest","tracks":{(tr.clone()):{"keys":[[0,0,0,0],[1,0,0,0]],"interpolation":"cubicish"}}}),"interpolation must be eased or continuous"),
            (json!({"from":"rest","tracks":{"shape:puff":continuous(json!([[0,0],[1,1.1]]))}}),"shape goes from 0 to 1")
        ] {
            let mut r=r.clone();r.0["motion"]["clips"]["bad"]=bad;
            let err=gb_motion::build_clips(&asset,&r,Some(&["bad".into()])).err().expect("invalid authoring accepted");
            let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,match reason{"first and last values must match"=>"motion.continuousClosure","fit its period"=>"motion.continuousPeriod","ambiguous 180-degree key pair"=>"motion.continuousHalfTurn","interpolation must be eased or continuous"=>"motion.interpolation",_=>"motion.shapeTrackRange"});assert!(d.received.is_some());assert!(d.allowed.is_object());assert!(d.path.starts_with("/motion/clips/bad/tracks/"));
        }
    }
}

/// Convert the independently sampled exported basis to orientation. The
/// helper's columns are transposed into the matrix constructor's rows.
fn orientation(p:&Path,clip:&str,t:f64,bone:&str)->Quat {
    let b=glb_world_at(p,Some(clip),t)[bone].1;
    quat_normalize(gb_motion::pose::quat_from_mat([0,1,2].map(|k|[b[0][k],b[1][k],b[2][k]])))
}

/// Physical angular vector, shortest, in the first orientation's frame.
fn turn(a:Quat,b:Quat)->V3 {
    let q=quat_normalize(quat_mul(quat_conj(a),b));
    let q=if q[3]<0. {q.map(|x|-x)} else {q};
    let v=[q[0],q[1],q[2]];
    let n=len(v);
    if n<1e-12 {[0.;3]} else {scale(v,2.*n.atan2(q[3])/n)}
}

#[test]
fn quaternion_curves_keep_physical_angular_velocity_on_actual_exports() {
    let tmp=scratch("quaternion-continuous");
    for core in [false,true] {
        let label=if core {"core"} else {"axial"};
        let here=tmp.join(label);
        let (mut v,bone)=fixture(core);
        // Intentionally arbitrary noncommuting rotations, half-turn crossing
        // and a complete spin; this control alone needs explicit free intent.
        common::intent(&mut v,&bone,common::free());
        let rot=format!("bone:{bone}.rotation");
        let wrap=json!([[0,0,170,0],[0.5,0,-170,0],[1,0,-140,0]]);
        let mixed=json!([[0,0,150,0],[0.2,20,170,12],[0.7,45,-165,34],[1,50,-145,60]]);
        let held=json!([[0,0,0,0],[0.25,0,30,0],[0.5,0,30,0],[0.75,0,60,0],[1,0,30,0]]);
        let spin=json!([[0,0,0,0],[0.25,0,90,0],[0.5,0,180,0],[0.75,0,270,0],[1,0,360,0]]);
        let loop3=json!([[0,0,0,0],[0.2,15,30,10],[0.5,0,0,0],[0.8,-15,-30,-10],[1,0,0,0]]);
        let n=120;
        v["motion"]=json!({"fps":n,"include":["wrap","mixed","held","spin","loop3","no_spin","old"],"clips":{
            "wrap":{"from":"rest","ground":false,"tracks":{(rot.clone()):continuous(wrap)}},
            "mixed":{"from":"rest","ground":false,"tracks":{(rot.clone()):continuous(mixed.clone())}},
            "held":{"from":"rest","ground":false,"tracks":{(rot.clone()):continuous(held)}},
            "spin":{"from":"rest","ground":false,"loop":true,"tracks":{(rot.clone()):continuous(spin)}},
            "loop3":{"from":"rest","ground":false,"loop":true,"length":1,"tracks":{(rot.clone()):continuous(loop3)}},
            "no_spin":{"from":"rest","ground":false,"tracks":{(rot.clone()):continuous(json!([[0,0,0,0],[1,0,360,0]]))}},
            "old":{"from":"rest","ground":false,"tracks":{(rot.clone()):mixed.clone()}}
        }});
        let p=build(&v,&here,"all");
        let q=|clip:&str,t:f64|orientation(&p,clip,t,&bone);
        let dt=1./n as f64;
        let speed=|clip:&str,t:f64| {
            let center=q(clip,t);
            [scale(turn(center,q(clip,t-dt)),-1./dt),scale(turn(center,q(clip,t+dt)),1./dt)]
        };
        // The +/-180 crossing follows the 50-degree short physical path,
        // not a long Euler sweep in the opposite direction.
        let increments:Vec<_>=(0..n).map(|i|turn(q("wrap",i as f64*dt),q("wrap",(i+1) as f64*dt))).collect();
        let total=increments.iter().map(|v|len(*v)).sum::<f64>().to_degrees();
        assert!((total-50.).abs()<0.003 && increments.iter().all(|v|v[1]>-1e-6),"{label} wrap {total}");
        for t in [0.2,0.7] {
            let [a,b]=speed("mixed",t);
            let err=len(sub(a,b));
            eprintln!("{label} irregular mixed at {t}: incoming {a:?}, outgoing {b:?}, difference {err:.5} rad/s");
            assert!(len(a)>0.25 && len(b)>0.25 && err<0.35 && dot(norm(a),norm(b))>0.95);
        }
        // Equal orientations hold exactly; intentional reversal brakes.
        let at=q("held",0.25);
        for i in n/4..=n/2 { assert!(len(turn(at,q("held",i as f64*dt)))<2e-6); }
        let [before,after]=speed("held",0.75);
        assert!(len(before)<0.25 && len(after)<0.25 && before[1]>0. && after[1]<0.,"reversal {before:?} {after:?}");
        // Explicit sub-180 keys carry a full intentional spin around the
        // physical seam. Equal endpoint orientations alone infer no spin.
        let path=(0..n).map(|i|turn(q("spin",i as f64*dt),q("spin",(i+1) as f64*dt))).collect::<Vec<_>>();
        assert!((path.iter().map(|x|x[1]).sum::<f64>().to_degrees()-360.).abs()<0.004);
        assert!(path.iter().all(|v|(v[1]-std::f64::consts::TAU*dt).abs()<2e-6));
        for clip in ["spin","loop3"] {
            let a=q(clip,0.);
            assert!(len(turn(a,q(clip,1.)))<2e-6,"{clip} did not close physically");
            let s0=scale(turn(a,q(clip,dt)),1./dt);
            let s1=scale(turn(a,q(clip,1.-dt)),-1./dt);
            eprintln!("{label} {clip} seam {s0:?} {s1:?} rad/s");
            assert!(len(s0)>0.2 && len(s1)>0.2 && len(sub(s0,s1))<0.35);
        }
        for i in 0..=n {assert!(len(turn(q("no_spin",0.),q("no_spin",i as f64*dt)))<2e-6);}
        // Explicit/implicit old Euler sampler complete file bytes match.
        v["motion"]["include"]=json!(["old"]);
        let default=build(&v,&here,"default");
        v["motion"]["clips"]["old"]["tracks"][&rot]=json!({"keys":mixed,"interpolation":"eased"});
        let explicit=build(&v,&here,"explicit");
        assert_eq!(digest(&default),digest(&explicit),"{label} default rotation changed");
        let g=GlbAsset::load(&std::fs::read(&p).unwrap()).unwrap();
        assert_eq!(g.mesh_nodes().len(),3);
        let tools=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools");
        let three=std::env::var_os("GB_THREE_DIR").map(PathBuf::from).unwrap_or_else(||tools.clone());
        if three.join("node_modules/three/package.json").exists() {
            let samples=here.join("rotation_samples.json");
            cli(&["motion","samples",p.to_str().unwrap(),"--out",samples.to_str().unwrap(),"--every","9"]).unwrap();
            let out=here.join("rotation_three.json");
            let status=std::process::Command::new("node").arg(tools.join("three_motion_parity.mjs")).arg(&three).arg(&p).arg(&samples).arg(&out).status().unwrap();
            let r=read_json(&out);
            assert!(status.success() && r["pass"]==true,"{r}");
        } else {eprintln!("Three.js parity skipped: install pinned dependency");}
    }
}

#[test]
fn continuous_rotation_requires_enough_baked_samples_for_fast_turns() {
    for core in [false,true] {
        let (mut v,bone)=fixture(core);
        common::intent(&mut v,&bone,json!({"type":"hinge","axis":[0,1,0],"min":0,"max":120}));
        v["motion"]=json!({"fps":1,"clips":{"fast":{"from":"rest","length":1,"ground":false,
            "tracks":{(format!("bone:{bone}.rotation")):continuous(json!([[0,0,0,0],[0.05,0,120,0],[1,0,120,0]]))}}}});
        let r=Recipe::from_value(v).unwrap();
        let asset=gb_rig::assemble(&r,&Default::default()).unwrap();
        let e=gb_motion::build_clips(&asset,&r,Some(&["fast".into()])).err().unwrap();
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"motion.continuousSampling");assert_eq!(d.path,format!("/motion/clips/fast/tracks/bone:{bone}.rotation"));assert!(d.received.as_ref().unwrap()["angleDegrees"].as_f64().unwrap()>=179.);assert_eq!(d.allowed["properties"]["angleDegrees"]["exclusiveMaximum"],179);
    }
}

#[path="common/bodies.rs"]
mod bodies;

#[test]
fn continuous_rotation_feeds_the_existing_scene_hold_solver() {
    let tmp=scratch("quaternion-hold");
    let mut v=bodies::walker("hold_controls");
    v["expectations"]=json!({}); v["scale"]=json!({"metersPerUnit":0.4});
    v["motion"]=json!({"fps":60,"include":["hold"],"clips":{
        "hold":{"from":"rest","rootMotion":[[0,0,0,0,0],[0.5,0.005,0,-0.01,2],[1,0.01,0,-0.02,4]],
            "tracks":{"bone:chest.rotation":continuous(json!([[0,0,0,0],[0.5,1,2,0],[1,2,4,1]]))},
            "ops":[{"id":"pin","op":"hold","limb":"fore_L","to":"scene","end":1,"turn":true}]}}});
    let p=build(&v,&tmp,"hold");
    let start=glb_world_at(&p,Some("hold"),0.);
    let mut worst:f64=0.;
    for i in 0..=120 {
        let pose=glb_world_at(&p,Some("hold"),i as f64/120.);
        worst=worst.max(len(sub(pose["fore_paw_L"].0,start["fore_paw_L"].0)));
    }
    eprintln!("continuous chest rotation and root path, pinned paw worst {worst:.6}m");
    assert!(worst<0.004);
    let report=read_json(&p.with_extension("report.json"));
    assert_eq!(report["clips"][0]["holds"][0]["reached"],true,"{}",report["clips"][0]["holds"]);
}
