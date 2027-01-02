//! Legs and arms built from ordinary chains, with tips made of plain shapes.
#[path = "common/bodies.rs"]
mod bodies;
mod common;
use common::{hoof, mitten, pincer};
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::json;

fn walker() -> Recipe {
    let mut r = bodies::walker("walker");
    r["clay"]["voxel"] = json!(0.016);
    r["motion"]["include"] = json!(["walk"]);
    Recipe::from_value(r).unwrap()
}

#[test]
fn paw_and_hoof_walk_round_trip() {
    let mut r = walker();
    for split in [false, true] {
        if split {
            r.0["limbs"][0]["tip"] = hoof();
        }
        let result = gb_tools::build_asset(
            &r,
            &gb_tools::BuildOptions {
                dense: true,
                ..Default::default()
            },
        )
        .unwrap();
        let glb = GlbAsset::load(&result.glb).unwrap();
        assert!(glb.animation_names().iter().any(|s| s == "walk"));
        for side in ["L", "R"] {
            for joint in ["upper", "lower", "pastern", "paw"] {
                let b = result.asset.bone_index[&format!("fore_{joint}_{side}")];
                assert!(
                    result
                        .asset
                        .skin_index
                        .iter()
                        .zip(&result.asset.skin_weight)
                        .any(|(&k, &w)| k as usize == b && w > 0.01),
                    "unweighted fore_{joint}_{side}"
                );
            }
        }
        for t in [0., 0.25, 0.5, 0.75, 1.] {
            let scene = glb
                .scene(
                    0,
                    Some("walk"),
                    t * glb.animation_duration("walk").unwrap(),
                    false,
                )
                .unwrap();
            let (lo, hi) = scene.bounds();
            assert!(lo.iter().chain(&hi).all(|x| x.is_finite()));
        }
    }
}

/// Author the exact mounted hinge of this deliberately actuated tip.
/// The declared actuator frame supplies its reflected rest-world axis;
/// its written positive 35-degree aperture is the allowed local range.
fn declare_grip(r: &mut Recipe, asset: &gb_rig::Asset, uid: &str) {
    let table = gb_rig::joint_limits::JointTable::new(asset,r).unwrap();
    let mut ops=vec![];
    for side in ["L","R"] {
        let name = format!("{uid}_tip_grip_{side}");
        let row = &table.rows[asset.bone_index[&name]];
        let hinge = row.part_hinges.iter().find(|h| h.role == "grip").expect("native tip hinge");
        assert_eq!(hinge.amplitude_degrees,35.);
        common::intent(&mut r.0,&name,json!({"type":"hinge","axis":hinge.axis_rest_world,"min":0,"max":35}));
        // The authored positive cycle starts and ends at bind and moves
        // only this actual actuator, not the arm's undeclared joints.
        ops.push(json!({"id":format!("pinch_{side}"),"op":"wave","chain":format!("bone:{name}"),
            "axis":hinge.axis_rest_world,"amp":17.5,"bias":17.5,"phase":-0.25,"cycles":1}));
    }
    r.0["motion"]=json!({"include":["pinch"],"clips":{"pinch":{"from":"rest","length":1,"ground":false,"loop":true,"ops":ops}}});
}

#[test]
fn a_claw_uses_a_mirrored_grip_hinge() {
    let mut r = walker();
    r.0["limbs"] = json!([{"uid":"claw","role":"arm","mount":r.0["limbs"][0]["mount"],
        "segments":[[0.16,-0.05,0.04],[0.14,-0.03,0.08]],"radii":[0.06,0.05,0.04],"tip":pincer(0.16)}]);
    r.0["motion"]=json!({"clips":{}});
    let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    declare_grip(&mut r,&asset,"claw");
    let clips = gb_motion::build_clips(&asset, &r, None).unwrap();
    for side in ["L", "R"] {
        let index = asset.bone_index[&format!("claw_tip_grip_{side}")];
        assert!(clips[0].tracks.iter().any(|tr| tr.bone == index && matches!(&tr.channel,gb_motion::Channel::Rotation(keys) if keys.windows(2).any(|q|q[0]!=q[1]))));
        assert!(asset
            .skin_index
            .iter()
            .zip(&asset.skin_weight)
            .any(|(&b, &w)| b as usize == index && w > 0.5));
    }
}

