//! Bodies with no trunk: arm sockets, supports, actions and ground checks.
mod common;
use common::star;
use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::json;

#[test]
fn radial_attachment_retains_its_radial_owner() {
    use gb_core::math::*;
    for (arms, rigid, socket) in [(8, false, "arm_1"), (5, false, "arm_1"), (10, true, "arm_1"), (2, false, "arm_0")] {
        let id = arms;
        let recipe = Recipe::from_value(json!({"format":"globberator3js.recipe",
            "body":star(arms, rigid),"limbs":[{"uid":"attachment","role":"arm","mount":{"socket":socket},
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
    for (action, count) in [("pulse", 8), ("crawl", 5), ("idle", 10), ("swim", 2)] {
        let id = action;
        let mut v = json!({"format":"globberator3js.recipe","body":star(count, action == "idle"),"clay":{"voxel":if count==2{0.022}else{0.012}}});
        if action != "idle" { v["motion"]["locomotion"] = json!(if action == "swim" { "paddling" } else { action }); }
        let r = Recipe::from_value(v).unwrap();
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

/// Each arm's socket sits on the clay at the arm's end, and opposite arms agree.
#[test]
fn arm_sockets_sit_on_the_surface_and_bad_bodies_are_refused() {
    use gb_core::math::*;
    let layout = |body| gb_rig::layout(&Recipe::from_value(json!({"format":"globberator3js.recipe","body":body})).unwrap());
    let lay = layout(star(6, false)).unwrap();
    assert_eq!(lay.sockets.len(), 6);
    for s in &lay.sockets {
        let d = lay.primitives.iter().map(|p| p.sdf(s.point)).fold(f64::INFINITY, f64::min);
        assert!(d.abs() < 1e-4, "{} is {d} from the clay", s.name);
        assert!((dot(s.point, s.normal) - 0.395).abs() < 0.01, "{} at {:?}", s.name, s.point);
        let across = lay.sockets.iter().find(|t| dot(t.normal, s.normal) < -0.999).unwrap();
        assert!(len(add(s.point, across.point)) < 1e-4);
    }
    // Named arms.
    let mut named = star(3, false);
    named["params"]["armName"] = json!("petal");
    assert_eq!(layout(named).unwrap().sockets[2].name, "petal_2");
    // Faults say what to change.
    for (edit, want) in [(json!({"arms": 1}), "from 2 to 64"), (json!({"cap": "flop"}), "belongs to a part"),
        (json!({"shapes": [{"type": "ellipsoid", "center": [0.5, 0, 0], "radii": [0.1, 0.1, 0.1]}]}), "no clay reaches direction")] {
        let mut b = star(5, false);
        for (k, v) in edit.as_object().unwrap() { b["params"][k] = v.clone(); }
        let err = layout(b).err().unwrap().to_string();
        assert!(err.contains(want), "{err}");
    }
    let err = layout(json!({"part": "bell_radial"})).err().unwrap().to_string();
    assert!(err.contains("removed") && err.contains("radial_body"), "{err}");
}

/// A small body far from the origin is measured or refused at once: the work
/// follows its size, not its distance.
#[test]
fn a_body_moved_far_away_costs_no_more_to_measure() {
    use gb_core::math::*;
    let at = |offset: [f64; 3]| {
        let mut b = star(5, false);
        b["params"]["offset"] = json!(offset);
        gb_rig::layout(&Recipe::from_value(json!({"format":"globberator3js.recipe","body":b})).unwrap())
    };
    let t = std::time::Instant::now();
    let err = at([300.0, 0.0, 0.0]).err().unwrap().to_string();
    assert!(err.contains("no clay reaches direction") && err.contains("offset"), "{err}");
    // Straight up it still surrounds the axis, so it is measured where it is.
    let (home, far) = (at([0.0; 3]).unwrap(), at([0.0, 300.0, 0.0]).unwrap());
    for (a, b) in home.sockets.iter().zip(&far.sockets) {
        assert!((dot(a.point, a.normal) - dot(b.point, b.normal)).abs() < 0.02 && (b.point[1] - 300.0).abs() < 0.1, "{:?} {:?}", a.point, b.point);
    }
    assert!(t.elapsed().as_secs() < 20, "took {:?}", t.elapsed());
}
