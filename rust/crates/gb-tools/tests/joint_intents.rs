//! Typed authoring intent on actual assembled rigs. Stage 2 validates the
//! shared contract itself; the legacy playback readers are migrated separately.
mod common;
use gb_core::{math::*,Recipe};
use gb_rig::joint_limits::{JointTable,Limit,RotationIntent};
use serde_json::{json,Value};

fn fixture()->Value{
    let mut r=common::blank(&[[0.1,-0.4,0.12,0.1],[0.3,0.,0.18,0.14],[0.55,0.3,0.1,0.08]],&["base","chest","head"]);
    let mut l=common::limb("lever","appendage",json!(["r0","r1",0.7]),40.,0.8,
        json!([[0.14,-0.08,0.04],[0.12,-0.10,-0.03],[0.09,-0.04,0.04],[0.06,-0.01,0.02]]),json!([0.05,0.04,0.031,0.025,0.02]));
    l["articulation"]=json!({
        "each":{"type":"free","forward":[0,0,1],"up":[0,1,0]},
        "first":{"type":"hinge","axis":[0,1,1],"min":20,"max":40,"translation":[[-0.02,0.03],[0,0],[0,0]]},
        "joints":[{"type":"hinge","axis":[1,0,0],"bend":[-80,80]},{"type":"swing","axis":[0,0,1],"up":[0,1,0],"cone":50,"twist":[-15,35]},null],
        "last":{"type":"fixed"}
    });
    r["limbs"]=json!([l]);
    r["rig"]["constraints"]=json!({
        "chest":{"type":"free","forward":[0,0,1],"up":[0,1,0]},
        "head":{"translation":[[0,0],[-0.03,0.04],[0,0]],"scale":[[1,1],[0.8,1.1],[1,1]]}
    });
    r["skeleton"]=json!({"joints":[
        {"id":"probe","parent":"chest","at":[0.08,0.09,0.02],"rotate":[17,23,9],"mirror":true,
         "constraint":{"type":"hinge","axis":[0,1,0],"min":-12,"max":60,"reference":30}},
        {"id":"probe_tip","parent":"probe","at":[0.04,0.07,0.02]}
    ]});
    r["motion"]=json!({"include":[]});
    r
}
fn assembled(v:Value)->(Recipe,gb_rig::Asset,JointTable){
    let r=Recipe::from_value(v).unwrap();
    let a=gb_rig::assemble(&r,&Default::default()).unwrap();
    let t=JointTable::new(&a,&r).unwrap();
    (r,a,t)
}
fn close(a:V3,b:V3){assert!(len(sub(a,b))<1e-6,"{a:?} != {b:?}");}
fn ref_vec(v:V3,n:V3)->V3{sub(v,scale(n,2.*dot(v,n)))}
fn apply(f:[V3;3],v:V3)->V3{add(add(scale(f[0],v[0]),scale(f[1],v[1])),scale(f[2],v[2]))}
#[test]
fn every_actual_joint_has_editable_zero_or_explicit_intent_and_mirrored_mount_frame(){
    let (r,a,t)=assembled(fixture());
    assert_eq!(t.rows.len(),a.bones.len());
    let row=|n:&str|&t.rows[a.bone_index[n]];
    assert!(matches!(row("root").intent.rotation,RotationIntent::Undeclared));
    assert!(matches!(row("root").intent.effective_rotation(),Limit::Zero));
    assert_eq!(row("root").intent.translation.range,[[0.;2];3]);
    assert_eq!(row("root").intent.scale.range,[[1.;2];3]);
    assert!(matches!(row("chest").intent.effective_rotation(),Limit::Free));
    assert!(matches!(row("head").intent.effective_rotation(),Limit::Zero));
    assert_eq!(row("head").intent.translation.range[1],[-0.03,0.04]);
    assert_eq!(row("head").intent.scale.range[1],[0.8,1.1]);
    close(row("chest").intent.reference_frame().unwrap()[2],[0.,0.,1.]);
    let l=&a.layout.limbs.iter().find(|(k,_)|k=="lever_L").unwrap().1;
    let rr=&a.layout.limbs.iter().find(|(k,_)|k=="lever_R").unwrap().1;
    let frame=gb_rig::layout::mount_axes(a.layout.spine.as_deref(),&r.limbs()[0]["mount"]).unwrap().unwrap();
    let local=norm([0.,1.,1.]);let n=frame[0];
    let expected=norm(apply(frame,local));
    assert!(len(sub(expected,local))>0.05,"fixture must rotate the mount");
    let axis=|name:&str|match row(name).intent.effective_rotation(){
        Limit::Hinge{axis,min,max,reference}=>{assert!((min.to_degrees()-20.).abs()<1e-8);assert!((max.to_degrees()-40.).abs()<1e-8);assert_eq!(reference,0.);axis}
        _=>panic!("missing actual first hinge"),
    };
    let axl=axis(&l.bones[0]);let axr=axis(&rr.bones[0]);
    close(axl,expected);close(axr,scale(ref_vec(axl,n),-1.));
    assert_eq!(row(&l.bones[0]).intent.translation.range[0],[-0.02,0.03]);
    assert_eq!(row(&rr.bones[0]).intent.translation.range[0],[-0.03,0.02]);
    assert!(matches!(row(l.bones.last().unwrap()).intent.effective_rotation(),Limit::Fixed));
    assert!(matches!(row(&l.bones[3]).intent.effective_rotation(),Limit::Free));
    assert!(matches!(row(&rr.bones[3]).intent.effective_rotation(),Limit::Free));
    let span=|k:usize|a.bones[a.bone_index[&l.bones[k]]].rest;
    let bend_axis=norm(apply(frame,[1.,0.,0.]));
    let expected_ref=gb_rig::joint_limits::bend_about(bend_axis,sub(span(1),span(0)),sub(span(2),span(1)));
    match row(&l.bones[1]).intent.effective_rotation(){
        Limit::Hinge{axis,reference,min,max}=>{
            close(axis,bend_axis);assert!((reference-expected_ref).abs()<1e-9);
            assert!(((min+reference).to_degrees()+80.).abs()<1e-7);
            assert!(((max+reference).to_degrees()-80.).abs()<1e-7);
        }
        x=>panic!("actual declared signed bend missing: {x:?}"),
    }
    assert!(matches!(row(rr.bones.last().unwrap()).intent.effective_rotation(),Limit::Fixed));
    match (row(&l.bones[2]).intent.effective_rotation(),row(&rr.bones[2]).intent.effective_rotation()){
        (Limit::Swing{twist:a,..},Limit::Swing{twist:b,..})=>{assert!((a[0].to_degrees()+15.).abs()<1e-8&&(a[1].to_degrees()-35.).abs()<1e-8);assert!((b[0].to_degrees()+35.).abs()<1e-8&&(b[1].to_degrees()-15.).abs()<1e-8);}
        x=>panic!("missing explicit mirrored swing: {x:?}"),
    }
    // The resolved local-world axis is applied to the actual exported
    // translation-only bind hierarchy once, including parent transforms.
    let mut p=gb_motion::Poser::new(&a);
    let l0=a.bone_index[&l.bones[0]];let l1=a.bone_index[&l.bones[1]];
    let r0=a.bone_index[&rr.bones[0]];let r1=a.bone_index[&rr.bones[1]];
    let q=quat_axis_angle(norm([0.3,0.2,0.8]),0.25);
    p.q[a.bone_index["chest"]]=q;
    let (_,before)=p.world_all();
    p.turn(l0,axl,30.);p.turn(r0,axr,30.);
    let (_,after)=p.world_all();
    for (root,child,axis) in [(l0,l1,axl),(r0,r1,axr)]{
        let par=p.parent[root].unwrap();
        let world_axis=quat_rotate(p.world_quat(par),axis);
        close(sub(after[child],after[root]),quat_rotate(quat_axis_angle(world_axis,30_f64.to_radians()),sub(before[child],before[root])));
    }
    let probe=a.layout.skeleton.get("probe_L").unwrap();
    let probe_r=a.layout.skeleton.get("probe_R").unwrap();
    match (row("probe_L").intent.effective_rotation(),row("probe_R").intent.effective_rotation()){
        (Limit::Hinge{axis:l,..},Limit::Hinge{axis:r,..})=>{close(l,probe.axes[1]);close(r,scale(probe_r.axes[1],-1.));}
        _=>panic!("authored skeleton declaration not resolved"),
    }
    assert!(matches!(row("probe_tip_L").intent.effective_rotation(),Limit::Zero));
}
#[test]
fn missing_geometric_axis_is_unresolved_not_free_and_conflicting_exact_binding_refused(){
    let mut v=fixture();
    v["limbs"][0]["articulation"]["joints"][0]=json!({"bend":[-30,50]});
    let (_,a,t)=assembled(v.clone());
    let l=&a.layout.limbs.iter().find(|(k,_)|k=="lever_L").unwrap().1;
    let row=&t.rows[a.bone_index[&l.bones[1]]];
    assert!(matches!(row.intent.rotation,RotationIntent::Unresolved{..}));
    assert!(matches!(row.intent.effective_rotation(),Limit::Zero));
    v["rig"]["constraints"][&l.bones[0]]=json!({"type":"free","forward":[0,0,1],"up":[0,1,0]});
    let r=Recipe::from_value(v).unwrap();let a=gb_rig::assemble(&r,&Default::default()).unwrap();
    let e=JointTable::new(&a,&r).unwrap_err();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"rig.conflictingRotation");assert!(d.received.is_some());
    let mut bad=fixture();bad["rig"]["constraints"]["not_a_real_joint"]=json!({"type":"fixed"});
    let r=Recipe::from_value(bad).unwrap();let a=gb_rig::assemble(&r,&Default::default()).unwrap();
    let e=JointTable::new(&a,&r).unwrap_err();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"rig.unknownJoint");assert_eq!(d.received.as_ref(),Some(&json!("not_a_real_joint")));
}
#[test]
fn placed_part_linear_slide_and_surface_glide_are_distinct_coordinates(){
    let mut v=common::seal();
    v["motion"]=json!({"include":[]});
    v["rig"]["glides"]=json!({"girdle":{"bone":"fin_0","pair":true,"along":{"way":[0,1,0],"range":[-0.1,0.1]}}});
    v["parts"]=json!([{"uid":"slider","part":"prims","mount":{"bind":["r2","r3",0.3],"theta":25},
        "params":{"slide":{"axis":[0,1,0],"range":[-0.02,0.06]},"shapes":[{"type":"plate","length":0.08,"width":0.03,"thickness":0.012}]}},
        {"uid":"flap","part":"prims","mount":{"bind":["r2","r3",0.6],"theta":-25},"mirror":true,"orient":"surface",
         "params":{"hinges":{"leaf":{"pivot":[0,0,0.025],"axis":[0,1,0],"angle":30,"role":"gill"}},
         "shapes":[{"type":"ellipsoid","center":[0,0,0],"radii":[0.025,0.02,0.04]},
                   {"type":"ellipsoid","hinge":"leaf","center":[0,0.02,0.02],"radii":[0.025,0.01,0.035]}]}}]);
    let (_,a,t)=assembled(v.clone());
    let p=a.layout.parts.iter().find(|p|p.uid=="slider").unwrap();
    let row=&t.rows[a.bone_index[&p.bone]];
    let slide=row.linear_slide.as_ref().expect("actual part linear slide");
    assert_eq!(slide.range,[-0.02,0.06]);
    close(slide.axis_rest_world,norm(slide.frame[1]));
    assert!(row.surface_glide.is_none());
    let hinges:Vec<_>=t.rows.iter().flat_map(|r|r.part_hinges.iter().map(move|h|(r,h))).filter(|(_,h)|h.owner.starts_with("flap")).collect();
    assert_eq!(hinges.len(),2);
    for (r,h) in hinges{
        let handed=dot(cross(h.frame[0],h.frame[1]),h.frame[2]).signum();
        close(h.axis_rest_world,scale(norm(h.frame[1]),handed));
        assert!(matches!(r.intent.effective_rotation(),Limit::Zero),"actuator amplitude must not unlock arbitrary rotation");
    }
    for glide in &a.layout.glides{
        let row=&t.rows[a.bone_index[&glide.carrier]];
        let s=row.surface_glide.as_ref().expect("surface glide carrier");
        assert_eq!(s.range,glide.range);
        assert_eq!(s.carrier,glide.carrier);
        assert!(row.linear_slide.is_none());
    }
    let mut competing=v.clone();
    competing["rig"]["constraints"][&p.bone]=json!({"translation":[[0,1],[0,0],[0,0]]});
    let r=Recipe::from_value(competing).unwrap();
    let e=JointTable::new(&a,&r).unwrap_err();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"rig.conflictingSlide");assert!(d.received.is_some());
    v["rig"]["constraints"][&a.layout.glides[0].carrier]=json!({"type":"free","forward":[0,0,1],"up":[0,1,0]});
    let r=Recipe::from_value(v).unwrap();
    let e=JointTable::new(&a,&r).unwrap_err();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"rig.conflictingGlide");assert!(d.received.is_some());
}
