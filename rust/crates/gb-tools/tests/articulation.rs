//! Authored limb rotations respect their actual joint limits and signed axes.
mod common;
use gb_core::Recipe;
use gb_motion::Clip;
use serde_json::{json, Value};

/// A plain winged body: two chain legs and a three-bone wing.
fn bird(wing: Value) -> Recipe {
    let mut r = gb_tools::ops::new_recipe("bird", "blank").unwrap();
    r["clay"]["voxel"] = json!(0.02);
    let mut w = json!({"uid": "wing", "role": "wing", "mirror": true, "mount": {"bind": ["r1", "r1", 0], "theta": 60, "depth": 0.8},
        "segments": [[0.16, 0.025, -0.095], [0.18, 0.024, 0.09], [0.12, 0.003, -0.05]], "radii": [0.045, 0.035, 0.028, 0.02]});
    for (k, v) in wing.as_object().unwrap() { w[k] = v.clone(); }
    // This fixture deliberately changes wing stance, flight and water
    // posture. The shoulder is multiaxial and the caller's explicit
    // inner bend axes replace the general angular intent for those joints.
    w["articulation"]["first"] = common::swing([1.,0.,0.],[0.,1.,0.],150.,[-125.,125.]);
    w["articulation"]["each"] = common::swing([1.,0.,0.],[0.,1.,0.],140.,[-100.,100.]);
    w["articulation"]["last"] = common::swing([1.,0.,0.],[0.,1.,0.],60.,[-45.,45.]);
    r["limbs"] = json!([
        {"uid": "leg", "role": "leg", "mirror": true, "mount": {"bind": ["r0", "r1", 0.5], "theta": 150, "depth": 0.7},
         "segments": [[0.0, -0.17, 0.05], [0.0, -0.17, -0.05]], "radii": [0.05, 0.04, 0.035],
         "articulation":{
            "first":common::swing([0.,-1.,0.],[0.,0.,1.],95.,[-65.,65.]),
            "each":common::swing([0.,-1.,0.],[0.,0.,1.],120.,[-85.,85.]),
            "last":common::swing([0.,0.,1.],[0.,1.,0.],90.,[-65.,65.])
         }},
        w]);
    // Keep a declared frame for the trunk; direct clip tests only turn the limbs.
    for n in ["pelvis","chest"] {
        common::intent(&mut r,n,common::swing([0.,0.,1.],[0.,1.,0.],50.,[-35.,35.]));
    }
    common::intent(&mut r,"pelvis",json!({"translation":[[-0.35,0.35],[-0.25,0.60],[-0.35,0.35]]}));
    r["motion"] = json!({"include":["still"],"clips":{"still":{"from":"rest","length":1,"ground":false,"tracks":{}}}});
    Recipe::from_value(r).unwrap()
}
fn clips(r: &Recipe) -> anyhow::Result<(gb_rig::Asset, Vec<Clip>)> {
    let asset = gb_rig::assemble(r, &Default::default())?;
    let clips = gb_motion::build_clips(&asset, r, None)?;
    Ok((asset, clips))
}
/// Actual signed angle in the authored hinge plane, rather than the
/// unsigned angle in 3D (fitted mount pivots can shift the bind spans
/// slightly out of the written plane).
fn elbow(asset: &gb_rig::Asset, clip: &Clip) -> f64 {
    use gb_core::math::*;
    let (m, p)=gb_motion::pose_at(asset,Some(clip),0.);
    let names=&asset.layout.limbs.iter().find(|(k,_)| k=="wing_L").unwrap().1.bones;
    let [a,b,c]=[0,1,2].map(|k|asset.bone_index[&names[k]]);
    let axis:V3=serde_json::from_value(wing_bends()[0]["axis"].clone()).unwrap();
    // Straight fixture mount: the declared axis is in the rest-world
    // frame. Carry it through the posed incoming wing bone.
    let w=[0,1,2].map(|k|m[a][k]*axis[0]+m[a][3+k]*axis[1]+m[a][6+k]*axis[2]);
    let u=sub(p[b],p[a]);let v=sub(p[c],p[b]);let w=norm(w);
    let (u,v)=(sub(u,scale(w,dot(u,w))),sub(v,scale(w,dot(v,w))));
    dot(w,cross(u,v)).atan2(dot(u,v)).to_degrees()
}
/// Signed positive bend axes of the deliberately angled wing spans.
fn wing_bends() -> Value {
    let spans = [[0.16,0.025,-0.095],[0.18,0.024,0.09],[0.12,0.003,-0.05]];
    let a = gb_core::norm(gb_core::math::cross(spans[0],spans[1]));
    let b = gb_core::norm(gb_core::math::cross(spans[1],spans[2]));
    json!([{"axis":a,"bend":[10,115]},{"axis":b,"bend":[0,115]}])
}
/// A control author computes a chosen signed bend from the assembled bind
/// vectors. The exported clip must obey this explicit local rotation, with
/// each partner mirrored in the actual constraint plane.
fn authored_bends(r: &mut Recipe, name: &str, uid: &str, axis: [f64;3], bend: f64) {
    use gb_core::math::*;
    let asset=gb_rig::assemble(r,&Default::default()).unwrap();
    let mut tracks=serde_json::Map::new();
    for (key, limb) in &asset.layout.limbs {
        if limb.uid != uid { continue; }
        // The constraint's mirrored normal is an axial vector.
        let ax=if key.ends_with("_R"){[axis[0],-axis[1],-axis[2]]}else{axis};
        let p:Vec<_>=limb.bones[..3].iter().map(|b|asset.bones[asset.bone_index[b]].rest).collect();
        let from=gb_motion::anim::bend_about(ax,sub(p[1],p[0]),sub(p[2],p[1])).to_degrees();
        let q=quat_axis_angle(ax,(bend-from).to_radians());
        // The authored rotation convention is Ry*Rx*Rz, not rotation-vector
        // components. Read the YXZ angles from the actual basis.
        let i=quat_rotate(q,[1.,0.,0.]);
        let j=quat_rotate(q,[0.,1.,0.]);
        let k=quat_rotate(q,[0.,0.,1.]);
        let x=(-k[1]).clamp(-1.,1.).asin().to_degrees();
        let y=k[0].atan2(k[2]).to_degrees();
        let z=i[1].atan2(j[1]).to_degrees();
        tracks.insert(format!("bone:{}.rotation",limb.bones[1]),json!([[0,x,y,z],[1,x,y,z]]));
    }
    r.0["motion"]["clips"][name]=json!({"from":"rest","length":1,"ground":false,"tracks":tracks});
}

