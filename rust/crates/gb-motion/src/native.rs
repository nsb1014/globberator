//! The curl action of limbs that ask for it (`motionCap: "curl"`). The action is authored as
//! timed bone tracks so it passes through the same checks as recipe tracks.
use anyhow::{ensure, Context, Result};
use gb_core::{math::*, Recipe};
use gb_rig::{Asset,joint_limits::{JointTable,Limit}};
use serde_json::{json, Map, Value};

fn can_curl(limb: &Value) -> bool { limb["motionCap"] == "curl" }

/// Available when a limb asks for it. Selecting the action remains explicit.
pub fn actions(recipe: &Recipe) -> Vec<String> {
    if recipe.limbs().iter().any(can_curl) {
        vec!["curl".into()]
    } else {
        vec![]
    }
}

pub fn curl_spec(asset: &Asset, recipe: &Recipe, table:&JointTable) -> Result<(Value,Value)> {
    let mut tracks = Map::new();
    let duration = 1.8;
    let mut used=Map::new();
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
            let count = spans.len() - 1;
            for (i, bone) in side.bones.iter().skip(1).take(count).enumerate() {
                // This explicitly selected generic action uses the declared
                // local signed bend chart, not a fitted/borrowed plane.
                let row=&table.rows[asset.bone_index[bone]];
                let Limit::Hinge{axis,min,max,..}=row.intent.effective_rotation() else {
                    anyhow::bail!("motion.curl: {bone} needs an explicit signed hinge axis/range; declare it or author a direct track");
                };
                ensure!(min<=0.&&max>=0.,"motion.curl: {bone} cannot start and return to the neutral bind in its declared range; author a direct track");
                let requested=0.9*2.*(i+1)as f64/(count*(count+1))as f64;
                // Axis declares positive curl; a negative-only chart
                // explicitly selects the other direction.
                let (want,angle)=if max>1e-9{(requested,requested.min(max))}
                    else{(-requested,(-requested).max(min))};
                ensure!(angle.abs()>1e-9,"motion.curl: {bone} has zero permitted curl; declare the intended range or author a direct track");
                used.insert(bone.clone(),json!({
                    "axisRestWorld":axis,"requestedDegrees":want.to_degrees(),
                    "authoredPeakDegrees":angle.to_degrees(),"limited":(angle-want).abs()>1e-9
                }));
                let keys: Vec<_> = [0., 0.25, 0.5, 0.75, 1.]
                    .into_iter()
                    .zip([0., 0.5, 1., 0.5, 0.])
                    .map(|(phase, amplitude)| {
                        let m = quat_to_mat3(quat_axis_angle(axis, angle * amplitude));
                        let euler = [-m[7].clamp(-1.,1.).asin(), m[6].atan2(m[8]), m[1].atan2(m[4])];
                        [
                            duration * phase,
                            euler[0].to_degrees(),
                            euler[1].to_degrees(),
                            euler[2].to_degrees(),
                        ]
                    })
                    .collect();
                tracks.insert(format!("bone:{bone}.rotation"), json!({"interpolation":"continuous","keys":keys}));
            }
        }
    }
    ensure!(
        !tracks.is_empty(),
        "motion.curl: no limb with motionCap curl"
    );
    Ok((json!({"from":"rest","length":duration,"loop":true,"tracks":tracks}),Value::Object(used)))
}
