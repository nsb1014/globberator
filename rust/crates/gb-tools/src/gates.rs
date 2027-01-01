//! The five hard gates (pass/fail: a working file), flags (quality findings
//! to review unless a declared limit is violated) and diagnostics (numbers,
//! no thresholds). Gates are measured on the exported GLB as an engine loads it.
//!   1. valid GLB   2. requested clips exist and loop endpoints match   3. planted feet neither
//!   slide nor sink; whole-mesh ground and declared limits   4. no detached or missing geometry   5. deterministic build, when asked
use anyhow::{ensure, Result};
mod floor;
use crate::behavior::ground::GroundFrame;
use gb_core::{json as j, math::*, Recipe};
use gb_render::scene::{GlbAsset, JointTransform};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

fn gate(name: &str, pass: bool, detail: Value) -> Value { json!({"gate": name, "pass": pass, "detail": detail,"class":if name.starts_with("planted"){"physical"}else{"structural"},"blocking":true}) }

/// Body size for tolerances: the height, or half the longest horizontal
/// extent for low, long bodies (a centipede is barely taller than its legs).
fn height(glb: &GlbAsset) -> Result<f64> {
    // Every piece of the model at its finest level: one mesh in our exports.
    let nodes = glb.mesh_nodes();
    let level = |name: &str| crate::import::detail(name);
    let finest = |name: &str| { let (piece, n) = level(name); !nodes.iter().any(|(_, o)| { let (p, m) = level(o); p == piece && m < n }) };
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for (i, _) in nodes.iter().enumerate().filter(|(_, (_, name))| finest(name)) {
        let (a, b) = glb.scene(i, None, 0.0, false)?.bounds();
        for k in 0..3 { lo[k] = lo[k].min(a[k]); hi[k] = hi[k].max(b[k]); }
    }
    ensure!((0..3).all(|k| lo[k].is_finite() && hi[k].is_finite()), "the GLB has no mesh to measure");
    Ok((hi[1] - lo[1]).max(0.5 * (hi[0] - lo[0]).max(hi[2] - lo[2])).max(1e-6))
}

/// Gate 2: expected clips present; looping clips end where they start (relative to root).
fn clips_gate(glb: &GlbAsset, expected: &[String], tol: f64) -> Result<Value> {
    clips_gate_for(glb, expected, tol, None)
}

fn clips_gate_for(glb: &GlbAsset, expected: &[String], tol: f64, only: Option<&str>) -> Result<Value> {
    // Floating-point roundoff is several orders smaller than these allowances.
    // Pose closure checks terminal rotations as well as joint locations.
    const ORIENTATION_TOLERANCE_DEGREES: f64 = 0.1;
    const SCALE_TOLERANCE: f64 = 1e-3;
    let names = glb.animation_names();
    let missing: Vec<&String> = expected.iter().filter(|n| !names.contains(n)).collect();
    let mut loops = serde_json::Map::new();
    let mut ok = missing.is_empty();
    let anims = glb.glb.json["animations"].as_array().cloned().unwrap_or_default();
    // A skinned mesh's own node does not move it: its bones do. A mesh without
    // a skin moves with its node, so that has to close too.
    let nodes = j::arr(&glb.glb.json, "nodes");
    let skinned: HashSet<usize> = nodes.iter().enumerate().filter(|(_, n)| n.get("mesh").is_some() && n.get("skin").is_some()).map(|(i, _)| i).collect();
    // Travel is taken off whatever the root carries, and nothing else.
    let mut carried = HashSet::new();
    let mut todo: Vec<usize> = nodes.iter().position(|n| n["name"] == "root").into_iter().collect();
    while let Some(i) = todo.pop() {
        if carried.insert(i) { todo.extend(j::arr(&nodes[i], "children").iter().filter_map(Value::as_u64).map(|c| c as usize)); }
    }
    for n in names.iter().filter(|n| only.is_none_or(|name| n.as_str() == name)) {
        // One-shot actions (extras loop: false) need not close.
        let looping = anims.iter().find(|a| a["name"].as_str() == Some(n)).map_or(true, |a| a["extras"]["globberator"]["loop"].as_bool() != Some(false));
        if !looping { loops.insert(n.clone(), json!({"loop": false, "pass": true})); continue; }
        let d = glb.animation_duration(n).unwrap_or(0.0);
        let a = glb.joint_transforms(Some(n), 0.0)?;
        let b = glb.joint_transforms(Some(n), d)?;
        let root = |v: &[JointTransform]| v.iter().find(|x| x.name == "root").map(|x| x.position).unwrap_or([0.0; 3]);
        let (ra, rb) = (root(&a), root(&b));
        let joints = || a.iter().zip(&b).enumerate().filter(|(i,_)| !skinned.contains(i)).map(|(_,pair)| pair);
        let travel = sub(rb, ra);
        let (bone, gap) = a.iter().zip(&b).enumerate().filter(|(i, _)| !skinned.contains(i))
            .map(|(i, (p, q))| (&p.name, len(sub(sub(q.position, p.position), if carried.contains(&i) { travel } else { [0.0; 3] }))))
            .max_by(|a,b|a.1.total_cmp(&b.1)).map_or(("",0.0), |(n,v)|(n.as_str(),v));
        let mut rotation = ("", 0.0f64);
        let mut axis_scale = ("", 0.0f64);
        for (p,q) in joints() {
            for (u,v) in p.basis.into_iter().zip(q.basis) {
                let change = (len(u) - len(v)).abs();
                if change > axis_scale.1 { axis_scale = (&p.name,change); }
                if len(u) > 1e-8 && len(v) > 1e-8 {
                    let diff = dot(norm(u), norm(v)).clamp(-1.0, 1.0).acos().to_degrees();
                    if diff > rotation.1 { rotation = (&p.name,diff); }
                }
            }
        }
        // Skin that ends in another shape jumps as surely as a bone does.
        let shape = glb.shape_gap(n, 0.0, d)?;
        let loop_ok = gap <= tol && shape.as_ref().is_none_or(|s| s.0 <= tol) && rotation.1 <= ORIENTATION_TOLERANCE_DEGREES && axis_scale.1 <= SCALE_TOLERANCE;
        ok &= loop_ok;
        let mut row = json!({"duration": round_dp(d, 6), "loopGap": round_dp(gap, 6), "loopGapBone":bone,
            "orientationGapDegrees":rotation.1,"orientationGapBone":rotation.0,"axisScaleGap":axis_scale.1,"axisScaleGapBone":axis_scale.0,
            "class":"structural","blocking":true,"pass": loop_ok});
        if let Some((by, mesh, name)) = shape { row["shapeGap"] = json!(round_dp(by, 6)); row["shapeGapMesh"] = json!(mesh); row["shapeGapShape"] = json!(name); }
        loops.insert(n.clone(), row);
    }
    Ok(gate("clips exist and loop endpoints match", ok, json!({"expected": expected, "missing": missing, "clips": loops, "tolerance": tol,
        "orientationToleranceDegrees":ORIENTATION_TOLERANCE_DEGREES,"axisScaleTolerance":SCALE_TOLERANCE})))
}

/// Gate 3: during stance a foot stays put in the moving ground frame and
/// never goes below the ground. A foot with heel and toe markers counts as
/// planted while either one holds the place it had at mid-stance (feet roll
/// heel to toe); without markers its sole socket must hold still.
fn feet_gate(glb: &GlbAsset, tol_slide: f64, tol_sink: f64) -> Result<Value> {
    feet_gate_for(glb, tol_slide, tol_sink, None)
}

