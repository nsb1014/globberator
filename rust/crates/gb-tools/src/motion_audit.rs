//! Motion audit of a serialized GLB: measured timing and stride, and findings
//! with the affected chain and time interval for slipping supports, root
//! displacement applied twice, joints bending against their axis, crossings
//! between keys and (from the recipe) ambiguous track writes.
//!
//! Everything is sampled from the exported file the way an engine plays it:
//! each channel's own keys, the midpoints between them, and every contact
//! event. Distances are metres in the file and recipe units after dividing by
//! the file's metersPerUnit.
use crate::behavior::ground::GroundFrame;
use anyhow::{Context, Result};
use gb_core::{json as j, math::*, Recipe};
use gb_render::scene::GlbAsset;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

/// Finding thresholds, as fractions of the rest height unless stated.
pub struct Tolerance {
    pub slip: f64,
    pub crossing: f64,
    /// Degrees past a joint limit before the joint is reported.
    pub limit_deg: f64,
}
impl Default for Tolerance {
    fn default() -> Self {
        Self { slip: 0.02, crossing: 0.01, limit_deg: 8. }
    }
}

/// Key times of an animation: the union of every sampler's input.
pub fn key_times(glb: &GlbAsset, name: &str) -> Result<Vec<f64>> {
    let a = glb.glb.json["animations"]
        .as_array()
        .and_then(|x| x.iter().find(|a| a["name"] == name))
        .with_context(|| format!("no animation {name:?}"))?;
    let mut times: Vec<f64> = vec![];
    for s in a["samplers"].as_array().into_iter().flatten() {
        let (t, _) = glb.glb.read(s["input"].as_u64().context("sampler input")? as usize)?;
        times.extend(t);
    }
    times.sort_by(f64::total_cmp);
    times.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    Ok(times)
}

fn meta<'a>(glb: &'a GlbAsset, name: &str) -> &'a Value {
    glb.glb.json["animations"]
        .as_array()
        .and_then(|x| x.iter().find(|a| a["name"] == name))
        .map_or(&Value::Null, |a| &a["extras"]["globberator"])
}

pub fn meters_per_unit(glb: &GlbAsset) -> f64 {
    glb.glb.json["scenes"][0]["extras"]["globberator"]["metersPerUnit"].as_f64().filter(|m| *m > 0.).unwrap_or(1.)
}

/// Joint names, JOINTS_0 and WEIGHTS_0 of one LOD, in the order `scene` emits vertices.
/// Joint names, then per-vertex joint indices and weights.
pub type Skin = (Vec<String>, Vec<[usize; 4]>, Vec<[f64; 4]>);

pub fn lod_skin(glb: &GlbAsset, lod: usize) -> Result<Skin> {
    let j = &glb.glb.json;
    let (node, _) = *glb.mesh_nodes().get(lod).with_context(|| format!("no LOD {lod}"))?;
    let nd = &j["nodes"][node];
    let names: Vec<String> = match nd["skin"].as_u64() {
        Some(s) => j["skins"][s as usize]["joints"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|n| j["nodes"][n.as_u64().unwrap() as usize]["name"].as_str().unwrap_or("").to_owned())
            .collect(),
        None => vec![],
    };
    let mesh = &j["meshes"][nd["mesh"].as_u64().context("mesh")? as usize];
    let (mut joints, mut weights) = (vec![], vec![]);
    for prim in mesh["primitives"].as_array().into_iter().flatten() {
        let n = glb.glb.read(prim["attributes"]["POSITION"].as_u64().context("POSITION")? as usize)?.0.len() / 3;
        match (prim["attributes"]["JOINTS_0"].as_u64(), prim["attributes"]["WEIGHTS_0"].as_u64()) {
            (Some(a), Some(b)) => {
                let (js, ws) = (glb.glb.read(a as usize)?.0, glb.glb.read(b as usize)?.0);
                for v in 0..n {
                    joints.push(std::array::from_fn(|k| js[4 * v + k] as usize));
                    weights.push(std::array::from_fn(|k| ws[4 * v + k]));
                }
            }
            _ => {
                joints.extend(std::iter::repeat_n([0; 4], n));
                weights.extend(std::iter::repeat_n([1., 0., 0., 0.], n));
            }
        }
    }
    Ok((names, joints, weights))
}

/// (limb key, bone above, joint bone, bone below, rest bend axis, limits)
type Hinge = (String, String, String, String, V3, (f64, f64), bool);

struct Chains {
    /// bone name -> chain (limb key, spine, or the bone itself)
    of: HashMap<String, String>,
    hinges: Vec<Hinge>,
}

