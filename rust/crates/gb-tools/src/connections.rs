//! Each limb's and part's connection rechecked on the exported meshes: every
//! LOD, at rest and (for an authored overlap or clear) at sampled clip poses.
//! Regions come from the `_REGION` tag each exported vertex carries, so the
//! check names the seam that fails rather than counting mesh components.
use gb_core::math::*;
use gb_core::recipe::Recipe;
use gb_motion::skinning::pose_at;
use gb_motion::Clip;
use gb_rig::Asset;
use serde_json::{json, Value};
use std::collections::HashMap;

fn r(v: f64) -> f64 { round_dp(v, 6) }

/// One exported mesh: a LOD, or the dense mesh in a dense build.
pub struct View<'a> {
    pub name: String,
    pub positions: &'a [f32],
    pub indices: &'a [u32],
    pub skin_index: &'a [u16],
    pub skin_weight: &'a [f32],
    pub region: Vec<u16>,
}

struct Conn {
    name: String,
    uid: String,
    path: String,
    kind: &'static str,
    spec: gb_rig::connect::Spec,
    region: u16,
    targets: Vec<(String, u16)>,
}

fn region_index(asset: &Asset, name: &str) -> Option<u16> { asset.regions.iter().position(|r| r == name).map(|i| i as u16) }

/// The regions a target UID names for an instance on `suffix`'s side: that
/// side's copy, or for an unpaired instance every copy.
fn target_regions(asset: &Asset, t: &str, suffix: &str) -> Vec<String> {
    if t == "body" { return vec!["body".into()]; }
    let mut names: Vec<String> = asset.layout.skeleton.joints.iter().filter(|j| j.id == t).map(|j| j.root.clone()).collect();
    names.extend([t.to_string(), format!("{t}_L"), format!("{t}_R")]);
    names.retain(|n| region_index(asset, n).is_some());
    names.sort();
    names.dedup();
    let own: Vec<String> = names.iter().filter(|n| !suffix.is_empty() && n.ends_with(suffix)).cloned().collect();
    if !own.is_empty() { own } else { names }
}

fn plan(asset: &Asset, recipe: &Recipe) -> Vec<Conn> {
    let lay = &asset.layout;
    let instances = &lay.anatomy.instances;
    let name_of = |id: &gb_core::identity::InstanceId| if id.uid == "@body" { "body".to_string() } else { format!("{}{}", id.uid, id.side.suffix()) };
    let mut out = vec![];
    for inst in instances.iter().filter(|i| i.kind == "limb" || i.kind == "part") {
        let uid = inst.id.uid.as_str();
        let suffix = inst.id.side.suffix();
        let (item, path, is_limb) = if let Some(i) = recipe.limbs().iter().position(|l| l["uid"] == uid) {
            (&recipe.limbs()[i], format!("/limbs/{i}"), true)
        } else if let Some(i) = recipe.parts().iter().position(|p| p["uid"] == uid) {
            (&recipe.parts()[i], format!("/parts/{i}"), false)
        } else { continue };
        let part = item["part"].as_str().unwrap_or("");
        if part == "membrane" { continue; }
        let name = format!("{uid}{suffix}");
        let region_name = lay.volumes.iter().find(|v| v.name == name).map(|v| v.region.clone()).unwrap_or(name.clone());
        let Some(region) = region_index(asset, &region_name) else { continue };
        // The recorded host, else (a socket on an authored joint) the
        // instance whose bone the part hangs from.
        let host = inst.host.as_ref().filter(|h| h.uid != "@body").map(name_of).or_else(|| {
            let bone = inst.transform_parent.as_deref()?;
            instances.iter().filter(|o| o.id != inst.id && o.kind != "body").find(|o| o.features.iter().any(|f| f.bone == bone)).map(|o| name_of(&o.id))
        }).unwrap_or_else(|| "body".into());
        let kind = if part == "volume" { "seam" } else if item["mount"]["socket"].is_string() && inst.socket.is_some() && !is_limb { "socket" } else if is_limb { "limb" } else { "mount" };
        for spec in gb_rig::connect::specs(item) {
            let mut targets: Vec<String> = if spec.to.is_empty() { vec![host.clone()] } else { spec.to.iter().flat_map(|t| target_regions(asset, t, suffix)).collect() };
            targets.sort();
            targets.dedup();
            let targets: Vec<(String, u16)> = targets.into_iter().filter(|t| *t != region_name).filter_map(|t| region_index(asset, &t).map(|i| (t, i))).collect();
            if targets.is_empty() { continue; }
            out.push(Conn { name: name.clone(), uid: uid.into(), path: format!("{path}{}", spec.path), kind, spec, region, targets });
        }
    }
    out
}