fn feet_gate_for(glb: &GlbAsset, tol_slide: f64, tol_sink: f64, only: Option<&str>) -> Result<Value> {
    let anims = glb.glb.json["animations"].as_array().cloned().unwrap_or_default();
    let mut ok = true;
    let mut per = serde_json::Map::new();
    let joint_names: Vec<String> = glb.joint_positions(None, 0.0)?.into_iter().map(|(n, _)| n).collect();
    let mut support_classification = serde_json::Map::new();
    for a in anims.iter().filter(|a| only.is_none_or(|name| a["name"].as_str() == Some(name))) {
        let name = a["name"].as_str().unwrap_or("").to_string();
        let meta = &a["extras"]["globberator"];
        let d = glb.animation_duration(&name).unwrap_or(0.0);
        let events = meta["events"].as_array().cloned().unwrap_or_default();
        let resolved = crate::support_markers::resolve(glb, &joint_names, &events)?;
        support_classification.insert(name.clone(), json!({"source":resolved.source,
            "supports":resolved.feet.iter().map(|f| &f.key).collect::<Vec<_>>(),
            "unresolvedEvents":resolved.unresolved_events,
            "unmeasuredSupports":resolved.unmeasured(),
            "note":if resolved.feet.is_empty() { Some("no identified support markers; foot slide and sink unmeasured") }
                else if resolved.feet.iter().any(|f| !f.measured()) { Some("some support markers are missing; those supports are unmeasured") } else { None }}));
        if resolved.missing_grounded_feet(meta, d) {
            support_classification.get_mut(&name).unwrap()["status"] = json!("unmeasured");
        }
        if meta["grounded"].as_bool() == Some(false) {
            per.insert(name, json!({"grounded": false}));
            continue;
        }
        if resolved.feet.is_empty() {
            per.insert(name, json!({}));
            continue;
        }
        let travel = GroundFrame::new(meta);
        let n = ((d * 60.0).round() as usize).max(8);
        let mut times: Vec<f64> = (0..=n).map(|i| d * i as f64 / n as f64).collect();
        // Every key too: a dip one key long can fall between even samples.
        times.extend(crate::motion_audit::key_times(glb, &name)?.into_iter().filter(|t| (0. ..=d).contains(t)));
        times.extend(j::ground_moments(meta).into_iter().filter(|t| (0. ..=d).contains(t)));
        times.sort_by(f64::total_cmp);
        times.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        let samples: Vec<HashMap<String, V3>> = times.iter().map(|&t| glb.joint_positions(Some(&name), t).map(|v| v.into_iter().collect())).collect::<Result<_>>()?;
        let ground = |p: V3, t: f64| travel.point(p, t, d);
        let mut clip = serde_json::Map::new();
        let ground_sampled = times.iter().any(|&t| j::on_ground(meta, t));
        for foot in &resolved.feet {
            let key = foot.key.as_str();
            if !foot.measured() {
                let assumed = meta["groundAssumed"] == true;
                // Cannot certify an incomplete contact patch. This is not a
                // measured slip/sink; keep every other gate/support available.
                ok &= assumed || !ground_sampled;
                clip.insert(key.to_string(), json!({"measured":false,"slide":null,"sink":null,"pass":ground_sampled.then_some(false),
                    "rolling":foot.rolling(),"markers":foot.anchors(),"sole":foot.sole,
                    "missingMarkers":foot.missing_markers,"units":"m","class":"physical","blocking":ground_sampled && !assumed,
                    "note":"required support markers are missing; slide and sink unmeasured"}));
                continue;
            }
            let explicit = meta["supportIntent"] == "explicit";
            let has_events = explicit || events.iter().any(|e| e["type"] == "footdown" || e["type"] == "footup");
            let mut marks: Vec<(f64, bool)> = events.iter().filter(|e| e["foot"] == key && matches!(e["type"].as_str(), Some("footdown" | "footup")))
                .filter_map(|e| Some((e["phase"].as_f64().filter(|p| (0. ..=1.).contains(p))?, e["type"] == "footdown"))).collect();
            marks.sort_by(|a, b| a.0.total_cmp(&b.0));
            let looping = meta["loop"].as_bool() != Some(false);
            // Stance windows from footdown to the next footup, shrunk a little at each
            // end. Loops wrap; one-shot clips run from the start or to the end.
            let mut windows: Vec<(f64, f64)> = vec![];
            if marks.is_empty() && !explicit { windows.push((0.0, 1.0)); }
            for (i, &(ph, down)) in marks.iter().enumerate() {
                if !down { continue; }
                let next_up = if looping { (1..=marks.len()).map(|k| marks[(i + k) % marks.len()]).find(|m| !m.1).map(|m| m.0) }
                    else { marks[i + 1..].iter().find(|m| !m.1).map(|m| m.0) };
                // Unwrapped: a lift-off before the touchdown is in the next cycle.
                windows.push(match next_up { Some(up) => (ph + 0.02, if up <= ph { up + 1.0 } else { up } - 0.02), None if looping => (ph + 0.02, ph + 0.98), None => (ph + 0.02, 1.0) });
            }
            if !looping { if let Some(first) = marks.first() { if !first.1 { windows.push((0.0, first.0 - 0.02)); } } }
            let window_of = |ph: f64| -> Option<usize> {
                if !has_events { return Some(0); }
                windows.iter().position(|&(a, b)| (ph >= a && ph <= b) || (looping && ph + 1.0 >= a && ph + 1.0 <= b))
            };
            let rolling = foot.rolling();
            let points = foot.anchors();
            let (mut slide, mut sink) = (0f64, 0f64);
            let (mut slide_frame,mut sink_frame)=(0,0);
            // Group samples by window, anchor each point at the window's middle sample.
            // Each time on the ground has its own anchors.
            let mut groups: Vec<((usize, usize), Vec<usize>)> = vec![];
            for (i, &t) in times.iter().enumerate() {
                let ph = t / d.max(1e-9);
                let Some(span) = j::ground_span(meta, t) else { continue };
                for m in foot.sole.iter().chain(&points) { if let Some(p) = samples[i].get(m) { if p[1]<sink { sink=p[1]; sink_frame=i; } } }
                let Some(w) = window_of(ph).map(|w| (w, span)) else { continue };
                match groups.last_mut() { Some(g) if g.0 == w && *g.1.last().unwrap() + 1 == i => g.1.push(i), _ => groups.push((w, vec![i])) }
            }
            for (_, idx) in &groups {
                let half = 0.5 * (times[idx[0]] + times[idx[idx.len() - 1]]);
                let mid = *idx.iter().min_by(|a, b| (times[**a] - half).abs().total_cmp(&(times[**b] - half).abs())).unwrap();
                let anchors: Vec<Option<V3>> = points.iter().map(|m| samples[mid].get(m).map(|p| ground(*p, times[mid]))).collect();
                for &i in idx {
                    let t = times[i];
                    let s = points.iter().zip(&anchors).filter_map(|(m, a)| Some(len(sub(ground(*samples[i].get(m)?, t), (*a)?)))).fold(f64::INFINITY, f64::min);
                    if s.is_finite() && s>slide { slide=s; slide_frame=i; }
                }
            }
            let pass = slide <= tol_slide && -sink <= tol_sink;
            let assumed = meta["groundAssumed"] == true;
            ok &= pass || assumed;
            clip.insert(key.to_string(), json!({"slide": round_dp(slide, 5), "sink": round_dp(-sink, 5), "pass": pass, "rolling": rolling,
                "markers":points,"sole":foot.sole,
                "units":"m","slideFrame":slide_frame,"sinkFrame":sink_frame,"slideTime":times[slide_frame],
                "sinkTime":times[sink_frame],"intervalSeconds":d/n as f64,"class":"physical","blocking":!assumed}));
            if groups.is_empty() && (explicit || meta["groundTimes"].is_array()) {
                clip[key]["slide"] = Value::Null;
                clip[key]["note"] = if explicit { json!("no declared plant window was measured for this foot; slide unknown, sink still checked") } else { json!("this foot is not planted in any of the clip's ground times, so whether it slides was not measured") };
            }
        }
        per.insert(name, Value::Object(clip));
    }
    Ok(gate("planted feet neither slide nor sink", ok, json!({"clips": per, "supportClassification":support_classification, "tolerance": {"slide": tol_slide, "sink": tol_sink}})))
}

/// What the ground gate found in clips that never said they stand on it.
pub fn ground_flags(gates: &Value) -> Vec<Value> {
    let Some(detail) = j::arr(gates, "gates").iter().find(|g| g["detail"]["wholeMeshGround"].is_object()).map(|g| &g["detail"]) else { return vec![] };
    let mut found: std::collections::BTreeMap<&str, Vec<String>> = Default::default();
    // One line a clip, from its worst level of detail.
    let mut worst: HashMap<&str, (f64, f64)> = HashMap::new();
    for r in j::arr(&detail["wholeMeshGround"], "clips").iter().filter(|r| r["assumed"] == true && r["pass"] == false) {
        let w = worst.entry(j::s(r, "clip").unwrap_or("")).or_insert((0., 0.));
        if j::f(r, "thirdDepthM", 0.) > w.0 { *w = (j::f(r, "thirdDepthM", 0.), j::f(r, "peakTime", 0.)); }
    }
    for (clip, (deep, t)) in worst { found.entry(clip).or_default().push(format!("goes {deep:.3} m below the ground at {t:.3} s")); }
    for (clip, feet) in detail["clips"].as_object().into_iter().flatten() {
        let bad: Vec<&str> = feet.as_object().into_iter().flatten().filter(|(_, r)| r["pass"] == false && r["blocking"] == false && r["measured"] != false).map(|(k, _)| k.as_str()).collect();
        if !bad.is_empty() { found.entry(clip).or_default().push(format!("slides or sinks {}", bad.join(", "))); }
    }
    found.into_iter().map(|(clip, what)| json!({"severity": "warning", "class": "physical", "blocking": false, "source": "ground", "clip": clip,
        "look": format!("{clip} {}, and does not say whether it stands on the ground. Set motion.clips.{clip}.ground to true, false (swimming, flying) or [[from, to], ...] for the seconds it is on it", what.join(" and "))})).collect()
}