fn chains(recipe: Option<&Recipe>) -> Result<Chains> {
    let mut out = Chains { of: HashMap::new(), hinges: vec![] };
    let Some(recipe) = recipe else { return Ok(out) };
    let asset = gb_rig::assemble(recipe, &Default::default())?;
    if asset.layout.spine.is_none() {
        return Ok(out);
    }
    let rig = gb_motion::anim::AnimRig::from_asset(&asset, recipe)?;
    for &b in &rig.spine {
        out.of.insert(rig.names[b].clone(), "spine".into());
    }
    for l in &rig.limbs {
        for &b in &l.bones {
            out.of.insert(rig.names[b].clone(), l.key.clone());
        }
        let refs = gb_motion::anim::Animator::bend_references(&l.joints, l);
        for k in 1..l.joints.len().saturating_sub(1) {
            let (Some(Some(axis)), Some(Some(lim))) = (refs.get(k - 1), l.joint_limits.get(k - 1)) else { continue };
            if l.joint_any.get(k - 1).copied().unwrap_or(false) || k + 1 >= l.bones.len() {
                continue;
            }
            out.hinges.push((l.key.clone(), rig.names[l.bones[k - 1]].clone(), rig.names[l.bones[k]].clone(),
                rig.names[l.bones[k + 1]].clone(), *axis, *lim, l.hinges.get(k - 1).is_some_and(Option::is_some)));
        }
    }
    Ok(out)
}

/// Stance windows of one foot as [down, up] fractions of the cycle (unwrapped).
fn stance_windows(events: &[Value], foot: &str, looping: bool) -> Vec<(f64, f64)> {
    let mut marks: Vec<(f64, bool)> = events
        .iter()
        .filter(|e| e["foot"] == foot && (e["type"] == "footdown" || e["type"] == "footup"))
        .filter_map(|e| Some((e["phase"].as_f64().filter(|p| (0. ..=1.).contains(p))?, e["type"] == "footdown")))
        .collect();
    marks.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = vec![];
    for (i, &(ph, down)) in marks.iter().enumerate() {
        if !down {
            continue;
        }
        let next = if looping {
            (1..=marks.len()).map(|k| marks[(i + k) % marks.len()]).find(|m| !m.1).map(|m| if m.0 <= ph { m.0 + 1. } else { m.0 })
        } else {
            marks[i + 1..].iter().find(|m| !m.1).map(|m| m.0)
        };
        out.push((ph, next.unwrap_or(if looping { ph + 1. } else { 1. })));
    }
    if !looping {
        if let Some(first) = marks.first().filter(|m| !m.1) {
            out.push((0., first.0));
        }
    }
    out
}

fn interval(a: f64, b: f64) -> Value {
    json!([round_dp(a, 4), round_dp(b, 4)])
}