/// Dense vertices on each authored weld's seam (every vertex of a triangle
/// shared by the instance and its target), for the LODs to keep, so the
/// declared seam and the instance's region survive simplification.
pub fn seam_vertices(asset: &Asset, recipe: &Recipe) -> Vec<usize> {
    if asset.region.len() != asset.vertex_count() { return vec![]; }
    let welds: Vec<(u32, Vec<u32>)> = plan(asset, recipe).into_iter().filter(|c| c.spec.declared && c.spec.mode == "weld")
        .map(|c| (c.region as u32, c.targets.iter().map(|t| t.1 as u32).collect())).collect();
    let mut out = vec![];
    for t in asset.indices.chunks(3) {
        let r = [t[0], t[1], t[2]].map(|k| asset.region[k as usize]);
        if welds.iter().any(|(own, targets)| r.contains(own) && r.iter().any(|x| targets.contains(x))) {
            out.extend(t.iter().map(|&k| k as usize));
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Posed positions of the listed vertices of a view.
fn posed(asset: &Asset, v: &View, wm: &[[f64; 9]], wp: &[V3], which: &[usize]) -> Vec<V3> {
    which.iter().map(|&k| {
        let x = [v.positions[3 * k] as f64, v.positions[3 * k + 1] as f64, v.positions[3 * k + 2] as f64];
        let mut out = [0.0; 3];
        let mut total = 0.0;
        for s in 0..4 {
            let w = v.skin_weight[4 * k + s] as f64;
            if w == 0.0 { continue; }
            let b = v.skin_index[4 * k + s] as usize;
            let m = &wm[b];
            let d = sub(x, asset.bones[b].rest);
            let p = add(wp[b], [m[0] * d[0] + m[3] * d[1] + m[6] * d[2], m[1] * d[0] + m[4] * d[1] + m[7] * d[2], m[2] * d[0] + m[5] * d[1] + m[8] * d[2]]);
            out = add(out, scale(p, w));
            total += w;
        }
        if total == 0.0 { x } else { out }
    }).collect()
}

fn point_triangle(p: V3, a: V3, b: V3, c: V3) -> f64 {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 { return len(ap); }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 { return len(bp); }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 { return len(sub(p, add(a, scale(ab, d1 / (d1 - d3))))); }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 { return len(cp); }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 { return len(sub(p, add(a, scale(ac, d2 / (d2 - d6))))); }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return len(sub(p, add(b, scale(sub(c, b), w))));
    }
    let denom = 1.0 / (va + vb + vc);
    len(sub(p, add(a, add(scale(ab, vb * denom), scale(ac, vc * denom)))))
}

/// Smallest distance from any of `points` to the surface of `tris`: exact
/// within `h` through a grid of cell `h`; beyond it, from a bounded sample
/// of the points.
fn nearest(points: &[V3], tris: &[[V3; 3]], h: f64) -> f64 {
    if points.is_empty() || tris.is_empty() { return f64::INFINITY; }
    let cell = |p: V3| [(p[0] / h).floor() as i64, (p[1] / h).floor() as i64, (p[2] / h).floor() as i64];
    let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    for (k, t) in tris.iter().enumerate() {
        let lo = cell([0, 1, 2].map(|i| t[0][i].min(t[1][i]).min(t[2][i])));
        let hi = cell([0, 1, 2].map(|i| t[0][i].max(t[1][i]).max(t[2][i])));
        if (0..3).map(|i| hi[i] - lo[i] + 1).product::<i64>() > 4096 { continue; } // left to the fallback
        for x in lo[0]..=hi[0] { for y in lo[1]..=hi[1] { for z in lo[2]..=hi[2] { grid.entry([x, y, z]).or_default().push(k); } } }
    }
    let mut best = f64::INFINITY;
    for &p in points {
        let c = cell(p);
        for dx in -1..=1 { for dy in -1..=1 { for dz in -1..=1 {
            if let Some(list) = grid.get(&[c[0] + dx, c[1] + dy, c[2] + dz]) {
                for &k in list { let t = &tris[k]; best = best.min(point_triangle(p, t[0], t[1], t[2])); }
            }
        }}}
    }
    if best <= h { return best; }
    let step = (points.len() / 256).max(1);
    points.iter().step_by(step).flat_map(|&p| tris.iter().map(move |t| point_triangle(p, t[0], t[1], t[2]))).fold(best, f64::min)
}

/// Every times sample of a clip.
fn times(c: &Clip, frames: usize) -> Vec<f64> {
    let mut t: Vec<f64> = c.times.iter().map(|&x| x as f64).collect();
    t.extend((0..=frames).map(|i| c.duration * i as f64 / frames as f64));
    t.sort_by(f64::total_cmp);
    t.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    t
}

/// The connections report: one entry per connection with each LOD's
/// measures and the faults that name it, plus the membranes' rail seams.
/// `tolerance` is the seating allowance in the views' units (the clay
/// voxel): an overlap may stand off its target by at most this much, and a
/// clear connection without `gap` must keep at least this much.
pub fn report(asset: &Asset, recipe: &Recipe, views: &[View], clips: &[Clip], membranes: &Value, tolerance: f64) -> Value {
    let conns = plan(asset, recipe);
    let mut rows = vec![];
    // Rest and per-clip bone transforms, shared by every connection.
    let rest = pose_at(asset, None, 0.0);
    let mut sampled: Vec<(String, f64, (Vec<[f64; 9]>, Vec<V3>))> = vec![];
    if conns.iter().any(|c| c.spec.declared && c.spec.mode != "weld") {
        for c in clips { for t in times(c, 8) { sampled.push((c.name.clone(), t, pose_at(asset, Some(c), t))); } }
    }
    for c in &conns {
        let target_set: Vec<u16> = c.targets.iter().map(|t| t.1).collect();
        let mut lods = vec![];
        let mut faults = vec![];
        for v in views {
            let own: Vec<usize> = (0..v.region.len()).filter(|&k| v.region[k] == c.region).collect();
            // The target's surface: triangles touching a target vertex and
            // none of this instance's.
            let mut other: Vec<usize> = vec![];
            let mut faces: Vec<[usize; 3]> = vec![];
            let mut shared = 0usize;
            for t in v.indices.chunks(3) {
                let mine = t.iter().any(|&k| v.region[k as usize] == c.region);
                let theirs = t.iter().any(|&k| target_set.contains(&v.region[k as usize]));
                if mine && theirs { shared += 1; }
                if theirs && !mine { faces.push([t[0] as usize, t[1] as usize, t[2] as usize]); }
            }
            for f in &faces { other.extend_from_slice(f); }
            other.sort_unstable();
            other.dedup();
            let slot: HashMap<usize, usize> = other.iter().enumerate().map(|(i, &k)| (k, i)).collect();
            let surface = |pose: &(Vec<[f64; 9]>, Vec<V3>)| -> Vec<[V3; 3]> {
                let at = posed(asset, v, &pose.0, &pose.1, &other);
                faces.iter().map(|f| f.map(|k| at[slot[&k]])).collect()
            };
            let distance = |pose: &(Vec<[f64; 9]>, Vec<V3>), h: f64| nearest(&posed(asset, v, &pose.0, &pose.1, &own), &surface(pose), h);
            let required = c.spec.gap.unwrap_or(tolerance);
            let h = tolerance.max(required).max(1e-6);
            let rest_distance = distance(&rest, h);
            let mut row = json!({"lod": v.name, "vertices": own.len(), "sharedTriangles": shared, "tolerance": r(tolerance), "restDistance": r(rest_distance.min(1e6))});
            if own.is_empty() {
                faults.push(json!({"code": "attachment.missingRegion", "lod": v.name, "value": 0}));
                lods.push(row);
                continue;
            }
            match c.spec.mode {
                "weld" => if shared == 0 {
                    faults.push(json!({"code": "attachment.detached", "lod": v.name, "value": r(rest_distance.min(1e6))}));
                },
                "overlap" => {
                    let mut worst = (rest_distance, None::<(String, f64)>);
                    if c.spec.declared {
                        for (clip, t, pose) in &sampled {
                            let d = distance(pose, h);
                            if d > worst.0 { worst = (d, Some((clip.clone(), *t))); }
                        }
                    }
                    row["maxDistance"] = json!(r(worst.0.min(1e6)));
                    if worst.0 > tolerance {
                        let mut f = json!({"code": "attachment.detached", "lod": v.name, "value": r(worst.0.min(1e6)), "allowed": r(tolerance)});
                        if let Some((clip, t)) = worst.1 { f["clip"] = json!(clip); f["time"] = json!(r(t)); }
                        faults.push(f);
                    }
                }
                _ => {
                    if shared > 0 { faults.push(json!({"code": "attachment.fused", "lod": v.name, "value": shared})); }
                    let mut worst = (rest_distance, None::<(String, f64)>);
                    if c.spec.declared {
                        for (clip, t, pose) in &sampled {
                            let d = distance(pose, h);
                            if d < worst.0 { worst = (d, Some((clip.clone(), *t))); }
                        }
                    }
                    row["minDistance"] = json!(r(worst.0.min(1e6)));
                    if shared == 0 && worst.0 < required {
                        let mut f = json!({"code": "attachment.tooClose", "lod": v.name, "value": r(worst.0), "required": r(required)});
                        if let Some((clip, t)) = worst.1 { f["clip"] = json!(clip); f["time"] = json!(r(t)); }
                        faults.push(f);
                    }
                }
            }
                        lods.push(row);
        }
        let mut row = json!({
            "name": c.name, "uid": c.uid, "path": c.path, "kind": c.kind, "mode": c.spec.mode, "declared": c.spec.declared,
            "targets": c.targets.iter().map(|t| t.0.clone()).collect::<Vec<_>>(),
            "lods": lods, "faults": faults, "pass": faults.is_empty(),
        });
        if let Some(g) = c.spec.gap { row["gap"] = json!(g); }
        rows.push(row);
    }
    // A membrane's connection is its rails: the membranes report checks them.
    for m in membranes.as_array().into_iter().flatten() {
        let mut faults: Vec<Value> = m["rest"]["faults"].as_array().cloned().unwrap_or_default();
        for (clip, c) in m["clips"].as_object().into_iter().flatten() {
            for f in c["faults"].as_array().into_iter().flatten() { let mut f = f.clone(); f["clip"] = json!(clip); faults.push(f); }
        }
        let mut anchors: Vec<String> = m["anchors"].as_array().into_iter().flatten().filter_map(|a| a["target"].as_str().map(String::from)).collect();
        anchors.sort();
        anchors.dedup();
        rows.push(json!({"name": m["name"], "uid": m["uid"], "path": m["path"], "kind": "seam", "mode": "overlap", "declared": true, "membrane": true,
            "targets": anchors, "maxRootGap": m["maxRootGap"], "faults": faults, "pass": m["pass"]}));
    }
    let failed: Vec<Value> = rows.iter().filter(|c| c["pass"] == false && c["declared"] == true).map(|c| c["name"].clone()).collect();
    // The connections gate covers authored connect; the membranes gate covers rails.
    let gated: Vec<Value> = rows.iter().filter(|c| c["pass"] == false && c["declared"] == true && c["membrane"] != true).map(|c| c["name"].clone()).collect();
    let warnings: Vec<Value> = rows.iter().filter(|c| c["pass"] == false && c["declared"] == false).map(|c| c["name"].clone()).collect();
    json!({"connections": rows, "pass": failed.is_empty(), "failed": failed, "gated": gated, "implied": warnings})
}