/// Gate 4: every LOD has geometry; every small connected piece touches the
/// main body; every recipe limb and part owns some vertices in LOD0.
/// Without a recipe, ownership is not judged.
fn geometry_gate(glb: &GlbAsset, recipe: Option<&Recipe>, touch: f64) -> Result<Value> {
    let mut ok = true;
    let mut lods = vec![];
    for (li, (_, name)) in glb.mesh_nodes().iter().enumerate() {
        let s = glb.scene(li, None, 0.0, false)?;
        // Which part or limb each vertex came from, where the file says.
        let named = &glb.glb.json["scenes"][0]["extras"]["globberator"]["regions"];
        let mut region: Vec<u32> = vec![];
        let mut object: Vec<String> = vec![];
        let prims = glb.mesh_nodes().get(li).and_then(|(n, _)| glb.glb.json["nodes"][*n]["mesh"].as_u64()).map(|m| &glb.glb.json["meshes"][m as usize]["primitives"]);
        for (m, p) in s.meshes.iter().zip(prims.and_then(Value::as_array).into_iter().flatten()) {
            object.extend(std::iter::repeat_n(p["extras"]["globberator"]["object"].as_str().unwrap_or("").to_string(), m.positions.len() / 3));
            match p["attributes"]["_REGION"].as_u64() {
                Some(a) => region.extend(glb.glb.read(a as usize)?.0.iter().map(|r| *r as u32)),
                None => region.extend(std::iter::repeat_n(u32::MAX, m.positions.len() / 3)),
            }
        }
        // One surface per material: judged together as one mesh.
        let mut surfaces = s.meshes.into_iter();
        let mut m = surfaces.next().unwrap_or_default();
        for more in surfaces {
            let base = (m.positions.len() / 3) as u32;
            m.positions.extend(more.positions);
            m.indices.extend(more.indices.iter().map(|i| i + base));
        }
        let n = m.positions.len() / 3;
        if n == 0 { ok = false; lods.push(json!({"mesh": name, "triangles": 0, "pieces": 0, "detachedPieces": []})); continue; }
        // The creature and each separate object are judged alone, since they come apart.
        object.resize(n, String::new());
        let mut groups: Vec<&str> = vec![""];
        let group: Vec<usize> = object.iter().map(|o| groups.iter().position(|g| g == o).unwrap_or_else(|| { groups.push(o); groups.len() - 1 })).collect();
        // Weld by position, union-find over triangles.
        let mut weld: HashMap<(usize, [u32; 3]), usize> = HashMap::new();
        let id: Vec<usize> = (0..n).map(|v| { let k = (group[v], [m.positions[3 * v].to_bits(), m.positions[3 * v + 1].to_bits(), m.positions[3 * v + 2].to_bits()]); let l = weld.len(); *weld.entry(k).or_insert(l) }).collect();
        let mut parent: Vec<usize> = (0..weld.len()).collect();
        fn find(p: &mut [usize], x: usize) -> usize { let mut r = x; while p[r] != r { r = p[r]; } let mut y = x; while p[y] != r { let nx = p[y]; p[y] = r; y = nx; } r }
        for t in m.indices.chunks_exact(3) {
            let (a, b, c) = (find(&mut parent, id[t[0] as usize]), find(&mut parent, id[t[1] as usize]), find(&mut parent, id[t[2] as usize]));
            parent[b] = a; let c2 = find(&mut parent, c); parent[c2] = a;
        }
        // A vertex no triangle uses draws nothing, so it is not a piece.
        let mut used = vec![false; n];
        for &i in &m.indices { used[i as usize] = true; }
        let mut comp: HashMap<usize, Vec<usize>> = HashMap::new();
        for v in (0..n).filter(|&v| used[v]) { let r = find(&mut parent, id[v]); comp.entry(r).or_default().push(v); }
        let mut comps: Vec<Vec<usize>> = comp.into_values().collect();
        comps.sort_by_key(|c| std::cmp::Reverse(c.len()));
        let team: Vec<usize> = comps.iter().map(|c| group[c[0]]).collect();
        // Two pieces touch when a vertex of the smaller lies within `touch` of
        // the other's surface (its triangles, not only its vertices: a reduced
        // LOD's vertices can be far apart), or when they pass through each
        // other, or when one is inside the other. A piece is attached if touching pieces
        // of its own group lead to the largest one.
        let cell = touch.max(1e-6);
        let at = |v: usize| -> V3 { [m.positions[3 * v] as f64, m.positions[3 * v + 1] as f64, m.positions[3 * v + 2] as f64] };
        let key = |p: V3| p.map(|x| (x / cell).floor() as i64);
        let mut piece = vec![0usize; n];
        for (i, c) in comps.iter().enumerate() { for &v in c { piece[v] = i; } }
        let mut faces: Vec<Vec<[V3; 3]>> = vec![vec![]; comps.len()];
        let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
        for (ti, t) in m.indices.chunks_exact(3).enumerate() {
            let q = [at(t[0] as usize), at(t[1] as usize), at(t[2] as usize)];
            faces[piece[t[0] as usize]].push(q);
            if comps.len() == 1 { continue; }
            let lo = key([0, 1, 2].map(|k| q[0][k].min(q[1][k]).min(q[2][k])));
            let hi = key([0, 1, 2].map(|k| q[0][k].max(q[1][k]).max(q[2][k])));
            if (0..3).map(|k| hi[k] - lo[k] + 1).product::<i64>() > 100_000 { continue; }
            for x in lo[0]..=hi[0] { for y in lo[1]..=hi[1] { for z in lo[2]..=hi[2] { grid.entry([x, y, z]).or_default().push(ti); } } }
        }
        let mut joined: Vec<usize> = (0..comps.len()).collect();
        for (i, c) in comps.iter().enumerate().skip(1) {
            for &v in c {
                let (p, k) = (at(v), key(at(v)));
                for d in 0..27 {
                    for &ti in grid.get(&[k[0] + d % 3 - 1, k[1] + d / 3 % 3 - 1, k[2] + d / 9 - 1]).into_iter().flatten() {
                        let t = &m.indices[3 * ti..3 * ti + 3];
                        let other = piece[t[0] as usize];
                        if other == i || team[other] != team[i] { continue; }
                        let (a, b) = (find(&mut joined, i), find(&mut joined, other));
                        if a != b && crate::connections::point_triangle(p, at(t[0] as usize), at(t[1] as usize), at(t[2] as usize)) <= touch { joined[a] = b; }
                    }
                }
            }
        }
        let (mut detached, mut names) = (vec![], vec![]);
        let mut broken = std::collections::BTreeSet::new();
        for g in 0..groups.len() {
            let mine: Vec<usize> = (0..comps.len()).filter(|&i| team[i] == g).collect();
            let Some(&main) = mine.first() else { continue };
            // Slower, so only where it decides something: from what is attached, outward.
            let mut todo = vec![main];
            let mut tried = vec![false; comps.len()];
            while let Some(a) = todo.pop() {
                if std::mem::replace(&mut tried[a], true) { continue; }
                for &b in &mine[1..] {
                    if find(&mut joined, b) != find(&mut joined, main) && (crate::connections::crosses(&faces[b], &faces[a]) || crate::connections::wraps(faces[b][0][0], &faces[a]) > 0.5) {
                        let (x, y) = (find(&mut joined, b), find(&mut joined, main));
                        joined[x] = y;
                    }
                }
                if mine[1..].iter().any(|&b| find(&mut joined, b) != find(&mut joined, main)) {
                    todo.extend(mine[1..].iter().copied().filter(|&b| !tried[b] && find(&mut joined, b) == find(&mut joined, main)).collect::<Vec<_>>());
                }
            }
            for &i in &mine[1..] {
                if find(&mut joined, i) == find(&mut joined, main) { continue; }
                detached.push(comps[i].len());
                if g > 0 { broken.insert(groups[g]); }
                if let Some(name) = region.get(comps[i][0]).and_then(|r| named[*r as usize].as_str()) { names.push(name); }
            }
        }
        let missing: Vec<&str> = glb.glb.json["scenes"][0]["extras"]["globberator"]["objects"].as_array().into_iter().flatten()
            .filter_map(|o| o["name"].as_str()).filter(|o| !groups.contains(o)).collect();
        let empty = m.indices.is_empty();
        ok &= detached.is_empty() && !empty && missing.is_empty();
        names.sort_unstable();
        names.dedup();
        let mut row = json!({"mesh": name, "triangles": m.indices.len() / 3, "pieces": comps.len(), "detachedPieces": detached});
        if !names.is_empty() { row["detached"] = json!(names); }
        if !broken.is_empty() { row["brokenObjects"] = json!(broken); }
        if !missing.is_empty() { row["missingObjects"] = json!(missing); }
        lods.push(row);
    }
    let Some(recipe) = recipe else { return Ok(gate("no detached or missing geometry", ok, json!({"lods": lods, "touchDistance": touch}))); };
    // Ownership: each limb/part's bones dominate some LOD0 vertices.
    let (jn, js, ws) = crate::motion_audit::lod_skin(glb, 0)?;
    let mut owned: HashMap<&str, usize> = HashMap::new();
    for (j, w) in js.iter().zip(&ws) {
        let k = (0..4).max_by(|&a, &b| w[a].partial_cmp(&w[b]).unwrap()).unwrap();
        *owned.entry(jn[j[k]].as_str()).or_default() += 1;
    }
    let mut missing = vec![];
    for l in recipe.limbs() {
        let uid = j::s(l, "uid").unwrap_or("");
        if !owned.iter().any(|(b, c)| b.starts_with(&format!("{uid}_")) && *c > 0) { missing.push(uid.to_string()); }
    }
    for p in recipe.parts() {
        // Parts on a host bone (blobs without their own bone) share it: only own-bone parts are checked.
        let uid = j::s(p, "uid").unwrap_or("");
        let has_bone = jn.iter().any(|b| b == uid || b.starts_with(&format!("{uid}_")));
        if has_bone && !owned.iter().any(|(b, c)| (*b == uid || b.starts_with(&format!("{uid}_"))) && *c > 0) { missing.push(uid.to_string()); }
    }
    ok &= missing.is_empty();
    Ok(gate("no detached or missing geometry", ok, json!({"lods": lods, "missingParts": missing, "touchDistance": touch})))
}

fn socket_findings(glb: &GlbAsset) -> Vec<Value> {
    let json = &glb.glb.json;
    let nodes = j::arr(json, "nodes");
    let scene = json["scene"].as_u64().unwrap_or(0) as usize;
    let metadata = &json["scenes"][scene]["extras"]["globberator"];
    let mut findings = Vec::new();
    for socket in j::arr(metadata, "sockets") {
        let (Some(name), Some(host)) = (j::s(socket, "name"), j::s(socket, "bone")) else { continue };
        let mut matching = nodes.iter().enumerate().filter(|(_,n)|n["name"] == name);
        let node = matching.next().map(|(i,_)|i);
        let problem = if node.is_none() {
            Some("export.missingSocket")
        } else if matching.next().is_some() {
            Some("export.ambiguousSocket")
        } else if !nodes.iter().any(|p|p["name"] == host &&
            j::arr(p,"children").iter().any(|c| c.as_u64().map(|i|i as usize) == node)) {
            Some("export.socketHost")
        } else {
            None
        };
        if let Some(code) = problem {
            findings.push(json!({"code":code,"bone":name,"expectedParent":host,"class":"structural","blocking":true}));
        }
    }
    findings
}