#[test]
fn exchanging_a_grasping_arm_tip_changes_available_actuators() {
    let mut r = walker();
    r.0["limbs"] = json!([{"uid":"arm","role":"arm","mount":r.0["limbs"][0]["mount"],
        "segments":[[0.16,-0.05,0.04],[0.14,-0.03,0.08]],"radii":[0.05,0.04,0.03],"tip":pincer(0.14)}]);
    r.0["motion"]=json!({"clips":{}});
    let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    declare_grip(&mut r,&asset,"arm");
    let table=gb_rig::joint_limits::JointTable::new(&asset,&r).unwrap();
    assert_eq!(table.rows.iter().flat_map(|row| &row.part_hinges).filter(|h| h.role=="grip").count(),2);
    let clips = gb_motion::build_clips(&asset, &r, None).unwrap();
    for side in ["L", "R"] {
        let bone = asset.bone_index[&format!("arm_tip_grip_{side}")];
        assert!(clips[0].tracks.iter().any(|track| track.bone == bone && matches!(&track.channel,gb_motion::Channel::Rotation(keys) if keys.windows(2).any(|q|q[0]!=q[1]))));
    }
    r.0["limbs"][0]["tip"] = mitten(0.1);
    // This geometry no longer has the two actual finger hinges.
    for side in ["L","R"] {
        r.0["rig"]["constraints"].as_object_mut().unwrap().remove(&format!("arm_tip_grip_{side}"));
    }
    let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    let table=gb_rig::joint_limits::JointTable::new(&asset,&r).unwrap();
    assert!(!table.rows.iter().flat_map(|row| &row.part_hinges).any(|h| h.role=="grip"));
    for side in ["L","R"] { assert!(!asset.bone_index.contains_key(&format!("arm_tip_grip_{side}"))); }
    // The same authored operation is no longer possible on this tip.
    let err=gb_motion::build_clips(&asset,&r,None).err().unwrap();let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"motion.unknownBone");assert!(d.received.as_ref().unwrap().as_str().unwrap().starts_with("arm_tip_grip"));
}

#[test]
fn a_missing_fitted_contact_names_the_side_and_marker() {
    let mut r = walker();
    r.0["limbs"][0]["tip"] = hoof();
    let mut asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    gb_rig::invariants::validate(&asset).unwrap();
    asset.contacts.retain(|(k, _)| k != "fore_R.toe");
    assert!(gb_rig::invariants::validate(&asset)
        .unwrap_err()
        .to_string()
        .contains("fore_R.toe"));
}

/// `contactMode` picks what plants: authored points, or the tip's lowest clay.
#[test]
fn tip_contacts_follow_their_mode() {
    let mut r = walker();
    r.0["limbs"][0]["tip"] = hoof();
    let contact = |r: &Recipe| {
        let asset = gb_rig::assemble(r, &Default::default()).unwrap();
        let of = |k: &str| asset.contacts.iter().find(|(n, _)| n == k).unwrap_or_else(|| panic!("no contact {k}")).1;
        (of("fore_L.heel"), of("fore_L.toe"), of("fore_R.toe"))
    };
    let (heel, toe, right) = contact(&r);
    assert!(toe[2] - heel[2] > 0.05, "authored points: {heel:?} {toe:?}");
    assert!((toe[0] + right[0]).abs() < 1e-6 && (toe[2] - right[2]).abs() < 1e-6);
    r.0["limbs"][0]["tip"]["contactMode"] = json!("tipMesh");
    r.0["limbs"][0]["tip"]["params"].as_object_mut().unwrap().remove("contacts");
    let (heel, toe, _) = contact(&r);
    assert!(toe[2] > heel[2], "measured points: {heel:?} {toe:?}");
    // Authored points are required where the mode asks for them.
    r.0["limbs"][0]["tip"]["contactMode"] = json!("anatomical");
    let err=gb_rig::layout(&r).err().unwrap();let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"rig.tipContactsMissing");assert!(d.path.ends_with("/tip/params/contacts"));assert!(d.allowed["required"].as_array().unwrap().contains(&json!("heel")));
}

fn curl_recipe() -> Recipe {
    let mut r = walker();
    r.0["limbs"] = json!([{"uid":"arm","role":"arm","mount":r.0["limbs"][0]["mount"],
        "segments":[[0.12,-0.05,0.0],[0.11,-0.04,0.0],[0.1,-0.03,0.0],[0.09,-0.02,0.0]],"radii":[0.05,0.042,0.034,0.026,0.018],
        // The three deliberately planar spans curl around positive Z;
        // the reflected side gets the opposite axial direction. The
        // native 0.9-rad total is shared 1:2:3 across these inner links.
        "articulation":{"joints":[
            {"type":"hinge","axis":[0,0,1],"min":0,"max":15},
            {"type":"hinge","axis":[0,0,1],"min":0,"max":25},
            {"type":"hinge","axis":[0,0,1],"min":0,"max":35}
        ]}}]);
    // Write each actual signed inner hinge explicitly, in its rest-world
    // axis, rather than asking the preset curl action to infer the movement.
    r.0["motion"]=json!({"clips":{}});
    let asset=gb_rig::assemble(&r,&Default::default()).unwrap();
    let table=gb_rig::joint_limits::JointTable::new(&asset,&r).unwrap();
    let mut ops=vec![];
    for (_,limb) in &asset.layout.limbs {
        for (idx,name) in limb.bones.iter().skip(1).take(3).enumerate(){
            let gb_rig::joint_limits::Limit::Hinge{axis,..}=table.rows[asset.bone_index[name]].intent.effective_rotation() else {panic!("{name}")};
            let angle=[3.,12.,18.][idx];
            ops.push(json!({"op":"wave","chain":format!("bone:{name}"),"axis":axis,"amp":angle/2.,"bias":angle/2.,"phase":-0.25,"cycles":1}));
        }
    }
    r.0["motion"] = json!({"include":["curl"],"clips":{"curl":{"from":"rest","ground":false,"length":1,"loop":true,"ops":ops}}});
    r
}

