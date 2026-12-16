use gb_core::Recipe;
use gb_render::scene::GlbAsset;
use serde_json::json;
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
