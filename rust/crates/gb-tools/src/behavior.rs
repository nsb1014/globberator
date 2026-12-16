//! Measurements in exported, root-relative metres. Uncalibrated cues never block.
use anyhow::Result;
use gb_core::{math::*, Recipe};
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};

fn range(v: impl Iterator<Item = f64>) -> f64 {
    let (lo, hi) = v.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
        (lo.min(x), hi.max(x))
    });
    hi - lo
}
fn measure(
    names: &[String],
    frames: &[Vec<V3>],
    d: f64,
    spine: &[&str],
    flexible: bool,
    looping: bool,
) -> Value {
    let n = frames.len() - 1;
    let dt = d / n as f64;
    let mut peaks = vec![];
    let mut findings = vec![];
    for (i, name) in names.iter().enumerate() {
        let p = |k: usize| frames[k][i];
        let vel = |k: usize| scale(sub(p(k + 1), p(k)), 1. / dt);
        let seam = len(sub(vel(0), vel(n - 1)));
        let (frame, accel) = (1..n)
            .map(|k| (k, len(sub(vel(k), vel(k - 1))) / dt))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap();
        let (at, travel) = (0..=n)
            .map(|k| (k, len(sub(p(k), p(0)))))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap();
        let normal = (1..n).map(|k| len(sub(vel(k), vel(k - 1)))).sum::<f64>() / (n - 1) as f64;
        if looping && seam > 4. * normal.max(1e-5) {
            findings.push(json!({"code":"motion.velocitySeam","class":"physical","blocking":false,"bone":name,"frame":n,"time":d,"value":seam,"units":"m/s","reference":null,"interiorMean":normal,"view":"side"}));
        }
        peaks.push(json!({"bone":name,"excursionM":travel,"frame":at,"time":dt*at as f64,"peakAccelerationMps2":accel,"accelerationFrame":frame,"velocityGapMps":looping.then_some(seam),"closureM":looping.then(||len(sub(p(0),p(n))))}));
    }
    let trunk: Vec<_> = spine
        .iter()
        .filter_map(|&s| names.iter().position(|k| k == s))
        .collect();
    let mut torso = Value::Null;
    if trunk.len() >= 2 {
        let a = trunk[0];
        let b = *trunk.last().unwrap();
        let span = sub(frames[0][b], frames[0][a]);
        let sway = range(frames.iter().map(|f| f[a][0]));
        let bob = range(frames.iter().map(|f| f[a][1]));
        let flex = frames
            .iter()
            .map(|f| len(sub(sub(f[b], f[a]), span)))
            .fold(0., f64::max);
        torso = json!({"lateralRangeM":sway,"verticalRangeM":bob,"spanChangeM":flex,"from":names[a],"to":names[b]});
        if flexible && flex < 1e-5 * len(span).max(1e-6) {
            findings.push(json!({"code":"motion.frozenTrunk","class":"plausibility","blocking":false,"bone":names[a],"frames":[0,n],"value":flex,"units":"m","reference":null,"view":"three_quarter"}));
        }
    }
    json!({"samples":n+1,"intervalSeconds":dt,"torso":torso,"joints":peaks,"findings":findings})
}
/// Compare chain-end movement to its own length and carrier travel.
fn chain_motion(
    recipe: &Recipe,
    names: &[String],
    frames: &[Vec<V3>],
    dt: f64,
    report: &mut Value,
) {
    let mut chains = vec![];
    for source in recipe.limbs() {
        let Ok(l) = gb_parts::native::resolve(source) else {
            continue;
        };
        let Some(uid) = l["uid"].as_str() else {
            continue;
        };
        let count = gb_core::json::arr(&l, "segments").len();
        for suffix in ["", "_L", "_R"] {
            let mut bones = (0..count)
                .map(|k| {
                    l["joints"][k]
                        .as_str()
                        .map(String::from)
                        .unwrap_or_else(|| k.to_string())
                })
                .collect::<Vec<_>>();
            bones.push(l["terminal"].as_str().unwrap_or("end").to_owned());
            let Some(indices) = bones
                .iter()
                .map(|b| {
                    names
                        .iter()
                        .position(|s| s == &format!("{uid}_{b}{suffix}"))
                })
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            let length = indices
                .windows(2)
                .map(|w| len(sub(frames[0][w[1]], frames[0][w[0]])))
                .sum::<f64>();
            if length < 1e-8 {
                continue;
            }
            let root = indices[0];
            let tip = *indices.last().unwrap();
            let relative = |f: &[V3]| sub(f[tip], f[root]);
            let (k, dist) = frames
                .iter()
                .enumerate()
                .map(|(i, f)| (i, len(sub(relative(f), relative(&frames[0])))))
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap();
            let carrier = frames
                .iter()
                .map(|f| len(sub(f[root], frames[0][root])))
                .fold(0., f64::max);
            let angles: Vec<_> = indices
                .windows(3)
                .map(|w| {
                    let angle = |f: &Vec<V3>| {
                        dot(norm(sub(f[w[1]], f[w[0]])), norm(sub(f[w[2]], f[w[1]])))
                            .clamp(-1., 1.)
                            .acos()
                            .to_degrees()
                    };
                    let (at, max) = frames
                        .iter()
                        .enumerate()
                        .map(|(i, f)| (i, angle(f)))
                        .max_by(|a, b| a.1.total_cmp(&b.1))
                        .unwrap();
                    json!({"bone":names[w[1]],"maxBendDegrees":max,"frame":at})
                })
                .collect();
            chains.push(
                json!({"chain":format!("{uid}{suffix}"),"lengthM":length,"peakFrame":k,
            "distalTravelM":dist,"travelOfLength":dist/length,"carrierTravelM":carrier,
            "amplification":(carrier>1e-6).then(||dist/carrier),"bends":angles}),
            );
            if l["role"] == "tail" && dist > length && dist > 4. * carrier {
                report["findings"].as_array_mut().unwrap().push(json!({"code":"motion.tailExcursion",
                "class":"plausibility","blocking":false,"bone":names[tip],"frame":k,"time":k as f64*dt,
                "value":dist/length,"units":"chain lengths","view":"side","reference":null}));
            }
        }
    }
    report["chains"] = json!(chains);
}

