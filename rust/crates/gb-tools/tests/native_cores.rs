use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::json;

#[test]
fn native_core_attachment_retains_its_radial_owner() {
    use gb_core::math::*;
    for (id, socket) in [
        ("bell_radial", "rim_1"),
        ("sea_star_rayed_core", "ray_1"),
        ("urchin_test", "plate_1"),
        ("ray_continuous_pectoral_disc", "pectoral_0"),
    ] {
        let recipe = Recipe::from_value(json!({"format":"globberator3js.recipe",
            "body":{"part":id},"limbs":[{"uid":"attachment","role":"arm","mount":{"socket":socket},
            "segments":[[0.1,-0.02,0.03]],"radii":[0.035,0.023],"mirror":true}]}))
        .unwrap();
        let layout = gb_rig::layout(&recipe).unwrap();
        assert!(layout.spine.is_none());
        assert_eq!(layout.limbs.len(), 2);
        let parent = layout.sockets.iter().find(|s| s.name == socket).unwrap();
        let reflected = layout
            .sockets
            .iter()
            .find(|s| {
                s.name != socket
                    && len(sub(
                        s.normal,
                        [-parent.normal[0], parent.normal[1], parent.normal[2]],
                    )) < 1e-9
            })
            .unwrap();
        for ((_, limb), mount) in layout.limbs.iter().zip([parent, reflected]) {
            assert_eq!(limb.spine_bone, mount.owner, "{id}");
            assert!(len(sub(limb.joints[0], mount.point)) < 1e-9, "{id}");
            assert!(dot(mount.point, mount.normal) > 0., "{id}");
        }
    }
}

#[test]
fn cores_export_their_own_supports() {
    for (id, action, count) in [
        ("bell_radial", "pulse", 8),
        ("sea_star_rayed_core", "crawl", 5),
        ("urchin_test", "idle", 10),
        ("ray_continuous_pectoral_disc", "swim", 2),
    ] {
        let r=Recipe::from_value(json!({"format":"globberator3js.recipe","body":{"part":id},"clay":{"voxel":if count==2{0.022}else{0.012}}})).unwrap();
        let b =
            gb_tools::build_asset(&r, &Default::default()).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert!(b.sidecar.get("rigJson").is_none(), "{id}");
        let body = &b.sidecar["collision"]["body"];
        assert!(body["radius"].as_f64().unwrap() > 0., "{id}");
        assert!(body["center"].as_array().unwrap().iter().all(|x| x.is_number()));
        let discovery = gb_tools::animations::list(&r, None).unwrap();
        let behaviors = discovery["behaviors"].as_array().unwrap();
        assert!(behaviors.iter().any(|b| b["clip"] == action && b["status"] == "available"));
        assert!(behaviors.iter().any(|b| b["clip"] == "walk" && b["status"] == "blocked"));
        let glb = GlbAsset::load(&b.glb).unwrap();
        assert_eq!(b.asset.layout.sockets.len(), count);
        for s in &b.asset.layout.sockets {
            let k = b.asset.bone_index[&s.owner];
            assert!(
                b.asset
                    .skin_index
                    .iter()
                    .zip(&b.asset.skin_weight)
                    .any(|(&i, &w)| i as usize == k && w > 0.05),
                "{id} {}",
                s.owner
            );
        }
        let floating = matches!(action, "swim" | "pulse");
        let checked = gb_tools::gates::check(&b.glb, &r, &json!({"errors":0}), None).unwrap();
        let rows = checked["gates"][2]["detail"]["wholeMeshGround"]["clips"]
            .as_array().expect("whole-mesh ground rows");
        for name in glb.animation_names() {
            let matching: Vec<_> = rows.iter().filter(|row| row["clip"] == name).collect();
            let meta = &glb.glb.json["scenes"][0]["extras"]["globberator"]["clips"][&name];
            if floating {
                assert_eq!(matching.len(), 1, "{id} {name}: {rows:?}");
                assert_eq!(matching[0]["grounded"], false, "{id} {name}");
                assert_eq!(meta["grounded"], false, "{id} {name}");
            } else {
                assert_eq!(matching.len(), glb.mesh_nodes().len(), "{id} {name}: {rows:?}");
                assert!(matching.iter().all(|row| row["grounded"] == true), "{id} {name}");
                assert_ne!(meta["grounded"], false, "{id} {name}");
            }
        }
        let duration = glb.animation_duration(action).unwrap();
        for t in [0., 0.25, 0.5, 0.75, 1.] {
            let (a, b) = glb
                .scene(0, Some(action), t * duration, false)
                .unwrap()
                .bounds();
            assert!(a.iter().chain(&b).all(|v| v.is_finite()));
        }
    }
}
