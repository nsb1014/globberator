//! Joint and contact measurements from poses reimported from the shipped GLB.
use anyhow::Result;
use gb_core::{math::*, Recipe};
use gb_render::scene::{GlbAsset, JointTransform};
use serde_json::{json, Value};
use std::collections::HashSet;

pub(crate) mod ground;
pub(crate) mod limits;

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
    looping: bool,
    length: f64,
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
        let seam_of_length = seam * d / length;
        if looping && seam > 4. * normal.max(1e-5) && seam_of_length > 0.04 {
            findings.push(json!({"code":"motion.velocitySeam","class":"physical","blocking":false,"bone":name,"frame":n,"phase":1.0,"time":d,"value":seam,"units":"m/s",
                "velocityGapLengthsPerCycle":seam_of_length,"normalizationLengthM":length,
                "reference":null,"interiorMean":normal,"view":"side"}));
        }
        peaks.push(json!({"bone":name,"excursionM":travel,"frame":at,"time":dt*at as f64,
            "peakAccelerationMps2":accel,"peakAccelerationLengthsPerCycle2":accel*d*d/length,"accelerationFrame":frame,
            "velocityGapMps":looping.then_some(seam),"velocityGapLengthsPerCycle":looping.then_some(seam_of_length),
            "closureM":looping.then(||len(sub(p(0),p(n))))}));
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
        torso = json!({"lateralRangeM":sway,"verticalRangeM":bob,"spanChangeM":flex,
            "lateralRangeOfLength":sway/length,"verticalRangeOfLength":bob/length,"spanChangeOfLength":flex/length,
            "from":names[a],"to":names[b]});
    }
    json!({"samples":n+1,"intervalSeconds":dt,"torso":torso,"joints":peaks,"findings":findings})
}

fn axis_angle(a: [V3; 3], b: [V3; 3]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(&a, b)| dot(norm(a), norm(b)).clamp(-1.0, 1.0).acos().to_degrees())
        .fold(0.0, f64::max)
}

fn angular_velocity(a: [V3; 3], b: [V3; 3], dt: f64) -> V3 {
    // Delta rotation in the same coordinate frame at both ends of the interval.
    let a = a.map(norm);
    let b = b.map(norm);
    let matrix = std::array::from_fn(|row| {
        std::array::from_fn(|col| (0..3).map(|k| b[k][row] * a[k][col]).sum())
    });
    let [x, y, z, w] = quat_normalize(gb_motion::pose::quat_from_mat(matrix));
    let axis = if w < 0. { [-x, -y, -z] } else { [x, y, z] };
    let sin_half = len(axis);
    if sin_half < 1e-9 {
        return scale(axis, 2. / dt);
    }
    scale(axis, 2. * sin_half.atan2(w.abs()) / (dt * sin_half))
}