pub fn report(glb: &GlbAsset, recipe: &Recipe) -> Result<Value> {
    let mut clips = serde_json::Map::new();
    let mut spine: Vec<_> = gb_core::json::arr(recipe.get("rig"), "spine")
        .iter()
        .filter_map(|s| s["name"].as_str())
        .collect();
    if spine.is_empty() && !recipe.get("spine").is_null() {
        spine = vec!["pelvis", "chest", "head"];
    }
    let names: Vec<_> = glb
        .joint_positions(None, 0.)?
        .into_iter()
        .map(|x| x.0)
        .collect();
    let root = names.iter().position(|k| k == "root");
    for anim in gb_core::json::arr(&glb.glb.json, "animations") {
        let Some(name) = anim["name"].as_str() else {
            continue;
        };
        let Some(d) = glb.animation_duration(name).filter(|&d| d > 0.) else {
            continue;
        };
        let n = ((d * 60.).round() as usize).clamp(8, 3600);
        let frames = (0..=n)
            .map(|i| {
                let joints = glb.joint_positions(Some(name), d * i as f64 / n as f64)?;
                let base = root.map_or([0.; 3], |k| joints[k].1);
                Ok(joints.iter().map(|x| sub(x.1, base)).collect())
            })
            .collect::<Result<Vec<_>>>()?;
        let flexible =
            name == "walk" && recipe.get("motion")["trunkFlexibility"].as_str() == Some("flexible");
        let mut report = measure(
            &names,
            &frames,
            d,
            &spine,
            flexible,
            anim["extras"]["globberator"]["loop"] != false,
        );
        chain_motion(recipe, &names, &frames, d / n as f64, &mut report);
        clips.insert(name.into(), report);
    }
    Ok(json!({"schema":1,"space":"root-relative","reference":null,"clips":clips}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn excessive_tail_swing_identifies_the_terminal() {
        let r = Recipe(json!({"limbs":[{"uid":"whip","role":"tail","segments":[[0,0,-1]]}]}));
        let mut report = json!({"findings":[]});
        chain_motion(
            &r,
            &["whip_0".into(), "whip_end".into()],
            &[vec![[0.; 3], [0., 0., -1.]], vec![[0.; 3], [0., 0., 1.]]],
            0.1,
            &mut report,
        );
        assert_eq!(report["findings"][0]["bone"], "whip_end");
        assert_eq!(report["findings"][0]["frame"], 1);
    }
    #[test]
    fn seeded_velocity_seam_and_rigid_control() {
        let names = vec!["pelvis".into(), "chest".into(), "tail".into()];
        let f: Vec<_> = (0..=60)
            .map(|i| {
                let t = i as f64 / 60.;
                vec![[0.; 3], [0., 0., 1.], [0., t * (1. - t), -1.]]
            })
            .collect();
        for flex in [true, false] {
            let m = measure(&names, &f, 1., &["pelvis", "chest"], flex, true);
            let flags = m["findings"].as_array().unwrap();
            assert_eq!(
                flags.iter().any(|a| a["code"] == "motion.frozenTrunk"),
                flex
            );
            assert!(flags.iter().any(|a| a["code"] == "motion.velocitySeam"
                && a["bone"] == "tail"
                && a["frame"] == 60));
            assert!(flags.iter().all(|a| a["blocking"] == false));
        }
    }
}
