//! Ordinary generated terminal-mesh contacts must be the same actual points
//! in the assembled skin, recorder, exported markers and explicit fit anchors.
#[path = "common/bodies.rs"]
mod bodies;
mod common;
use gb_core::{math::*,Recipe};
use serde_json::{json,Value};

fn recipe(tip:Value)->Value {
    let mut r=bodies::walker("terminal_contact_parity");
    r["scale"]=json!({"metersPerUnit":0.8});
    r["limbs"].as_array_mut().unwrap().truncate(1);
    r["limbs"][0]["tip"]=tip;
    r.as_object_mut().unwrap().remove("expectations");
    r["motion"]=json!({"fps":30,"include":["act"],"clips":{"act":{
        "from":"rest","length":0.5,"loop":false,"ground":true,
        "tracks":{"bone:fore_upper_L.rotation":[[0,0,0,0],[0.5,0,0,0]]}}}});
    r
}
fn build(r:&Value)->gb_tools::BuildResult {
    gb_tools::build_asset(&Recipe::from_value(r.clone()).unwrap(),
        &gb_tools::BuildOptions{texture:64,ao_rays:2,triangles:vec![6000,3000,1200],..Default::default()}).unwrap()
}
fn fit(r:&Value,o:&Value,label:&str)->anyhow::Result<(Value,std::path::PathBuf)> {
    let d=common::scratch(label);
    let rp=d.join("recipe.json");let op=d.join("observations.json");let out=d.join("fit");
    common::write_json(&rp,r);common::write_json(&op,o);
    let dig=common::digest(&rp);
    let result=common::cli(&["motion","fit",rp.to_str().unwrap(),"--observations",op.to_str().unwrap(),"--out",out.to_str().unwrap()]);
    assert_eq!(common::digest(&rp),dig);
    if result.is_err(){assert!(!out.join("recipe.json").exists() && !out.join("landmark_fit.json").exists());}
    result.map(|v|(v,out))
}