/// Audit the clips of a GLB. `recipe` adds chain names, joint axes and limits,
/// and the recipe-level conflict check.
pub fn audit(glb: &GlbAsset, recipe: Option<&Recipe>, clips: Option<Vec<String>>, tol: &Tolerance) -> Result<Value> {
    let mpu = meters_per_unit(glb);
    let rest = glb.scene(0, None, 0., false)?;
    let (lo, hi) = rest.bounds();
    let height = (hi[1] - lo[1]).max(1e-6);
    let chains = chains(recipe)?;
    let chain_of = |bone: &str| chains.of.get(bone).cloned().unwrap_or_else(|| bone.to_owned());
    let names = clips.unwrap_or_else(|| glb.animation_names());
    let joint_names: Vec<String> = glb.joint_positions(None, 0.)?.into_iter().map(|(n, _)| n).collect();
    let (skin_names, skin_joints, skin_weights) = lod_skin(glb, 0)?;
    let rest_joints: HashMap<String, V3> = glb.joint_positions(None, 0.)?.into_iter().collect();
    let mut out = vec![];
    let mut findings = vec![];
    for name in &names {
        let m = meta(glb, name);
        let d = glb.animation_duration(name).with_context(|| format!("no animation {name:?}"))?;
        let looping = m["loop"].as_bool() != Some(false);
        let root_motion = m["rootMotion"] == true;
        let events: Vec<Value> = j::arr(m, "events").to_vec();
        let frame = GroundFrame::new(m);
        let heading = frame.forward();
        let keys = key_times(glb, name)?;
        let mut times: Vec<f64> = keys.clone();
        for w in keys.windows(2) {
            times.push(0.5 * (w[0] + w[1]));
        }
        times.extend(events.iter().filter_map(|e| e["time"].as_f64()));
        times.sort_by(f64::total_cmp);
        times.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
        let poses: Vec<HashMap<String, V3>> = times
            .iter()
            .map(|&t| glb.joint_positions(Some(name), t).map(|v| v.into_iter().collect()))
            .collect::<Result<_>>()?;
        let root = |i: usize| poses[i].get("root").copied().unwrap_or([0.; 3]);
        let root_travel = sub(root(times.len() - 1), root(0));
        let root_distance = (root_travel[0].powi(2) + root_travel[2].powi(2)).sqrt();
        // Supports: contact markers when both heel and toe exist, else the socket.
        let mut clip_findings = vec![];
        let mut supports = BTreeMap::new();
        let grounded = m["grounded"].as_bool() != Some(false);
        let mut planted_speed = vec![];
        let resolved = crate::support_markers::resolve(glb, &joint_names, &events)?;
        for support in &resolved.feet {
            let foot = &support.key;
            let points = support.points();
            let windows = stance_windows(&events, foot, looping);
            let declared: f64 = windows.iter().map(|w| w.1 - w.0).sum();
            if !support.measured() {
                supports.insert(foot.clone(), json!({"measured":false,"missingMarkers":support.missing_markers,
                    "markers":points,"sole":support.sole,"stanceWindows":windows.iter().map(|w| interval(w.0,w.1)).collect::<Vec<_>>(),
                    "declaredDuty":round_dp(declared,4),"measuredDuty":null,"maxDrift":null,"markerDrift":null,
                    "note":"required support markers are missing; support motion unmeasured"}));
                continue;
            }
            // Measured duty: samples whose lowest marker is on the ground.
            let low = times.iter().enumerate().filter(|(i, _)| points.iter().filter_map(|p| poses[*i].get(p)).map(|p| p[1]).fold(f64::INFINITY, f64::min) <= tol.crossing * height).count();
            let mut worst: Option<(f64, f64, f64, f64, f64)> = None; // drift, t0, t1, ratio, cos
            let mut marker_drift: BTreeMap<String, f64> = BTreeMap::new();
            for &(a, b) in &windows {
                // Interior of the window: contact events can land a key early or late.
                let (a2, b2) = (a + 0.03 * (b - a), b - 0.03 * (b - a));
                let idx: Vec<usize> = times.iter().enumerate().filter(|(_, &t)| {
                    let ph = t / d.max(1e-9);
                    j::on_ground(m, t) && ((ph >= a2 && ph <= b2) || (looping && ph + 1. >= a2 && ph + 1. <= b2))
                }).map(|(i, _)| i).collect();
                if idx.len() < 2 {
                    continue;
                }
                // Order by unwrapped phase so a window across the loop seam is continuous.
                let mut ordered: Vec<(f64, usize)> = idx.iter().map(|&i| { let ph = times[i] / d; (if ph < a2 { ph + 1. } else { ph }, i) }).collect();
                ordered.sort_by(|x, y| x.0.total_cmp(&y.0));
                // Travel space, continued across the seam for in-place loops.
                let ground = |i: usize, p: &str, unwrapped: f64| {
                    let g = frame.point(poses[i][p], times[i], d);
                    if unwrapped - times[i] / d.max(1e-9) < 0.5 {
                        g
                    } else if root_motion {
                        add(g, root_travel)
                    } else {
                        add(g, frame.advance(d))
                    }
                };
                let (first, last) = (ordered[0], *ordered.last().unwrap());
                let mut drift = 0f64;
                for p in &points {
                    let anchor = ground(first.1, p, first.0);
                    let mut d = 0f64;
                    for &(u, i) in &ordered {
                        let g = ground(i, p, u);
                        d = d.max(((g[0] - anchor[0]).powi(2) + (g[2] - anchor[2]).powi(2)).sqrt());
                    }
                    let e = marker_drift.entry(p.clone()).or_insert(0f64);
                    *e = e.max(d);
                    drift = drift.max(d);
                }
                // World motion of the support against the root's over the same window.
                let p0 = poses[first.1][&points[0]];
                let mut p1 = poses[last.1][&points[0]];
                if last.0 - times[last.1] / d.max(1e-9) >= 0.5 && root_motion { p1 = add(p1, root_travel); }
                let span = (last.0 - first.0) * d;
                let world = (p1[0] - p0[0]).hypot(p1[2] - p0[2]);
                let rootw = sub(root(last.1), root(first.1));
                let rootw = if last.0 - times[last.1] / d.max(1e-9) >= 0.5 { add(rootw, root_travel) } else { rootw };
                let rootd = rootw[0].hypot(rootw[2]);
                if span > 0. && !root_motion {
                    // In place, a planted support moves backward at the travel speed.
                    planted_speed.push(-((p1[0] - p0[0]) * heading[0] + (p1[2] - p0[2]) * heading[2]) / span);
                }
                let ratio = if rootd > 1e-9 { world / rootd } else { 0. };
                // Direction: does the support move the way the root does?
                let cos = if rootd > 1e-9 && world > 1e-9 { ((p1[0] - p0[0]) * rootw[0] + (p1[2] - p0[2]) * rootw[2]) / (world * rootd) } else { 0. };
                if worst.is_none_or(|w| drift > w.0) {
                    worst = Some((drift, first.0 * d, last.0 * d, ratio, cos));
                }
            }
            let mut entry = json!({"stanceWindows":windows.iter().map(|w| interval(w.0, w.1)).collect::<Vec<_>>(),
                "declaredDuty":round_dp(declared, 4),"measuredDuty":round_dp(low as f64 / times.len() as f64, 4),
                "markers":points});
            if points.len() > 1 {
                entry["markerDrift"] = json!(marker_drift.iter().map(|(k, v)| (k.clone(), json!(round_dp(*v, 5)))).collect::<serde_json::Map<_, _>>());
            }
            if let Some((drift, t0, t1, ratio, cos)) = worst {
                entry["maxDrift"] = json!(round_dp(drift, 5));
                if grounded && drift > tol.slip * height {
                    let (t0, t1) = (t0.rem_euclid(d), t1.rem_euclid(d));
                    if root_motion && root_distance > tol.slip * height && (0.6..1.4).contains(&ratio) && cos > 0.9 {
                        // A candidate only: a doubled root needs several supports agreeing.
                        clip_findings.push(json!({"kind":"doubledRoot","clip":name,"chain":"root","supports":[foot],
                            "interval":interval(t0, t1),"units":"s","drift":round_dp(drift, 5),"driftUnits":"m","tolerance":round_dp(tol.slip * height, 5),
                            "ratioToRootTravel":round_dp(ratio, 3),"directionCos":round_dp(cos, 3)}));
                    } else {
                        let mut f = json!({"kind":"slip","clip":name,"chain":foot,"interval":interval(t0, t1),"units":"s",
                            "drift":round_dp(drift, 5),"driftUnits":"m","tolerance":round_dp(tol.slip * height, 5),
                            "space":if root_motion {"world"} else {"travel"}});
                        if root_motion {
                            f["againstRoot"] = json!({"ratio":round_dp(ratio, 3),"directionCos":round_dp(cos, 3)});
                        }
                        clip_findings.push(f);
                    }
                }
            }
            supports.insert(foot.clone(), entry);
        }
        // A doubled root is claimed only when two or more supports each travel
        // with the root, in its direction and at about its speed. With one
        // support it stays a slip, and the root comparison is a hypothesis.
        let doubled: Vec<Value> = clip_findings.iter().filter(|f| f["kind"] == "doubledRoot").cloned().collect();
        clip_findings.retain(|f| f["kind"] != "doubledRoot");
        if doubled.len() >= 2 {
            let mut f = doubled[0].clone();
            f["supports"] = json!(doubled.iter().map(|x| x["supports"][0].clone()).collect::<Vec<_>>());
            let a = doubled.iter().map(|x| x["interval"][0].as_f64().unwrap()).fold(f64::INFINITY, f64::min);
            let b = doubled.iter().map(|x| x["interval"][1].as_f64().unwrap()).fold(0., f64::max);
            f["interval"] = interval(a, b);
            let r: Vec<f64> = doubled.iter().filter_map(|x| x["ratioToRootTravel"].as_f64()).collect();
            let c: Vec<f64> = doubled.iter().filter_map(|x| x["directionCos"].as_f64()).collect();
            f["ratioToRootTravel"] = json!([r.iter().cloned().fold(f64::INFINITY, f64::min), r.iter().cloned().fold(0., f64::max)]);
            f["directionCos"] = json!(c.iter().cloned().fold(f64::INFINITY, f64::min));
            // Pelvis control: over the same window, how far the pelvis moves
            // relative to the root, against how far the root moves.
            let near = |t: f64| (0..times.len()).min_by(|&x, &y| (times[x] - t).abs().total_cmp(&(times[y] - t).abs())).unwrap();
            let (i0, i1) = (near(a), near(b));
            if let (true, Some(p0), Some(p1)) = (b > a, poses[i0].get("pelvis"), poses[i1].get("pelvis")) {
                let rw = sub(root(i1), root(i0));
                let rel = sub(sub(*p1, *p0), rw);
                let along = (rel[0] * rw[0] + rel[2] * rw[2]) / rw[0].hypot(rw[2]).max(1e-9);
                f["pelvis"] = json!({"window":interval(times[i0], times[i1]),"relativeToRoot":round_dp(rel[0].hypot(rel[2]), 5),
                    "alongRoot":round_dp(along, 5),"rootTravel":round_dp(rw[0].hypot(rw[2]), 5),"units":"m"});
            }
            f["detail"] = json!("Several planted supports travel with the root in its direction and at about its speed: root displacement is likely applied in the bones and again on the root.");
            clip_findings.push(f);
        } else {
            for x in doubled {
                let mut f = json!({"kind":"slip","clip":name,"chain":x["supports"][0],"interval":x["interval"],"units":"s",
                    "drift":x["drift"],"driftUnits":"m","tolerance":x["tolerance"],"space":"world"});
                f["hypothesis"] = json!({"cause":"root displacement applied twice","ratioToRootTravel":x["ratioToRootTravel"],"directionCos":x["directionCos"],
                    "why":"Only this support travels with the root, so the cause is not attributed to the root."});
                clip_findings.push(f);
            }
        }
        // Joints bending against their axis or past their limits.
        for (limb, above, joint, below, axis, (low, high), authored) in &chains.hinges {
            if !poses[0].contains_key(joint) {
                continue;
            }
            let bend = |p: &HashMap<String, V3>, basis: Option<[[f64; 3]; 3]>| {
                let inc = sub(p[joint], p[above]);
                let outv = sub(p[below], p[joint]);
                let ax = basis.map_or(*axis, |b| norm([b[0][0] * axis[0] + b[1][0] * axis[1] + b[2][0] * axis[2],
                    b[0][1] * axis[0] + b[1][1] * axis[1] + b[2][1] * axis[2], b[0][2] * axis[0] + b[1][2] * axis[1] + b[2][2] * axis[2]]));
                // An authored axis need not be square to the bones: measure around it.
                if *authored { return gb_motion::anim::bend_about(ax, inc, outv).to_degrees(); }
                dot(cross(inc, outv), ax).atan2(dot(inc, outv)).to_degrees()
            };
            let rest_bend = bend(&rest_joints, None);
            let mut reversed: Vec<(f64, f64)> = vec![];
            let mut beyond: Vec<(f64, f64)> = vec![];
            for (i, &t) in times.iter().enumerate() {
                let tr = glb.joint_transforms(Some(name), t)?;
                let basis = tr.iter().find(|x| x.name == *above).map(|x| x.basis);
                let b = bend(&poses[i], basis);
                // A hinge limited to one side bends the other way: its axis is reversed.
                let wrong = (*low >= 0. && b < -tol.limit_deg) || (*high <= 0. && b > tol.limit_deg);
                if wrong {
                    reversed.push((t, b));
                } else if b < low - tol.limit_deg || b > high + tol.limit_deg {
                    beyond.push((t, b));
                }
            }
            for (kind, hits) in [("reversedAxis", reversed), ("jointLimit", beyond)] {
                if hits.is_empty() {
                    continue;
                }
                let peak = hits.iter().map(|h| h.1).fold(0., |a: f64, b| if b.abs() > a.abs() { b } else { a });
                clip_findings.push(json!({"kind":kind,"clip":name,"chain":limb,"joint":joint,
                    "interval":interval(hits[0].0, hits.last().unwrap().0),"units":"s","samples":hits.len(),
                    "peakBendDeg":round_dp(peak, 2),"limitsDeg":[low, high],"restBendDeg":round_dp(rest_bend, 2)}));
            }
        }
        // Crossings between keys: the whole LOD0 surface below the ground at a
        // midpoint, clear at both keys around it.
        let lowest = |t: f64| -> Result<(f64, usize)> {
            let s = glb.scene(0, Some(name), t, false)?;
            let mut best = (f64::INFINITY, 0);
            let mut base = 0;
            for mesh in &s.meshes {
                for (v, y) in mesh.positions.chunks(3).map(|p| p[1] as f64).enumerate() {
                    if y < best.0 {
                        best = (y, base + v);
                    }
                }
                base += mesh.positions.len() / 3;
            }
            Ok(best)
        };
        if grounded {
            let key_low: Vec<(f64, usize)> = keys.iter().map(|&t| lowest(t)).collect::<Result<_>>()?;
            let bone_of = |vertex: usize| skin_joints.get(vertex).zip(skin_weights.get(vertex)).map(|(js, ws)| {
                let k = (0..4).max_by(|&a, &b| ws[a].total_cmp(&ws[b])).unwrap();
                skin_names.get(js[k]).cloned().unwrap_or_default()
            }).unwrap_or_default();
            // Penetration already present at keys: runs of keys below the ground.
            let below: Vec<bool> = key_low.iter().zip(&keys).map(|(k, &t)| j::on_ground(m, t) && k.0 < -tol.crossing * height).collect();
            let mut i = 0;
            while i < keys.len() {
                if !below[i] {
                    i += 1;
                    continue;
                }
                let a = i;
                while i < keys.len() && below[i] {
                    i += 1;
                }
                let deepest = (a..i).min_by(|&x, &y| key_low[x].0.total_cmp(&key_low[y].0)).unwrap();
                let bone = bone_of(key_low[deepest].1);
                clip_findings.push(json!({"kind":"keyPenetration","clip":name,"chain":chain_of(&bone),"bone":bone,
                    "interval":interval(keys[a], keys[i - 1]),"units":"s","keys":i - a,"depth":round_dp(-key_low[deepest].0, 5),"depthUnits":"m",
                    "worstKey":round_dp(keys[deepest], 4),"vertex":key_low[deepest].1,"lod":0}));
            }
            // Crossings between keys: below the ground at a midpoint while
            // both keys around it are clear.
            let mut crossings: Vec<Value> = vec![];
            for (k, w) in keys.windows(2).enumerate() {
                if below[k] || below[k + 1] || [w[0], 0.5 * (w[0] + w[1]), w[1]].iter().any(|&t| !j::on_ground(m, t)) {
                    continue;
                }
                let (mid, vertex) = lowest(0.5 * (w[0] + w[1]))?;
                let clear = key_low[k].0.min(key_low[k + 1].0);
                if mid < -tol.crossing * height {
                    let bone = bone_of(vertex);
                    crossings.push(json!({"kind":"betweenKeyCrossing","clip":name,"chain":chain_of(&bone),"bone":bone,
                        "interval":interval(w[0], w[1]),"units":"s","depth":round_dp(-mid, 5),"depthUnits":"m",
                        "clearAtKeys":round_dp(clear, 5),"vertex":vertex,"lod":0}));
                }
            }
            clip_findings.extend(crossings);
        }
        // Timing and stride.
        let declared_speed = j::f(m, "speed", 0.);
        let measured_speed = if root_motion {
            root_distance / d.max(1e-9)
        } else if !planted_speed.is_empty() {
            planted_speed.iter().sum::<f64>() / planted_speed.len() as f64
        } else {
            0.
        };
        // If the speed would rely on the incomplete contact patch and no
        // complete planted window was sampled, do not invent zero travel.
        let speed_unmeasured = grounded && times.iter().any(|&t| j::on_ground(m, t)) && !root_motion && planted_speed.is_empty() && resolved.feet.iter().any(|f| !f.measured());
        let entry = json!({"clip":name,"duration":d,"loop":looping,"rootMotion":root_motion,
            "keys":keys.len(),"samples":times.len(),"frequencyHz":if looping && d > 0. {1. / d} else {0.},
            "stride":{"measured":(!speed_unmeasured).then(||round_dp(measured_speed * d, 5)),"measuredRecipeUnits":(!speed_unmeasured).then(||round_dp(measured_speed * d / mpu, 5)),
                "declared":round_dp(declared_speed * d, 5),"source":if root_motion {"root translation"} else if speed_unmeasured {"unmeasured: missing support markers"} else {"planted contact speed"},"units":"m per cycle"},
            "speed":{"measured":(!speed_unmeasured).then(||round_dp(measured_speed, 5)),"declared":declared_speed,"units":"m/s"},
            "rootTravel":round_dp(root_distance, 5),"supports":supports,
            "supportClassification":{"source":resolved.source,"unresolvedEvents":resolved.unresolved_events,
                "unmeasuredSupports":resolved.unmeasured(),
                "note":if resolved.feet.is_empty() { Some("no identified support markers; support motion unmeasured") }
                    else if resolved.feet.iter().any(|f| !f.measured()) { Some("some support markers are missing; those supports are unmeasured") } else { None }},
            "findings":clip_findings.len()});
        findings.extend(clip_findings);
        out.push(entry);
    }
    // Recipe-level: ambiguous writes in authored clips.
    if let Some(recipe) = recipe {
        let asset = gb_rig::assemble(recipe, &Default::default())?;
        if asset.layout.spine.is_some() {
            findings.extend(gb_motion::dispatch::conflicts(&asset, recipe)?);
        }
    }
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for f in &findings {
        *kinds.entry(f["kind"].as_str().unwrap_or("").to_owned()).or_default() += 1;
    }
    Ok(json!({"metersPerUnit":mpu,"height":height,"tolerance":{"slip":tol.slip*height,"crossing":tol.crossing*height,"limitDeg":tol.limit_deg,"units":"m"},
        "clips":out,"findings":findings,"counts":kinds,"clean":findings.is_empty()}))
}

