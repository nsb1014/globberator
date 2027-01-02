//! Public attach operation: seating, host choice, reflection, and recipe overrides.
#[path = "common/bodies.rs"]
mod bodies;
mod common;
use common::{bead, hoof};
use gb_core::{math::*, Recipe};
use gb_tools::ops::{attach_item, new_recipe, Where};
use serde_json::json;

#[test]
fn a_seated_pair_sinks_by_its_inset() {
    let base = new_recipe("fixture", "blank").unwrap();
    let shape = json!({"uid":"plate", "part":"prims", "orient":"surface", "mirror":true,
        "mount":{"bind":["r0","r1",0.7],"theta":0}, "params":bead(true)});
    let (nominal, _) = attach_item(&base, &shape, &Where::default()).unwrap();
    let place = |inset: f64| {
        let mut r = nominal.clone();
        r["parts"][0]["inset"] = json!(inset);
        gb_rig::layout(&Recipe(r)).unwrap()
    };
    let at = |l: &gb_rig::Layout, uid: &str| l.bones.iter().find(|b| b.name == uid).unwrap().position;
    let (flush, sunk) = (place(0.0), place(0.02));
    let (l, r) = (at(&flush, "plate_L"), at(&flush, "plate_R"));
    // On the clay's surface at theta 0, and mirrored.
    assert!((l[0] + r[0]).abs() < 1e-6 && (l[1] - r[1]).abs() < 1e-6 && l[0] > 0.05, "{l:?} {r:?}");
    let moved = len(sub(l, at(&sunk, "plate_L")));
    assert!((moved - 0.02).abs() < 1e-6 && at(&sunk, "plate_L")[0] < l[0], "{moved}");
    assert_eq!(sunk.fits[0]["inset"], 0.02);
    assert_eq!(sunk.fits[0]["orient"], "surface");
}

#[test]
fn limb_surface_is_a_child_not_a_replacement_tip() {
    let base = bodies::walker("fixture");
    let target = Where { on_limb: Some("fore".into()), ..Default::default() };
    let shape = json!({"uid":"knee", "part":"prims", "orient":"surface", "params":bead(true)});
    let (with_knee, _) = attach_item(&base, &shape, &target).unwrap();
    assert_eq!(with_knee["limbs"][0]["tip"], base["limbs"][0]["tip"]);
    let l = gb_rig::layout(&Recipe(with_knee.clone())).unwrap();
    for side in ["L","R"] {
        let name = format!("knee_{side}");
        let p = l.bones.iter().find(|b| b.name == name).unwrap().parent.as_ref().unwrap();
        assert!(p.starts_with("fore_") && p.ends_with(side), "{p}");
    }
    let tip = hoof();
    let (with_tip, _) = attach_item(&with_knee, &tip, &target).unwrap();
    assert_eq!(with_tip["limbs"][0]["tip"], tip);
    assert!(attach_item(&base, &shape, &Where::default()).is_err());
}

#[test]
fn attach_keeps_opt_in_contact_mode() {
    let base = bodies::walker("fixture");
    let target = Where { on_limb: Some("fore".into()), ..Default::default() };
    for mode in ["anatomical", "tipMesh"] {
        let mut tip = hoof();
        tip["contactMode"] = json!(mode);
        let (next, _) = attach_item(&base, &tip, &target).unwrap();
        let fore = next["limbs"].as_array().unwrap().iter().find(|l| l["uid"] == "fore").unwrap();
        assert_eq!(fore["tip"], tip);
    }
}

#[test]
fn parent_order_and_invalid_frames_are_checked_before_meshing() {
    let mut r = bodies::walker("graph");
    r["parts"].as_array_mut().unwrap().reverse();
    let mut recipe=gb_core::Recipe::from_value(r).unwrap();
    gb_rig::layout(&recipe).unwrap();
    recipe.0["parts"]=json!([{"uid":"a","on":"b"},{"uid":"b","on":"a"}]);
    let e=gb_rig::layout(&recipe).err().unwrap();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"rig.cycle");assert!(d.path.starts_with("/parts/"));
    recipe.0["parts"]=json!([]);
    recipe.0["limbs"][0]["tip"]["forward"]=json!([0,1,0]);
    let e=gb_rig::layout(&recipe).err().unwrap();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!(d.code,"rig.invalidFrame");assert!(d.received.is_some());
}