/// The delivery gates that need only the exported GLB, per clip. Which failures
/// block a clip, and why:
///
/// - loop closure (a looping clip must end where it starts) and the socket
///   structure of the export: structural, so the clip is not playable as a loop;
/// - planted feet that slide or sink in a grounded clip: the clip does not hold
///   its contacts, which is the action's defining physical behaviour;
/// - skin below the floor in a grounded clip, on every LOD: the action buries
///   the creature.
///
/// Not applied here: the geometry gate needs the recipe. Frozen exported
/// joint intent is measured on the same local contract as recipe checks. Warnings,
/// clipping depth between parts and every audit finding stay advisory.
pub fn export_clip_gates(glb: &GlbAsset, clips: &[String]) -> Result<Value> {
    let limits=crate::behavior::limits::measure(glb,None,Some(clips));
    export_clip_gates_with_limits(glb,clips,&limits)
}
pub(crate) fn export_clip_gates_with_limits(glb:&GlbAsset,clips:&[String],limits:&Value)->Result<Value>{
    export_clip_gates_selected(glb,clips,limits,&["clips","ground"])
}
/// Advisory view of only the explicitly requested measurements.
pub(crate) fn export_clip_gates_selected(glb:&GlbAsset,clips:&[String],limits:&Value,only:&[&str])->Result<Value>{
    let h = height(glb)?;
    let structure = socket_findings(glb);
    let names = glb.animation_names();
    let mut out = serde_json::Map::new();
    for name in clips {
        let mut failures: Vec<Value> = vec![];
        let mut support_classification = Value::Null;
        let sampling_failure = |gate: &str, class: &str, error: anyhow::Error| {
            json!({"gate": gate, "class": class, "detail": {"error": format!("{error:#}")}})
        };
        if !names.contains(name) {
            failures.push(json!({"gate":"requested clip exists","class":"structural","detail":{"missing":name}}));
        } else {
            if only.contains(&"clips") { match clips_gate_for(glb, &[], h * 1e-3, Some(name)) {
                Ok(loops) => {
                    let l = &loops["detail"]["clips"][name];
                    if l["pass"] == false {
                        failures.push(json!({"gate": "loop closure", "class": "structural", "detail": l}));
                    }
                }
                Err(e) => failures.push(sampling_failure("loop closure", "structural", e)),
            } }
            if only.contains(&"ground") { match feet_gate_for(glb, h * 0.01, h * 0.01, Some(name)) {
                Ok(feet) => {
                    support_classification = feet["detail"]["supportClassification"][name].clone();
                    for (foot, row) in feet["detail"]["clips"][name].as_object().into_iter().flatten() {
                        if row["pass"] == false { failures.push(json!({"gate": "planted feet neither slide nor sink", "class": "physical", "foot": foot, "detail": row})); }
                    }
                }
                Err(e) => failures.push(sampling_failure("planted feet neither slide nor sink", "physical", e)),
            }
            match floor::measure_for(glb, Some(name)) {
                Ok(floor) => {
                    for row in floor["clips"].as_array().into_iter().flatten() {
                        if row["pass"] == false { failures.push(json!({"gate": "skin stays above the floor", "class": "physical", "detail": row})); }
                    }
                }
                Err(e) => failures.push(sampling_failure("skin stays above the floor", "physical", e)),
            } }
        }
        let checked=&limits["clips"][name];
        let violations:Vec<_>=j::arr(checked,"rows").iter().filter(|r|r["blocking"]==true).collect();
        if only.contains(&"clips") && (limits["status"]=="malformed" || !violations.is_empty()){
            failures.push(json!({"gate":"declared joint motion","class":"structural",
                "detail":{"status":limits["status"],"reason":limits["reason"],"jointLimits":violations}}));
        }
        out.insert(name.clone(), json!({"pass": failures.is_empty(), "failures": failures, "supportClassification":support_classification,
            "jointLimitStatus":checked["status"],"jointLimits":checked["rows"]}));
    }
    Ok(json!({"structure": structure, "toleranceM": {"slide": h * 0.01, "sink": h * 0.01, "floor": 0.003}, "clips": out,"jointLimitContract":limits}))
}

/// Run all gates on a built GLB. `rebuilt` is the GLB of a second build (gate 5).
pub fn check(glb_bytes: &[u8], recipe: &Recipe, validation: &Value, rebuilt: Option<&[u8]>) -> Result<Value> {
    check_some(glb_bytes, recipe, validation, rebuilt, &["clips", "ground", "pieces"])
}

/// The chosen gates. Whether the file is valid is always among them.
pub fn check_some(glb_bytes: &[u8], recipe: &Recipe, validation: &Value, rebuilt: Option<&[u8]>, only: &[&str]) -> Result<Value> {
    let recipe = &*recipe.expanded()?;
    let expected: Vec<String> = j::arr(recipe.get("expectations"), "clips").iter().filter_map(|v| v.as_str().map(String::from)).collect();
    run(glb_bytes, GlbAsset::load(glb_bytes).as_ref(), Some(recipe), &expected, validation, rebuilt, only,None)
}

/// The gates that need only the file. `glb` holds the clips to judge.
pub fn check_file(bytes: &[u8], glb: GlbAsset, expected: &[String], validation: &Value) -> Result<Value> {
    check_file_with_limits(bytes,&glb,expected,validation,None)
}
pub(crate) fn check_file_with_limits(bytes:&[u8],glb:&GlbAsset,expected:&[String],validation:&Value,limits:Option<&Value>)->Result<Value>{
    check_file_selected_with_limits(bytes,glb,expected,validation,limits,&["clips","ground","pieces"])
}
pub(crate) fn check_file_selected_with_limits(bytes:&[u8],glb:&GlbAsset,expected:&[String],validation:&Value,limits:Option<&Value>,only:&[&str])->Result<Value>{
    run(bytes, Ok(glb), None, expected, validation, None, only,limits)
}

pub(crate) fn unreadable_file(bytes:&[u8],expected:&[String],validation:&Value,error:anyhow::Error)->Result<Value>{
    run(bytes,Err(&error),None,expected,validation,None,&[],None)
}

fn run(glb_bytes: &[u8], loaded: std::result::Result<&GlbAsset,&anyhow::Error>, recipe: Option<&Recipe>, expected: &[String], validation: &Value, rebuilt: Option<&[u8]>, only: &[&str], supplied_limits:Option<&Value>) -> Result<Value> {
    let mut gates = vec![];
    let errors = validation["errors"].as_u64().unwrap_or(1);
    let required_sockets = loaded.map(socket_findings).unwrap_or_default();
    gates.push(gate("valid GLB", errors == 0 && loaded.is_ok() && required_sockets.is_empty(), json!({"validator": validation["validator"], "errors": errors, "warnings": validation["warnings"], "messages": validation["messages"], "imports": loaded.as_ref().err().map(|e| e.to_string()).unwrap_or_else(|| "ok".into()), "findings": required_sockets})));
    let valid_asset = loaded.ok().filter(|_| errors == 0);
    if let Some(glb) = valid_asset.filter(|_| !only.is_empty()) {
        let h = height(glb)?;
        if only.contains(&"clips") { gates.push(clips_gate(glb, expected, h * 1e-3)?); }
        if only.contains(&"ground") {
        let mut feet=feet_gate(glb,h*0.01,h*0.01)?;
        let rest:HashMap<_,_>=glb.joint_positions(None,0.)?.into_iter().collect();
        if let Some(per)=feet["detail"]["clips"].as_object_mut(){
            for l in recipe.into_iter().flat_map(|r|r.limbs()){
                if !j::s(l,"role").unwrap_or("").contains("leg"){continue;}
                let uid=j::s(l,"uid").unwrap_or("");
                let segs=j::arr(l,"segments");
                for suffix in ["","_L","_R"]{
                    let key=format!("{uid}{suffix}");
                    let names=(0..segs.len()).map(|i|l["joints"][i].as_str().map(String::from).unwrap_or_else(||i.to_string()))
                        .chain(std::iter::once(j::s(l,"terminal").unwrap_or("end").to_string()));
                    let Some(points)=names.map(|n|rest.get(&format!("{uid}_{n}{suffix}")).copied()).collect::<Option<Vec<_>>>()else{continue};
                    let length:f64=points.windows(2).map(|p|len(sub(p[1],p[0]))).sum();
                    if length<1e-8{continue;}
                    for clip in per.values_mut(){
                        if let Some(row)=clip.get_mut(&key){
                            row["legLengthM"]=json!(length);
                            if row["measured"] == false {
                                row["slideOfLeg"] = Value::Null;
                                row["sinkOfLeg"] = Value::Null;
                            } else {
                                row["slideOfLeg"]=json!(j::f(row,"slide",0.)/length);
                                row["sinkOfLeg"]=json!(j::f(row,"sink",0.)/length);
                            }
                        }
                    }
                }
            }
        }
        let floor = floor::measure(glb)?;
        if floor["pass"] == false { feet["pass"] = json!(false); }
        feet["detail"]["wholeMeshGround"] = floor;
        gates.push(feet);
        }
        if only.contains(&"pieces") {
        let meta = &glb.glb.json["scenes"][0]["extras"]["globberator"];
        // The voxel it was built with, from the file, so a file and its recipe
        // are judged alike.
        let voxel = meta["clayVoxelM"].as_f64().or_else(|| Some(j::f(recipe?.get("clay"), "voxel", 0.008) * meta["metersPerUnit"].as_f64().unwrap_or(1.0)));
        gates.push(match voxel {
            Some(v) => geometry_gate(glb, recipe, v * 3.0)?,
            // How far apart is detached depends on how it was made, so pieces
            // standing clear are left for the caller to report.
            None => {
                let mut g = geometry_gate(glb, None, h * 0.01)?;
                g["pass"] = json!(j::arr(&g["detail"], "lods").iter().all(|l| l["triangles"] != 0));
                g["detail"]["judged"] = json!("only that each mesh has triangles: the file does not say how it was built");
                g
            }
        });
        }
    }
    if let Some(b) = rebuilt {
        let same = b == glb_bytes;
        gates.push(gate("deterministic build", same, json!({"bytes": [glb_bytes.len(), b.len()], "identical": same})));
    }
    let joint_limits=valid_asset.filter(|_|only.contains(&"clips"))
        .map(|g|supplied_limits.cloned().unwrap_or_else(||crate::behavior::limits::measure(g,recipe,None)));
    let behavior=valid_asset.zip(recipe).filter(|_|only.contains(&"clips")||only.contains(&"ground"))
        .map(|(g,r)|crate::behavior::report_selected(g,r,joint_limits.as_ref().unwrap_or(&Value::Null),only.contains(&"clips"),only.contains(&"ground"))).transpose()?;
    if let Some(limits)=&joint_limits {
        if let Some(gate)=gates.iter_mut().find(|g|g["gate"]=="clips exist and loop endpoints match"){
            let failures:Vec<_>=limits["clips"].as_object().into_iter().flat_map(|c|c.values())
                .flat_map(|c|j::arr(c,"rows")).filter(|r|r["blocking"]==true).collect();
            if limits["blocking"]==true {gate["pass"]=json!(false);}
            gate["detail"]["jointLimits"]=json!(failures);
            gate["detail"]["jointLimitStatus"]=limits["status"].clone();
            gate["detail"]["jointLimitSourceMatch"]=limits["sourceMatch"].clone();
            if let Some(reason)=limits.get("sourceMismatchReason").filter(|r|!r.is_null()).or_else(||limits.get("reason")){gate["detail"]["jointLimitReason"]=reason.clone();}
        }
    }
    let pass = gates.iter().all(|g| g["pass"].as_bool() == Some(true));
    Ok(json!({"pass": pass, "gates": gates,"behavior":behavior,"jointLimitContract":joint_limits}))
}