/// Engine samples of a serialized GLB for an independent player to match:
/// every LOD, at each clip's keys, the midpoints between them, contact plant
/// and release, and both ends of the loop. `every` keeps every Nth vertex.
pub fn samples(glb: &GlbAsset, clips: Option<Vec<String>>, every: usize) -> Result<Value> {
    let every = every.max(1);
    let lods = glb.mesh_nodes();
    let names = clips.unwrap_or_else(|| glb.animation_names());
    let markers: Vec<String> = glb
        .joint_positions(None, 0.)?
        .into_iter()
        .map(|(n, _)| n)
        .filter(|n| n == "root" || n.starts_with("socket_") || n.starts_with("contact_"))
        .collect();
    let mut out_clips = vec![];
    for name in &names {
        let m = meta(glb, name);
        let d = glb.animation_duration(name).with_context(|| format!("no animation {name:?}"))?;
        let keys = key_times(glb, name)?;
        let mut times: Vec<(f64, &str)> = keys.iter().map(|&t| (t, "key")).collect();
        for w in keys.windows(2) {
            times.push((0.5 * (w[0] + w[1]), "midpoint"));
        }
        for e in j::arr(m, "events") {
            if let (Some(t), Some(ty)) = (e["time"].as_f64(), e["type"].as_str()) {
                times.push((t.min(d), if ty == "footdown" { "plant" } else if ty == "footup" { "release" } else { "event" }));
            }
        }
        times.push((0., "wrap"));
        times.push((d, "wrap"));
        times.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)));
        times.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-7 && a.1 == b.1);
        let mut frames = vec![];
        for &(t, kind) in &times {
            let joints: HashMap<String, V3> = glb.joint_positions(Some(name), t)?.into_iter().collect();
            let mut per_lod = vec![];
            for lod in 0..lods.len() {
                let s = glb.scene(lod, Some(name), t, false)?;
                let all: Vec<f32> = s.meshes.iter().flat_map(|mesh| mesh.positions.iter().copied()).collect();
                let kept: Vec<f64> = all.chunks(3).step_by(every).flat_map(|p| p.iter().map(|&x| round_dp(x as f64, 6))).collect();
                per_lod.push(kept);
            }
            frames.push(json!({"t":t,"kind":kind,"lods":per_lod,
                "markers":markers.iter().map(|n| joints[n].map(|x| round_dp(x, 6))).collect::<Vec<_>>()}));
        }
        out_clips.push(json!({"name":name,"duration":d,"loop":m["loop"].as_bool() != Some(false),"rootMotion":m["rootMotion"] == true,"frames":frames}));
    }
    Ok(json!({"every":every,"lods":lods.iter().map(|(i, n)| json!({"node":i,"name":n})).collect::<Vec<_>>(),
        "markers":markers,"clips":out_clips,"sampler":"gb-render GlbAsset (slerp rotations, linear translations, 4-influence skinning)"}))
}