#[test]
fn actual_ordinary_tips_and_raised_contact_targets() {
    let mut raised_case=false;
    let mut midpoint_mismatch=false;
    // The fixture uses authored geometry with the same dimensions as the
    // previously tested terminal forms. No explicit sole: derive it from skin.
    let paw=bodies::walker("terminal_shape")["limbs"][0]["tip"].clone();
    let u=0.036_f64; // fore limb's last radius in the fixture
    let hoof=json!({"part":"prims","params":{
        "shapes":[{"type":"cone","a":[0.,0.2*u,0.],"b":[0.,-0.9*u,0.25*u],"r":[u,1.25*u]}],
        "contacts":{"heel":[0.,-2.*u,-0.35*u],"toe":[0.,-2.*u,0.85*u]}}});
    let foot=json!({"part":"prims","params":{
        "shapes":[{"type":"ellipsoid","center":[0.,-0.6*u,-0.3*u],"radii":[0.9*u,0.6*u,0.9*u]},
                  {"type":"ellipsoid","center":[0.,-0.6*u,1.2*u],"radii":[u,0.6*u,2.2*u]}],
        "contacts":{"heel":[0.,-1.2*u,-0.3*u],"toe":[0.,-1.2*u,2.8*u]}}});
    let mut tip_mesh=hoof.clone();
    tip_mesh["contactMode"]=json!("tipMesh");
    for (name,tip) in [
        ("paw",paw),
        ("hoof",hoof),
        ("foot",foot),
        ("tipMesh",tip_mesh),
    ] {
        let mut r=recipe(tip);
        let recipe=Recipe::from_value(r.clone()).unwrap();
        let asset=gb_rig::assemble(&recipe,&Default::default()).unwrap();
        let mesh=&asset.report["fittedContacts"]["fore_L"];
        assert_eq!(mesh["state"],"measured","{name}: {mesh}");
        assert!(mesh["samples"].as_u64().unwrap()>=3);
        let (_,limb)=asset.layout.limbs.iter().find(|(k,_)|k=="fore_L").unwrap();
        assert_eq!(limb.tip_contacts==gb_rig::TipContacts::TerminalMesh,name!="tipMesh");
        let rig=gb_motion::anim::AnimRig::from_asset(&asset,&recipe).unwrap();
        if name=="paw" {
            // Stance is author-declared metadata, not inferred from the shape
            // or allowed to change the contact/rig descriptor.
            let mut marked=r.clone();
            marked["limbs"][0]["stance"]=json!("digitigrade");
            let marked_recipe=Recipe::from_value(marked).unwrap();
            let marked_asset=gb_rig::assemble(&marked_recipe,&Default::default()).unwrap();
            let mut marked_rig=gb_motion::anim::AnimRig::from_asset(&marked_asset,&marked_recipe).unwrap().to_python();
            let original_rig=rig.to_python();
            for row in original_rig["limbs"].as_array().unwrap() {
                assert!(row.get("stance").is_none());
                assert!(row.get("pad_roll_surface").is_none());
            }
            for row in marked_rig["limbs"].as_array_mut().unwrap() {
                assert_eq!(row["stance"],"digitigrade");
                assert!(row.get("pad_roll_surface").is_none());
                row.as_object_mut().unwrap().remove("stance");
            }
            assert_eq!(marked_rig,original_rig,"stance may change metadata only");
        }
        let support=rig.limbs.iter().find(|l|l.key=="fore_L").unwrap();
        let patch=support.contacts.as_ref().unwrap();
        let terminal=*support.bones.last().unwrap();
        let origin=asset.bones[terminal].rest;
        let recorded=[patch.sole,patch.heel,patch.toe].map(|p|add(origin,p));
        let measured=[ "sole","heel","toe" ].map(|k|serde_json::from_value::<V3>(mesh[k]["mesh"].clone()).unwrap());
        for (a,b) in recorded.iter().zip(&measured) {assert!(len(sub(*a,*b))<1e-8,"{name}: {a:?} {b:?}");}
        // Independent real skin sample: the stored lowest point must coincide
        // with the lowest dominant terminal/tip vertex, not the end pivot.
        let slots=if name=="tipMesh" {gb_rig::asset::tip_bones(limb,&asset.bones,&asset.bone_index)}else{vec![terminal]};
        let low=(0..asset.vertex_count()).filter(|&v|{
            let k=(0..4).max_by(|&a,&b|asset.skin_weight[4*v+a].total_cmp(&asset.skin_weight[4*v+b])).unwrap();
            asset.skin_weight[4*v+k]>0.5&&slots.contains(&(asset.skin_index[4*v+k] as usize))
        }).map(|v|asset.positions[3*v+1] as f64).fold(f64::INFINITY,f64::min);
        assert!((measured[0][1]-low).abs()<1e-8);
        let old=[(measured[1][0]+measured[2][0])*0.5,measured[1][1].min(measured[2][1]),(measured[1][2]+measured[2][2])*0.5];
        let diff=len(sub(old,measured[0]))*0.8;
        if name!="tipMesh" {midpoint_mismatch|=diff>0.001;}
        let b=build(&r);assert_eq!(b.report["validation"]["errors"],0);
        let g=gb_render::scene::GlbAsset::load(&b.glb).unwrap();
        let marker=["socket_fore_L","contact_fore_L_heel","contact_fore_L_toe"];
        let positions=g.joint_transforms(None,0.).unwrap();
        let rest=marker.map(|n|positions.iter().find(|p|p.name==n).unwrap().position);
        for (a,b) in rest.iter().zip(&measured) {assert!(len(sub(*a,scale(*b,0.8)))<2e-6,"{name}: {a:?} {b:?}");}
        // The fixture has only this pair of tips and they supply its actual floor.
        // A small mesh sampling difference is permitted within the typed plant
        // tolerance, but never shift the heel/toe targets down to the sole.
        let floor=b.report["groundShift"].as_f64().unwrap()*0.8;
        assert!(rest[0][1].abs()<0.003,"{name} sole at {:?}",rest[0]);
        let sole=[rest[0][0],-floor,rest[0][2]];
        let world=|p:V3|sub(p,[0.,floor,0.]);
        let heel=world(rest[1]);let toe=world(rest[2]);
        raised_case|=heel[1]+floor>0.005&&toe[1]+floor>0.005;
        println!("{name}: measured {} vertices, old midpoint discrepancy {:.3}mm, heel/toe height {:.3}/{:.3}mm",mesh["samples"],diff*1000.,rest[1][1]*1000.,rest[2][1]*1000.);
        r["motion"]["clips"]["act"]["ops"]=json!([{"id":"plant","op":"plant","limb":"fore_L","at":0.}]);
        let o=json!({"units":"meters","frame":"recipeWorld","clip":"act","interval":[0.,0.5],
            "rotations":["fore_upper_L","fore_lower_L","fore_paw_L"],"landmarks":{},"samples":[],
            "contactAnchors":{"plant":{"positionM":sole,"heelM":heel,"toeM":toe,"weight":1000.}}});
        let (v,dir)=fit(&r,&o,&format!("terminal-contact-{name}")).unwrap();
        assert_eq!(v["candidateWritten"],true,"{name}: {v}");
        assert_eq!(v["contactConstraints"]["candidateSatisfiesContactIntent"],true,"{name}: {}",v["contactConstraints"]);
        assert_eq!(v["contactConstraints"]["existingTypedContactsVerified"],true);
        let candidate=common::read_json(&dir.join("recipe.json"));
        let actual=build(&candidate);assert_eq!(actual.report["validation"]["errors"],0);
        let g=gb_render::scene::GlbAsset::load(&actual.glb).unwrap();
        for t in [0.,0.13,0.25,0.5] {
            let got=g.joint_transforms(Some("act"),t).unwrap();
            for (n,target) in marker.iter().zip([sole,heel,toe]){
                let p=got.iter().find(|p|p.name==*n).unwrap().position;
                assert!(len(sub(world(p),target))<0.003,"{name} {n} {t}: {p:?} {target:?}");
            }
        }
        if name=="paw" {
            let mut bad=r.clone();
            bad["sockets"]=json!([{"name":"socket_fore_L","bone":"fore_paw_L","at":[0.,0.,0.]}]);
            let e=fit(&bad,&o,"terminal-contact-override").unwrap_err();
            let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
            assert_eq!((d.code,d.path.as_str()),("fit.contactMarker","/contactAnchors/plant"));
            assert_eq!(d.received.as_ref().unwrap()["marker"],"socket_fore_L");
            assert_eq!(d.allowed["parent"]["const"],"fore_paw_L");
            let actual:V3=serde_json::from_value(d.received.as_ref().unwrap()["position"].clone()).unwrap();
            let expected:V3=serde_json::from_value(d.allowed["position"]["reference"].clone()).unwrap();
            assert!(len(sub(actual,expected))*0.8>1e-7);
            let mut below=o.clone();below["contactAnchors"]["plant"]["heelM"][1]=json!(-floor-0.01);
            let e=fit(&r,&below,"terminal-contact-below").unwrap_err();
            let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
            assert_eq!((d.code,d.path.as_str()),("fit.anchorMarkerHeight","/contactAnchors/plant/heelM/1"));
            assert_eq!(d.received,Some(below["contactAnchors"]["plant"]["heelM"][1].clone()));
            assert!((d.allowed["minimum"].as_f64().unwrap()+floor+1e-6).abs()<1e-9);
            let mut bare=r.clone();bare["limbs"][0].as_object_mut().unwrap().remove("tip");
            let bare_asset=gb_rig::assemble(&Recipe::from_value(bare.clone()).unwrap(),&Default::default()).unwrap();
            assert_eq!(bare_asset.report["fittedContacts"]["fore_L"]["state"],"unavailable");
            let e=fit(&bare,&o,"terminal-contact-bare").unwrap_err();
            let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
            assert_eq!((d.code,d.path.as_str()),("fit.unmeasuredSupport","/contactAnchors/plant"));
            assert_eq!(d.received,Some(json!({"support":"fore_L","state":"unavailable"})));
            assert_eq!(d.allowed["properties"]["state"]["const"],"measured");
        }
    }
    assert!(midpoint_mismatch,"ordinary-tip parity fixture did not reproduce the archived discrepancy");
    assert!(raised_case,"fixture did not exercise above-floor heel AND toe");
}