/// Depth, as a share of body height, from which a clipping event is graded a
/// warning rather than info. Grading orders review; it never fails a check.
pub const CLIP_WARN_DEPTH: f64 = 0.05;
/// Reach past an appendage's root, as a share of height, from which a
/// rest-pose seam is graded a warning rather than info.
pub const REST_WARN_REACH: f64 = 0.10;

/// Range-of-motion grading, set against the strips of the three creature fixtures.
/// Volume change is a share of the part the joint moves: a clean wrist or
/// fin tip changes by about 10%, a hip that reads as a thigh moving under
/// the skin about 13%, and a shoulder whose leg tears out of the chest or a
/// wing root swinging a buried plate out of the thorax 40% and more. A clean
/// 60° knee folds about 4% of its blended surface in the crease.
pub const ROM_INFO_VOLUME: f64 = 0.20;
pub const ROM_WARN_VOLUME: f64 = 0.35;
pub const ROM_INFO_FOLD: f64 = 0.05;
pub const ROM_WARN_FOLD: f64 = 0.08;

/// Flags from `rom::sweep`: joints whose skin loses or gains volume, or folds,
/// when the joint alone is bent, side-bent or twisted through its range.
pub fn rom_flags(rom: &Value) -> Vec<Value> {
    let mut flags: Vec<Value> = rom["joints"].as_array().into_iter().flatten().filter_map(|j| {
        let vol = j["worst"]["loss"].as_f64().unwrap_or(0.0);
        let fold = j["worstFold"]["share"].as_f64().unwrap_or(0.0);
        let warn = vol.abs() >= ROM_WARN_VOLUME || fold >= ROM_WARN_FOLD;
        if !warn && vol.abs() < ROM_INFO_VOLUME && fold < ROM_INFO_FOLD { return None; }
        let bone = j["bone"].as_str().unwrap_or("");
        // What the antisymmetric part says about the cause.
        let l = &j["loss"];
        let f = |k: &str| l[k].as_f64().unwrap_or(0.0);
        let one_sided = (f("bend+") - f("bend-")).abs().max((f("side+") - f("side-")).abs()) / 2.0 >= 0.5 * vol.abs();
        let pivot = j["pivotOffset"].as_f64().unwrap_or(0.0);
        let cause = if vol.abs() < ROM_INFO_VOLUME || !one_sided { None }
            else if pivot > 1.0 { Some("one side swells as the other collapses, and no pivot near the joint would keep the volume: the skin it bends is lopsided, the limb lying in or along the body. If the animal's limb stands free there, re-pose or reshape it. If its upper limb is enclosed in the body (a quadruped's upper arm or thigh), rig for that instead: rootReach out to where it comes free, a girdle to carry the root, and skin.paint to share the skin over it (describe --part chain, describe --skin); the default sweep can swing a root past the animal's range, so judge the strip at the angles the animal reaches") }
            else if pivot > 0.25 { Some("one side swells as the other collapses: the pivot sits off the centre of the skin it bends (pivotOffset); move the joint into that centre") }
            else { None };
        let mut what = vec![];
        if vol.abs() >= ROM_INFO_VOLUME { what.push(format!("{} {:.0}% of the volume it moves at {}", if vol > 0.0 { "loses" } else { "gains" }, vol.abs() * 100.0, j["worst"]["pose"].as_str().unwrap_or(""))); }
        if fold >= ROM_INFO_FOLD { what.push(format!("folds {:.0}% of its blended surface at {}", fold * 100.0, j["worstFold"]["pose"].as_str().unwrap_or(""))); }
        Some(json!({"severity": if warn { "warning" } else { "info" }, "class":"physical","blocking":false,"source": "rom", "bone": bone, "parent": j["parent"],
            "volume": -vol, "folded": fold, "cause": cause, "look": format!("rom: {bone} {}{} (globberator rom RECIPE --joints {bone})", what.join("; "), cause.map(|c| format!(" — {c}")).unwrap_or_default())}))
    }).collect();
    // A range that runs a part into a neighbour: a warning when the animator
    // drives the joint that far (its own limits) and it goes deep.
    for j in rom["joints"].as_array().into_iter().flatten() {
        // Only bend+/- on a limited joint are authored endpoints. Side
        // and twist are fixed probes. A deeper probe must not mask a warning.
        let limited = |c: &Value| j["range"] == "limits" && matches!(c["pose"].as_str(), Some("bend+" | "bend-"));
        let depth = |c: &Value| c["depthOfHeight"].as_f64().unwrap_or(0.0);
        let warning = |c: &Value| limited(c) && depth(c) >= CLIP_WARN_DEPTH;
        let Some(c) = j["contacts"].as_array().into_iter().flatten()
            .filter(|c| c["kind"] == "collision")
            .max_by(|a, b| warning(a).cmp(&warning(b)).then_with(|| depth(a).total_cmp(&depth(b)))) else { continue };
        let bone = j["bone"].as_str().unwrap_or("");
        let into = c["into"].as_str().unwrap_or("");
        let pose = c["pose"].as_str().unwrap_or("");
        flags.push(json!({"severity": if warning(c) { "warning" } else { "info" }, "class":"physical","blocking":false,"source": "rom", "kind": "collision", "bone": bone, "parent": j["parent"],
            "into": into, "pose": pose, "depthOfHeight": c["depthOfHeight"],
            "cause": if limited(c) { "the joint's own limits run it into a part it does not touch at rest: narrow the limits for the anatomy, or move or reshape the parts" }
                else { "a test pose reaches a separate part. Check whether any clip reaches this pose before changing the shape or motion" },
            "look": format!("rom: {bone} at {pose} passes into {into}, {:.1}% of the height deep (globberator rom RECIPE --joints {bone})", c["depthOfHeight"].as_f64().unwrap_or(0.0) * 100.0)}));
    }
    flags
}

/// Depth alone misses wide, persistent clipping in thin surfaces. A broad
/// patch (10% of either region's rest area) at qualifying depth for at least
/// a tenth of a second and a tenth of the clip also merits review, as
/// does qualifying overlap in a one-shot final pose that may be held.
pub(crate) fn ordinary_clip_warning(e: &Value) -> bool {
    e["depthOfHeight"].as_f64().unwrap_or(0.0) >= CLIP_WARN_DEPTH || e["beyondTouchM"].as_f64().is_some_and(|v| v > 0.) ||
        (e["kind"] == "collision" &&
         (e["atEnd"] == true || (e["broadSampleSeconds"].as_f64().unwrap_or(0.0) >= 0.1 &&
         e["broadSampleShare"].as_f64().unwrap_or(0.0) >= 0.1) ||
         (e["separatedSampleSeconds"].as_f64().unwrap_or(0.0) >= 0.1 &&
         e["separatedSampleShare"].as_f64().unwrap_or(0.0) >= 0.1)))
}