/// Surface strain on every LOD at each clip's keys: per triangle, the largest
/// and smallest edge length ratio to rest, grouped by the bone that leads the
/// triangle's vertices. `bones` limits the report to those bones' skin. With
/// `before`, also compares each LOD's skin weights with an earlier build.
pub fn deformation(glb: &GlbAsset, clips: Option<Vec<String>>, bones: Option<&[String]>, before: Option<&GlbAsset>) -> Result<Value> {
    let names = clips.unwrap_or_else(|| glb.animation_names());
    let mut lods_out = vec![];
    for (lod, (_, lod_name)) in glb.mesh_nodes().iter().enumerate() {
        let (skin_names, joints, weights) = lod_skin(glb, lod)?;
        let dominant: Vec<String> = joints.iter().zip(&weights).map(|(js, ws)| {
            let k = (0..4).max_by(|&a, &b| ws[a].total_cmp(&ws[b])).unwrap();
            skin_names.get(js[k]).cloned().unwrap_or_default()
        }).collect();
        let rest = glb.scene(lod, None, 0., false)?;
        let flat = |s: &gb_render::scene::Scene| -> (Vec<V3>, Vec<[usize; 3]>) {
            let (mut p, mut t, mut base) = (vec![], vec![], 0);
            for m in &s.meshes {
                p.extend(m.positions.chunks(3).map(|c| [c[0] as f64, c[1] as f64, c[2] as f64]));
                t.extend(m.indices.chunks(3).map(|c| [base + c[0] as usize, base + c[1] as usize, base + c[2] as usize]));
                base += m.positions.len() / 3;
            }
            (p, t)
        };
        let (rp, tris) = flat(&rest);
        // Triangle owner: the bone leading most of its corners.
        let owner: Vec<String> = tris.iter().map(|t| {
            let (a, b, c) = (&dominant[t[0]], &dominant[t[1]], &dominant[t[2]]);
            if b == c { b.clone() } else { a.clone() }
        }).collect();
        let keep: Vec<usize> = (0..tris.len()).filter(|&i| bones.is_none_or(|b| b.iter().any(|x| *x == owner[i]))).collect();
        let area = |p: &[V3], t: &[usize; 3]| 0.5 * len(cross(sub(p[t[1]], p[t[0]]), sub(p[t[2]], p[t[0]])));
        let rest_area: Vec<f64> = tris.iter().map(|t| area(&rp, t)).collect();
        // Area scale sqrt(A / A_rest) of each kept triangle at every key, by owner bone.
        let mut scales: BTreeMap<String, Vec<(f64, usize, f64)>> = BTreeMap::new();
        for (ci, name) in names.iter().enumerate() {
            for t in key_times(glb, name)? {
                let (p, _) = flat(&glb.scene(lod, Some(name), t, false)?);
                for &i in &keep {
                    if rest_area[i] < 1e-12 { continue; }
                    scales.entry(owner[i].clone()).or_default().push(((area(&p, &tris[i]) / rest_area[i]).sqrt(), ci, t));
                }
            }
        }
        let pct = |v: &mut Vec<(f64, usize, f64)>, q: f64| -> (f64, usize, f64) {
            v.sort_by(|a, b| a.0.total_cmp(&b.0));
            v[((v.len() - 1) as f64 * q).round() as usize]
        };
        let mut per_bone: BTreeMap<String, Value> = BTreeMap::new();
        let (mut worst, mut least) = (1f64, 1f64);
        for (bone, v) in scales.iter_mut() {
            if v.is_empty() { continue; }
            let hi = pct(v, 0.99);
            let lo = pct(v, 0.01);
            let (max, min) = (v.last().unwrap().0, v[0].0);
            worst = worst.max(hi.0);
            least = least.min(lo.0);
            per_bone.insert(bone.clone(), json!({"p99Stretch":round_dp(hi.0, 4),"p01Compression":round_dp(lo.0, 4),
                "maxStretch":round_dp(max, 4),"minCompression":round_dp(min, 4),"clip":names[hi.1],"time":round_dp(hi.2, 4),"samples":v.len()}));
        }
        let mut entry = json!({"lod":lod,"name":lod_name,"vertices":rp.len(),"triangles":tris.len(),"checkedTriangles":keep.len(),
            "p99Stretch":round_dp(worst, 4),"p01Compression":round_dp(least, 4),"bones":per_bone});
        if let Some(old) = before {
            // LOD simplification depends on the weights, so vertices are matched by
            // rest position (every LOD vertex is a dense vertex), not by index.
            let (old_names, old_joints, old_weights) = lod_skin(old, lod)?;
            let (old_rest, _) = flat(&old.scene(lod, None, 0., false)?);
            let key = |p: V3| p.map(|x| (x * 1e5).round() as i64);
            let index: HashMap<[i64; 3], usize> = old_rest.iter().enumerate().map(|(i, p)| (key(*p), i)).collect();
            let (mut matched, mut changed) = (0usize, 0usize);
            let mut touched: BTreeMap<String, f64> = BTreeMap::new();
            for v in 0..joints.len() {
                let Some(&o) = index.get(&key(rp[v])) else { continue };
                matched += 1;
                let mut map: HashMap<&str, f64> = HashMap::new();
                for k in 0..4 {
                    *map.entry(skin_names[joints[v][k]].as_str()).or_default() += weights[v][k];
                    *map.entry(old_names[old_joints[o][k]].as_str()).or_default() -= old_weights[o][k];
                }
                if map.values().map(|x| x.abs()).sum::<f64>() > 1e-3 {
                    changed += 1;
                    for (b, x) in map {
                        if x.abs() > 1e-3 { *touched.entry(b.to_owned()).or_default() += x.abs(); }
                    }
                }
            }
            entry["weightChange"] = json!({"matchedVertices":matched,"vertices":joints.len(),"changedVertices":changed,
                "bones":touched.into_iter().map(|(b, x)| (b, json!(round_dp(x, 4)))).collect::<serde_json::Map<_, _>>()});
        }
        lods_out.push(entry);
    }
    Ok(json!({"lods":lods_out,"clips":names,"bones":bones,"units":"triangle area scale sqrt(A / A_rest) at every key (1 = unchanged); p99 and p01 per owning bone",
        "corrections":{
            "weights":{"supported":true,"paths":["game GLB, every LOD (LODs keep the dense vertices' weights)","handoff dense GLB and Blender scene"],
                "how":"skin.paint (set, add, scale, transfer, limit, exclude, smooth) and skin.diffusion regions; rig optimize searches diffusion"},
            "twist":{"supported":true,"how":"ops twist distributes an angle along a chain (even, root or tip)"},
            "auxiliaryBones":{"supported":false,"reason":"No helper or twist bones are inserted; use ops twist on the existing chain."},
            "correctiveShapes":{"supported":true,"how":"motion mend works one out for a joint or for two parts that press. See the guide page mend."}}}))
}
