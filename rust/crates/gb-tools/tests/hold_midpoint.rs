//! Independent exported rotation samples for tight, held two-legged rigs.
use gb_core::{math::*,Recipe};
use gb_render::scene::GlbAsset;
use serde_json::Value;

// Decompose the actual local rotation by measuring the rotated axis and
// the projected quaternion component about the declared axis. This does
// not call the engine's projection or excess reader.
fn swing_twist(q:Quat, axis:V3)->(f64,f64){
    let q=quat_normalize(q);
    let swing=dot(axis,quat_rotate(q,axis)).clamp(-1.,1.).acos().to_degrees();
    let twist=(2.*dot([q[0],q[1],q[2]],axis).atan2(q[3])).to_degrees();
    (swing,(twist+180.).rem_euclid(360.)-180.)
}
fn angle(a:Quat,b:Quat)->f64{
    (2.*a.iter().zip(b).map(|(x,y)|x*y).sum::<f64>().abs().clamp(0.,1.).acos()).to_degrees()
}

#[test]
fn tight_holds_keep_exported_interpolation_inside_declared_limits(){
    for (fixture,step_cap) in [(include_str!("fixtures/hold_midpoint_biped.json"),15.0),(include_str!("fixtures/hold_midpoint_longer.json"),19.0)] {
        let r:Value=serde_json::from_str(fixture).unwrap();
        let limits=r["rig"]["constraints"].as_object().unwrap().clone();
        let options=gb_tools::BuildOptions{dense:true,texture:64,ao_rays:4,clips:Some(vec!["grip".into()]),..Default::default()};
        let result=gb_tools::pipeline::build_asset(&Recipe::from_value(r).unwrap(),&options).unwrap();
        let glb=GlbAsset::load(&result.glb).unwrap();
        let g=&glb.glb;
        let a=g.json["animations"].as_array().unwrap().iter().find(|a|a["name"]=="grip").unwrap();
        let mut seen=0;
        let mut clock=Vec::new();
        let mut peak=0f64;
        for c in a["channels"].as_array().unwrap() {
            if c["target"]["path"]!="rotation" {continue;}
            let n=g.json["nodes"][c["target"]["node"].as_u64().unwrap() as usize]["name"].as_str().unwrap();
            let Some(l)=limits.get(n).filter(|l|l["type"]=="swing") else{continue;};
            seen+=1;
            let axis:V3=serde_json::from_value(l["axis"].clone()).unwrap();
            let cone=l["cone"].as_f64().unwrap();
            let twist:[f64;2]=serde_json::from_value(l["twist"].clone()).unwrap();
            let s=&a["samplers"][c["sampler"].as_u64().unwrap()as usize];
            if clock.is_empty(){clock=g.read(s["input"].as_u64().unwrap()as usize).unwrap().0;}
            let values=g.read(s["output"].as_u64().unwrap()as usize).unwrap().0;
            let q:Vec<Quat>=values.chunks_exact(4).map(|v|quat_normalize(v.try_into().unwrap())).collect();
            assert!(q.len()>1);
            // The exporter uses linear quaternion channels: independently
            // evaluate the spherical midpoint of each stored pair.
            for p in q.iter().copied().chain(q.windows(2).map(|w|quat_slerp(w[0],w[1],0.5))){
                let (s,t)=swing_twist(p,axis);
                assert!(s<=cone+0.05 && t>=twist[0]-0.05 && t<=twist[1]+0.05,"{n} exported swing {s}, twist {t}");
            }
            let step=q.windows(2).map(|w|angle(w[0],w[1])).fold(0.,f64::max);
            peak=peak.max(step);
            eprintln!("{n}: maximum stored local step {step:.4} degrees");
        }
        assert!(seen>=6,"fixture must actually rotate both constrained legs");
        // The original independent endpoint solves produced 15.102 and
        // 21.667 degree single-frame jumps before rejecting the arc. Keep
        // the repaired actual sampler strictly below those measured peaks.
        assert!(peak<step_cap,"maximum exported local step {peak} exceeds {step_cap}");
        let mut world=0f64;
        for w in clock.windows(2){
            let a=glb.joint_transforms(Some("grip"),w[0]).unwrap();
            let b=glb.joint_transforms(Some("grip"),w[1]).unwrap();
            for x in a.iter().filter(|j|j.name.starts_with("leg_")){
                let y=b.iter().find(|j|j.name==x.name).unwrap();
                let trace=x.basis.iter().zip(y.basis).map(|(&a,b)|dot(norm(a),norm(b))).sum::<f64>();
                world=world.max(((trace-1.)*0.5).clamp(-1.,1.).acos().to_degrees());
            }
        }
        eprintln!("maximum exported local/world step {peak:.4}/{world:.4} degrees");
    }
}