#[test]
fn explicit_standing_and_open_wing_poses_have_each_authored_bend() {
    let mut r=bird(json!({"articulation":{"joints":wing_bends()}}));
    let axis=serde_json::from_value(wing_bends()[0]["axis"].clone()).unwrap();
    for (name,bend) in [("stand",100.),("glide",45.),("tuck",60.),("walk",80.),("swim",100.)] {
        authored_bends(&mut r,name,"wing",axis,bend);
    }
    r.0["motion"]["include"]=json!(["stand","glide","tuck","walk","swim"]);
    let (asset,c)=clips(&r).unwrap();
    for (name,bend) in [("stand",100.),("glide",45.),("tuck",60.),("walk",80.),("swim",100.)] {
        let got=elbow(&asset,c.iter().find(|c|c.name==name).unwrap());
        assert!((got-bend).abs()<1.0,"{name}: actual {got}, requested {bend}");
    }
}

/// The turn of one bone in its parent's frame, away from rest, as an axis and
/// degrees, at the start of a clip.
fn turn(clip: &Clip, bone: usize) -> ([f64; 3], f64) {
    let keys = clip.tracks.iter().find_map(|t| match &t.channel { gb_motion::Channel::Rotation(k) if t.bone == bone => Some(k), _ => None });
    let q = keys.map_or([0.0, 0.0, 0.0, 1.0], |k| k[0].map(f64::from));
    let v = [q[0], q[1], q[2]];
    let a = 2.0 * gb_core::len(v).atan2(q[3].abs());
    (gb_core::scale(gb_core::norm(v), if q[3] < 0.0 { -1.0 } else { 1.0 }), a.to_degrees())
}

