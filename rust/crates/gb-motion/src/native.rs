//! Anatomy-gated actions for native appendages. The action is authored as
//! timed bone tracks so it passes through the same checks as recipe tracks.
use anyhow::{ensure, Context, Result};
use gb_core::{math::*, Recipe};
use gb_rig::Asset;
use serde_json::{json, Map, Value};

const FLEXIBLE: &[&str] = &[
    "arm_hydrostatic",
    "seahorse_grasping_tail",
    "tail_flexible",
    "tail_segmented",
];

fn can_curl(limb: &Value) -> bool {
    limb["generator"]
        .as_str()
        .is_some_and(|id| FLEXIBLE.contains(&id))
}

/// Available on compatible anatomy. Selecting the action remains explicit.
pub fn actions(recipe: &Recipe) -> Vec<String> {
    if recipe.limbs().iter().any(can_curl) {
        vec!["curl".into()]
    } else {
        vec![]
    }
}

pub fn curl_spec(asset: &Asset, recipe: &Recipe) -> Result<Value> {
    let mut tracks = Map::new();
    let duration = 1.8;
    for limb in recipe.limbs().iter().filter(|limb| can_curl(limb)) {
        let uid = limb["uid"]
            .as_str()
            .context("motion.curl: missing limb UID")?;
        for (_, side) in asset
            .layout
            .limbs
            .iter()
            .filter(|(_, side)| side.uid == uid)
        {
            let spans: Vec<_> = side
                .joints
                .windows(2)
                .map(|j| norm(sub(j[1], j[0])))
                .collect();
            ensure!(
                spans.len() >= 2,
                "motion.curl: {uid} needs at least two spans"
            );
            // Use the fitted curvature to choose the bend plane. The cross
            // product also gives the proper axial reflection on the other side.
            let bend = spans
                .windows(2)
                .map(|pair| cross(pair[0], pair[1]))
                .max_by(|a, b| len(*a).total_cmp(&len(*b)))
                .unwrap();
            let axis = if len(bend) > 1e-6 {
                norm(bend)
            } else {
                [0., 0., side.side]
            };
            let count = spans.len() - 1;
            for (i, bone) in side.bones.iter().skip(1).take(count).enumerate() {
                // Keep the proximal root fixed and concentrate the bend near
                // the free end. The cumulative bend is bounded by 0.9 rad.
                let angle = 0.9 * 2. * (i + 1) as f64 / (count * (count + 1)) as f64;
                let keys: Vec<_> = [0., 0.25, 0.5, 0.75, 1.]
                    .into_iter()
                    .zip([0., 0.5, 1., 0.5, 0.])
                    .map(|(phase, amplitude)| {
                        let m = quat_to_mat3(quat_axis_angle(axis, angle * amplitude));
                        let euler = [-m[7].asin(), m[6].atan2(m[8]), m[1].atan2(m[4])];
                        [
                            duration * phase,
                            euler[0].to_degrees(),
                            euler[1].to_degrees(),
                            euler[2].to_degrees(),
                        ]
                    })
                    .collect();
                tracks.insert(format!("bone:{bone}.rotation"), json!(keys));
            }
        }
    }
    ensure!(
        !tracks.is_empty(),
        "motion.curl: no resolved native flexible appendage"
    );
    Ok(json!({"length":duration,"loop":true,"tracks":tracks}))
}