fn motion_axes(
    frames: &[Vec<JointTransform>],
    names: &[String],
    spine: &[&str],
    duration: f64,
    looping: bool,
    flexible: bool,
    report: &mut Value,
) {
    let last = frames.len() - 1;
    let dt = duration / last as f64;
    let root = names.iter().position(|s| s == "root");
    let relative_basis = |f: usize, i: usize, base: Option<usize>| {
        let axes = frames[f][i].basis;
        base.map_or(axes, |b| {
            let carrier = frames[f][b].basis.map(norm);
            axes.map(|axis| carrier.map(|v| dot(v, axis)))
        })
    };
    let mut seam_findings = Vec::new();
    for (i, v) in report["joints"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        let first = relative_basis(0, i, root);
        let (frame, excursion) = (0..=last)
            .map(|f| (f, axis_angle(first, relative_basis(f, i, root))))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap();
        v["orientationExcursionDegrees"] = json!(excursion);
        v["orientationFrame"] = json!(frame);
        v["orientationClosureDegrees"] =
            json!(looping.then(|| axis_angle(first, relative_basis(last, i, root))));
        if looping {
            let velocities: Vec<_> = (0..last)
                .map(|f| {
                    angular_velocity(
                        relative_basis(f, i, root),
                        relative_basis(f + 1, i, root),
                        dt,
                    )
                })
                .collect();
            let seam = len(sub(velocities[0], velocities[last - 1])).to_degrees();
            let interior = velocities
                .windows(2)
                .map(|v| len(sub(v[0], v[1])).to_degrees())
                .sum::<f64>()
                / (last - 1) as f64;
            let screen = (4. * interior).max(12. / duration);
            v["angularVelocityGapDegps"] = json!(seam);
            v["angularVelocityScreenDegps"] = json!(screen);
            if seam > screen {
                seam_findings.push(json!({"code":"motion.angularVelocitySeam",
                    "class":"physical","blocking":false,"bone":names[i],
                    "frame":last,"phase":1.0,"time":duration,"value":seam,"units":"deg/s",
                    "screenDegps":screen,"interiorMeanDegps":interior,"reference":null,
                    "view":"three_quarter"}));
            }
        }
    }
    report["findings"]
        .as_array_mut()
        .unwrap()
        .extend(seam_findings);
    let pelvis = names.iter().position(|s| s == "pelvis").or_else(|| {
        spine
            .first()
            .and_then(|s| names.iter().position(|n| n == s))
    });
    let Some(pelvis) = pelvis else { return };
    let Some(chest) = names
        .iter()
        .position(|s| s == "chest")
        .or_else(|| spine.last().and_then(|s| names.iter().position(|n| n == s)))
        .filter(|&chest| chest != pelvis)
    else {
        return;
    };
    let span_at = |f: usize, bone: usize| {
        let a = &frames[f][pelvis];
        let span = sub(frames[f][bone].position, a.position);
        a.basis.map(|v| dot(norm(v), span))
    };
    let trunk: Vec<_> = names
        .iter()
        .enumerate()
        .filter(|(i, name)| {
            *i == chest
                || spine
                    .iter()
                    .take_while(|&&s| s != names[chest])
                    .any(|&s| s == *name)
        })
        .map(|(i, _)| i)
        .collect();
    let length = len(span_at(0, chest)).max(1e-6);
    let (pos_frame, flex) = (0..=last)
        .map(|f| {
            (
                f,
                trunk
                    .iter()
                    .map(|&i| len(sub(span_at(f, i), span_at(0, i))))
                    .fold(0., f64::max),
            )
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    let (rot_frame, twist) = (0..=last)
        .map(|f| {
            (
                f,
                trunk
                    .iter()
                    .map(|&i| {
                        axis_angle(
                            relative_basis(0, i, Some(pelvis)),
                            relative_basis(f, i, Some(pelvis)),
                        )
                    })
                    .fold(0., f64::max),
            )
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    report["torso"]["pelvisLocalSpine"] = json!({"from":names[pelvis],"to":names[chest],"spanM":length,
        "excursionM":flex,"excursionOfSpan":flex/length,"frame":pos_frame,"time":pos_frame as f64 * duration / last as f64,
        "maxAngularExcursionDegrees":twist,"angularFrame":rot_frame});
    if flexible && flex < 1e-5 * length && twist < 0.001 {
        report["findings"].as_array_mut().unwrap().push(json!({"code":"motion.frozenTrunk","class":"plausibility","blocking":false,
            "bone":names[pelvis],"into":names[chest],"frames":[0,last],"timeRange":[0.0,duration],"value":flex,"units":"m",
            "angularExcursionDegrees":twist,"reference":null,"view":"three_quarter"}));
    }
}

struct Chain {
    key: String,
    indices: Vec<usize>,
    length: f64,
    leg: bool,
    tail: bool,
}

fn chains(recipe: &Recipe, names: &[String], rest: &[V3]) -> Vec<Chain> {
    let mut chains = Vec::new();
    for l in recipe.limbs() {
        let Some(uid) = l["uid"].as_str() else {
            continue;
        };
        let count = gb_core::json::arr(l, "segments").len();
        let mut local_names: Vec<_> = (0..count)
            .map(|k| {
                l["joints"][k]
                    .as_str()
                    .map(String::from)
                    .unwrap_or_else(|| k.to_string())
            })
            .collect();
        local_names.push(l["terminal"].as_str().unwrap_or("end").to_owned());
        let role = l["role"].as_str().unwrap_or_default();
        for side in ["", "_L", "_R"] {
            let Some(indices) = local_names
                .iter()
                .map(|b| names.iter().position(|s| s == &format!("{uid}_{b}{side}")))
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            let length = indices
                .windows(2)
                .map(|p| len(sub(rest[p[1]], rest[p[0]])))
                .sum();
            if length > 1e-8 {
                chains.push(Chain {
                    key: format!("{uid}{side}"),
                    indices,
                    length,
                    leg: role.to_ascii_lowercase().contains("leg"),
                    tail: role == "tail",
                });
            }
        }
    }
    chains
}
/// Compare chain-end movement to its own length and carrier travel.
fn chain_motion(
    resolved: &[Chain],
    names: &[String],
    frames: &[Vec<V3>],
    dt: f64,
    report: &mut Value,
) {
    let mut chains = vec![];
    for Chain {
        key,
        indices,
        length,
        tail,
        ..
    } in resolved
    {
        let length = *length;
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
                json!({"bone":names[w[1]],"maxBendDegrees":max,"frame":at,"time":at as f64*dt})
            })
            .collect();
        chains.push(
                json!({"chain":key,"lengthM":length,"peakFrame":k,
            "distalTravelM":dist,"travelOfLength":dist/length,"carrierTravelM":carrier,"carrierTravelOfLength":carrier/length,
            "amplification":(carrier>1e-6).then(||dist/carrier),"bends":angles}),
            );
        if *tail && dist > length && dist > 4. * carrier {
            report["findings"].as_array_mut().unwrap().push(json!({"code":"motion.tailExcursion",
                "class":"plausibility","blocking":false,"chain":key,"bone":names[tip],"frame":k,"time":k as f64*dt,
                "phase":k as f64/(frames.len()-1) as f64,
                "value":dist/length,"units":"chain lengths","view":"side","reference":null}));
        }
    }
    report["chains"] = json!(chains);
}

pub(crate) fn rest_mass_center(
    glb: &GlbAsset,
    recipe: &Recipe,
) -> Result<Option<(V3, &'static str)>> {
    if let Some(p) = gb_core::json::v3k(recipe.get("motion"), "massCenter") {
        let units = &glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"];
        return Ok(units
            .as_f64()
            .map(|s| (scale(p, s), "authored centre carried by a trunk joint")));
    }
    if glb.mesh_nodes().is_empty() {
        return Ok(None);
    }
    let scene = glb.scene(0, None, 0.0, false)?;
    let mut volume6 = 0.0;
    let mut moment6 = [0.0; 3];
    for mesh in &scene.meshes {
        let vertex = |i: u32| [0, 1, 2].map(|k| mesh.positions[i as usize * 3 + k] as f64);
        for face in mesh.indices.chunks_exact(3) {
            let [a, b, c] = [face[0], face[1], face[2]].map(vertex);
            let v = dot(a, cross(b, c));
            volume6 += v;
            moment6 = add(moment6, scale(add(add(a, b), c), v));
        }
    }
    Ok((volume6.abs() > 1e-12).then(|| {
        (
            scale(moment6, 0.25 / volume6),
            "uniform-density LOD0 rest centroid carried by a trunk joint",
        )
    }))
}

pub fn report(glb: &GlbAsset, recipe: &Recipe) -> Result<Value> {
    let joint_limits=limits::measure(glb,Some(recipe),None);
    report_with_limits(glb,recipe,&joint_limits)
}
pub(crate) fn report_with_limits(glb:&GlbAsset,recipe:&Recipe,joint_limits:&Value)->Result<Value>{
    report_selected(glb,recipe,joint_limits,true,true)
}
pub(crate) fn report_selected(glb:&GlbAsset,recipe:&Recipe,joint_limits:&Value, motion:bool, on_ground:bool)->Result<Value>{
    let mut clips = serde_json::Map::new();
    let mut spine: Vec<_> = gb_core::json::arr(recipe.get("rig"), "spine")
        .iter()
        .filter_map(|s| s["name"].as_str())
        .collect();
    if spine.is_empty() && !recipe.get("spine").is_null() {
        spine = vec!["pelvis", "chest", "head"];
    }
    let meshes: HashSet<_> = glb.mesh_nodes().iter().map(|(i, _)| *i).collect();
    let sample = |clip, time| {
        glb.joint_transforms(clip, time).map(|joints| {
            joints
                .into_iter()
                .enumerate()
                .filter_map(|(i, j)| (!meshes.contains(&i)).then_some(j))
                .collect::<Vec<_>>()
        })
    };
    let rest = sample(None, 0.)?;
    let names: Vec<_> = rest.iter().map(|j| j.name.clone()).collect();
    let root = names.iter().position(|k| k == "root");
    let resolved = chains(
        recipe,
        &names,
        &rest.iter().map(|j| j.position).collect::<Vec<_>>(),
    );
    let mut feet: Vec<_> = resolved
        .iter()
        .filter(|c| c.leg)
        .filter_map(|c| {
            let idx = |name: &str| names.iter().position(|n| n == name);
            Some(ground::Foot {
                key: c.key.clone(),
                sole: idx(&format!("socket_{}", c.key))?,
                rolling: idx(&format!("contact_{}_heel", c.key))
                    .zip(idx(&format!("contact_{}_toe", c.key)))
                    .map(|(a, b)| [a, b]),
                length: c.length,
            })
        })
        .collect();
    let normalizing_leg =
        (!feet.is_empty()).then(|| feet.iter().map(|f| f.length).sum::<f64>() / feet.len() as f64);
    let (length, length_source) = if let Some(leg) = normalizing_leg {
        (leg, "mean fitted leg length")
    } else {
        let span = rest
            .iter()
            .map(|a| len(sub(a.position, root.map_or([0.; 3], |i| rest[i].position))))
            .fold(0., f64::max);
        (span.max(1e-6), "rest root to farthest joint")
    };
    // The advisory recipe-based report must not quietly fall back to the
    // sole of a declared rolling support whose marker has gone missing.
    // Preserve the prior normalization of unrelated joint/foot measures.
    let supports = crate::support_markers::resolve(glb, &names, &[])?;
    let missing: Vec<_> = supports.feet.iter().filter(|f| !f.measured()).collect();
    feet.retain(|f| !missing.iter().any(|m| m.key == f.key));
    let animations = gb_core::json::arr(&glb.glb.json, "animations");
    // Historical exports may carry the old schedule. For authored motion
    // require actual exported events for each known support, not a clip name.
    let has_measured_support_timing = |anim: &Value| {
        let meta = &anim["extras"]["globberator"];
        meta["supportSchedule"].is_object() || (missing.is_empty() && !feet.is_empty() && feet.iter().all(|foot| {
            gb_core::json::arr(meta, "events").iter().any(|e| e["foot"] == foot.key
                && matches!(e["type"].as_str(), Some("footup" | "footdown"))
                && e["phase"].as_f64().is_some_and(|p| (0.0..=1.0).contains(&p)))
        }))
    };
    let mass_center = if on_ground && missing.is_empty() && !feet.is_empty() && animations.iter().any(has_measured_support_timing) {
        let carrier = names
            .iter()
            .position(|n| n == "pelvis")
            .or_else(|| {
                spine
                    .first()
                    .and_then(|s| names.iter().position(|n| n == s))
            })
            .or(root);
        rest_mass_center(glb, recipe)?
            .zip(carrier)
            .map(|((p, source), j)| (j, sub(p, rest[j].position), source))
    } else {
        None
    };
    for anim in animations {
        let Some(name) = anim["name"].as_str() else {
            continue;
        };
        let Some(d) = glb.animation_duration(name).filter(|&d| d > 0.) else {
            continue;
        };
        // Even steps, as these measures are of speed, and small enough that every
        // key of an evenly keyed clip is on one. A jerk may last a single key.
        let keys = crate::motion_audit::key_times(glb, name)?;
        let spans = keys.len().saturating_sub(1).max(1);
        let n = ((d * 60. / spans as f64).ceil().max(1.) as usize * spans).clamp(8, 3600);
        let missed = keys.iter().filter(|t| { let x = **t / d * n as f64; (x - x.round()).abs() > 1e-3 }).count();
        let transforms = (0..=n)
            .map(|i| sample(Some(name), d * i as f64 / n as f64))
            .collect::<Result<Vec<_>>>()?;
        let frames: Vec<_> = transforms
            .iter()
            .map(|joints| {
                let base = root.map_or([0.; 3], |k| joints[k].position);
                joints.iter().map(|x| sub(x.position, base)).collect()
            })
            .collect();
        let flexible =
            has_measured_support_timing(anim) && recipe.get("motion")["trunkFlexibility"].as_str() == Some("flexible");
        let meta = &anim["extras"]["globberator"];
        let looping = meta["loop"] != false;
        let mut report = if motion { measure(&names, &frames, d, &spine, looping, length) } else { json!({"findings":[]}) };
        if motion {
        motion_axes(
            &transforms,
            &names,
            &spine,
            d,
            looping,
            flexible,
            &mut report,
        );
        let limits = gb_core::json::arr(&joint_limits["clips"][name],"rows");
        report["findings"]
            .as_array_mut()
            .unwrap()
            .extend(limits.iter().filter(|l| l["blocking"] == true).cloned());
        report["jointLimits"] = json!(limits);
        report["jointLimitStatus"] = joint_limits["clips"][name]["status"].clone();
        chain_motion(&resolved, &names, &frames, d / n as f64, &mut report);
        }
        if on_ground {
        let mut ground = ground::report(
            meta,
            &rest,
            &transforms,
            d,
            &feet,
            mass_center,
            has_measured_support_timing(anim),
        );
        if supports.missing_grounded_feet(meta, d) {
            ground["status"] = json!("unmeasured");
            ground["reason"] = json!("no identified support markers; foot slide and sink unmeasured");
        }
        if meta["grounded"] != false && !missing.is_empty() {
            ground["unmeasuredSupports"] = json!(supports.unmeasured());
            ground["support"] = Value::Null;
            ground["supportNote"] = json!("support polygon unmeasured: required support markers are missing");
            if ground["status"] == "measured" {
                ground["status"] = json!("partial");
            }
            if feet.is_empty() && (0..=n).any(|i| gb_core::json::on_ground(meta, d * i as f64 / n as f64)) {
                ground["status"] = json!("unmeasured");
                ground["reason"] = json!("required support markers are missing");
            }
            if !ground["feet"].is_array() { ground["feet"] = json!([]); }
            let rows = ground["feet"].as_array_mut().unwrap();
            rows.extend(missing.iter().map(|f| json!({"foot":f.key,"measured":false,
                "markers":f.points(),"missingMarkers":f.missing_markers,
                "peakHorizontalSlip":null,"peakGroundPenetration":null,"minSwingClearance":null,"peakSwingClearance":null,
                "note":"required support markers are missing; support motion unmeasured"})));
        }
        if let Some(findings) = ground.get_mut("findings").and_then(Value::as_array_mut) {
            report["findings"].as_array_mut().unwrap().append(findings);
            ground.as_object_mut().unwrap().remove("findings");
        }
        report["ground"] = ground;
        } else { report["ground"] = json!({"status":"not run","reason":"run ground"}); }
        report["sampling"] = json!({"samples": n + 1, "keys": keys.len(), "keysBetweenSamples": missed});
        for finding in report["findings"].as_array_mut().unwrap() {
            finding["clip"] = json!(name);
            finding["severity"] = if finding["blocking"] == true {
                json!("error")
            } else {
                json!("warning")
            };
        }
        clips.insert(name.into(), report);
    }
    Ok(json!({"schema":1,"space":"root-relative","reference":null,"jointLimitContract":joint_limits,
        "normalizationLengthM":length,"normalizationSource":length_source,"clips":clips}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn angular_velocity_preserves_the_short_arc_and_direction() {
        let rest = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
        for radians in [0.001, -0.5, 3.13] {
            let rotation = quat_axis_angle([0., 1., 0.], radians);
            let moved = rest.map(|axis| quat_rotate(rotation, axis));
            let velocity = angular_velocity(rest, moved, 0.5);
            assert!(len(sub(velocity, [0., 2. * radians, 0.])) < 1e-9);
        }
    }

    #[test]
    fn excessive_tail_swing_identifies_the_terminal() {
        let r = Recipe(json!({"limbs":[{"uid":"whip","role":"tail","segments":[[0,0,-1]]}]}));
        let mut report = json!({"findings":[]});
        let names = &["whip_0".into(), "whip_end".into()];
        let start = vec![[0.; 3], [0., 0., -1.]];
        chain_motion(
            &chains(&r, names, &start),
            names,
            &[start, vec![[0.; 3], [0., 0., 1.]]],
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
            let mut m = measure(&names, &f, 1., &["pelvis", "chest"], true, 1.0);
            let poses: Vec<_> = f
                .iter()
                .map(|p| {
                    names
                        .iter()
                        .zip(p)
                        .map(|(name, &position)| JointTransform {
                            name: name.clone(),
                            position,
                            basis: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                        })
                        .collect()
                })
                .collect();
            motion_axes(
                &poses,
                &names,
                &["pelvis", "chest"],
                1.0,
                true,
                flex,
                &mut m,
            );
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