#[cfg(test)]
#[test]
fn shallow_but_broad_sustained_contact_is_advisory_warning() {
    let event = |seconds, share| json!({"kind":"collision","bone":"a","into":"b","depthOfHeight":0.02,
        "broadSampleSeconds":seconds,"broadSampleShare":share});
    let flags = clipping_flags(&json!({"clips":{"clip":{"events":[event(0.3,0.3),event(0.07,0.05),event(0.3,0.05)]}}}));
    assert_eq!(flags.iter().map(|f|f["severity"].as_str().unwrap()).collect::<Vec<_>>(),["warning","info","info"]);
    assert!(flags.iter().all(|f|f["blocking"]==false));
    let event = |seconds,share| json!({"kind":"collision","depthOfHeight":0.02,"separatedSampleSeconds":seconds,"separatedSampleShare":share});
    let flags = clipping_flags(&json!({"clips":{"clip":{"events":[event(0.3,0.3),event(0.07,0.3),event(0.3,0.05)]}}}));
    assert_eq!(flags.iter().map(|f|f["severity"].as_str().unwrap()).collect::<Vec<_>>(),["warning","info","info"]);
    assert!(flags.iter().all(|f|f["blocking"]==false));
}

#[cfg(test)]
#[test]
fn clipping_severity_then_depth_orders_review() {
    let event=|d,wide|json!({"kind":"collision","depthOfHeight":d,
        "broadSampleSeconds":if wide {0.2} else {0.},"broadSampleShare":if wide {0.2} else {0.}});
    let flags=clipping_flags(&json!({"clips":{"a":{"events":[event(0.01,true),event(0.02,false),event(0.08,false)]},
        "b":{"events":[event(0.04,false),event(0.03,false)]}}}));
    let ordered:Vec<_>=flags.iter().map(|f|(f["severity"].as_str().unwrap(),f["depthOfHeight"].as_f64().unwrap())).collect();
    assert_eq!(ordered,[("warning",0.08),("warning",0.01),("info",0.04),("info",0.03),("info",0.02)]);
}

/// Flags from `diag::clipping`: advisory collision or ground findings, with
/// the clip and actual representative bone and time to render.
pub fn clipping_flags(clipping: &Value) -> Vec<Value> {
    let mut flags = vec![];
    for (name, c) in clipping["clips"].as_object().into_iter().flatten() {
        for e in c["events"].as_array().into_iter().flatten() {
            let mut f = e.clone();
            let deep = ordinary_clip_warning(e);
            if f.get("declaration").is_none() {
                f["severity"] = json!(if deep { "warning" } else { "info" });
                f["blocking"] = json!(false);
            }
            f["source"] = json!("clipping");
            f["class"] = json!("physical");
            f["clip"] = json!(name);
            if e["metric"] == "exported touch maximum" {
                // Dominant bones may be the same on both patches of shared
                // skin. The actual measured region pair is what is wrong.
                f["look"] = json!(format!("{name} at {:.4}s: {} and {} overlap {:.1} mm on LOD{}",
                    e["peakTime"].as_f64().unwrap_or(0.), e["between"][0].as_str().unwrap_or(""),
                    e["between"][1].as_str().unwrap_or(""), e["depth"].as_f64().unwrap_or(0.)*1000.,
                    e["lod"].as_u64().unwrap_or(0)));
            } else {
                let into = e["into"].as_str().map(|b| format!(" into {b}")).unwrap_or_else(|| " below the ground".into());
                f["look"] = json!(format!("{name} at {:.4}s: {}{into}", e["peakTime"].as_f64().unwrap_or(0.0), e["bone"].as_str().unwrap_or("")));
            }
            flags.push(f);
        }
    }
    // Worst first, for the report and for the pictures alike.
    let rank = |f: &Value| match f["severity"].as_str() { Some("error") => 0, Some("warning") => 1, _ => 2 };
    let depth = |f: &Value| f["depthOfHeight"].as_f64().unwrap_or(0.);
    flags.sort_by(|a, b| rank(a).cmp(&rank(b)).then(depth(b).total_cmp(&depth(a))));
    flags
}

/// Flags from `diag::rest_fusion`: appendages fused to the body or to each
/// other beyond their root in the rest pose.
pub fn rest_flags(fusion: &Value) -> Vec<Value> {
    fusion["fused"].as_array().into_iter().flatten().map(|f| {
        let mut f = f.clone();
        let far = f["reachOfHeight"].as_f64().unwrap_or(0.0) >= REST_WARN_REACH;
        f["severity"] = json!(if far { "warning" } else { "info" });
        f["source"] = json!("restFusion");
        f["class"] = json!("structural");
        f["blocking"] = json!(false);
        f["look"] = json!(format!("rest pose: {} fused with {} near {}, {} out along {} where up to {} is meant", f["bone"].as_str().unwrap_or(""), f["with"].as_str().unwrap_or(""), f["at"], f["joined"]["out"], f["joined"]["limb"].as_str().unwrap_or(""), f["joined"]["meant"]));
        f["cause"] = json!("skin shared past the appendage's root: pose it clear if the animal's limb stands free there; if two limbs that move separately have joined, set \"surface\": \"independent\" on each; if its upper limb lies inside the body that far, set rootReach on the limb out to where it comes free (describe --part chain)");
        f
    }).collect()
}

/// Diagnostics: numbers to help locate a problem already seen in a render.
pub fn diagnostics(report: &Value) -> Value {
    let clips: Vec<Value> = report["clips"].as_array().cloned().unwrap_or_default().iter().map(|c| json!({
        "name": c["name"], "type": c["type"], "speedMetersPerSecond": c["speedMetersPerSecond"],
    })).collect();
    json!({
        "clips": clips,
        "lods": report["game"]["lods"], "atlas": report["game"]["atlas"], "bake": report["game"]["texture"], "splitTangents": report["game"]["splitTangents"],
        "metersPerUnit": report["metersPerUnit"], "bounds": report["bounds"], "namingIssues": report["namingIssues"],
        "note": "Diagnostics have no thresholds. Use them to locate a problem seen in a render, never as the reason to call something finished.",
    })
}

/// One warning per sliding part that leaves its host in a clip, where the
/// recipe declares no connection to check.
pub fn slide_flags(connections: &Value) -> Vec<Value> {
    connections["connections"].as_array().into_iter().flatten().filter(|c| c["declared"] == false).filter_map(|c| {
        let f = c["faults"].as_array()?.iter().find(|f| f["code"] == "attachment.detached" && f["clip"].is_string())?;
        Some(json!({"severity": "warning", "class": "design", "blocking": false, "source": "slide", "piece": c["name"], "clip": f["clip"], "time": f["time"],
            "look": format!("{} at {:.4}s: {} slides off its host", f["clip"].as_str()?, f["time"].as_f64().unwrap_or(0.0), c["name"].as_str()?)}))
    }).collect()
}

/// One warning per layer whose pieces cut through each other.
pub fn layer_flags(layers: &Value) -> Vec<Value> {
    layers.as_object().into_iter().flatten().filter(|(_, l)| l["cutting"].as_u64().unwrap_or(0) > 0).map(|(name, l)| {
        let (w, n) = (&l["worst"], l["cutting"].as_u64().unwrap_or(0));
        let when = w["clip"].as_str().map_or("at rest".to_string(), |c| format!("{c} at {:.4}s", w["time"].as_f64().unwrap_or(0.0)));
        let deep = w["depth"].as_f64().map_or("at too steep an angle for one to lie on the other".to_string(), |d| format!("{d:.3} deep"));
        json!({"severity": "warning", "class": "design", "blocking": false, "source": "layer", "layer": name, "clip": w["clip"], "time": w["time"],
            "cutting": n, "steep": l["steep"].as_u64().unwrap_or(0), "depth": w["depth"],
            "look": format!("{when}: {n} pair{} in layer {name} cut through each other, such as {} and {}, {deep}", if n == 1 { "" } else { "s" }, w["pieces"][0].as_str().unwrap_or(""), w["pieces"][1].as_str().unwrap_or(""))})
    }).collect()
}

/// One warning per clip that asks a linked loop for a pose its bars can't reach.
pub fn link_flags(clips: &Value) -> Vec<Value> {
    clips.as_array().into_iter().flatten().flat_map(|c| c["links"].as_object().into_iter().flatten().filter(|(_, l)| l["open"] == true || l["flipped"] == true).map(|(name, l)| {
        if l["open"] != true {
            return json!({"severity": "warning", "class": "design", "blocking": false, "source": "link", "issue": "flipped", "link": name, "clip": c["name"],
                "look": format!("{}: the bars of {name} line up and then bend the other way, so the loop jumps where it repeats; stop the driving bar short of that", c["name"].as_str().unwrap_or(""))});
        }
        let (t, gap) = (l["time"].as_f64().unwrap_or(0.0), l["gap"].as_f64().unwrap_or(0.0));
        let why = if l["betweenKeys"] == true { "between two keys, because the bars turn far from one to the next; raise motion.fps or slow the clip" }
            else { "because its bars can't reach; move the driving bar less, change their lengths, or hang both ends of the loop on one bone" };
        json!({"severity": "warning", "class": "design", "blocking": false, "source": "link", "issue": "open", "link": name, "clip": c["name"], "time": l["time"], "gap": l["gap"],
            "look": format!("{} at {t:.4}s: a pin of {name} is {gap:.4} apart {why}", c["name"].as_str().unwrap_or(""))})
    })).collect()
}