/// An authored axis is what the joint turns about, whatever the rest chain's
/// own bend suggests, and its partner is the mirror image.
#[test]
fn an_authored_axis_decides_how_a_bent_chain_turns_on_both_sides() {
    let axis = gb_core::norm([0.25, 0.9, 0.2]);
    let same = |got: [f64; 3], want: [f64; 3], what: &str| assert!(gb_core::len(gb_core::sub(got, want)) < 1e-3, "{what}: {got:?}, not {want:?}");
    // The wing's elbow is already bent at rest, about nearly -Y: the other way.
    let mut joints = wing_bends();
    // The intentionally reversed axis has a negative signed bind bend.
    // Keep both that bind and the positive 70-degree authored pose.
    joints[0] = json!({"axis":axis,"bend":[-100,85]});
    let mut r = bird(json!({"articulation": {"joints": joints}}));
    authored_bends(&mut r,"idle","wing",axis,70.);
    r.0["motion"]["include"]=json!(["idle"]);
    let (asset, c) = clips(&r).unwrap();
    let idle = c.iter().find(|c| c.name == "idle").unwrap();
    // Measured at the joints as built, on the left.
    let rest = |asset: &gb_rig::Asset, uid: &str, axis: [f64; 3]| {
        let limb = &asset.layout.limbs.iter().find(|(k, _)| *k == format!("{uid}_L")).unwrap().1;
        let p: Vec<_> = limb.bones[..3].iter().map(|b| asset.bones[asset.bone_index[b]].rest).collect();
        gb_motion::anim::bend_about(axis, gb_core::sub(p[1], p[0]), gb_core::sub(p[2], p[1])).to_degrees()
    };
    let from = rest(&asset, "wing", axis);
    assert!(from < 0.0, "the control needs a chain bent the other way: {from}");
    for (key, limb) in &asset.layout.limbs {
        if limb.uid != "wing" { continue; }
        let (a, angle) = turn(idle, asset.bone_index[&limb.bones[1]]);
        let want = if key.ends_with("_R") { [axis[0], -axis[1], -axis[2]] } else { axis };
        same(a, want, key);
        assert!((angle - (70.0 - from)).abs() < 0.1, "{key} turned {angle}");
    }
    // A leg trailing in flight takes its axis the same way.
    let mut r = bird(json!({}));
    let axis = gb_core::norm([-0.95, 0.1, 0.25]);
    r.0["limbs"][0]["articulation"]["joints"] = json!([{"axis":axis,"bend":[-75,75]}]);
    authored_bends(&mut r,"glide","leg",axis,50.);
    // This control measures only the authored leg bend.
    r.0["motion"]["include"]=json!(["glide"]);
    let (asset, c) = clips(&r).unwrap();
    let glide = c.iter().find(|c| c.name == "glide").unwrap();
    let want = 50.0 - rest(&asset, "leg", axis);
    for (key, limb) in &asset.layout.limbs {
        if limb.uid != "leg" { continue; }
        let (a, angle) = turn(glide, asset.bone_index[&limb.bones[1]]);
        let sign = want.signum() * if key.ends_with("_R") { -1.0 } else { 1.0 };
        same(a, [axis[0] * want.signum(), axis[1] * sign, axis[2] * sign], key);
        assert!((angle - want.abs()).abs() < 0.1, "{key} turned {angle}, not {want}");
    }
}

#[test]
fn a_mistake_names_the_limb_and_field_before_anything_is_built() {
    let e = clips(&bird(json!({"articulation": {"poses": {"stowed": [100]}}}))).err().unwrap();
    let d = e.downcast_ref::<gb_core::diagnostic::Diagnostic>().expect("a diagnostic");
    assert!(e.to_string().contains("wing.articulation.poses.stowed"), "{e}");
    assert!(json!(d).to_string().contains("/limbs/1/articulation"), "{}", json!(d));
}