#[test]
fn authored_curl_moves_each_declared_inner_hinge() {
    let r=curl_recipe();
    let asset = gb_rig::assemble(&r, &Default::default()).unwrap();
    let clips = gb_motion::build_clips(&asset, &r, None).unwrap();
    for (_, limb) in &asset.layout.limbs {
        for bone in limb.bones.iter().skip(1).take(3){
            assert!(clips[0].tracks.iter().any(|t| asset.bone_index[bone]==t.bone
                && matches!(&t.channel, gb_motion::Channel::Rotation(k) if k.windows(2).any(|w| w[0] != w[1]))), "{bone} is still");
        }
    }
}

/// A named signed hinge preserves actual local rotation and refuses an
/// undeclared or explicitly zero range; the terminal follows passively.
#[test]
fn curl_respects_declared_hinge_and_refuses_unknown_or_zero() {
    use gb_core::math::*;
    let mut r=curl_recipe();
    r.0["scale"]=json!({"metersPerUnit":0.4});
    r.0["limbs"][0]["articulation"]["joints"][0]=json!({"type":"hinge","axis":[0,0,1],"min":0,"max":3});
    let built=gb_tools::build_asset(&r,&gb_tools::BuildOptions {dense:true, ..Default::default()}).unwrap();
    let table=gb_rig::joint_limits::JointTable::new(&built.asset,&r).unwrap();
    let g=GlbAsset::load(&built.glb).unwrap();
    let rest=g.joint_transforms(None,0.).unwrap();
    let peak=g.joint_transforms(Some("curl"),0.5).unwrap();
    for (_,limb) in &built.asset.layout.limbs {
        let bone=&limb.bones[1];
        let gb_rig::joint_limits::Limit::Hinge{axis,..}=table.rows[built.asset.bone_index[bone]].intent.effective_rotation() else {panic!("{bone}")};
        let i=rest.iter().position(|j| &j.name==bone).unwrap();
        let k=(0..3).min_by(|a,b| dot(rest[i].basis[*a],axis).abs().total_cmp(&dot(rest[i].basis[*b],axis).abs())).unwrap();
        let a=norm(rest[i].basis[k]); let b=norm(peak[i].basis[k]);
        let turn=dot(axis,cross(a,b)).atan2(dot(a,b)).to_degrees();
        assert!((turn-3.).abs()<0.01,"{bone}: exported signed turn {turn}");
        let root=rest.iter().position(|j| j.name==limb.bones[0]).unwrap();
        assert!(len(sub(rest[root].position,peak[root].position))<1e-6);
        assert!((0..3).all(|k|len(sub(rest[root].basis[k],peak[root].basis[k]))<1e-6));
    }
    for constraint in [
        serde_json::Value::Null,
        json!({"type":"hinge","axis":[0,0,1],"min":0,"max":0})
    ] {
        let mut bad=r.clone();
        bad.0["limbs"][0]["articulation"]["joints"][0]=constraint;
        let asset=gb_rig::assemble(&bad,&Default::default()).unwrap();
        let err=gb_motion::build_clips(&asset,&bad,None).err().expect("curl must refuse");let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"motion.jointIntent");assert!(d.received.is_some());
    }
}

/// The removed `family` setting and library limb ids fail with what to do.
#[test]
fn removed_library_limbs_say_what_to_use() {
    let mut r = walker().0;
    r["limbs"][0]["family"] = json!("wing_feathered");
    let err=Recipe::from_value(r).and_then(|r|gb_rig::layout(&r).map(|_|())).unwrap_err();let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),("recipe.unknownField","/limbs/0/family"));assert!(d.received.is_some());
    let mut r = walker().0;
    r["limbs"][0]["generator"] = json!("leg_digitigrade");
    let err=Recipe::from_value(r).and_then(|r|gb_rig::layout(&r).map(|_|())).unwrap_err();let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert!(d.path.ends_with("/generator"));assert_eq!(d.received.as_ref(),Some(&json!("leg_digitigrade")));
}