/// One warning per limb whose root can't glide as it is asked to: another limb is in the
/// way of its skin, or in a clip its foot can't stay, it is asked for more than its range,
/// or the body is squeezed flat under it.
pub fn glide_flags(built: &Value, clips: &Value) -> Vec<Value> {
    let flag = |issue: &str, bone: &str, look: String| json!({"severity": "warning", "class": "design", "blocking": false, "source": "glide", "issue": issue, "bone": bone, "look": look});
    let crowded = built.as_object().into_iter().flatten().filter(|(_, g)| g["needs"].is_number()).map(|(b, g)| flag("crowded", b,
        format!("{b}: {} is {:.3} from it over the skin, and skin needs {:.3} to follow so long a glide without folding; shorten its range, or set the two further apart", g["stopsAt"].as_str().unwrap_or(""), g["gap"].as_f64().unwrap_or(0.0), g["needs"].as_f64().unwrap_or(0.0))));
    let moved = clips.as_array().into_iter().flatten().flat_map(|c| c["glides"].as_object().into_iter().flatten().flat_map(move |(b, g)| {
        let clip = c["name"].as_str().unwrap_or("");
        let at = |k: &str, by: &str| Some((g[k][by].as_f64()?, g[k]["time"].as_f64()?));
        [at("endOff", "distance").map(|(d, t)| ("endOff", t, format!("{clip} at {t:.4}s: the foot of {b} is pulled {d:.3} off its place, because the leg can't reach that far; glide less there, or move the body closer to the foot"))),
         at("cutShort", "by").map(|(d, t)| ("cutShort", t, format!("{clip} at {t:.4}s: the tracks and drivers of {b} add up to {d:.3} past its range, and it stops at the end of it; turn one down, or widen the range"))),
         at("tooClose", "needs").map(|(d, t)| ("crowded", t, format!("{clip} at {t:.4}s: {b} and {} go apart or together over {:.3} of skin, which needs {d:.3} to follow without folding; glide them less at once, or set the two further apart", g["tooClose"]["to"].as_str().unwrap_or(""), g["tooClose"]["gap"].as_f64().unwrap_or(0.0)))),
         at("skinMovedAfter", "distance").map(|(d, t)| ("skinMovedAfter", t, format!("{clip} at {t:.4}s: a pad, soft skin, or a shape that follows the limb itself, moves the body {d:.3} from under {b}, and turns it by {:.0} degrees, after it was put in place; keep it away from the root, or protect the skin there", g["skinMovedAfter"]["degrees"].as_f64().unwrap_or(0.0)))),
         g["squeezedFlat"].as_f64().map(|t| ("squeezedFlat", t, format!("{clip} at {t:.4}s: the body is squeezed flat under {b}, so it has no way to face; bend the body less there")))]
            .into_iter().flatten().map(move |(issue, t, look)| { let mut f = flag(issue, b, look); f["clip"] = c["name"].clone(); f["time"] = json!(t); f }).collect::<Vec<_>>()
    }));
    let loose = built.as_object().into_iter().flatten().filter_map(|(b, g)| Some(flag("overLoose", b, format!("{b} glides over the loose skin {}, which swings away from under it: the root follows the body's bones and shapes, and not loose skin; protect that place in the loose area", g["overLoose"].as_str()?))));
    crowded.chain(loose).chain(moved).collect()
}

/// Soft skin that is pressed further than it can give. Once for each area and what presses
/// it, at the worst of its clips.
pub fn soft_flags(clips: &Value) -> Vec<Value> {
    // How far, when, in which clip, into what, how far as built, why that is an estimate, whether any skin gave way, and whether a prescribed material limits the area.
    let mut worst: std::collections::BTreeMap<(String, String), (f64, f64, String, String, f64, String, bool, bool)> = Default::default();
    let mut few: std::collections::BTreeMap<String, (f64, f64, String, u64)> = Default::default();
    for c in clips.as_array().into_iter().flatten() { for (name, s) in c["soft"].as_object().into_iter().flatten() {
        let clip = || c["name"].as_str().unwrap_or("").to_string();
        if let (Some(n), Some(off), Some(t)) = (s["off"]["ranOut"].as_u64(), s["off"]["most"].as_f64(), s["off"]["time"].as_f64()) {
            let row = few.entry(name.clone()).or_insert((0.0, 0.0, String::new(), n));
            if off > row.0 { *row = (off, t, clip(), n); }
        }
        let still = &s["stillIn"];
        let (Some(by), Some(t), Some(part)) = (still["by"].as_f64(), still["time"].as_f64(), still["part"].as_str()) else { continue };
        let row = worst.entry((name.clone(), part.to_string())).or_insert((0.0, 0.0, String::new(), String::new(), 0.0, String::new(), false, false));
        if by > row.0 { *row = (by, t, clip(), still["into"].as_str().unwrap_or("").to_string(), still["asBuilt"].as_f64().unwrap_or(0.0), still["doubt"].as_str().unwrap_or("").to_string(), s["pressed"].as_f64() > Some(0.0), s["materialConstrained"] == true); }
    } }
    let flag = |issue: &str, area: &str, clip: &str, t: f64, look: String| json!({"severity": "warning", "class": "design", "blocking": false, "source": "soft", "issue": issue, "area": area, "clip": clip, "time": t, "look": look});
    let still = worst.into_iter().map(|((name, part), (by, t, clip, into, built, doubt, gave, physical))| {
        let built = if built > 0.0 { format!(", {built:.3} of it as built") } else { String::new() };
        let doubt = if doubt.is_empty() { String::new() } else { format!(" ({doubt})") };
        let clear = format!("motion clear --clip {clip} --between {into},{part}");
        // More depth is no help for a limb that is right under the skin.
        let look = if physical { format!("{by:.3} into {name}{built}{doubt}; a prescribed-pressure material applies here and may limit how far it can give. Check the assigned material and load, or adjust the motion with {clear}") }
            else if gave { format!("still {by:.3} into the soft skin {name} after it has given way{built}{doubt}; raise its depth, or turn the limb away with {clear}") }
            else { format!("{by:.3} into the soft skin {name}, which doesn't give way at all: the limb is right under the skin there, or goes in only beside its own joint{built}{doubt}. Turn it away with {clear}, or change the motion") };
        let mut f = flag("stillIn", &name, &clip, t, format!("{clip} at {t:.4}s: {part} is {look}"));
        f["part"] = json!(part);
        f
    });
    let few = few.into_iter().map(|(name, (off, t, clip, n))| flag("tooFewShapes", &name, &clip, t, format!("{clip} at {t:.4}s: {n} shapes for the soft skin {name} are too few, so it is up to {off:.3} from where it should be; raise /soft/{name}/shapes, build fewer clips together, or lower its release")));
    still.chain(few).collect()
}

/// A pattern too fine for the texture to hold.
pub fn material_flags(material: &Value) -> Vec<Value> {
    material["layers"].as_array().into_iter().flatten().filter_map(|l| {
        let across = l["texelsAcross"].as_f64().filter(|t| *t < 4.0)?;
        Some(json!({"severity": "warning", "class": "design", "blocking": false, "source": "material", "piece": l["name"], "texelsAcross": across,
            "look": format!("material {} is {across} texels wide, too fine to show: use a size about {:.1} times as large, or a larger --texture", l["name"].as_str().unwrap_or(""), 6.0 / across.max(0.1))}))
    }).collect()
}

