//! Public attach operation: defaults, host choice, reflection, and recipe overrides.
use gb_core::Recipe;
use gb_tools::ops::{attach_item, new_recipe, Where};
use serde_json::json;

#[test]
fn surface_defaults_and_instance_seat() {
    let base = new_recipe("fixture", "blank").unwrap();
    let shape = json!({"uid":"plate", "part":"limb_girdle_skin_fold"});
    let (nominal, _) = attach_item(&base, &shape, &Where::default()).unwrap();
    let place = |v| gb_rig::layout(&Recipe(v)).unwrap();
    let default = place(nominal.clone());
    let mut explicit = nominal.clone();
    explicit["parts"][0]["mount"] = json!({"bind":["r0","r1",0.7],"theta":0,"depth":1});
    let expected = place(explicit);
    let l = &default.parts.iter().find(|p| p.uid == "plate_L").unwrap().origin;
    assert_eq!(l, &expected.parts.iter().find(|p| p.uid == "plate_L").unwrap().origin);
    assert!(default.parts.iter().any(|p| p.uid == "plate_R"));
    let mut shallow = nominal;
    shallow["parts"][0]["inset"] = json!(0.0);
    let shallow = place(shallow);
    assert!(shallow.parts.iter().find(|p| p.uid == "plate_L").unwrap().origin[0] > l[0]);
    assert_eq!(shallow.fits[0]["insetFrom"], "instance");
    assert_eq!(default.fits[0]["insetFrom"], "family");
}

#[test]
fn limb_surface_is_a_child_not_a_replacement_tip() {
    let base = gb_tools::ops::legacy_quadruped_fixture("fixture");
    let target = Where { on_limb: Some("fore".into()), ..Default::default() };
    let shape = json!({"uid":"knee", "part":"kneecap"});
    let (with_knee, _) = attach_item(&base, &shape, &target).unwrap();
    assert_eq!(with_knee["limbs"][0]["tip"], base["limbs"][0]["tip"]);
    let l = gb_rig::layout(&Recipe(with_knee.clone())).unwrap();
    for side in ["L","R"] {
        let name = format!("knee_{side}");
        let p = l.bones.iter().find(|b| b.name == name).unwrap().parent.as_ref().unwrap();
        assert!(p.starts_with("fore_") && p.ends_with(side), "{p}");
    }
    let tip = json!({"part":"foot_hoof", "fit":{"length":0.2}, "rot":[0,15,0]});
    let (with_tip, _) = attach_item(&with_knee, &tip, &target).unwrap();
    assert_eq!(with_tip["limbs"][0]["tip"], tip);
    assert!(attach_item(&base, &shape, &Where::default()).is_err());
}

#[test]
fn discovery_reports_native_slot_support() {
    let catalog = gb_tools::ops::search_parts("", None, None, 400).unwrap();
    let rows = catalog["results"].as_array().unwrap();
    assert_eq!(rows.len(), 328);
    let audit = gb_tools::evidence::audit(55).unwrap();
    let mut stale=audit.clone();
    stale["engine"]=json!("previous-build");
    assert_eq!(gb_tools::evidence::lookup(&stale,"foot_hoof").unwrap()["state"],"untested");
    assert_eq!(gb_tools::evidence::lookup(&audit,"foot_hoof").unwrap()["attachment"],"verified");
    let matrix = audit["rows"].as_array().unwrap();
    assert_eq!(matrix.len(),rows.len());
    for row in rows {
        let record = matrix.iter().find(|m| m["id"]==row["id"]).unwrap();
        assert_eq!(record["generator"],row["generator"]);
        assert_eq!(record["geometry"]["state"],"verified");
    }
    // A class claim has a mirrored placement for every control case.
    // Native terminals separately exercise one reference tip per class.
    let (mut claims, mut tip_cases, mut terminals) = (0, 0, 0);
    for row in matrix {
        let sockets = row["declaredSockets"].as_array().unwrap();
        let probes = row["placements"].as_array().unwrap();
        if row["kind"] == "tip" {
            let cases = row["geometry"]["samples"].as_array().unwrap();
            claims += sockets.len();
            tip_cases += probes.len();
            assert_eq!(probes.len(), sockets.len() * cases.len());
            for socket in sockets {
                for (index, controls) in cases.iter().enumerate() {
                    let placement = probes.iter().find(|p| p["socket"] == *socket && p["case"] == index)
                        .unwrap_or_else(|| panic!("missing {} {socket} case {index}", row["id"]));
                    assert_eq!(placement["controls"], *controls);
                    assert_eq!(placement["state"], "verified");
                    assert_eq!(placement["fit"]["sides"].as_array().unwrap().len(), 2);
                }
            }
        } else if row["kind"] == "limb" {
            terminals += probes.len();
            assert_eq!(probes.len(), sockets.len());
            for socket in sockets {
                assert!(probes.iter().any(|p| p["socket"] == *socket && p["state"] == "verified"));
                assert!(audit["negativePairs"].as_array().unwrap().iter().any(|p|
                    p["host"] == row["id"] && p["socket"] == *socket && p["code"] == "socket.incompatible"));
            }
        }
    }
    assert_eq!((claims, tip_cases, terminals), (47, 472, 11));
    assert_eq!(tip_cases + terminals, 483);
    let feet = gb_tools::ops::search_matching("",None,None,400,Some("foot"),None).unwrap();
    let tips=feet["results"].as_array().unwrap();
    assert!(tips.iter().any(|r|r["id"]=="foot_hoof"));
    assert!(!tips.iter().any(|r|r["id"]=="hand_pincer"));
    for (id, status) in [("kneecap","implemented"), ("foot_hoof","implemented"),
                         ("arm_grasping","implemented"), ("urchin_test","implemented")] {
        assert_eq!(gb_tools::ops::describe_part(id).unwrap()["generator"], status);
    }
}

#[test]
fn attach_keeps_opt_in_contact_mode() {
    let base = gb_tools::ops::legacy_quadruped_fixture("fixture");
    let target = Where { on_limb: Some("fore".into()), ..Default::default() };
    for mode in ["anatomical", "tipMesh"] {
        let tip = json!({"part":"foot_hoof", "contactMode":mode, "fit":{"length":0.2}});
        let (next, _) = attach_item(&base, &tip, &target).unwrap();
        let fore = next["limbs"].as_array().unwrap().iter().find(|l| l["uid"] == "fore").unwrap();
        assert_eq!(fore["tip"], tip);
    }
}

#[test]
fn parent_order_and_invalid_frames_are_checked_before_meshing() {
    let mut r = gb_tools::ops::legacy_quadruped_fixture("graph");
    r["parts"].as_array_mut().unwrap().reverse();
    let mut recipe=gb_core::Recipe::from_value(r).unwrap();
    gb_rig::layout(&recipe).unwrap();
    recipe.0["parts"]=json!([{"uid":"a","on":"b"},{"uid":"b","on":"a"}]);
    assert!(gb_rig::layout(&recipe).err().unwrap().to_string().contains("rig.cycle"));
    recipe.0["parts"]=json!([]);
    recipe.0["limbs"][0]["tip"]["forward"]=json!([0,1,0]);
    assert!(gb_rig::layout(&recipe).err().unwrap().to_string().contains("rig.invalidFrame"));
}
