//! Independent check for the two opposite-shoulder ray exits in PR #55.
//! Include entire triangles touching either named region so mixed ownership
//! at its boundary cannot artificially widen the measured gap.
use gb_core::Recipe;
use gb_motion::{build_clips, pose_at, skin_vertices};
use serde_json::json;
use std::path::Path;

#[test]
fn beagle_opposite_foreleg_patches_stay_separate() {
    let mut recipe = Recipe::load(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/creatures/beagle.recipe.json"),
    )
    .unwrap();
    recipe.0["motion"]["wholeBody"] = json!(true);
    let asset = gb_rig::assemble(&recipe, &Default::default()).unwrap();
    let clip = build_clips(&asset, &recipe, Some(&["walk".into()]))
        .unwrap()
        .remove(0);
    let owner: Vec<_> = (0..asset.vertex_count())
        .map(|v| {
            let first = 4 * v;
            let strongest = (first + 1..first + 4).fold(first, |best, k| {
                if asset.skin_weight[k] > asset.skin_weight[best] {
                    k
                } else {
                    best
                }
            });
            &asset.bones[asset.skin_index[strongest] as usize].name
        })
        .collect();
    let patch = |bone: &str| {
        let mut vertices: Vec<_> = asset
            .indices
            .chunks_exact(3)
            .filter(|face| face.iter().any(|&v| owner[v as usize] == bone))
            .flatten()
            .map(|&v| v as usize)
            .collect();
        vertices.sort_unstable();
        vertices.dedup();
        assert!(!vertices.is_empty(), "missing patch for {bone}");
        vertices
    };
    let pairs = [
        (patch("fore_lower_L"), patch("fore_upper_R")),
        (patch("fore_upper_L"), patch("fore_lower_R")),
    ];
    let mut worst = [f32::INFINITY; 2];
    // 1/12 and 7/12 are the two peak frames in the 15 Hz inspect pass.
    for frame in 0..48 {
        let t = clip.duration * frame as f64 / 48.0;
        let (q, p) = pose_at(&asset, Some(&clip), t);
        let (posed, _) = skin_vertices(&asset, &q, &p);
        for (i, (left, right)) in pairs.iter().enumerate() {
            let lo = left
                .iter()
                .map(|v| posed[3 * v])
                .fold(f32::INFINITY, f32::min);
            let hi = right
                .iter()
                .map(|v| posed[3 * v])
                .fold(f32::NEG_INFINITY, f32::max);
            let gap = lo - hi;
            assert!(
                gap > 0.0,
                "pair {i} lost lateral separation at {t}s, gap {gap}"
            );
            worst[i] = worst[i].min(gap);
            if frame == [4, 28][i] {
                println!("pair {i} at {t}s, x gap {gap} recipe units");
            }
        }
    }
    println!("minimum x gaps over 48 phases {worst:?}");
}