/// A separate object whose skin also follows the creature, so it would
/// stretch when it is left behind.
pub fn object_flags(objects: &Value) -> Vec<Value> {
    objects.as_array().into_iter().flatten().filter(|o| o["alsoMovedBy"].is_object()).map(|o| {
        let (name, by) = (o["name"].as_str().unwrap_or(""), &o["alsoMovedBy"]);
        let bones: Vec<&str> = by["bones"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        json!({"severity": "warning", "class": "design", "blocking": false, "source": "object", "piece": name, "share": by["share"],
            "look": format!("{name} is a separate object, but {} also moves its skin, by up to {:.0}%: it will stretch when the two part. Check skin.paint and skin.diffusion", bones.join(", "), 100.0 * by["share"].as_f64().unwrap_or(0.0))})
    }).collect()
}

/// One warning per piece hidden inside the model, so an edit that buries
/// another one shows as new.
pub fn buried_flags(names: &Value) -> Vec<Value> {
    names.as_array().into_iter().flatten().filter_map(Value::as_str).map(|n| json!({"severity": "warning", "class": "design", "blocking": false, "source": "buried", "piece": n,
        "look": format!("{n} is wholly inside the model at rest and in every clip built: move it out or remove it, unless meant")})).collect()
}

#[cfg(test)]
mod grading_tests {
    use super::*;

    #[test]
    fn only_actual_bend_limits_promote_a_rom_collision() {
        let mut rom = json!({"joints": [{"bone":"a", "range":"limits", "contacts":[
            {"kind":"collision", "pose":"side+", "depthOfHeight":0.12},
            {"kind":"collision", "pose":"twist-", "depthOfHeight":0.11},
            {"kind":"collision", "pose":"bend-", "depthOfHeight":0.04}
        ]}]});
        assert_eq!(rom_flags(&rom)[0]["severity"], "info");
        rom["joints"][0]["contacts"][2]["depthOfHeight"] = json!(0.06);
        let flags = rom_flags(&rom);
        assert_eq!(flags[0]["pose"], "bend-");
        assert_eq!(flags[0]["severity"], "warning");
        rom["joints"][0]["range"] = json!("chain");
        assert_eq!(rom_flags(&rom)[0]["severity"], "info");
    }
}

#[cfg(test)]
mod export_gate_tests {
    use super::*;
    use gb_gltf::{Animation, Channel, Document, Joint, Material, MeshData, Track};

    /// Loose pieces of a mesh made of flat strips, `[x0, x1, y]` each.
    fn loose(strips: &[[f32; 3]]) -> Vec<Value> {
        let positions: Vec<f32> = strips.iter().enumerate().flat_map(|(i, &[a, b, y])| {
            // The first has more corners, so that it is the main piece.
            let z = if i == 0 { 0.2 } else { 0.1 };
            let m = (a + b) / 2.;
            if i == 0 { vec![a, y, -z, m, y, -z, b, y, -z, a, y, z, m, y, z, b, y, z] } else { vec![a, y, -z, b, y, -z, a, y, z, b, y, z] }
        }).collect();
        let n = positions.len() / 3;
        let mut indices = vec![0, 3, 1, 1, 3, 4, 1, 4, 2, 2, 4, 5];
        for i in 1..strips.len() as u32 { let k = 6 + 4 * (i - 1); indices.extend([k, k + 2, k + 1, k + 1, k + 2, k + 3]); }
        let bytes = Document {
            scene_name: "strips".into(), joints: vec![Joint { name: "bone".into(), parent: None, rest: [0.; 3] }],
            meshes: vec![MeshData { name: "strips".into(), positions, normals: [0., 1., 0.].repeat(n), joints: vec![0; 4 * n], weights: [1., 0., 0., 0.].repeat(n), indices, ..Default::default() }],
            material: Material::Clay { name: "plain".into(), roughness: 0.5 }, animations: vec![], scene_extras: None,
        }.to_glb().unwrap();
        geometry_gate(&GlbAsset::load(&bytes).unwrap(), None, 0.01).unwrap()["detail"]["lods"][0]["detachedPieces"].as_array().unwrap().clone()
    }

    #[test]
    fn a_piece_may_reach_the_body_through_another_piece() {
        // B rests on A, and A on the body, in either order.
        assert!(loose(&[[0., 1., 0.], [0.9, 1.5, 0.005], [1.4, 2., 0.01]]).is_empty());
        assert!(loose(&[[0., 1., 0.], [1.4, 2., 0.01], [0.9, 1.5, 0.005]]).is_empty());
        // Two that touch only each other are both loose.
        assert_eq!(loose(&[[0., 1., 0.], [1.2, 1.6, 0.], [1.5, 2., 0.005]]).len(), 2);
    }

    /// One foot that slides and sinks 0.1 for a moment around 0.806 s and
    /// again, somewhere else, around 1.206 s. Both fall between the 60 Hz samples.
    fn stepping(bad: bool, spans: Value) -> Value {
        let y = if bad { -0.1 } else { 0.0 };
        let doc = Document {
            scene_name: "step".into(),
            joints: vec![Joint { name: "root".into(), parent: None, rest: [0.; 3] }, Joint { name: "socket_fore_L".into(), parent: Some(0), rest: [0.; 3] }],
            meshes: vec![MeshData { name: "m".into(), positions: vec![0., 0., 0., 1., 0., 0., 0., 1., 0.], normals: [0., 1., 0.].repeat(3), joints: vec![0; 12], weights: [1., 0., 0., 0.].repeat(3), indices: vec![0, 1, 2], ..Default::default() }],
            animations: vec![Animation { name: "haul".into(), weights: None, extras: Some(json!({"loop": false, "grounded": true, "groundTimes": spans})),
                tracks: vec![Track { joint: 1, times: vec![0., 0.801, 0.806, 0.811, 1.0, 1.201, 2.0], channel: Channel::Translation(vec![[0.; 3], [0.; 3], [if bad { 0.1 } else { 0. }, y, 0.], [0.; 3], [0.; 3], [0.5, 0., 0.], [0.5, 0., 0.]]) }] }],
            material: Material::Clay { name: "test".into(), roughness: 0.5 },
            scene_extras: Some(json!({"groundSupports":[{"key":"fore_L","sole":"socket_fore_L"}]})),
        };
        let glb = GlbAsset::load(&doc.to_glb().unwrap()).unwrap();
        feet_gate_for(&glb, 0.01, 0.01, None).unwrap()
    }

    #[test]
    fn a_short_time_on_the_ground_is_still_measured() {
        let bad = stepping(true, json!([[0.803, 0.809]]));
        let row = &bad["detail"]["clips"]["haul"]["fore_L"];
        assert!(bad["pass"] == false && row["sink"].as_f64().unwrap() > 0.09 && row["slide"].as_f64().unwrap() > 0.03, "{bad}");
        assert!((row["sinkTime"].as_f64().unwrap() - 0.806).abs() < 1e-6, "{bad}");
        assert_eq!(stepping(false, json!([[0.803, 0.809]]))["pass"], true);
        // Two times on the ground, in two places. Neither slides.
        let two = stepping(false, json!([[0.803, 0.809], [1.203, 1.209]]));
        assert_eq!(two["pass"], true, "{two}");
        assert!(stepping(false, json!([[0.803, 1.209]]))["pass"] == false);
    }

    #[test]
    fn a_foot_that_is_never_planted_is_not_said_to_hold_still() {
        let lifted = |down: bool| {
            let mut doc = json!({"foot": "fore_L"});
            doc["type"] = json!(if down { "footdown" } else { "footup" });
            doc["phase"] = json!(0.0);
            doc
        };
        let gate = |events: Value| {
            let doc = Document {
                scene_name: "air".into(),
                joints: vec![Joint { name: "root".into(), parent: None, rest: [0.; 3] }, Joint { name: "socket_fore_L".into(), parent: Some(0), rest: [0.; 3] }],
                meshes: vec![MeshData { name: "m".into(), positions: vec![0., 0., 0., 1., 0., 0., 0., 1., 0.], normals: [0., 1., 0.].repeat(3), joints: vec![0; 12], weights: [1., 0., 0., 0.].repeat(3), indices: vec![0, 1, 2], ..Default::default() }],
                animations: vec![Animation { name: "haul".into(), weights: None, extras: Some(json!({"loop": false, "events": events, "groundTimes": [[0.5, 1.0]]})),
                    tracks: vec![Track { joint: 1, times: vec![0., 2.], channel: Channel::Translation(vec![[0.; 3], [0.; 3]]) }] }],
                material: Material::Clay { name: "test".into(), roughness: 0.5 },
                scene_extras: None,
            };
            feet_gate_for(&GlbAsset::load(&doc.to_glb().unwrap()).unwrap(), 0.01, 0.01, None).unwrap()["detail"]["clips"]["haul"]["fore_L"].clone()
        };
        let up = gate(json!([lifted(false)]));
        assert!(up["slide"].is_null() && up["note"].is_string() && up["pass"] == true, "{up}");
        assert_eq!(gate(json!([lifted(true)]))["slide"], 0.0);
    }

    #[test]
    fn malformed_motion_blocks_only_its_own_requested_clip() {
        let animation = |name: &str| Animation {
            name: name.into(), weights: None,
            extras: Some(json!({"grounded":true,"loop":true})),
            tracks: vec![Track {
                joint: 0,
                times: vec![0., 0.25],
                channel: Channel::Translation(vec![[0., 0., 0.], [0., 0., 0.]]),
            }],
        };
        let doc = Document {
            scene_name: "isolated clips".into(),
            joints: vec![
                Joint { name: "root".into(), parent: None, rest: [0.; 3] },
                Joint { name: "socket_fore_L".into(), parent: Some(0), rest: [0.; 3] },
            ],
            meshes: vec![MeshData {
                name: "test".into(),
                positions: vec![-0.05, 0., 0., 0., 0.05, 0.05, 0.05, 0., 0.],
                normals: [0., 1., 0.].repeat(3),
                joints: vec![0; 12],
                weights: [1., 0., 0., 0.].repeat(3),
                indices: vec![0, 1, 2],
                ..Default::default()
            }],
            animations: vec![animation("walk"), animation("unrecognized")],
            material: Material::Clay { name: "test".into(), roughness: 0.5 },
            scene_extras: Some(json!({"groundSupports":[{"key":"fore_L","sole":"socket_fore_L"}]})),
        };
        let mut glb = GlbAsset::load(&doc.to_glb().unwrap()).unwrap();
        let walk = "walk".to_owned();
        let other = "unrecognized".to_owned();
        let before = export_clip_gates(&glb, &[walk.clone(), other.clone()]).unwrap();
        assert_eq!(before["clips"][&walk]["pass"], true, "{before}");
        assert_eq!(before["clips"][&other]["pass"], true, "{before}");

        // A target path this reader does not know: decoding the clip
        // returns an ordinary sampling error without affecting the rest mesh.
        glb.glb.json["animations"][1]["channels"][0]["target"]["path"] = json!("pointer");
        let walk_only = export_clip_gates(&glb, &[walk.clone()]).unwrap();
        assert_eq!(walk_only["clips"][&walk], before["clips"][&walk]);
        let mixed = export_clip_gates(&glb, &[walk.clone(), other.clone()]).unwrap();
        assert_eq!(mixed["clips"][&walk], before["clips"][&walk]);
        assert_eq!(mixed["clips"][&other]["pass"], false, "{mixed}");
        let failures = mixed["clips"][&other]["failures"].as_array().unwrap();
        for gate in ["loop closure", "planted feet neither slide nor sink", "skin stays above the floor"] {
            assert!(failures.iter().any(|f| f["gate"] == gate
                && f["detail"]["error"] == "unsupported animation path"), "{gate}: {mixed}");
        }
    }
}
